use super::*;
use crate::game::mods::safe_path;
use std::{
    io::{self, Cursor, Read},
    time::UNIX_EPOCH,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub(crate) fn check(path: &Path) -> Result<()> {
    if path.try_exists()? || path.is_symlink() {
        let meta = path.symlink_metadata()?;
        ensure!(!meta.is_symlink(), "Linked path: {}", path.display());
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "Reparse point: {}",
                path.display()
            );
        }
    }
    Ok(())
}

fn child(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.contains(['/', '\\']) && !name.trim().is_empty(),
        "Invalid filename"
    );
    let path = dir.join(safe_path(name)?);
    check(&path)?;
    Ok(path)
}

fn instance_base(root: &Path, id: &str) -> Result<PathBuf> {
    check(&root.join("instances"))?;
    let base = game_dir(root, id)?;
    check(&base)?;
    Ok(base)
}

pub(crate) fn instance_child(root: &Path, id: &str, name: &str) -> Result<PathBuf> {
    child(&instance_base(root, id)?, name)
}

fn folders(root: &Path, id: &str) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let base = instance_base(root, id)?;
    let saves = child(&base, "saves")?;
    let backups = child(&child(root, "backups")?, id)?;
    Ok((child(&base, "screenshots")?, saves, backups))
}
fn image_file(name: &str) -> bool {
    matches!(
        name.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg")
    )
}

#[tauri::command]
pub(crate) async fn screenshot(
    store: State<'_, Store>,
    id: String,
    name: String,
    action: String,
) -> crate::Result<tauri::ipc::Response> {
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let file = child(&folders(&root, &id)?.0, &name)?;
        ensure!(image_file(&name) && file.is_file(), "Invalid screenshot");
        if action == "open" {
            let explorer = PathBuf::from(std::env::var_os("SystemRoot").context("SystemRoot")?)
                .join("explorer.exe");
            std::process::Command::new(explorer)
                .arg("/select,")
                .arg(file)
                .spawn()?;
            return Ok(vec![]);
        }
        ensure!(
            file.metadata()?.len() <= 128 * 1024 * 1024,
            "Image too large"
        );
        if action == "full" {
            return Ok(fs::read(file)?);
        }
        let mut reader = image::ImageReader::open(file)?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let img = reader.decode()?;
        if action == "copy" {
            let data = arboard::ImageData {
                width: img.width() as usize,
                height: img.height() as usize,
                bytes: img.into_rgba8().into_raw().into(),
            };
            arboard::Clipboard::new()?.set_image(data)?;
            return Ok(vec![]);
        }
        ensure!(action == "thumb", "Unknown action");
        let mut out = Cursor::new(Vec::new());
        img.thumbnail(360, 220)
            .to_rgb8()
            .write_to(&mut out, image::ImageFormat::Jpeg)?;
        Ok(out.into_inner())
    })
    .await
    .map_err(|e| e.to_string())?
    .map(tauri::ipc::Response::new)
    .map_err(|e| format!("{e:#}"))
}

#[derive(Serialize, Deserialize)]
struct Level {
    #[serde(rename = "Data")]
    data: World,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct World {
    level_name: String,
    last_played: i64,
}
fn world_info(path: &Path) -> Result<World> {
    let mut buf = vec![];
    flate2::read::GzDecoder::new(fs::File::open(path)?)
        .take(16 * 1024 * 1024)
        .read_to_end(&mut buf)?;
    Ok(fastnbt::from_bytes::<Level>(&buf)?.data)
}
#[derive(Serialize)]
pub(crate) struct Entry {
    name: String,
    label: String,
    time: i64,
}
#[derive(Serialize)]
pub(crate) struct Media {
    shots: Vec<Entry>,
    worlds: Vec<Entry>,
    backups: Vec<Entry>,
}

fn entries(dir: &Path, kind: &str) -> Result<Vec<Entry>> {
    let mut rows = vec![];
    if !dir.is_dir() {
        return Ok(rows);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(path) = child(dir, &name) else {
            continue;
        };
        let mut label = name.clone();
        let mut played = None;
        let stamp = match kind {
            "shots" if image_file(&name) && path.is_file() => path,
            "worlds" if path.is_dir() => {
                let Ok(level) = child(&path, "level.dat") else {
                    continue;
                };
                if !level.is_file() {
                    continue;
                }
                if let Ok(world) = world_info(&level) {
                    if !world.level_name.is_empty() {
                        label = world.level_name;
                    }
                    if world.last_played > 0 {
                        played = Some(world.last_played);
                    }
                }
                level
            }
            "backups" if path.is_file() && name.ends_with(".zip") => {
                if let Ok(archive) = ZipArchive::new(fs::File::open(&path)?) {
                    if let Some(Ok(name)) = archive.file_names().next() {
                        label = name.split('/').next().unwrap_or_default().to_owned();
                    }
                    if let Some(data) = String::from_utf8(archive.comment().to_vec())
                        .ok()
                        .filter(|s| !s.is_empty())
                    {
                        label = data;
                    }
                }
                path
            }
            _ => continue,
        };
        let time = played.unwrap_or(
            stamp
                .metadata()?
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64,
        );
        rows.push(Entry { name, label, time });
    }
    rows.sort_by_key(|e| std::cmp::Reverse(e.time));
    Ok(rows)
}

#[tauri::command]
pub(crate) async fn instance_media(store: State<'_, Store>, id: String) -> crate::Result<Media> {
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || -> Result<Media> {
        let (shots, saves, backups) = folders(&root, &id)?;
        Ok(Media {
            shots: entries(&shots, "shots")?,
            worlds: entries(&saves, "worlds")?,
            backups: entries(&backups, "backups")?,
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

pub(super) type Writer<'a> = ZipWriter<&'a mut fs::File>;
pub(super) fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true)
}
pub(super) fn tree(out: &mut Writer<'_>, dir: &Path, prefix: &str) -> Result<()> {
    check(dir)?;
    ensure!(prefix.matches('/').count() < 96, "Directory tree too deep");
    out.add_directory(format!("{prefix}/"), SimpleFileOptions::default())?;
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        check(&path)?;
        let name = format!(
            "{prefix}/{}",
            item.file_name().to_str().context("Invalid filename")?
        );
        safe_path(&name)?;
        if path.is_dir() {
            tree(out, &path, &name)?;
        } else if path.is_file() {
            out.start_file(name, options())?;
            io::copy(&mut fs::File::open(path)?, out)?;
        }
    }
    Ok(())
}

const DISK_RESERVE: u64 = 256 * 1024 * 1024;
// Allow room for cluster rounding and ZIP/directory metadata on typical volumes.
const ENTRY_OVERHEAD: u64 = 8192;

#[cfg(windows)]
fn available_disk_bytes(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }

    let path = path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let mut available = 0;
    // SAFETY: path is NUL-terminated, available is writable, and the other outputs are optional.
    let success = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(available)
}

fn ensure_disk_headroom(_dir: &Path, _bytes: u64) -> Result<()> {
    #[cfg(windows)]
    {
        let needed = _bytes.checked_add(DISK_RESERVE).context("Disk size overflow")?;
        let available = available_disk_bytes(_dir).context("Cannot check disk space")?;
        ensure!(available >= needed, "Not enough free disk space");
    }
    Ok(())
}

fn backup_size(dir: &Path, depth: u8) -> Result<u64> {
    check(dir)?;
    ensure!(depth < 96, "Directory tree too deep");
    let mut bytes = ENTRY_OVERHEAD;
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        check(&path)?;
        let meta = fs::symlink_metadata(&path)?;
        let size = if meta.is_dir() {
            backup_size(&path, depth + 1)?
        } else if meta.is_file() {
            // Deflate can grow incompressible files slightly.
            meta.len()
                .checked_add(meta.len() / 100)
                .and_then(|x| x.checked_add(ENTRY_OVERHEAD))
                .context("Backup size overflow")?
        } else {
            continue;
        };
        bytes = bytes.checked_add(size).context("Backup size overflow")?;
    }
    Ok(bytes)
}

// Always extract into a fresh temporary directory. Never follow archive links.
pub(crate) fn extract(
    path: &Path,
    dir: &Path,
    allowed: impl Fn(&str) -> bool,
    limit: u64,
) -> Result<()> {
    let mut archive = ZipArchive::new(fs::File::open(path)?)?;
    ensure!(archive.len() <= 200_000, "Too many files");
    let mut unpacked = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i)?;
        let raw = crate::archive::entry_name(&entry)?;
        ensure!(allowed(&raw), "Disallowed archive path: {raw}");
        if !entry.is_dir() {
            unpacked = unpacked.checked_add(entry.size()).context("Archive too large")?;
            ensure!(unpacked <= limit, "Archive too large");
        }
    }
    let estimated = unpacked
        .checked_add(archive.len() as u64 * ENTRY_OVERHEAD)
        .context("Archive too large")?;
    fs::create_dir_all(dir)?;
    ensure_disk_headroom(dir, estimated)?;
    let mut remaining = limit;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let raw = crate::archive::entry_name(&file)?;
        ensure!(allowed(&raw), "Disallowed archive path: {raw}");
        let dest = crate::archive::destination(dir, &raw)?;
        if file.is_dir() {
            fs::create_dir_all(&dest)?;
            continue;
        }
        let size = file.size();
        ensure!(size <= remaining, "Archive too large");
        fs::create_dir_all(dest.parent().context("Missing parent")?)?;
        let mut output = fs::File::create_new(dest)?;
        let count = io::copy(&mut file.by_ref().take(size + 1), &mut output)?;
        ensure!(count == size, "Archive size mismatch");
        remaining -= size;
    }
    Ok(())
}

fn backup(saves: &Path, backups: &Path, name: &str) -> Result<()> {
    let dir = child(saves, name)?;
    let level = child(&dir, "level.dat")?;
    ensure!(level.is_file(), "Missing level.dat");
    fs::create_dir_all(backups)?;
    ensure_disk_headroom(backups, backup_size(&dir, 0)?)?;
    let mut temp = tempfile::NamedTempFile::new_in(backups)?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    zip.set_comment(
        world_info(&level)
            .map(|w| w.level_name)
            .unwrap_or_else(|_| name.into()),
    )?;
    tree(&mut zip, &dir, name)?;
    zip.finish()?.sync_all()?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S_%3f");
    temp.persist_noclobber(
        backups.join(format!("{stamp}-{}.zip", &Uuid::new_v4().to_string()[..8])),
    )?;
    Ok(())
}

fn restore(saves: &Path, backups: &Path, name: &str) -> Result<()> {
    let path = child(backups, name)?;
    ensure!(name.ends_with(".zip") && path.is_file(), "Invalid backup");
    fs::create_dir_all(saves)?;
    let tmp = tempfile::tempdir_in(saves)?;
    extract(&path, tmp.path(), |_| true, 128 * 1024 * 1024 * 1024)?;
    let mut items = fs::read_dir(tmp.path())?;
    let restored = items.next().context("Empty backup")??;
    ensure!(
        items.next().is_none() && restored.path().join("level.dat").is_file(),
        "Invalid world"
    );
    world_info(&restored.path().join("level.dat")).context("Invalid world metadata")?;
    let folder = restored.file_name();
    let world = folder.to_str().context("Invalid world name")?;
    let dest = child(saves, world)?;
    if !dest.exists() {
        fs::rename(restored.path(), dest)?;
        return Ok(());
    }
    backup(saves, backups, world)?;
    let old = tmp.path().join(Uuid::new_v4().to_string());
    fs::rename(&dest, &old)?;
    if let Err(e) = fs::rename(restored.path(), &dest) {
        if fs::rename(&old, &dest).is_err() {
            anyhow::bail!("Original world retained in {}", tmp.keep().display());
        }
        return Err(e.into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn world_action(
    store: State<'_, Store>,
    id: String,
    name: String,
    restore_backup: bool,
) -> crate::Result<()> {
    {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
    }
    let root = store.minecraft.clone();
    let result = tokio::task::spawn_blocking(move || {
        let (_, saves, backups) = folders(&root, &id)?;
        if restore_backup {
            restore(&saves, &backups, &name)
        } else {
            backup(&saves, &backups, &name)
        }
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
    use std::io::Write;
    #[test]
    fn world_roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let id = uuid::Uuid::new_v4().to_string();
        let dir = root.join("instances").join(&id).join("saves/Forest");
        fs::create_dir_all(dir.join("region"))?;
        let (_, saves, backups) = folders(root, &id)?;
        let level = Level {
            data: World {
                level_name: "Тайга".into(),
                last_played: 123456789,
            },
        };
        let mut file = flate2::write::GzEncoder::new(
            fs::File::create(dir.join("level.dat"))?,
            flate2::Compression::fast(),
        );
        file.write_all(&fastnbt::to_bytes(&level)?)?;
        file.finish()?;
        fs::write(dir.join("region/r.0.mca"), "original")?;
        let worlds = entries(&saves, "worlds")?;
        assert_eq!(worlds[0].time, 123456789);
        assert_eq!(worlds[0].label, "Тайга");
        backup(&saves, &backups, "Forest")?;
        let zip = entries(&backups, "backups")?.remove(0);
        assert_eq!(zip.label, "Тайга");
        fs::write(dir.join("region/r.0.mca"), "changed")?;
        restore(&saves, &backups, &zip.name)?;
        assert_eq!(fs::read_to_string(dir.join("region/r.0.mca"))?, "original");
        let copies = entries(&backups, "backups")?;
        assert_eq!(copies.len(), 2);
        let previous = copies
            .iter()
            .find(|i| i.name != zip.name)
            .context("automatic backup")?;
        fs::rename(&dir, root.join("old"))?;
        restore(&saves, &backups, &previous.name)?;
        assert_eq!(fs::read_to_string(dir.join("region/r.0.mca"))?, "changed");
        assert!(backup(&saves, &backups, "..").is_err());
        assert!(restore(&saves, &backups, "../other.zip").is_err());
        Ok(())
    }
    #[test]
    fn gallery_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for (name, seconds) in [("old.png", 1), ("new.JPEG", 10), ("other.log", 20)] {
            fs::File::create(tmp.path().join(name))?
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(seconds))?;
        }
        let rows = entries(tmp.path(), "shots")?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "new.JPEG");
        Ok(())
    }
    #[test]
    fn unsafe_zip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("bad.zip");
        for name in [
            "../evil.txt",
            "folder/../evil.txt",
            "/evil.txt",
            "C:/evil.txt",
            r"..\evil.txt",
            r"\\server\share\evil.txt",
        ] {
            let mut zip = ZipWriter::new(fs::File::create(&file)?);
            zip.start_file(name, options())?;
            zip.write_all(b"bad")?;
            zip.finish()?;
            assert!(
                extract(&file, &tmp.path().join("out"), |_| true, 100).is_err(),
                "{name}"
            );
            assert!(!tmp.path().join("evil.txt").exists());
        }
        Ok(())
    }
}
