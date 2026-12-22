use super::{write, Instance};
use crate::{archive, game, Preferences, Store};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

const DIRS: [&str; 6] = [
    "mods",
    "config",
    "saves",
    "resourcepacks",
    "shaderpacks",
    "schematics",
];
const FILES: [&str; 2] = ["options.txt", "servers.dat"];

#[derive(Serialize)]
pub(crate) struct External {
    launcher: String,
    source_path: PathBuf,
    #[serde(flatten)]
    spec: Instance,
    mods: usize,
    worlds: Vec<String>,
    size: u64,
}

#[derive(Deserialize)]
struct Pack {
    components: Vec<Part>,
}
#[derive(Deserialize)]
struct Part {
    uid: String,
    version: Option<String>,
}

fn parse(folder: &str, cfg: &str, pack: Option<&[u8]>) -> Result<Instance> {
    let setting = |field: &str| {
        cfg.trim_start_matches('\u{feff}')
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == field).then(|| value.trim())
            })
            .filter(|s| !s.is_empty())
    };
    let name = setting("name").unwrap_or(folder);
    let mut game_version = String::new();
    let mut loader = "vanilla";
    let mut loader_version = String::new();
    let components = if let Some(bytes) = pack {
        serde_json::from_slice::<Pack>(bytes)?.components
    } else {
        game_version = setting("IntendedVersion")
            .context("Missing Minecraft version")?
            .into();
        Vec::new()
    };
    for part in components {
        let kind = match part.uid.as_str() {
            "net.minecraft" => {
                game_version = part.version.context("Missing Minecraft version")?;
                continue;
            }
            "net.fabricmc.fabric-loader" => "fabric",
            "net.neoforged" | "net.neoforged.neoforge" => "neoforge",
            "net.minecraftforge" => "forge",
            "org.quiltmc.quilt-loader" => "quilt",
            _ => continue,
        };
        ensure!(loader == "vanilla", "Multiple loaders");
        loader = kind;
        loader_version = part.version.context("Missing loader version")?;
    }
    ensure!(!game_version.is_empty(), "Missing Minecraft version");
    let mut prefs = Preferences::default();
    let spec = Instance {
        id: Uuid::new_v4().to_string(),
        name: name.chars().take(48).collect(),
        icon: "trees".into(),
        game_version,
        loader: loader.into(),
        loader_version,
        memory: prefs.memory,
    };
    spec.apply(&mut prefs);
    game::validate_settings(&prefs).map_err(anyhow::Error::msg)?;
    Ok(spec)
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(m) if linked(&m) => Ok(None),
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn blocked(path: &Path) -> bool {
    archive::pack_file(&path.to_string_lossy()).is_err()
}

fn destination(root: &Path, rel: &Path) -> Result<PathBuf> {
    for component in rel.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("Unsafe path")
        };
        let name = name.to_string_lossy();
        ensure!(
            !name.contains([':', '\\', '/']) && !name.ends_with([' ', '.']),
            "Unsafe filename"
        );
    }
    let path = root.join(rel);
    ensure!(path.starts_with(root), "Unsafe destination");
    Ok(path)
}

struct Plan {
    info: External,
    game: PathBuf,
    entries: Vec<(PathBuf, bool)>,
}

fn inspect(path: &Path, launcher: &str, fallback: Option<&str>) -> Result<Plan> {
    ensure!(
        metadata(path)?.is_some_and(|m| m.is_dir()),
        "Invalid instance"
    );
    let source = path.canonicalize()?;
    let game = ["minecraft", ".minecraft"]
        .into_iter()
        .map(|s| source.join(s))
        .find(|p| matches!(metadata(p),Ok(Some(m)) if m.is_dir()))
        .context("Missing minecraft folder")?;
    let read = |name: &str| -> Result<Option<Vec<u8>>> {
        let path = source.join(name);
        let Some(meta) = metadata(&path)? else {
            return Ok(None);
        };
        ensure!(
            meta.is_file() && meta.len() <= 8 * 1024 * 1024,
            "Invalid {name}"
        );
        Ok(Some(fs::read(path)?))
    };
    let cfg = String::from_utf8(read("instance.cfg")?.unwrap_or_default())?;
    let spec = parse(
        fallback
            .or_else(|| source.file_name()?.to_str())
            .context("Invalid folder")?,
        &cfg,
        read("mmc-pack.json")?.as_deref(),
    )?;
    let mut info = External {
        launcher: launcher.into(),
        source_path: source,
        spec,
        mods: 0,
        worlds: vec![],
        size: 0,
    };
    let mut entries = vec![];
    let mut pending: Vec<_> = DIRS.into_iter().chain(FILES).map(PathBuf::from).collect();
    while let Some(rel) = pending.pop() {
        let path = destination(&game, &rel)?;
        let Some(m) = metadata(&path)? else { continue };
        if rel.parent() == Some(Path::new(""))
            && m.is_dir() != DIRS.iter().any(|d| rel == Path::new(d))
        {
            continue;
        }
        if m.is_dir() {
            if rel.parent() == Some(Path::new("saves")) {
                info.worlds.push(
                    rel.file_name()
                        .context("Invalid world")?
                        .to_string_lossy()
                        .to_string(),
                );
            }
            for child in fs::read_dir(path)? {
                pending.push(rel.join(child?.file_name()));
            }
        } else if m.is_file() && !blocked(&rel) {
            if rel.parent() == Some(Path::new("mods"))
                && rel
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
            {
                info.mods += 1;
            }
            info.size += m.len();
        } else {
            continue;
        }
        entries.push((rel, m.is_dir()));
    }
    Ok(Plan {
        info,
        game,
        entries,
    })
}

#[derive(Default, Serialize)]
pub(crate) struct Scan {
    items: Vec<External>,
    errors: Vec<String>,
}

fn scan_folder(root: &Path, label: &str, scan: &mut Scan) -> Result<()> {
    ensure!(
        metadata(root)?.is_some_and(|m| m.is_dir()),
        "Invalid instances directory"
    );
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if !metadata(&path)?.is_some_and(|m| m.is_dir()) {
            continue;
        }
        match inspect(&path, label, None) {
            Ok(plan) => scan.items.push(plan.info),
            Err(e) => scan.errors.push(format!("{}: {e:#}", path.display())),
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn scan_external_launchers(manual: Option<bool>) -> crate::Result<Scan> {
    tauri::async_runtime::spawn_blocking(move || -> Result<Scan> {
        let mut scan = Scan::default();
        if manual == Some(true) {
            if let Some(root) = rfd::FileDialog::new().set_title("instances").pick_folder() {
                let label = root
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .unwrap_or("Portable");
                scan_folder(&root, label, &mut scan)?;
            }
        } else if let Some(base) = std::env::var_os("APPDATA") {
            for (dir, label) in [
                ("PineconeMC", "PineconeMC"),
                ("PrismLauncher", "Prism Launcher"),
                ("FreesmLauncher", "Freesm Launcher"),
            ] {
                let parent = Path::new(&base).join(dir);
                let root = parent.join("instances");
                if metadata(&parent)?.is_none() || !root.try_exists()? {
                    continue;
                }
                if let Err(e) = scan_folder(&root, label, &mut scan) {
                    scan.errors.push(format!("{label}: {e:#}"));
                }
            }
        }
        Ok(scan)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

fn copy_instance(root: &Path, plan: Plan, name: &str, mut progress: impl FnMut(u8)) -> Result<()> {
    let mut spec = plan.info.spec;
    ensure!(
        !name.trim().is_empty() && name.chars().count() <= 48,
        "Invalid name"
    );
    spec.name = name.trim().into();
    let parent = root.join("instances");
    fs::create_dir_all(&parent)?;
    ensure!(
        metadata(&parent)?.is_some_and(|m| m.is_dir()),
        "Invalid target"
    );
    let parent = parent.canonicalize()?;
    ensure!(
        !parent.starts_with(&plan.info.source_path),
        "Overlapping directories"
    );
    let temp = tempfile::tempdir_in(&parent)?;
    let target = temp.path().canonicalize()?;
    let mut bytes = 0u64;
    let mut last = Instant::now();
    let mut buffer = vec![0; 256 * 1024];
    progress(0);
    for (rel, is_dir) in plan.entries {
        let dest = destination(&target, &rel)?;
        ensure!(
            dest.parent()
                .context("Missing parent")?
                .canonicalize()?
                .starts_with(&target),
            "Unsafe destination"
        );
        if is_dir {
            fs::create_dir(dest)?;
            continue;
        }
        let src = plan.game.join(&rel);
        ensure!(
            metadata(&src)?.is_some_and(|m| m.is_file()) && src.canonicalize()? == src,
            "Source changed"
        );
        let mut input = File::open(src)?;
        let mut output = File::create_new(dest)?;
        loop {
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n])?;
            bytes += n as u64;
            if last.elapsed() >= Duration::from_millis(80) {
                progress((bytes.saturating_mul(100) / plan.info.size.max(1)).min(99) as u8);
                last = Instant::now();
            }
        }
    }
    ensure!(bytes == plan.info.size, "Source size changed");
    for dir in ["mods", "config", "saves"] {
        fs::create_dir_all(target.join(dir))?;
    }
    write(&target, "instance.json", &spec)?;
    fs::rename(&target, parent.join(spec.id))?;
    progress(100);
    Ok(())
}

fn import_source(
    root: &Path,
    source: &Path,
    name: Option<&str>,
    progress: impl FnMut(u8),
) -> Result<()> {
    let temp;
    let plan = if source.is_file() {
        super::library::check(source)?;
        let archive::ZipKind::External(folder) = archive::check_zip(source)? else {
            anyhow::bail!("Missing instance metadata")
        };
        temp = tempfile::tempdir()?;
        super::library::extract(
            source,
            temp.path(),
            |s| archive::pack_file(s).is_ok(),
            8 * 1024 * 1024 * 1024,
        )?;
        let fallback = if folder.is_empty() {
            Some(
                source
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("Invalid ZIP name")?,
            )
        } else {
            None
        };
        inspect(&temp.path().join(folder), "", fallback)?
    } else {
        inspect(source, "", None)?
    };
    let target = name.unwrap_or(&plan.info.spec.name).to_owned();
    copy_instance(root, plan, &target, progress)
}

#[tauri::command]
pub(crate) async fn import_external_instance(
    app: AppHandle,
    store: State<'_, Store>,
    source_path: PathBuf,
    target_name: Option<String>,
) -> crate::Result<()> {
    {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
    }
    let root = store.minecraft.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        import_source(&root, &source_path, target_name.as_deref(), |percent| {
            let _ = app.emit("external-import-progress", percent);
        })
    })
    .await;
    store.lock()?.busy = false;
    result
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FABRIC:&[u8]=br#"{"components":[{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},{"uid":"net.minecraft","version":"1.21.1"}]}"#;

    #[test]
    fn fabric_name_and_versions() -> Result<()> {
        let spec = parse("fallback", "[General]\r\nname=Лес = дом\r\n", Some(FABRIC))?;
        assert_eq!(spec.name, "Лес = дом");
        assert_eq!(spec.game_version, "1.21.1");
        assert_eq!(spec.loader, "fabric");
        assert_eq!(spec.loader_version, "0.16.14");
        Ok(())
    }

    #[test]
    fn neoforge_fallback() -> Result<()> {
        let spec=parse("Forest","name= ",Some(br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.42"}]}"#))?;
        assert_eq!(spec.name, "Forest");
        assert_eq!(spec.loader, "neoforge");
        assert_eq!(spec.loader_version, "21.1.42");
        Ok(())
    }

    #[test]
    fn isolated_copy_leaves_source_and_filters_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("portable/instances/Forest");
        let game = source.join(".minecraft");
        fs::create_dir_all(game.join("saves/Home"))?;
        fs::write(source.join("mmc-pack.json"), FABRIC)?;
        for dir in DIRS {
            fs::create_dir_all(game.join(dir))?;
        }
        for file in [
            "mods/a.jar",
            "options.txt",
            "saves/Home/level.dat",
            "mods/drop.EXE",
            "config/Bad.DlL",
            "other.txt",
        ] {
            fs::write(game.join(file), b"fox")?;
        }
        let mut scan = Scan::default();
        scan_folder(
            &tmp.path().join("portable/instances"),
            "Portable",
            &mut scan,
        )?;
        assert!(scan.errors.is_empty(), "{:?}", scan.errors);
        assert_eq!(scan.items[0].mods, 1);
        assert_eq!(scan.items[0].worlds, ["Home"]);
        assert_eq!(scan.items[0].size, 9);
        let plan = inspect(&source, "Portable", None)?;
        let id = plan.info.spec.id.clone();
        let mut events = vec![];
        copy_instance(tmp.path(), plan, "Copy", |p| events.push(p))?;
        assert_eq!(events.last(), Some(&100));
        let target = crate::profiles::game_dir(tmp.path(), &id)?;
        assert_eq!(
            crate::profiles::read_instance(tmp.path(), &id)?.name,
            "Copy"
        );
        for file in ["mods/a.jar", "options.txt", "saves/Home/level.dat"] {
            assert_eq!(fs::read(target.join(file))?, b"fox");
            assert_eq!(fs::read(game.join(file))?, b"fox");
        }
        for file in ["mods/drop.EXE", "config/Bad.DlL", "other.txt"] {
            assert!(!target.join(file).exists());
            assert!(game.join(file).exists());
        }
        Ok(())
    }

    #[test]
    fn imports_external_zip() -> Result<()> {
        for (prefix, marker, data, expected) in [
            ("", "mmc-pack.json", FABRIC, "Forest"),
            (
                "One/",
                "instance.cfg",
                b"name=Home\nIntendedVersion=1.21.1".as_slice(),
                "Home",
            ),
        ] {
            let tmp = tempfile::tempdir()?;
            let path = tmp.path().join("Forest.zip");
            let mut zip = zip::ZipWriter::new(File::create(&path)?);
            for (file, bytes) in [(marker, data), (".minecraft/mods/a.jar", b"fox".as_slice())] {
                zip.start_file(
                    format!("{prefix}{file}"),
                    zip::write::SimpleFileOptions::default(),
                )?;
                zip.write_all(bytes)?;
            }
            zip.finish()?;
            import_source(tmp.path(), &path, None, |_| {})?;
            let entry = fs::read_dir(tmp.path().join("instances"))?
                .next()
                .context("No instance")??;
            let id = entry.file_name().to_string_lossy().into_owned();
            assert_eq!(
                crate::profiles::read_instance(tmp.path(), &id)?.name,
                expected
            );
            assert_eq!(fs::read(entry.path().join("mods/a.jar"))?, b"fox");
        }
        Ok(())
    }

    #[test]
    fn rejects_traversal_and_executables() {
        assert!(destination(Path::new("root"), Path::new("mods/../other")).is_err());
        for ext in ["exe", "MSI", "bat", "cmd", "ps1", "vbs", "dll"] {
            assert!(blocked(Path::new(&format!("test.{ext}"))));
        }
    }
}
