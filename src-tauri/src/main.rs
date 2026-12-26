#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod background;
mod game;
mod links;
mod presence;
mod profiles;
mod recovery;
mod social;
mod streak;
mod update;
mod weather;

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use tauri::{AppHandle, Emitter, Manager, State};

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    Ru,
    En,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Arms {
    Classic,
    Slim,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
struct Preferences {
    nickname: String,
    version: String,
    loader: String,
    build: String,
    pack: String,
    instance: String,
    base_memory: u32,
    language: Language,
    festive: bool,
    background: background::Background,
    dimming: u8,
    atmosphere: weather::Atmosphere,
    arms: Arms,
    memory: u32,
    game_dir: String,
    minimize: bool,
    close_on_launch: bool,
    show_skin: bool,
    discord: bool,
    update_repo: String,
    jvm: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            nickname: "FoxPlayer".into(),
            version: "1.21.1".into(),
            loader: "vanilla".into(),
            build: String::new(),
            pack: String::new(),
            instance: String::new(),
            base_memory: 2048,
            language: Language::Ru,
            festive: true,
            background: background::Background::Forest,
            dimming: 20,
            atmosphere: weather::Atmosphere::default(),
            arms: Arms::Classic,
            memory: 2048,
            game_dir: String::new(),
            minimize: false,
            close_on_launch: true,
            show_skin: true,
            discord: true,
            update_repo: String::new(),
            jvm: String::new(),
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Profile {
    streak: streak::Streak,
    prefs: Preferences,
    skin: Option<String>,
    installed: BTreeSet<String>,
    packs: Vec<game::mods::Pack>,
}
#[derive(Clone, Serialize)]
struct Status {
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnosis: Option<game::crash::Diagnosis>,
    stage: &'static str,
    percent: u8,
    version: String,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            stage: "idle",
            diagnosis: None,
            percent: 0,
            version: String::new(),
        }
    }
}
struct Inner {
    busy: bool,
    profile: Profile,
    status: Status,
}
struct Store {
    minecraft: PathBuf,
    folder: PathBuf,
    inner: Mutex<Inner>,
}
impl Store {
    fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        self.inner.lock().map_err(|e| e.to_string())
    }
    fn commit(&self, state: &mut Inner, next: Profile) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        recovery::save(&self.folder.join("profile.json"), &bytes).map_err(|e| e.to_string())?;
        state.profile = next;
        Ok(())
    }
}
fn load_profile_file(folder: &Path) -> anyhow::Result<Profile> {
    let path = folder.join("profile.json");
    let profile = recovery::load(&path, |bytes| {
        // Profile uses serde defaults for older versions, so even {} would otherwise pass.
        let data: serde_json::Value = serde_json::from_slice(bytes)?;
        anyhow::ensure!(data["prefs"].is_object(), "Missing preferences");
        let profile: Profile = serde_json::from_value(data)?;
        game::validate_settings(&profile.prefs).map_err(anyhow::Error::msg)?;
        Ok(profile)
    })?;
    Ok(profile.unwrap_or_default())
}

fn minecraft_dir(data: &Path) -> std::io::Result<PathBuf> {
    let current = data.join("FoxyLauncher");
    let legacy = data.join("PineLauncher");
    if !current.try_exists()? && legacy.is_dir() {
        return Ok(legacy.join("minecraft"));
    }
    Ok(current.join("minecraft"))
}

#[test]
fn minecraft_directory_precedence() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let current = tmp.path().join("FoxyLauncher");
    let legacy = tmp.path().join("PineLauncher");
    assert_eq!(minecraft_dir(tmp.path())?, current.join("minecraft"));
    fs::create_dir(&legacy)?;
    assert_eq!(minecraft_dir(tmp.path())?, legacy.join("minecraft"));
    fs::create_dir(&current)?;
    assert_eq!(minecraft_dir(tmp.path())?, current.join("minecraft"));
    Ok(())
}

fn atomic_file(dir: &Path, path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(data)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
fn local_skin(name: &str) -> Result<&str> {
    if name.starts_with("skin-")
        && name.ends_with(".png")
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
    {
        Ok(name)
    } else {
        Err("invalid_skin".into())
    }
}
#[derive(Serialize)]
struct Snapshot {
    profile: Profile,
    status: Status,
    default_dir: PathBuf,
    has_background: bool,
}
#[tauri::command]
fn load_profile(app: AppHandle, store: State<Store>) -> Result<Snapshot> {
    let s = store.lock()?;
    Ok(Snapshot {
        default_dir: app.path().data_dir().map_err(|e| e.to_string())?
            .join("FoxyLauncher").join("minecraft"),
        has_background: {
            let path = background::directory(&store).join(background::FILE);
            path.is_file() || path.with_added_extension("bak").is_file()
        },
        profile: s.profile.clone(),
        status: s.status.clone(),
    })
}
#[tauri::command]
fn save_profile(mut prefs: Preferences, store: State<Store>) -> Result<()> {
    if !prefs.update_repo.is_empty() {
        update::repository(&prefs.update_repo).map_err(|e| e.to_string())?;
    }
    prefs.dimming = prefs.dimming.clamp(20, 85);
    game::validate_settings(&prefs)?;
    if prefs.nickname.len() > 16
        || !prefs
            .nickname
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err("invalid_profile".into());
    }
    let mut s = store.lock()?;
    let mut next = s.profile.clone();
    prefs.nickname.clone_from(&next.prefs.nickname);
    prefs.arms = next.prefs.arms;
    profiles::save_settings(&store, &next.prefs, &mut prefs)?;
    next.prefs = prefs;
    store.commit(&mut s, next)
}
fn load_skin_file(folder: &Path, name: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let path = folder.join(local_skin(name).map_err(anyhow::Error::msg)?);
    recovery::load(&path, |bytes| {
        validate_png(bytes).map_err(anyhow::Error::msg)?;
        Ok(bytes.to_vec())
    })
}

#[test]
fn restores_valid_skin_without_trusting_a_corrupt_png() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let name = "skin-test.png";
    let path = dir.path().join(name);
    image::RgbImage::new(64, 64).save(&path)?;
    let initial = load_skin_file(dir.path(), name)?;
    assert!(initial.is_some());
    fs::write(&path, b"broken")?;
    assert_eq!(load_skin_file(dir.path(), name)?, initial);
    Ok(())
}

fn validate_png(bytes: &[u8]) -> Result<()> {
    validate_skin_size(bytes, false)
}

fn validate_skin_size(bytes: &[u8], legacy: bool) -> Result<()> {
    if bytes.len() > 1024 * 1024 {
        return Err("invalid_png".into());
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: 4 * 1024 * 1024,
    });
    let mut reader = decoder.read_info().map_err(|_| "invalid_png")?;
    if reader.info().width != 64 || !(reader.info().height == 64 || legacy && reader.info().height == 32) {
        return Err("invalid_png".into());
    }
    let mut out = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut out).map_err(|_| "invalid_png")?;
    Ok(())
}
#[tauri::command]
fn read_skin(account: Option<String>, store: State<Store>) -> Result<Option<Vec<u8>>> {
    let s = store.lock()?;
    let skin = if let Some(id) = account {
        profiles::accounts(&store.folder)?
            .into_iter()
            .find(|a| a.id == id)
            .and_then(|a| a.skin_file)
    } else {
        s.profile.skin.clone()
    };
    match skin {
        Some(name) => load_skin_file(&store.folder, &name).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}
#[tauri::command]
fn set_skin(
    bytes: Option<Vec<u8>>,
    arms: Arms,
    app: AppHandle,
    store: State<Store>,
) -> Result<Option<String>> {
    if let Some(data) = &bytes {
        validate_png(data)?;
    }
    let mut s = store.lock()?;
    let previous = s.profile.skin.clone();
    let mut next = s.profile.clone();
    let mut fresh = None;
    if let Some(data) = bytes {
        let mut file = tempfile::Builder::new()
            .prefix("skin-")
            .suffix(".png")
            .tempfile_in(&store.folder)
            .map_err(|e| e.to_string())?;
        file.write_all(&data)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        let (_, path) = file.keep().map_err(|e| e.to_string())?;
        if let Err(e) = atomic_file(&store.folder, &path.with_added_extension("bak"), &data) {
            eprintln!("Skin backup unavailable: {e}");
        }
        next.skin = path.file_name().map(|p| p.to_string_lossy().into_owned());
        fresh = Some(path);
    } else {
        next.skin = None;
    }
    next.prefs.arms = arms;
    if let Err(e) = profiles::save_skin(&store, &mut s, next) {
        if let Some(path) = fresh {
            let _ = fs::remove_file(path.with_added_extension("bak"));
            let _ = fs::remove_file(path);
        }
        return Err(e);
    }
    let current = s.profile.skin.clone();
    drop(s);
    if let Some(name) = previous.and_then(|n| local_skin(&n).ok().map(str::to_owned)) {
        let path = store.folder.join(name);
        let _ = fs::remove_file(path.with_added_extension("bak"));
        let _ = fs::remove_file(path);
    }
    app.emit("mascot:skin-changed", &current)
        .map_err(|e| e.to_string())?;
    Ok(current)
}
fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(game::SkinSession::default())
        .on_window_event(game::keep_skin_server_alive)
        .manage(links::Pending::default())
        .manage(weather::Cache::default())
        .manage(profiles::schematics::catalog::Catalog::default())
        .manage(profiles::migration::Preview::default())
        .setup(|app| {
            let folder = app.path().app_data_dir()?;
            fs::create_dir_all(&folder)?;
            let mut profile = load_profile_file(&folder)?;
            let minecraft = minecraft_dir(&app.path().data_dir()?)?;
            profiles::restore(&folder, &minecraft, &mut profile)?;
            profile.installed.retain(|id| {
                game::valid_id(id) && {
                    let dir = minecraft.join("versions").join(id);
                    dir.join("client.jar").is_file() || dir.join(format!("{id}.json")).is_file()
                }
            });
            app.manage(update::Installed::current(app.handle())?);
            app.manage(Store {
                minecraft,
                folder,
                inner: Mutex::new(Inner {
                    busy: false,
                    profile,
                    status: Status::default(),
                }),
            });
            links::setup(app.handle())?;
            social::start(app.handle().clone())?;
            presence::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            profiles::drops::inspect_drop,
            profiles::drops::install_drop,
            links::pending_install,
            links::answer_install,
            load_profile,
            update::check_launcher_update,
            update::install_launcher_update,
            streak::open_streak,
            streak::set_cosmetic,
            save_profile,
            background::background_image,
            weather::search_city,
            weather::fetch_city_weather,
            read_skin,
            set_skin,
            profiles::list_accounts,
            profiles::account_action,
            profiles::list_instances,
            profiles::instance_action,
            profiles::import_external::scan_external_launchers,
            profiles::import_external::import_external_instance,
            profiles::migration::preview_instance_migration,
            profiles::migration::migrate_instance,
            profiles::migration::audit_and_fix_mods,
            profiles::library::instance_media,
            profiles::library::screenshot,
            profiles::library::world_action,
            profiles::schematics::list_schematics,
            profiles::schematics::materials::get_schematic_materials,
            profiles::schematics::textures::get_block_textures,
            profiles::schematics::catalog::search_schematics_catalog,
            profiles::schematics::catalog::preview_catalog_schematic,
            profiles::schematics::catalog::install_catalog_schematic,
            profiles::schematics::import_schematic,
            profiles::schematics::copy_schematic_to_instance,
            profiles::schematics::delete_schematic,
            profiles::schematics::open_schematics_folder,
            game::mods::litematica::check_litematica_installed,
            game::mods::litematica::install_litematica,
            game::list_versions,
            game::list_java,
            game::install_java,
            social::friends,
            game::server_host::host_server,
            game::run_minecraft,
            game::loaders::list_loaders,
            game::loaders::local_profiles,
            game::loaders::optifine::import_optifine,
            game::mods::search_modrinth,
            game::mods::install_modrinth_project,
            game::mods::presets::mod_preset,
            game::mods::presets::install_mod_preset,
            game::mods::list_mods,
            game::mods::list_shaders,
            game::mods::list_resourcepacks,
            game::mods::delete_resourcepack,
            game::mods::delete_shader,
            game::mods::toggle_mod,
            game::mods::delete_mod
        ])
        .build(tauri::generate_context!())?
        .run(|app, event| {
            match event {
                tauri::RunEvent::ExitRequested { code: None, api, .. } if game::window_unloaded(app) || social::defer_exit(app) => {
                    api.prevent_exit();
                }
                tauri::RunEvent::WindowEvent {
                    label, event: tauri::WindowEvent::Destroyed, ..
                } if label == "main" && game::window_unloaded(app) => {
                    app.state::<game::SkinSession>().destroyed.notify_one();
                }
                _ => {}
            }
        });
    Ok(())
}
