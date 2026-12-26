//! One verified sibling copy per launcher-owned file. Never treat an I/O error as bad data.
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
    sync::Mutex,
};

// The largest supported local file is a 32 MiB background.
const LIMIT: u64 = 32 * 1024 * 1024;

// Prevent a concurrent reader from restoring stale data over a completed save.
static FILES: Mutex<()> = Mutex::new(());

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    crate::profiles::library::check(path)?;
    match fs::metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(meta) => ensure!(meta.is_file(), "Expected an ordinary file"),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    // The original is moved intact if decoding fails, including oversized files.
    if bytes.len() as u64 > LIMIT {
        bytes.clear();
    }
    Ok(Some(bytes))
}

fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    crate::profiles::library::check(path)?;
    crate::atomic_file(path.parent().context("Missing parent")?, path, bytes)
        .map_err(anyhow::Error::msg)
}

fn mirror(path: &Path, bytes: &[u8]) {
    if let Err(e) = sync_backup(path, bytes) {
        eprintln!("Backup unavailable for {:?}: {e}", path.file_name());
    }
}

fn sync_backup(path: &Path, bytes: &[u8]) -> Result<()> {
    let backup = path.with_added_extension("bak");
    if read(&backup)?.as_deref() != Some(bytes) {
        replace(&backup, bytes)?;
    }
    Ok(())
}

pub(crate) fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() as u64 <= LIMIT, "Launcher file too large");
    let _guard = FILES.lock().map_err(|_| anyhow::anyhow!("Storage lock"))?;
    replace(path, bytes)?;
    // The primary is committed. Reporting failure now could make callers roll back related files.
    mirror(path, bytes);
    Ok(())
}

pub(crate) fn load<T>(path: &Path, decode: impl Fn(&[u8]) -> Result<T>) -> Result<Option<T>> {
    recover(path, decode, true)
}

pub(crate) fn recover<T>(
    path: &Path,
    decode: impl Fn(&[u8]) -> Result<T>,
    seed_backup: bool,
) -> Result<Option<T>> {
    let _guard = FILES.lock().map_err(|_| anyhow::anyhow!("Storage lock"))?;
    let primary = read(path)?;
    if let Some(bytes) = &primary {
        if let Ok(value) = decode(bytes) {
            if seed_backup {
                mirror(path, bytes);
            }
            return Ok(Some(value));
        }
    }

    let backup = path.with_added_extension("bak");
    let copy = read(&backup)?;
    let restored = copy.as_deref().and_then(|bytes| decode(bytes).ok());
    if primary.is_some() {
        let damaged = path.with_extension(format!("corrupt-{}.bak", uuid::Uuid::new_v4()));
        fs::rename(path, damaged).context("Preserve damaged file")?;
    }
    if let Some(bytes) = copy {
        if let Some(value) = restored {
            replace(path, &bytes)?;
            return Ok(Some(value));
        }
        fs::rename(
            &backup,
            backup.with_extension(format!("corrupt-{}.bak", uuid::Uuid::new_v4())),
        )?;
    }
    Ok(None)
}
