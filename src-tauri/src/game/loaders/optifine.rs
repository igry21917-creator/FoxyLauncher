use super::*;
use crate::{game, Store};
use std::io::{Cursor, Read};
use tauri::{
    ipc::{InvokeBody, Request},
    AppHandle, Emitter, State,
};
const SITE: &str = "https://optifine.net";
const LIMIT: usize = 64 * 1024 * 1024;
const PAGE_LIMIT: usize = 2 * 1024 * 1024;

fn official_client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(180))
        .user_agent("FoxyLauncher/1.0")
        .build()?)
}

fn official_builds(page: &str, game: &str) -> Vec<String> {
    // Read author links as metadata, including legacy http labels; requests always use SITE (HTTPS).
    let re = regex::Regex::new(
        r#"href\s*=\s*["'](?:https?://(?:www\.)?optifine\.net/|/)?adloadx\?f=(?:preview_)?OptiFine_([A-Za-z0-9._-]+)\.jar["']"#,
    )
    .expect("static OptiFine catalog pattern");
    let prefix = format!("{game}_");
    let mut out = Vec::new();
    for m in re.captures_iter(page) {
        if let Some(build) = m[1].strip_prefix(&prefix).filter(|b| valid_id(b)) {
            if !out.iter().any(|old| old == build) {
                out.push(build.to_owned());
            }
        }
    }
    out
}

pub(super) async fn versions(game: &str) -> Result<Vec<String>> {
    let http = official_client()?;
    let bytes = download_bytes(&http, &format!("{SITE}/downloads"), PAGE_LIMIT).await?;
    Ok(official_builds(std::str::from_utf8(&bytes)?, game))
}

fn identify(bytes: &[u8], game: &str) -> Result<String> {
    ensure!(bytes.len() <= LIMIT, "Oversized installer");
    let mut jar = zip::ZipArchive::new(Cursor::new(bytes))?;
    jar.by_name("optifine/Installer.class")
        .context("Missing OptiFine installer")?;
    let prefix = format!("OptiFine_{game}_");
    for name in [
        "notch/net/optifine/Config.class",
        "srg/net/optifine/Config.class",
        "net/optifine/Config.class",
        "Config.class",
    ] {
        if let Ok(class) = jar.by_name(name) {
            let mut data = vec![];
            class.take(2_000_000).read_to_end(&mut data)?;
            for token in data.split(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'_')) {
                if let Some(build) = std::str::from_utf8(token)?
                    .strip_prefix(&prefix)
                    .filter(|b| valid_id(b) && b.contains('_'))
                {
                    return Ok(build.into());
                }
            }
        }
    }
    anyhow::bail!("OptiFine JAR does not match Minecraft {game}")
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    ensure!(!to.is_symlink(), "Linked destination");
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &dest)?;
        } else if entry.file_type()?.is_file() {
            crate::atomic_file(to, &dest, &fs::read(entry.path())?).map_err(anyhow::Error::msg)?;
        }
    }
    Ok(())
}

async fn download_bytes(http: &Client, url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut resp = http.get(url).send().await?;
    ensure!(
        resp.status().is_success(),
        "OptiFine download failed: {}",
        resp.status()
    );
    ensure!(
        resp.url().host_str() == Some("optifine.net"),
        "Unexpected OptiFine origin"
    );
    ensure!(
        resp.content_length().unwrap_or_default() <= limit as u64,
        "Oversized OptiFine download"
    );
    let mut bytes = vec![];
    while let Some(chunk) = resp.chunk().await? {
        ensure!(
            bytes.len().saturating_add(chunk.len()) <= limit,
            "Oversized OptiFine download"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn official(p: &Preferences) -> Result<Vec<u8>> {
    let http = official_client()?;
    let prefix = if p.build.split('_').any(|part| part.starts_with("pre")) {
        "preview_"
    } else {
        ""
    };
    let file = format!("{prefix}OptiFine_{}_{}.jar", p.version, p.build);
    let page = download_bytes(&http, &format!("{SITE}/adloadx?f={file}"), PAGE_LIMIT).await?;
    let page = std::str::from_utf8(&page)?;
    let text = format!("downloadx?f={file}");
    let token = page
        .split_once(&text)
        .and_then(|(_, rest)| {
            rest.strip_prefix("&amp;x=")
                .or_else(|| rest.strip_prefix("&x="))
        })
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_hexdigit()).next())
        .filter(|token| token.len() == 32)
        .context(
            "OptiFine download unavailable; download the JAR from optifine.net and import it",
        )?;
    let data = download_bytes(
        &http,
        &format!("{SITE}/downloadx?f={file}&x={token}"),
        LIMIT,
    )
    .await?;
    ensure!(
        identify(&data, &p.version)? == p.build,
        "Unexpected OptiFine build"
    );
    Ok(data)
}

pub(in crate::game) async fn install(
    _http: &Client,
    root: &Path,
    p: &Preferences,
    exe: &Path,
    local: Option<&[u8]>,
) -> Result<()> {
    let game = &p.version;
    let temp = tempfile::tempdir_in(root)?;
    let jar = temp.path().join(format!("OptiFine_{game}_{}.jar", p.build));
    if let Some(bytes) = local {
        fs::write(&jar, bytes)?;
    } else {
        fs::write(&jar, official(p).await?)?;
    }
    // Installer.main resolves %APPDATA%/.minecraft independently of current_dir.
    let profiles = root.join("launcher_profiles.json");
    if !profiles.exists() {
        fs::write(profiles, br#"{"profiles":{}}"#)?;
    }
    let work = temp.path().join(".minecraft");
    let base = work.join("versions").join(game);
    fs::create_dir_all(&base)?;
    fs::write(work.join("launcher_profiles.json"), br#"{"profiles":{}}"#)?;
    fs::copy(profile_path(root, game), profile_path(&work, game))?;
    fs::copy(
        profile_path(root, game).with_file_name("client.jar"),
        profile_path(&work, game).with_extension("jar"),
    )?;
    let out = crate::game::crash::installer_output(
        java::command(exe)
            .current_dir(root)
            .env("APPDATA", temp.path())
            .arg(format!("-Duser.home={}", temp.path().display()))
            .args(["-Djava.awt.headless=true", "-cp"])
            .arg(jar)
            .arg("optifine.Installer"),
    )
    .await?;
    let name = id(p);
    let path = profile_path(&work, &name);
    ensure!(
        out.status.success() && path.is_file(),
        "OptiFine {}: {} {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let profile: Value = serde_json::from_slice(&fs::read(&path)?)?;
    ensure!(
        profile["id"] == name && profile["inheritsFrom"] == *game,
        "Unexpected OptiFine profile"
    );
    copy_tree(&work.join("libraries"), &root.join("libraries"))?;
    copy_tree(
        &work.join("versions").join(&name),
        &root.join("versions").join(&name),
    )
}

async fn import(app: &AppHandle, store: &Store, mut p: Preferences, bytes: &[u8]) -> Result<()> {
    let build = identify(bytes, &p.version)?;
    let root = &store.minecraft;
    if p.loader == "forge" {
        let dir = game::mods::directory(root, &p)?.join("mods");
        ensure!(!dir.is_symlink(), "Linked mods directory");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("OptiFine_{}_{build}.jar", p.version));
        ensure!(!path.exists(), "OptiFine already installed");
        return crate::atomic_file(&dir, &path, bytes).map_err(anyhow::Error::msg);
    }
    ensure!(p.loader == "vanilla", "Select Vanilla or Forge");
    p.loader = "optifine".into();
    p.build = build;
    validate(&p)?;
    game::run(app, store, &p, false, Some(bytes)).await?;
    crate::profiles::activate_optifine(store, p)
}

#[tauri::command]
pub(crate) async fn import_optifine(
    app: AppHandle,
    store: State<'_, Store>,
    request: Request<'_>,
) -> crate::Result<()> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected JAR".into());
    };
    let prefs = {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
        state.profile.prefs.clone()
    };
    let result = import(&app, &store, prefs.clone(), bytes).await;
    store.lock()?.busy = false;
    if let Err(e) = &result {
        let _ = app.emit("game:log", format!("{e:#}"));
        let _ = game::publish(&app, "error", 0, &id(&prefs));
    }
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keeps_official_stable_and_preview_builds_for_requested_version() {
        let page = r#"
            <a href="adloadx?f=OptiFine_26.3_HD_U_K3.jar">Download</a>
            <a href="http://optifine.net/adloadx?f=OptiFine_1.21.1_HD_U_J1.jar">Legacy author link</a>
            <a href="/adloadx?f=preview_OptiFine_26.3_HD_U_K4_pre1.jar">Preview</a>
            <a href="adloadx?f=OptiFine_26.2_HD_U_K2.jar">Other release</a>
            <a href="https://example.invalid/adloadx?f=OptiFine_26.3_HD_U_K5.jar">Unrelated</a>
        "#;
        assert_eq!(official_builds(page, "26.3"), ["HD_U_K3", "HD_U_K4_pre1"]);
        assert_eq!(official_builds(page, "1.21.1"), ["HD_U_J1"]);
    }
}
