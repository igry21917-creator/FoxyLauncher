use super::*;
use crate::game::mods::{
    self,
    compat::{self, Plan, Report},
};
use std::sync::Mutex;
use tokio::task::spawn_blocking;

#[derive(Default)]
pub(crate) struct Preview(Mutex<Option<Migration>>);

struct Migration {
    token: String,
    source: Instance,
    target: Instance,
    plan: Plan,
}

#[derive(Serialize)]
pub(crate) struct Summary {
    token: String,
    build: String,
    report: Report,
}

fn begin(store: &Store) -> crate::Result<Preferences> {
    let mut state = store.lock()?;
    if state.busy {
        return Err("busy".into());
    }
    state.busy = true;
    Ok(state.profile.prefs.clone())
}

fn check_source(root: &Path, id: &str) -> Result<PathBuf> {
    library::check(&root.join("instances"))?;
    let dir = game_dir(root, id)?;
    library::check(&dir)?;
    library::check(&dir.join("instance.json"))?;
    library::check(&dir.join("mods"))?;
    Ok(dir)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    library::check(from)?;
    fs::create_dir_all(to)?;
    if !from.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        library::check(&path)?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&path, &dest)?;
        } else {
            ensure!(
                entry.file_type()?.is_file(),
                "Unexpected file: {}",
                path.display()
            );
            fs::copy(path, dest)?;
        }
    }
    Ok(())
}

async fn stage_mods(base: &Path, plan: &Plan) -> Result<tempfile::TempDir> {
    let mods = base.join("mods");
    let temp = tempfile::tempdir_in(base)?;
    let stage = temp.path().join("mods");
    spawn_blocking(move || copy_tree(&mods, &stage)).await??;
    plan.stage(&temp.path().join("mods")).await?;
    Ok(temp)
}

fn swap_mods(
    base: &Path,
    temp: tempfile::TempDir,
    commit: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mods = base.join("mods");
    let backup = temp.path().join("original");
    let stage = temp.path().join("mods");
    let had_mods = mods.try_exists()?;
    if had_mods {
        fs::rename(&mods, &backup)?;
    }
    let mut installed = false;
    let result = (|| {
        fs::rename(&stage, &mods)?;
        installed = true;
        commit()
    })();
    if result.is_err() {
        // Never let TempDir remove the original on a failed rollback.
        let recovery = temp.keep();
        if installed {
            fs::rename(&mods, &stage)
                .with_context(|| format!("Recovery: {}", recovery.display()))?;
        }
        if had_mods {
            fs::rename(&backup, &mods)
                .with_context(|| format!("Recovery: {}", recovery.display()))?;
        }
        fs::remove_dir_all(recovery)?;
    }
    result
}

async fn audit(
    app: &tauri::AppHandle,
    store: &Store,
    prefs: &Preferences,
    target: &str,
) -> Result<Report> {
    ensure!(
        matches!(
            prefs.loader.as_str(),
            "fabric" | "quilt" | "forge" | "neoforge"
        ) && mods::token(prefs) == target,
        "Profile changed"
    );
    let base = mods::directory(&store.minecraft, prefs)?;
    let dir = base.join("mods");
    library::check(&base)?;
    library::check(&dir)?;
    let plan = compat::analyze(dir.clone(), prefs, false, Some(app)).await?;
    if !plan.changes_files() {
        return Ok(plan.report);
    }
    fs::create_dir_all(&base)?;
    let temp = stage_mods(&base, &plan).await?;
    plan.verify(dir).await?;
    let state = store.lock().map_err(anyhow::Error::msg)?;
    let active = &state.profile.prefs;
    ensure!(
        mods::token(active) == target && mods::directory(&store.minecraft, active)? == base,
        "Profile changed"
    );
    swap_mods(&base, temp, || Ok(()))?;
    Ok(plan.report)
}

#[tauri::command]
pub(crate) async fn audit_and_fix_mods(
    app: tauri::AppHandle,
    store: State<'_, Store>,
    target_profile_dir: String,
) -> crate::Result<Report> {
    let prefs = begin(&store)?;
    let result = audit(&app, &store, &prefs, &target_profile_dir).await;
    store.lock()?.busy = false;
    result.map_err(|e| format!("{e:#}"))
}

async fn preview(
    root: &Path,
    mut prefs: Preferences,
    id: &str,
    game_version: String,
    loader: String,
) -> Result<Migration> {
    let dir = check_source(root, id)?;
    let source = read_instance(root, id)?;
    ensure!(
        game::valid_id(&game_version)
            && matches!(
                loader.as_str(),
                "vanilla" | "fabric" | "neoforge" | "forge" | "quilt"
            ),
        "Invalid migration target"
    );
    let loader_version = if loader == "vanilla" {
        String::new()
    } else {
        game::loaders::list_loaders(game_version.clone(), loader.clone())
            .await
            .map_err(anyhow::Error::msg)?
            .into_iter()
            .next()
            .context("noBuild")?
    };
    let target = Instance {
        game_version,
        loader,
        loader_version,
        ..source.clone()
    };
    target.apply(&mut prefs);
    game::validate_settings(&prefs).map_err(anyhow::Error::msg)?;
    let plan = compat::analyze(dir.join("mods"), &prefs, true, None).await?;
    Ok(Migration {
        token: Uuid::new_v4().to_string(),
        source,
        target,
        plan,
    })
}

#[tauri::command]
pub(crate) async fn preview_instance_migration(
    store: State<'_, Store>,
    cache: State<'_, Preview>,
    id: String,
    game_version: String,
    loader: String,
) -> crate::Result<Summary> {
    let prefs = begin(&store)?;
    let result = preview(&store.minecraft, prefs, &id, game_version, loader).await;
    store.lock()?.busy = false;
    let migration = result.map_err(|e| format!("{e:#}"))?;
    let summary = Summary {
        token: migration.token.clone(),
        build: migration.target.loader_version.clone(),
        report: migration.plan.report.clone(),
    };
    *cache.inner().0.lock().map_err(|e| e.to_string())? = Some(migration);
    Ok(summary)
}

async fn migrate(
    app: &AppHandle,
    store: &Store,
    mut prefs: Preferences,
    migration: Migration,
    copy: bool,
) -> Result<Report> {
    let Migration {
        source,
        mut target,
        plan,
        ..
    } = migration;
    let root = &store.minecraft;
    let dir = check_source(root, &source.id)?;
    ensure!(
        source == read_instance(root, &source.id)?,
        "Instance changed, preview again"
    );
    plan.verify(dir.join("mods")).await?;
    let (base, temp) = if copy {
        target.id = Uuid::new_v4().to_string();
        let suffix = format!(" · {} {}", target.game_version, target.loader);
        target.name = target
            .name
            .chars()
            .take(48usize.saturating_sub(suffix.chars().count()))
            .collect::<String>()
            + &suffix;
        let temp = tempfile::Builder::new()
            .prefix(&target.id)
            .rand_bytes(0)
            .tempdir_in(root.join("instances"))?;
        let dest = temp.path().to_owned();
        let src = dir.clone();
        spawn_blocking(move || copy_tree(&src, &dest)).await??;
        let base = temp.path().to_owned();
        fs::create_dir_all(base.join("mods"))?;
        plan.stage(&base.join("mods")).await?;
        (base, temp)
    } else {
        (dir.clone(), stage_mods(&dir, &plan).await?)
    };
    target.apply(&mut prefs);
    game::run(app, store, &prefs, false, None).await?;
    plan.verify(dir.join("mods")).await?;
    ensure!(
        source == read_instance(root, &source.id)?,
        "Instance changed, preview again"
    );
    let commit = || {
        write(&base, "instance.json", &target)?;
        if let Err(e) = select(store, &target) {
            if !copy {
                write(&base, "instance.json", &source)?;
            }
            return Err(e);
        }
        Ok(())
    };
    if copy {
        commit()?;
        let _ = temp.keep();
    } else {
        swap_mods(&base, temp, commit)?;
    }
    Ok(plan.report)
}

#[tauri::command]
pub(crate) async fn migrate_instance(
    app: AppHandle,
    store: State<'_, Store>,
    cache: State<'_, Preview>,
    token: String,
    copy: bool,
) -> crate::Result<Report> {
    let migration = cache
        .inner()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .take_if(|m| m.token == token)
        .ok_or_else(|| "Preview expired".to_string())?;
    let prefs = begin(&store)?;
    let version = migration.target.game_version.clone();
    let result = migrate(&app, &store, prefs, migration, copy).await;
    store.lock()?.busy = false;
    if let Err(e) = &result {
        let _ = game::publish(&app, "error", 0, &version);
        let _ = app.emit("game:log", format!("{e:#}"));
    }
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_commit_restores_folder() -> Result<()> {
        let root = tempfile::tempdir()?;
        let base = root.path();
        let stage = tempfile::tempdir_in(base)?;
        fs::create_dir(base.join("mods"))?;
        fs::write(base.join("mods/current.jar"), b"original")?;
        fs::create_dir(stage.path().join("mods"))?;
        assert!(swap_mods(base, stage, || anyhow::bail!("failed")).is_err());
        assert_eq!(fs::read(base.join("mods/current.jar"))?, b"original");
        Ok(())
    }

    #[test]
    fn instance_copy_is_independent() -> Result<()> {
        let src = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        fs::create_dir_all(src.path().join("saves/world"))?;
        fs::write(src.path().join("saves/world/level.dat"), b"current")?;
        copy_tree(src.path(), dest.path())?;
        fs::write(dest.path().join("saves/world/level.dat"), b"changed")?;
        assert_eq!(
            fs::read(src.path().join("saves/world/level.dat"))?,
            b"current"
        );
        Ok(())
    }
}
