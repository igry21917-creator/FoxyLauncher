use crate::Store;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const REPO: &str = "FoxyDevStudio/FoxyLauncher";
const MAX_BYTES: u64 = 128 * 1024 * 1024;

fn github_only(client: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    client
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 5
                && url.scheme() == "https"
                && url.port().is_none()
                && matches!(
                    url.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
}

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

    fn release(version: &str, url: &str, digest: &str, size: u64) -> Result<Self> {
        let parsed = semver::Version::parse(version)?;
        ensure!(
            parsed.pre.is_empty() && parsed.build.is_empty() && parsed.to_string() == version,
            "invalid_version"
        );
        let expected=format!("https://github.com/{REPO}/releases/download/v{version}/FoxyLauncher_{version}_x64-setup.exe");
        ensure!(
            url == expected && (1..=MAX_BYTES).contains(&size),
            "missing_exe"
        );
        ensure!(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid_digest"
        );
        Ok(Self {
            repo: REPO.into(),
            version: version.into(),
            digest: digest.to_ascii_lowercase(),
        })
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

fn offer_for(update: &Update) -> Result<(Offer, u64)> {
    let meta = &update.raw_json["platforms"]["windows-x86_64"];
    let size = meta["size"].as_u64().context("missing_exe")?;
    let digest = meta["sha256"].as_str().context("missing_digest")?;
    ensure!(
        !update.signature.is_empty() && meta["signature"].as_str() == Some(&update.signature),
        "missing_signature"
    );
    Ok((
        Offer::release(&update.version, update.download_url.as_str(), digest, size)?,
        size,
    ))
}

async fn latest(app: &AppHandle) -> Result<Option<Update>> {
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Ok(None);
    }
    // The publisher key and endpoint are bundled with the app. Ignore legacy repo preferences.
    let updater = app
        .updater_builder()
        .target("windows-x86_64")
        .timeout(Duration::from_secs(12))
        .configure_client(github_only)
        .version_comparator(|current, release| {
            release.version.pre.is_empty()
                && release.version.build.is_empty()
                && release.version > current
        })
        .build()?;
    updater
        .check()
        .await
        .map_err(|_| anyhow::anyhow!("update_check_failed"))
}

#[tauri::command]
pub(crate) async fn check_launcher_update(
    app: AppHandle,
    installed: State<'_, Installed>,
    local_only: bool,
) -> crate::Result<Option<Offer>> {
    if installed.local_update().map_err(|e| e.to_string())? {
        return Ok(Some(Offer::local()));
    }
    if local_only {
        return Ok(None);
    }
    latest(&app)
        .await
        .and_then(|release| {
            release
                .as_ref()
                .map(|u| offer_for(u).map(|(offer, _)| offer))
                .transpose()
        })
        .map_err(|e| e.to_string())
}

fn idle(app: &AppHandle) -> Result<()> {
    ensure!(!crate::game::window_unloaded(app), "busy");
    if let Some(social) = app.try_state::<crate::social::Social>() {
        ensure!(
            !social
                .live
                .lock()
                .map_err(|_| anyhow::anyhow!("busy"))?
                .hosting,
            "busy"
        );
    }
    Ok(())
}

async fn install(app: &AppHandle, installed: &Installed, expected: Offer) -> Result<()> {
    idle(app)?;
    if expected.repo.is_empty() {
        expected.require_local()?;
        ensure!(installed.local_update()?, "update_changed");
        app.request_restart();
        return Ok(());
    }
    ensure!(
        expected.repo == REPO && !installed.local_update()?,
        "update_changed"
    );
    let update = latest(app).await?.context("update_changed")?;
    let (current, size) = offer_for(&update)?;
    ensure!(current == expected, "update_changed");
    let client = github_only(reqwest::Client::builder())
        .user_agent("FoxyLauncher updater")
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(15))
        .build()?;
    let mut response = client
        .get(update.download_url.clone())
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    ensure!(
        response.status() == reqwest::StatusCode::OK
            && response.content_length().is_none_or(|n| n == size),
        "update_download"
    );
    let mut bytes = Vec::with_capacity(size as usize);
    let mut progress = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(bytes.len() + chunk.len() <= size as usize, "update_size");
        bytes.extend_from_slice(&chunk);
        let percent = (bytes.len() as u64 * 100 / size) as u8;
        if percent > progress {
            progress = percent;
            let _ = app.emit("launcher-update-progress", percent);
        }
    }
    ensure!(
        bytes.len() == size as usize && format!("{:x}", Sha256::digest(&bytes)) == expected.digest,
        "update_digest"
    );
    idle(app)?;
    // Tauri verifies the publisher signature and signed version before starting NSIS.
    update.install(bytes)?;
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
    let result = install(&app, &installed, expected).await;
    if result.is_err() {
        store.lock()?.busy = false;
    }
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_official_stable_installer() -> Result<()> {
        let url = format!(
            "https://github.com/{REPO}/releases/download/v1.2.3/FoxyLauncher_1.2.3_x64-setup.exe"
        );
        let hash = "ac".repeat(32);
        let item = Offer::release("1.2.3", &url, &hash, 123)?;
        assert_eq!(item.repo, REPO);
        for bad in [
            url.replace(REPO, "another/repo"),
            url.replace("x64", "arm64"),
            format!("{url}?redirect"),
            url.replace("1.2.3", "1.2.4"),
        ] {
            assert!(Offer::release("1.2.3", &bad, &hash, 123).is_err());
        }
        assert!(Offer::release("1.2.3", &url, &hash, MAX_BYTES + 1).is_err());
        assert!(Offer::release("1.2.3", &url, "oops", 123).is_err());
        assert!(Offer::release(
            "1.2.3-beta",
            &url.replace("1.2.3", "1.2.3-beta"),
            &hash,
            123
        )
        .is_err());
        Ok(())
    }

    fn mock_updater() -> Result<tauri_plugin_updater::Updater> {
        test_updater(false)
    }

    fn test_updater(legacy: bool) -> Result<tauri_plugin_updater::Updater> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        let mut config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json"))?;
        if legacy {
            config["plugins"]["updater"]["endpoints"] = serde_json::json!([
                "https://github.com/igry21917-creator/FoxyLauncher/releases/latest/download/latest.json"
            ]);
        }
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), config["plugins"]["updater"].clone());
        context.package_info_mut().version = semver::Version::new(0, 1, if legacy { 5 } else { 2 });
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)?;
        Ok(app
            .updater_builder()
            .target("windows-x86_64")
            .configure_client(github_only)
            .build()?)
    }

    fn check_legacy_manifest(current: &Update, old: &Update) -> Result<()> {
        let mut expected = current.raw_json.clone();
        let version = &current.version;
        expected["platforms"]["windows-x86_64"]["url"] = format!(
            "https://github.com/igry21917-creator/FoxyLauncher/releases/download/v{version}/FoxyLauncher_{version}_x64-setup.exe"
        ).into();
        ensure!(old.raw_json == expected, "legacy manifest mismatch");
        ensure!(offer_for(old).is_err(), "legacy URL accepted by new client");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Downloads the current GitHub update for verification without installing"]
    async fn verify_github_update() -> Result<()> {
        let update = mock_updater()?
            .check()
            .await?
            .context("missing GitHub release")?;
        let (offer, size) = offer_for(&update)?;
        let bytes = update.download(|_, _| {}, || {}).await?;
        assert_eq!(offer.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(bytes.len() as u64, size);
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), offer.digest);
        let old = test_updater(true)?
            .check()
            .await?
            .context("missing legacy release")?;
        check_legacy_manifest(&update, &old)?;
        assert!(old.download(|_, _| {}, || {}).await? == bytes);
        Ok(())
    }

    #[test]
    fn no_downgrades_or_unsigned_installers() -> Result<()> {
        let updater = mock_updater()?;
        let mut manifest = serde_json::json!({"version":"0.1.2","platforms":{"windows-x86_64":{
            "url":"https://github.com/FoxyDevStudio/FoxyLauncher/releases/download/v0.1.3/FoxyLauncher_0.1.3_x64-setup.exe",
            "sha256":"00".repeat(32),"size":123,"signature":""
        }}});
        assert!(updater.restore_update(manifest.clone())?.is_none());
        manifest["version"] = "0.1.1".into();
        assert!(updater.restore_update(manifest.clone())?.is_none());
        manifest["version"] = "0.1.3".into();
        let update = updater
            .restore_update(manifest)?
            .context("expected offer")?;
        assert!(offer_for(&update).is_err());
        assert!(update.verify(b"unsigned").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Run after signing with FOXY_UPDATE_DIR set to the release directory"]
    fn verify_release_package() -> Result<()> {
        let folder = PathBuf::from(std::env::var("FOXY_UPDATE_DIR")?);
        let manifest = serde_json::from_slice(&fs::read(folder.join("latest-v2.json"))?)?;
        let legacy = serde_json::from_slice(&fs::read(folder.join("latest.json"))?)?;
        let old = test_updater(true)?
            .restore_update(legacy)?
            .context("missing legacy offer")?;
        let mut update = mock_updater()?
            .restore_update(manifest)?
            .context("expected newer release")?;
        let (offer, size) = offer_for(&update)?;
        ensure!(
            offer.version == env!("CARGO_PKG_VERSION"),
            "wrong release version"
        );
        let mut bytes =
            fs::read(folder.join(format!("FoxyLauncher_{}_x64-setup.exe", offer.version)))?;
        assert_eq!(size, bytes.len() as u64);
        assert_eq!(offer.digest, format!("{:x}", Sha256::digest(&bytes)));
        update.verify(&bytes)?;
        check_legacy_manifest(&update, &old)?;
        old.verify(&bytes)?;
        bytes[0] ^= 1;
        assert!(update.verify(&bytes).is_err());
        bytes[0] ^= 1;
        update.version = "999.0.0".into();
        assert!(update.verify(&bytes).is_err());
        Ok(())
    }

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
