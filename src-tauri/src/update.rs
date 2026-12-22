use crate::Store;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tauri::{AppHandle, Manager, State};

pub(crate) struct Installed {
    path: PathBuf,
    modified: SystemTime,
}

impl Installed {
    pub fn current(app: &AppHandle) -> io::Result<Self> {
        // Tauri caches the launch path, even when a running EXE has been renamed.
        let path = tauri::process::current_binary(&app.env())?;
        let modified = fs::metadata(&path)?.modified()?;
        Ok(Self { path, modified })
    }

    fn local_update(&self) -> Result<bool> {
        let info = fs::symlink_metadata(&self.path)?;
        if !info.is_file() || info.modified()? <= self.modified {
            return Ok(false);
        }
        check_exe(&self.path)?;
        Ok(true)
    }
}

pub(crate) fn repository(input: &str) -> Result<&str> {
    let input = input.trim().trim_end_matches('/');
    let slug = input.strip_prefix("https://github.com/").unwrap_or(input);
    let slug = slug.strip_suffix(".git").unwrap_or(slug);
    let (owner, repo) = slug.split_once('/').context("invalid_repo")?;
    ensure!(
        !owner.is_empty()
            && owner.len() <= 39
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !matches!(repo, "" | "." | "..")
            && repo.len() <= 100
            && repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "invalid_repo"
    );
    Ok(slug)
}

// Keep the existing bridge shape so cached preferences and older UI versions
// do not accidentally turn an old remote update offer into a local restart.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Offer {
    repo: String,
    version: String,
    digest: String,
}

impl Offer {
    fn local() -> Self {
        Self {
            repo: String::new(),
            version: String::new(),
            digest: String::new(),
        }
    }

    fn require_local(&self) -> Result<()> {
        ensure!(self.repo.is_empty(), "update_remote_disabled");
        ensure!(*self == Self::local(), "update_changed");
        Ok(())
    }
}

// Reject a partial download, DLL or binary targeting a different Windows architecture.
fn check_exe(path: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)?;
    ensure!(&header[..2] == b"MZ", "invalid_exe");
    let offset = u32::from_le_bytes(header[60..].try_into()?);
    file.seek(SeekFrom::Start(offset.into()))?;
    file.read_exact(&mut header)?;
    let machine = u16::from_le_bytes([header[4], header[5]]);
    let arch = match std::env::consts::ARCH {
        "x86_64" => 0x8664,
        "x86" => 0x14c,
        "aarch64" => 0xaa64,
        _ => bail!("unsupported_arch"),
    };
    let flags = u16::from_le_bytes([header[22], header[23]]);
    ensure!(
        &header[..4] == b"PE\0\0" && machine == arch && flags & 0x2002 == 2,
        "invalid_exe"
    );
    Ok(())
}

#[tauri::command]
pub(crate) async fn check_launcher_update(
    installed: State<'_, Installed>,
) -> crate::Result<Option<Offer>> {
    // A repository preference is not a publisher trust anchor. Until signed
    // updates are configured, only detect explicit local EXE replacement.
    installed
        .local_update()
        .map(|changed| changed.then(Offer::local))
        .map_err(|e| e.to_string())
}

fn install(app: &AppHandle, installed: &Installed, expected: Offer) -> Result<()> {
    expected.require_local()?;
    ensure!(installed.local_update()?, "update_changed");
    app.request_restart();
    Ok(())
}

#[tauri::command]
pub(crate) async fn install_launcher_update(
    app: AppHandle,
    store: State<'_, Store>,
    installed: State<'_, Installed>,
    expected: Offer,
) -> crate::Result<()> {
    {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
    }
    let result = install(&app, &installed, expected);
    if result.is_err() {
        store.lock()?.busy = false;
    }
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_only_github_repositories() -> Result<()> {
        for valid in [
            "fox/app",
            "https://github.com/fox/app.git",
            "https://github.com/fox/app/",
        ] {
            assert_eq!(repository(valid)?, "fox/app");
        }
        for invalid in [
            "",
            "https://github.com.evil/fox/app",
            "https://other.org/fox/app",
            "../app",
            "a/b?x",
            "a/..",
            "a/b/release",
            "foo/%2f",
        ] {
            assert!(repository(invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn reject_remote_and_stale_offers() {
        let mut remote = Offer::local();
        remote.repo = "fox/app".into();
        assert_eq!(
            remote.require_local().unwrap_err().to_string(),
            "update_remote_disabled"
        );

        let mut stale = Offer::local();
        stale.version = "1.0.0".into();
        assert_eq!(
            stale.require_local().unwrap_err().to_string(),
            "update_changed"
        );
        assert!(Offer::local().require_local().is_ok());
    }

    #[test]
    #[cfg(windows)]
    fn detect_new_executable_on_disk() -> Result<()> {
        let path = std::env::current_exe()?;
        let mut installed = Installed {
            modified: fs::metadata(&path)?.modified()?,
            path,
        };
        assert!(!installed.local_update()?);
        installed.modified = SystemTime::UNIX_EPOCH;
        assert!(installed.local_update()?);
        let bad = tempfile::NamedTempFile::new()?;
        assert!(check_exe(bad.path()).is_err());
        Ok(())
    }
}
