pub(crate) mod catalog;
pub(crate) mod materials;
pub(crate) mod textures;

use super::library::{check, instance_child};
use crate::{game::mods::safe_path, Store};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tauri::State;
use tokio::task::spawn_blocking;

const EXTENSIONS: [&str; 4] = ["litematic", "schem", "schematic", "nbt"];

#[derive(Serialize)]
pub(crate) struct Schematic {
    filename: String,
    size: u64,
    modified: u64,
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Document {
    #[serde(rename = "Metadata")]
    metadata: Metadata,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
struct Metadata {
    name: Option<String>,
    author: Option<String>,
    enclosing_size: Option<Dimensions>,
    total_blocks: Option<i64>,
}

#[derive(Deserialize, Serialize)]
struct Dimensions {
    #[serde(alias = "X")]
    x: i32,
    #[serde(alias = "Y")]
    y: i32,
    #[serde(alias = "Z")]
    z: i32,
}

fn metadata(path: &Path) -> Result<Metadata> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path)?)
        .take(16 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    Ok(fastnbt::from_bytes::<Document>(&bytes)?.metadata)
}

fn filename(name: &str) -> Result<&str> {
    ensure!(!name.contains(['/', '\\']), "Invalid schematic name");
    let ext = safe_path(name)?
        .extension()
        .and_then(|s| s.to_str())
        .context("Missing extension")?;
    ensure!(
        EXTENSIONS.iter().any(|s| ext.eq_ignore_ascii_case(s)),
        "Unsupported schematic: {name}"
    );
    Ok(name)
}

pub(crate) fn folder(root: &Path, id: &str) -> Result<PathBuf> {
    let dir = instance_child(root, id, "schematics")?;
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn scan(dir: &Path) -> Result<Vec<Schematic>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if filename(&name).is_err() {
            continue;
        }
        let Ok(info) = entry.metadata() else { continue };
        if !info.is_file() || check(&entry.path()).is_err() {
            continue;
        }
        let metadata = if name.to_ascii_lowercase().ends_with(".litematic") {
            metadata(&entry.path()).ok()
        } else {
            None
        };
        files.push(Schematic {
            filename: name,
            size: info.len(),
            modified: info
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            metadata,
        });
    }
    files.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then(a.filename.cmp(&b.filename))
    });
    Ok(files)
}

fn regular_file(path: &Path) -> Result<()> {
    check(path)?;
    ensure!(path.is_file(), "Expected a regular schematic file");
    Ok(())
}

fn copy_file(source: &Path, dir: &Path) -> Result<bool> {
    let Some(name) = source.file_name().and_then(|s| s.to_str()) else {
        return Ok(false);
    };
    if !source.is_absolute() || filename(name).is_err() {
        return Ok(false);
    }
    let dest = dir.join(name);
    regular_file(source)?;
    if dest.try_exists()? {
        return Ok(false);
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::copy(&mut fs::File::open(source)?, &mut temp)?;
    temp.persist_noclobber(dest)?;
    Ok(true)
}

#[tauri::command]
pub(crate) async fn list_schematics(
    store: State<'_, Store>,
    instance_id: String,
) -> crate::Result<Vec<Schematic>> {
    let root = store.minecraft.clone();
    spawn_blocking(move || scan(&folder(&root, &instance_id)?))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn change<T: Send + 'static>(
    store: &Store,
    id: String,
    action: impl FnOnce(&Path, &Path) -> Result<T> + Send + 'static,
) -> crate::Result<T> {
    {
        let mut state = store.lock()?;
        if state.busy || state.profile.prefs.instance != id {
            return Err("Profile busy or changed".into());
        }
        state.busy = true;
    }
    let root = store.minecraft.clone();
    let result = spawn_blocking(move || action(&root, &folder(&root, &id)?)).await;
    store.lock()?.busy = false;
    result
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub(crate) async fn import_schematic(
    store: State<'_, Store>,
    instance_id: String,
    file_paths: Option<Vec<PathBuf>>,
) -> crate::Result<(usize, usize)> {
    change(&store, instance_id, move |_, dir| {
        let paths = file_paths
            .or_else(|| {
                rfd::FileDialog::new()
                    .add_filter("Litematica", &EXTENSIONS)
                    .pick_files()
            })
            .unwrap_or_default();
        let mut imported = 0;
        for path in &paths {
            if copy_file(path, dir)? {
                imported += 1;
            }
        }
        Ok((imported, paths.len() - imported))
    })
    .await
}

#[tauri::command]
pub(crate) async fn copy_schematic_to_instance(
    store: State<'_, Store>,
    from_id: String,
    to_id: String,
    filename: String,
) -> crate::Result<bool> {
    change(&store, from_id, move |root, dir| {
        let dest = folder(root, &to_id)?;
        ensure!(dir != dest, "Select another instance");
        copy_file(&dir.join(self::filename(&filename)?), &dest)
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_schematic(
    store: State<'_, Store>,
    instance_id: String,
    filename: String,
) -> crate::Result<()> {
    change(&store, instance_id, move |_, dir| {
        let path = dir.join(self::filename(&filename)?);
        regular_file(&path)?;
        Ok(fs::remove_file(path)?)
    })
    .await
}

#[tauri::command]
pub(crate) fn open_schematics_folder(
    store: State<'_, Store>,
    instance_id: String,
) -> crate::Result<()> {
    let dir = folder(&store.minecraft, &instance_id).map_err(|e| e.to_string())?;
    let root = std::env::var_os("SystemRoot").ok_or("Missing Windows root")?;
    std::process::Command::new(PathBuf::from(root).join("explorer.exe"))
        .arg(dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;
    use uuid::Uuid;

    #[test]
    fn schematic_metadata_and_fallback() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let nbt = serde_json::json!({
            "Metadata": {
                "Name":"Лисья нора", "Author":"Fox",
                "EnclosingSize":{"x":12, "y":5, "z":8}, "TotalBlocks":127,
            },
            "Regions": {"base":{"Position":{"x":0,"y":0,"z":0}}}
        });
        let mut writer = GzEncoder::new(
            fs::File::create(dir.join("fox.LITEMATIC"))?,
            Compression::fast(),
        );
        writer.write_all(&fastnbt::to_bytes(&nbt)?)?;
        writer.finish()?;
        for name in [
            "bad.litematic",
            "a.schem",
            "b.SCHEMATIC",
            "c.nbt",
            "bogus.nbt.jar",
        ] {
            fs::write(dir.join(name), b"bad")?;
        }
        fs::create_dir(dir.join("folder.nbt"))?;
        let rows = scan(dir)?;
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|row| row.modified > 0));
        let bad = rows
            .iter()
            .find(|row| row.filename == "bad.litematic")
            .unwrap();
        assert!(bad.metadata.is_none());
        assert_eq!(bad.size, 3);
        let row = rows.iter().find(|r| r.filename == "fox.LITEMATIC").unwrap();
        let payload = serde_json::to_value(row)?;
        assert_eq!(payload["metadata"]["enclosing_size"]["z"], 8);
        let data = row.metadata.as_ref().unwrap();
        assert_eq!(data.name.as_deref(), Some("Лисья нора"));
        assert_eq!(data.author.as_deref(), Some("Fox"));
        let dims = data.enclosing_size.as_ref().unwrap();
        assert_eq!((dims.x, dims.y, dims.z), (12, 5, 8));
        assert_eq!(data.total_blocks, Some(127));
        Ok(())
    }

    #[test]
    fn schematic_isolation_and_conflicts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        for id in [&a, &b] {
            fs::create_dir_all(root.join("instances").join(id))?;
        }
        let from = folder(root, &a)?;
        let to = folder(root, &b)?;
        let path = root.join("build.schem");
        fs::write(&path, b"first")?;
        assert!(copy_file(&path, &from)?);
        assert!(scan(&to)?.is_empty());
        assert!(copy_file(&from.join("build.schem"), &to)?);
        fs::write(&path, b"second")?;
        assert!(!copy_file(&path, &to)?);
        assert_eq!(fs::read(to.join("build.schem"))?, b"first");
        assert!(folder(root, "..").is_err());
        for bad in [
            "../one.schem",
            r"..\one.nbt",
            "x:one.litematic",
            "con.nbt",
            "one.jar",
        ] {
            assert!(filename(bad).is_err());
        }
        Ok(())
    }
}
