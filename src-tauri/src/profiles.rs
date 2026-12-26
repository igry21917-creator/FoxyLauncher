pub(crate) mod drops;
pub(crate) mod import_external;
pub(crate) mod library;
pub(crate) mod migration;
pub(crate) mod packs;
pub(crate) mod schematics;
use crate::{game, recovery, Arms, Inner, Preferences, Profile, Store};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(crate) struct Account {
    pub id: String,
    username: String,
    pub skin_file: Option<String>,
    arm_model: Arms,
    active: bool,
}

fn write(dir: &Path, name: &str, data: &impl Serialize) -> Result<()> {
    recovery::save(&dir.join(name), &serde_json::to_vec_pretty(data)?)
}

fn load_accounts(folder: &Path) -> Result<Option<Vec<Account>>> {
    recovery::load(&folder.join("accounts.json"), |bytes| {
        let list: Vec<Account> = serde_json::from_slice(bytes)?;
        ensure!(
            list.iter().filter(|a| a.active).count() == 1,
            "Invalid active account"
        );
        ensure!(
            list.iter()
                .all(|a| !a.id.is_empty() && !a.username.is_empty()),
            "Invalid account"
        );
        Ok(list)
    })
}

pub(crate) fn accounts(folder: &Path) -> crate::Result<Vec<Account>> {
    load_accounts(folder)
        .and_then(|list| list.context("Missing accounts"))
        .map_err(|e| e.to_string())
}

fn apply_account(profile: &mut Profile, list: &[Account]) -> Result<()> {
    let active = list
        .iter()
        .find(|a| a.active)
        .context("No active account")?;
    profile.prefs.nickname.clone_from(&active.username);
    profile.prefs.arms = active.arm_model;
    profile.skin.clone_from(&active.skin_file);
    Ok(())
}

pub(crate) fn restore(folder: &Path, root: &Path, profile: &mut Profile) -> Result<()> {
    if let Some(list) = load_accounts(folder)? {
        apply_account(profile, &list)?;
    } else {
        let first = Account {
            id: Uuid::new_v4().to_string(),
            username: profile.prefs.nickname.clone(),
            skin_file: profile.skin.clone(),
            arm_model: profile.prefs.arms,
            active: true,
        };
        write(folder, "accounts.json", &[first])?;
    }
    let p = &mut profile.prefs;
    if p.instance.is_empty() {
        p.base_memory = p.memory;
    } else if let Ok(instance) = read_instance(root, &p.instance) {
        instance.apply(p);
    } else {
        p.instance.clear();
        p.memory = p.base_memory;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn list_accounts(store: State<Store>) -> crate::Result<Vec<Account>> {
    accounts(&store.folder)
}

fn change_account(list: &mut Vec<Account>, action: &str, id: &str, name: &str) -> Result<()> {
    if matches!(action, "add" | "rename") {
        ensure!(
            (3..=16).contains(&name.len())
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "invalid_profile"
        );
        ensure!(
            !list
                .iter()
                .any(|a| a.username.eq_ignore_ascii_case(name) && (action == "add" || a.id != id)),
            "duplicate_account"
        );
    }
    if action == "add" {
        for a in list.iter_mut() {
            a.active = false;
        }
        list.push(Account {
            id: Uuid::new_v4().to_string(),
            username: name.into(),
            arm_model: Arms::Classic,
            skin_file: None,
            active: true,
        });
        return Ok(());
    }
    let index = list
        .iter()
        .position(|a| a.id == id)
        .context("Unknown account")?;
    match action {
        "select" => {
            for a in list.iter_mut() {
                a.active = a.id == id;
            }
        }
        "rename" => list[index].username = name.into(),
        "delete" => {
            ensure!(list.len() > 1, "Cannot delete last account");
            if list.remove(index).active {
                list[0].active = true;
            }
        }
        _ => anyhow::bail!("Unknown account action"),
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn account_action(
    app: AppHandle,
    store: State<Store>,
    action: String,
    id: String,
    name: String,
) -> crate::Result<()> {
    let mut state = store.lock()?;
    if state.busy {
        return Err("busy".into());
    }
    let mut list = accounts(&store.folder)?;
    change_account(&mut list, &action, &id, name.trim()).map_err(|e| e.to_string())?;
    let mut next = state.profile.clone();
    apply_account(&mut next, &list).map_err(|e| e.to_string())?;
    let changed = next.skin != state.profile.skin;
    let skin = next.skin.clone();
    write(&store.folder, "accounts.json", &list).map_err(|e| e.to_string())?;
    state.profile = next;
    drop(state);
    if changed {
        app.emit("mascot:skin-changed", skin)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn save_skin(store: &Store, state: &mut Inner, next: Profile) -> crate::Result<()> {
    let mut list = accounts(&store.folder)?;
    let active = list
        .iter_mut()
        .find(|a| a.active)
        .ok_or("No active account")?;
    active.skin_file.clone_from(&next.skin);
    active.arm_model = next.prefs.arms;
    write(&store.folder, "accounts.json", &list).map_err(|e| e.to_string())?;
    state.profile = next;
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub(crate) struct Instance {
    #[serde(default)]
    id: String,
    name: String,
    icon: String,
    game_version: String,
    loader: String,
    loader_version: String,
    memory: u32,
}
impl Instance {
    fn apply(&self, p: &mut Preferences) {
        p.instance.clone_from(&self.id);
        p.version.clone_from(&self.game_version);
        p.loader.clone_from(&self.loader);
        p.build.clone_from(&self.loader_version);
        p.pack.clear();
        p.memory = self.memory;
    }
}

pub(crate) fn game_dir(root: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        Uuid::parse_str(id)?.to_string() == id,
        "Invalid instance ID"
    );
    let path = root.join("instances").join(id);
    ensure!(
        path.is_dir() && !path.is_symlink(),
        "Missing instance directory"
    );
    Ok(path)
}
fn read_instance(root: &Path, id: &str) -> Result<Instance> {
    let dir = game_dir(root, id)?;
    recovery::load(&dir.join("instance.json"), |bytes| {
        let spec: Instance = serde_json::from_slice(bytes)?;
        ensure!(
            spec.id == id && !spec.name.is_empty(),
            "Invalid instance metadata"
        );
        let mut prefs = Preferences::default();
        spec.apply(&mut prefs);
        game::validate_settings(&prefs).map_err(anyhow::Error::msg)?;
        Ok(spec)
    })?
    .context("Missing instance metadata")
}

pub(crate) fn instance_name(root: &Path, id: &str) -> String {
    read_instance(root, id).map(|i| i.name).unwrap_or_default()
}

pub(crate) fn match_game(
    store: &Store,
    p: &mut Preferences,
    g: &crate::social::Game,
) -> crate::Result<()> {
    if !g.instance.is_empty() {
        let spec = instances(&store.minecraft)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|i| {
                i.name == g.instance
                    && i.game_version == g.version
                    && i.loader == g.loader
                    && i.loader_version == g.build
            })
            .ok_or("Missing matching instance")?;
        spec.apply(p);
    } else {
        p.instance.clear();
        p.pack.clone_from(&g.pack);
        p.version.clone_from(&g.version);
        p.loader.clone_from(&g.loader);
        p.build.clone_from(&g.build);
        if !g.pack.is_empty()
            && !store
                .lock()?
                .profile
                .packs
                .iter()
                .any(|pack| pack.matches_game(g))
        {
            return Err("Missing matching modpack".into());
        }
    }
    Ok(())
}

fn instances(root: &Path) -> Result<Vec<Instance>> {
    let parent = root.join("instances");
    fs::create_dir_all(&parent)?;
    let mut items = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if let Ok(item) = read_instance(root, &entry.file_name().to_string_lossy()) {
            items.push(item);
        }
    }
    items.sort_by_key(|i| i.name.to_lowercase());
    Ok(items)
}

#[tauri::command]
pub(crate) fn list_instances(store: State<Store>) -> crate::Result<Vec<Instance>> {
    instances(&store.minecraft).map_err(|e| e.to_string())
}

pub(crate) fn save_settings(
    store: &Store,
    old: &Preferences,
    p: &mut Preferences,
) -> crate::Result<()> {
    if p.instance.is_empty() {
        p.base_memory = p.memory;
        return Ok(());
    }
    if old.instance != p.instance
        || old.version != p.version
        || old.loader != p.loader
        || old.build != p.build
        || !p.pack.is_empty()
    {
        return Err("Invalid instance selection".into());
    }
    p.base_memory = old.base_memory;
    if p.memory != old.memory {
        let mut spec = read_instance(&store.minecraft, &p.instance).map_err(|e| e.to_string())?;
        spec.memory = p.memory;
        let dir = game_dir(&store.minecraft, &spec.id).map_err(|e| e.to_string())?;
        write(&dir, "instance.json", &spec).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn activate_optifine(store: &Store, p: Preferences) -> Result<()> {
    let mut state = store.lock().map_err(anyhow::Error::msg)?;
    let mut next = state.profile.clone();
    if !p.instance.is_empty() {
        let mut spec = read_instance(&store.minecraft, &p.instance)?;
        ensure!(
            spec.loader == "vanilla" && spec.game_version == p.version,
            "Instance changed"
        );
        spec.loader.clone_from(&p.loader);
        spec.loader_version.clone_from(&p.build);
        write(
            &game_dir(&store.minecraft, &p.instance)?,
            "instance.json",
            &spec,
        )?;
    }
    next.prefs = p;
    store.commit(&mut state, next).map_err(anyhow::Error::msg)
}

fn select(store: &Store, spec: &Instance) -> Result<()> {
    let mut state = store.lock().map_err(anyhow::Error::msg)?;
    let mut next = state.profile.clone();
    spec.apply(&mut next.prefs);
    game::validate_settings(&next.prefs).map_err(anyhow::Error::msg)?;
    store.commit(&mut state, next).map_err(anyhow::Error::msg)
}

async fn manage(
    app: &AppHandle,
    store: &Store,
    action: &str,
    id: &str,
    spec: Option<Instance>,
) -> Result<()> {
    let root = &store.minecraft;
    if action == "import" {
        return packs::import(app, store).await;
    }
    if action == "export" {
        return packs::export(root, read_instance(root, id)?).await;
    }
    if action == "create" {
        let mut item = spec.context("Missing instance")?;
        item.id = Uuid::new_v4().to_string();
        item.name = item.name.trim().to_owned();
        ensure!(
            !item.name.is_empty()
                && item.name.chars().count() <= 48
                && matches!(item.icon.as_str(), "box" | "trees" | "flame" | "paw-print"),
            "Invalid instance"
        );
        let mut prefs = store
            .lock()
            .map_err(anyhow::Error::msg)?
            .profile
            .prefs
            .clone();
        item.apply(&mut prefs);
        game::validate_settings(&prefs).map_err(anyhow::Error::msg)?;
        let parent = root.join("instances");
        fs::create_dir_all(&parent)?;
        let temp = tempfile::tempdir_in(&parent)?;
        write(temp.path(), "instance.json", &item)?;
        for folder in ["mods", "saves", "config"] {
            fs::create_dir(temp.path().join(folder))?;
        }
        let path = parent.join(&item.id);
        fs::rename(temp.path(), &path)?;
        if prefs.loader == "vanilla" {
            return select(store, &item);
        }
        if let Err(e) = game::run(app, store, &prefs, false, None).await {
            let _ = game::publish(app, "error", 0, &prefs.version);
            let _ = app.emit("game:log", format!("{e:#}"));
            return Err(e);
        }
        return select(store, &item);
    }
    let item = read_instance(root, id)?;
    let dir = game_dir(root, id)?;
    match action {
        "select" => select(store, &item)?,
        "open" => {
            let explorer =
                PathBuf::from(std::env::var_os("SystemRoot").context("Missing Windows root")?)
                    .join("explorer.exe");
            std::process::Command::new(explorer).arg(dir).spawn()?;
        }
        "delete" => {
            let mut state = store.lock().map_err(anyhow::Error::msg)?;
            if state.profile.prefs.instance == id {
                let mut next = state.profile.clone();
                next.prefs.instance.clear();
                next.prefs.memory = next.prefs.base_memory;
                store.commit(&mut state, next).map_err(anyhow::Error::msg)?;
            }
            let trash = root.join("removed-instances");
            fs::create_dir_all(&trash)?;
            fs::rename(dir, trash.join(id))?;
        }
        _ => anyhow::bail!("Unknown instance action"),
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn instance_action(
    app: AppHandle,
    store: State<'_, Store>,
    action: String,
    id: String,
    spec: Option<Instance>,
) -> crate::Result<()> {
    {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
    }
    let result = manage(&app, &store, &action, &id, spec).await;
    store.lock()?.busy = false;
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    fn store(folder: &Path) -> Store {
        Store {
            minecraft: folder.join("mc"),
            folder: folder.to_owned(),
            inner: Mutex::new(Inner {
                busy: false,
                profile: Profile::default(),
                status: Default::default(),
            }),
        }
    }
    #[test]
    fn restore_recovers_profile_and_active_account_together() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        let mut profile = Profile::default();
        profile.prefs.memory = 4096;
        profile.prefs.nickname = "Alex".into();
        fs::write(folder.join("profile.json"), serde_json::to_vec(&profile)?)?;
        let mut profile = crate::load_profile_file(folder)?;
        restore(folder, folder, &mut profile)?;
        let mut list = load_accounts(folder)?.context("Missing accounts")?;
        change_account(&mut list, "add", "", "Steve")?;
        write(folder, "accounts.json", &list)?;
        for account in &mut list {
            account.active = false;
        }
        fs::write(folder.join("accounts.json"), serde_json::to_vec(&list)?)?;
        fs::write(folder.join("profile.json"), [0; 169])?;
        let mut restored = crate::load_profile_file(folder)?;
        restore(folder, folder, &mut restored)?;
        assert_eq!(restored.prefs.memory, 4096);
        assert_eq!(restored.prefs.nickname, "Steve");
        assert_eq!(load_accounts(folder)?.context("Missing accounts")?.len(), 2);
        for name in ["accounts.json", "profile.json"] {
            assert_eq!(
                fs::read(folder.join(name))?,
                fs::read(folder.join(format!("{name}.bak")))?
            );
        }
        Ok(())
    }

    #[test]
    fn startup_without_usable_copies_preserves_damaged_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        for name in ["accounts.json", "profile.json"] {
            fs::write(folder.join(name), b"{}")?;
            fs::write(folder.join(format!("{name}.bak")), b"broken")?;
        }
        let mut profile = crate::load_profile_file(folder)?;
        restore(folder, folder, &mut profile)?;
        assert_eq!(profile.prefs.nickname, "FoxPlayer");
        assert_eq!(load_accounts(folder)?.context("Missing accounts")?.len(), 1);
        let damaged = fs::read_dir(folder)?.collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(
            damaged
                .iter()
                .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
                .count(),
            4
        );
        Ok(())
    }

    #[test]
    fn account_migration_and_switch() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let store = store(tmp.path());
        let mut state = store.lock().map_err(anyhow::Error::msg)?;
        let p = &mut state.profile;
        p.prefs.nickname = "Alex".into();
        p.prefs.arms = Arms::Slim;
        p.skin = Some("skin-alex.png".into());
        restore(tmp.path(), &store.minecraft, p)?;
        let mut list = accounts(tmp.path()).map_err(anyhow::Error::msg)?;
        let alex = list[0].id.clone();
        assert!(change_account(&mut list, "delete", &alex, "").is_err());
        change_account(&mut list, "add", "", "Steve")?;
        let steve = list[1].id.clone();
        assert!(change_account(&mut list, "rename", &steve, "aLeX").is_err());
        apply_account(p, &list)?;
        assert!(p.skin.is_none() && matches!(p.prefs.arms, Arms::Classic));
        write(tmp.path(), "accounts.json", &list)?;
        let mut updated = p.clone();
        updated.skin = Some("skin-steve.png".into());
        save_skin(&store, &mut state, updated).map_err(anyhow::Error::msg)?;
        let mut list = accounts(tmp.path()).map_err(anyhow::Error::msg)?;
        assert_eq!(list[1].skin_file.as_deref(), Some("skin-steve.png"));
        change_account(&mut list, "select", &alex, "")?;
        change_account(&mut list, "rename", &alex, "Alex2")?;
        write(tmp.path(), "accounts.json", &list)?;
        let mut restored = Profile::default();
        restore(tmp.path(), &store.minecraft, &mut restored)?;
        assert_eq!(restored.prefs.nickname, "Alex2");
        assert!(matches!(restored.prefs.arms, Arms::Slim));
        assert_eq!(restored.skin.as_deref(), Some("skin-alex.png"));
        change_account(&mut list, "delete", &alex, "")?;
        assert!(list[0].active && list[0].id == steve);
        Ok(())
    }

    #[test]
    fn vanilla_to_optifine() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let store = store(tmp.path());
        let item = Instance {
            id: Uuid::new_v4().to_string(),
            name: "Grove".into(),
            icon: "trees".into(),
            game_version: "1.21.1".into(),
            loader: "vanilla".into(),
            loader_version: String::new(),
            memory: 4096,
        };
        let path = store.minecraft.join("instances").join(&item.id);
        fs::create_dir_all(path.join("saves"))?;
        fs::write(path.join("saves/marker"), "world")?;
        write(&path, "instance.json", &item)?;
        select(&store, &item)?;
        let mut prefs = Preferences::default();
        item.apply(&mut prefs);
        prefs.loader = "optifine".into();
        prefs.build = "HD_U_J1".into();
        activate_optifine(&store, prefs)?;
        fs::write(path.join("instance.json"), b"truncated")?;
        let updated = read_instance(&store.minecraft, &item.id)?;
        assert_eq!(updated.loader, "optifine");
        assert_eq!(updated.loader_version, "HD_U_J1");
        assert_eq!(updated.memory, 4096);
        assert_eq!(fs::read_to_string(path.join("saves/marker"))?, "world");
        Ok(())
    }

    #[test]
    fn isolated_instances() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let store = store(tmp.path());
        let root = &store.minecraft;
        let mut p = Preferences::default();
        assert!(game_dir(root, "../other").is_err());
        for memory in [4096, 8192] {
            let item = Instance {
                id: Uuid::new_v4().to_string(),
                name: "A".into(),
                icon: "trees".into(),
                game_version: "1.21.1".into(),
                loader: "fabric".into(),
                loader_version: "0.16.14".into(),
                memory,
            };
            let path = root.join("instances").join(&item.id);
            fs::create_dir_all(&path)?;
            write(&path, "instance.json", &item)?;
            item.apply(&mut p);
            let dir = game::mods::directory(root, &p)?;
            assert_eq!(dir, path);
            for child in ["mods", "config", "saves"] {
                assert!(!dir.join(child).exists());
                fs::create_dir(dir.join(child))?;
                fs::write(dir.join(child).join("marker"), memory.to_string())?;
            }
        }
        let old = p.clone();
        p.memory = 6144;
        save_settings(&store, &old, &mut p).map_err(anyhow::Error::msg)?;
        select(&store, &read_instance(root, &p.instance)?)?;
        assert_eq!(
            store
                .lock()
                .map_err(anyhow::Error::msg)?
                .profile
                .prefs
                .memory,
            6144
        );
        let all = instances(root)?;
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|i| i.memory == 4096));
        assert_eq!(p.base_memory, 2048);
        Ok(())
    }
}
