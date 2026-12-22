use super::{download, install, java, loaders, mods};
use crate::{
    social::{Game, Social},
    Preferences, Store,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Stdio, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    sync::oneshot,
    time::timeout,
};

fn server_mod(name: &str) -> bool {
    let lower = name.to_ascii_lowercase().replace(['_', '-'], "");
    lower.ends_with(".jar")
        && ![
            "sodium",
            "iris",
            "xaerosminimap",
            "zoomify",
            "immediatelyfast",
            "e4mc",
            "offlinelan",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
}
fn file_digest(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // A Windows junction may not be classified as a symlink.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}
fn valid_mod_name(name: &str) -> bool {
    Path::new(name).file_name().and_then(|file| file.to_str()) == Some(name)
        && !name.contains([':', '/', '\\'])
        && server_mod(name)
}
fn managed_mod(path: &Path, digest: &str) -> Result<bool> {
    if let Some(meta) = metadata(path)? {
        if meta.is_file() && !reparse_point(&meta) {
            return Ok(file_digest(path)? == digest);
        }
    }
    Ok(false)
}
fn copy_mods(source: &Path, dir: &Path) -> Result<()> {
    use std::collections::{BTreeMap, BTreeSet};
    let dest = dir.join("mods");
    fs::create_dir_all(&dest)?;
    ensure!(
        !reparse_point(&fs::symlink_metadata(&dest)?),
        "The dedicated server's mods directory must not be a link"
    );
    // The legacy manifest stored only names and cannot prove a file still
    // belongs to the launcher. Never overwrite or remove a legacy-only entry.
    let manifest = dir.join("foxy-mods-v2.json");
    let previous: BTreeMap<String, String> = if let Some(meta) = metadata(&manifest)? {
        ensure!(meta.is_file() && !reparse_point(&meta), "Invalid managed mod manifest");
        serde_json::from_slice(&fs::read(&manifest)?)?
    } else {
        BTreeMap::new()
    };
    let mut next = BTreeMap::new();
    let mut seen = BTreeSet::new();
    if source.is_dir() {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let Some(name) = entry.file_name().into_string().ok() else { continue; };
            let source_meta = fs::symlink_metadata(entry.path())?;
            if !source_meta.is_file() || reparse_point(&source_meta) || !valid_mod_name(&name) {
                continue;
            }
            seen.insert(name.to_ascii_lowercase());
            let target = dest.join(&name);
            let previous_digest = previous.get(&name);
            let occupied = metadata(&target)?.is_some();
            if occupied {
                let Some(expected) = previous_digest else { continue; };
                if !managed_mod(&target, expected)? {
                    // A user may have replaced a file we originally copied.
                    continue;
                }
            }
            let mut temp = tempfile::NamedTempFile::new_in(&dest)?;
            std::io::copy(&mut fs::File::open(entry.path())?, temp.as_file_mut())?;
            let digest = file_digest(temp.path())?;
            if occupied {
                let expected = previous_digest.context("Missing managed mod fingerprint")?;
                // Recheck after staging; do not reclaim a user-edited file.
                if !managed_mod(&target, expected)? {
                    continue;
                }
                if &digest != expected {
                    temp.persist(&target)?;
                }
            } else if let Err(err) = temp.persist_noclobber(&target) {
                if err.error.kind() == std::io::ErrorKind::AlreadyExists {
                    continue;
                }
                return Err(err.into());
            }
            next.insert(name, digest);
        }
    }
    for (name, old_digest) in previous {
        if valid_mod_name(&name) && !seen.contains(&name.to_ascii_lowercase()) {
            let obsolete = dest.join(&name);
            if managed_mod(&obsolete, &old_digest)? {
                fs::remove_file(obsolete)?;
            }
        }
    }
    let manifest_temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(manifest_temp.as_file(), &next)?;
    manifest_temp.persist(manifest)?;
    Ok(())
}
fn whitelist(dir: &Path, names: &[String]) -> Result<()> {
    let players = names
        .iter()
        .map(|name| -> Result<Value> {
            let id = uuid::Uuid::parse_str(&java::offline_uuid(name))?;
            Ok(json!({"name":name,"uuid":id.to_string()}))
        })
        .collect::<Result<Vec<_>>>()?;
    fs::write(dir.join("whitelist.json"), serde_json::to_vec(&players)?)?;
    Ok(())
}
async fn prepare(root: &Path, dir: &Path, p: &Preferences) -> Result<tokio::process::Command> {
    mods::check_no_public_tunnel(root, p)?;
    let http = download::client()?;
    let entry = install::versions(root, false)
        .await?
        .into_iter()
        .find(|v| v["id"] == p.version)
        .context("Unknown Minecraft version")?;
    let file: download::File = serde_json::from_value(entry)?;
    let meta = dir.join("version.json");
    download::fetch(&http, &file.url, &file.sha1, &meta).await?;
    let meta: Value = serde_json::from_slice(&fs::read(meta)?)?;
    let exe = java::find(&http, root, java::required(&meta)).await?;
    let mut cmd = java::command(&exe);
    cmd.current_dir(dir)
        .arg(format!("-Xmx{}M", p.memory))
        .kill_on_drop(true);
    let v = &p.version;
    let b = &p.build;
    if p.loader == "neoforge" {
        let args = format!("libraries/net/neoforged/neoforge/{b}/win_args.txt");
        if !dir.join(&args).is_file() {
            let url=format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{b}/neoforge-{b}-installer.jar");
            download::fetch(
                &http,
                &url,
                &loaders::checksum(&http, &url).await?,
                &dir.join("installer.jar"),
            )
            .await?;
            let result = super::crash::installer_output(
                java::command(&exe)
                    .current_dir(dir)
                    .args(["-jar", "installer.jar", "--installServer"]),
            )
            .await?;
            ensure!(
                result.status.success() && dir.join(&args).exists(),
                "NeoForge installer failed"
            );
        }
        cmd.arg(format!("@{args}"));
    } else {
        let jar: download::File = serde_json::from_value(meta["downloads"]["server"].clone())?;
        download::fetch(&http, &jar.url, &jar.sha1, &dir.join("server.jar")).await?;
        cmd.arg("-jar");
        if p.loader == "fabric" {
            let installer="https://maven.fabricmc.net/net/fabricmc/fabric-installer/1.0.3/fabric-installer-1.0.3.jar";
            if !dir.join("fabric-server-launch.jar").is_file() {
                download::fetch(
                    &http,
                    installer,
                    &loaders::checksum(&http, installer).await?,
                    &dir.join("installer.jar"),
                )
                .await?;
                let result = super::crash::installer_output(
                    java::command(&exe).current_dir(dir).args([
                        "-jar",
                        "installer.jar",
                        "server",
                        "-mcversion",
                        v,
                        "-loader",
                        b,
                        "-dir",
                        ".",
                    ]),
                )
                .await?;
                ensure!(
                    result.status.success() && dir.join("fabric-server-launch.jar").is_file(),
                    "Fabric installer failed"
                );
            }
            cmd.arg("fabric-server-launch.jar");
        } else {
            cmd.arg("server.jar");
        }
    }
    if p.loader != "vanilla" {
        copy_mods(&mods::directory(root, p)?.join("mods"), dir)?;
    }
    cmd.arg("nogui");
    Ok(cmd)
}
fn local_properties(port: u16) -> String {
    format!("server-ip=127.0.0.1\nserver-port={port}\nonline-mode=false\nenforce-secure-profile=false\nwhite-list=true\nenforce-whitelist=true\n")
}
async fn serve(app: &AppHandle, p: Preferences, mut stop: oneshot::Receiver<()>) -> Result<()> {
    let store = app.state::<Store>();
    let social = app.state::<Social>();
    let dir = store
        .minecraft
        .join("foxy-servers")
        .join(mods::token(&p))
        .join(loaders::id(&p));
    fs::create_dir_all(&dir)?;
    let mut cmd = tokio::select! {
        result = prepare(&store.minecraft, &dir, &p) => result?,
        _ = &mut stop => return Ok(()),
    };
    // Do not use the legacy public port or start an external relay for an
    // unauthenticated server. The port is handed only to the local launcher.
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    whitelist(&dir, std::slice::from_ref(&p.nickname))?;
    fs::write(dir.join("server.properties"), local_properties(port))?;
    fs::write(dir.join("eula.txt"), "eula=true\n")?;
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().context("stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().context("stdout")?);
    let mut bytes = Vec::with_capacity(8192);
    let mut ready = false;
    let mut log_window = std::time::Instant::now();
    let mut emitted = 0u16;
    let mut omitted = 0u64;
    let result: Result<()> = async {
        loop {
            tokio::select! {
                _ = &mut stop => break,
                line = super::crash::read_bounded_line(&mut stdout, &mut bytes) => {
                    ensure!(line?, "Minecraft server exited. See logs/latest.log");
                    let line = String::from_utf8_lossy(&bytes);
                    if log_window.elapsed() >= Duration::from_secs(1) {
                        log_window = std::time::Instant::now();
                        emitted = 0;
                        if omitted > 0 {
                            let _ = app.emit("game:log", format!("[server] Omitted {omitted} log lines"));
                            omitted = 0;
                        }
                    }
                    if emitted < 40 {
                        let _ = app.emit("game:log", format!("[server] {line}"));
                        emitted += 1;
                    } else {
                        omitted = omitted.saturating_add(1);
                    }
                    if !ready && line.contains("Done (") && line.contains("For help") {
                        ready = true;
                        let local = Game::new(&store, &p);
                        social.update(app, |s| {
                            s.server = Some(local);
                            s.port = port;
                        });
                    }
                }
            }
        }
        Ok(())
    }
    .await;
    social.update(app, |s| {
        s.server = None;
        s.port = 0;
    });
    let _ = input.write_all(b"stop\n").await;
    let _ = timeout(Duration::from_secs(30), child.wait()).await;
    result
}
#[tauri::command]
pub(crate) async fn host_server(
    app: AppHandle,
    store: State<'_, Store>,
    stop: bool,
) -> crate::Result<()> {
    let social = app.state::<Social>();
    if stop {
        if let Some(tx) = social.live.lock().map_err(|_| "social lock")?.stop.take() {
            let _ = tx.send(());
        }
        return Ok(());
    }
    let p = store.lock()?.profile.prefs.clone();
    super::validate_settings(&p)?;
    if !matches!(p.loader.as_str(), "vanilla" | "fabric" | "neoforge") {
        return Err("Vanilla / Fabric / NeoForge".into());
    }
    let (tx, rx) = oneshot::channel();
    {
        let mut l = social.live.lock().map_err(|_| "social lock")?;
        if l.hosting {
            return Err("busy".into());
        }
        l.hosting = true;
        l.stop = Some(tx);
    }
    social.changed(&app);
    let result = serve(&app, p, rx).await;
    social.update(&app, |s| {
        s.server = None;
        s.hosting = false;
        s.stop = None;
        s.port = 0;
    });
    if social.live.lock().map_err(|_| "social lock")?.exiting {
        app.exit(0);
    }
    result.map_err(|e| format!("{e:#}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_mod_filter() {
        for name in [
            "sodium-fabric.jar",
            "iris.jar",
            "Xaeros_Minimap_1.jar",
            "zoomify.jar",
            "ImmediatelyFast.jar",
            "foo.jar.disabled",
        ] {
            assert!(!server_mod(name));
        }
        assert!(server_mod("lithium.jar"));
    }

    #[test]
    fn dedicated_host_properties_stay_on_loopback() {
        let settings = local_properties(32123);
        assert!(settings.lines().any(|line| line == "server-ip=127.0.0.1"));
        assert!(settings.lines().any(|line| line == "server-port=32123"));
        assert!(settings.lines().any(|line| line == "enforce-whitelist=true"));
    }

    #[test]
    fn sync_preserves_manually_installed_and_edited_mods() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let source = workspace.path().join("client");
        let server = workspace.path().join("server");
        let dest = server.join("mods");
        fs::create_dir(&source)?;
        fs::create_dir_all(&dest)?;
        fs::write(server.join("foxy-mods.json"), r#"["legacy.jar"]"#)?;
        for (name, contents) in [("legacy.jar", "legacy"), ("manual.jar", "manual")] {
            fs::write(dest.join(name), contents)?;
            fs::write(source.join(name), "client")?;
        }
        fs::write(source.join("managed.jar"), "client v1")?;
        fs::write(source.join("edited.jar"), "original")?;
        copy_mods(&source, &server)?;
        assert_eq!(fs::read_to_string(dest.join("manual.jar"))?, "manual");
        assert_eq!(fs::read_to_string(dest.join("legacy.jar"))?, "legacy");
        assert_eq!(fs::read_to_string(dest.join("managed.jar"))?, "client v1");
        fs::write(dest.join("edited.jar"), "user edit")?;
        fs::write(source.join("managed.jar"), "client v2")?;
        fs::write(source.join("edited.jar"), "new client")?;
        copy_mods(&source, &server)?;
        assert_eq!(fs::read_to_string(dest.join("managed.jar"))?, "client v2");
        assert_eq!(fs::read_to_string(dest.join("edited.jar"))?, "user edit");
        fs::remove_file(source.join("managed.jar"))?;
        fs::remove_file(source.join("edited.jar"))?;
        copy_mods(&source, &server)?;
        assert!(!dest.join("managed.jar").exists());
        assert_eq!(fs::read_to_string(dest.join("edited.jar"))?, "user edit");
        Ok(())
    }
    #[test]
    fn players_use_offline_uuids() -> Result<()> {
        let d = tempfile::tempdir()?;
        whitelist(d.path(), &["Steve".into()])?;
        let v: Value = serde_json::from_slice(&fs::read(d.path().join("whitelist.json"))?)?;
        assert_eq!(v[0]["uuid"], "5627dd98-e6be-3c21-b8a8-e92344183641");
        Ok(())
    }
}
