pub(crate) mod crash;
pub(crate) mod download;
mod install;
mod java;
pub(crate) mod loaders;
pub(crate) mod mods;
pub(crate) mod server_host;
mod skin;
use crate::social::{Game as Activity, Social};

use crate::{Status, Store};
use anyhow::{Context, Result};
use std::{
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncRead, BufReader};

#[derive(Default)]
pub(crate) struct SkinSession {
    serving: AtomicBool,
    unloaded: AtomicBool,
    pub(crate) destroyed: tokio::sync::Notify,
}

pub(crate) fn window_unloaded(app: &AppHandle) -> bool {
    app.state::<SkinSession>().unloaded.load(Ordering::Acquire)
}

async fn restore_window(app: &AppHandle) -> Result<()> {
    // Even if Java exits immediately, reuse the label only after Tauri removes it.
    app.state::<SkinSession>().destroyed.notified().await;
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .context("Missing main window config")?;
    let window = tauri::WebviewWindowBuilder::from_config(app, config)?.build()?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    Ok(())
}

// Minecraft can request the profile long after the launcher window is closed.
pub(crate) fn keep_skin_server_alive(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main"
            && window
                .state::<SkinSession>()
                .serving
                .load(Ordering::Relaxed)
            && window.hide().is_ok()
        {
            api.prevent_close();
        }
    }
}

pub(super) fn valid_id(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !s.ends_with(['.', ' '])
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b' '))
}

#[tauri::command]
pub(crate) async fn list_versions(store: State<'_, Store>) -> crate::Result<Vec<(String, String)>> {
    let data = install::versions(&store.minecraft, true)
        .await
        .map_err(|e| format!("{e:#}"))?;
    Ok(data
        .iter()
        .filter_map(|v| Some((v["id"].as_str()?.to_owned(), v["type"].as_str()?.to_owned())))
        .collect())
}

pub(super) fn validate_settings(prefs: &crate::Preferences) -> crate::Result<()> {
    loaders::validate(prefs).map_err(|e| e.to_string())?;
    if !(1024..=32768).contains(&prefs.memory) {
        return Err("invalid_memory".into());
    }
    if !prefs.game_dir.is_empty()
        && (!std::path::Path::new(&prefs.game_dir).is_absolute() || prefs.game_dir.contains('\0'))
    {
        return Err("invalid_directory".into());
    }
    if prefs.jvm.len() > 4096
        || shlex::split(&prefs.jvm).is_none_or(|args| {
            args.iter()
                .any(|a| !a.starts_with('-') || a.starts_with("-Xmx") || a.contains('\0'))
        })
    {
        return Err("invalid_jvm".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn list_java(
    store: State<'_, Store>,
) -> crate::Result<Vec<(u64, std::path::PathBuf, bool)>> {
    Ok(java::installed(&store.minecraft).await)
}

#[tauri::command]
pub(crate) async fn install_java(major: u64, store: State<'_, Store>) -> crate::Result<()> {
    if !matches!(major, 8 | 17 | 21 | 25) {
        return Err("unsupported_java".into());
    }
    let http = download::client().map_err(|e| e.to_string())?;
    {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        state.busy = true;
    }
    let result = java::install(&http, &store.minecraft, major).await;
    store.lock()?.busy = false;
    result.map(|_| ()).map_err(|e| format!("{e:#}"))
}

pub(crate) fn publish(
    app: &AppHandle,
    stage: &'static str,
    percent: u8,
    version: &str,
) -> Result<()> {
    send_status(
        app,
        Status {
            stage,
            percent,
            version: version.into(),
            diagnosis: None,
        },
    )
}

fn send_status(app: &AppHandle, status: Status) -> Result<()> {
    app.state::<Store>()
        .lock()
        .map_err(anyhow::Error::msg)?
        .status = status.clone();
    if !window_unloaded(app) {
        let _ = app.emit("mascot:state", status);
    }
    Ok(())
}

fn crash_line(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("fatal") || line.contains("crash report") || line.contains("exception in thread")
}

async fn logs(
    stream: impl AsyncRead + Unpin,
    source: &str,
    app: &AppHandle,
    id: &str,
    tail: &Mutex<crash::Tail>,
) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    let window = std::time::Duration::from_secs(1);
    let mut since = std::time::Instant::now();
    let mut events = 0_u8;
    while crash::read_bounded_line(&mut reader, &mut buf).await? {
        let line = String::from_utf8_lossy(&buf);
        if since.elapsed() >= window {
            since = std::time::Instant::now();
            events = 0;
        }
        if events < 20 && !window_unloaded(app) {
            let _ = app.emit("game:log", format!("[{source}] {}", line.trim_end()));
            events += 1;
        }
        if tail
            .lock()
            .map_err(|_| anyhow::anyhow!("log lock"))?
            .push(&line)
        {
            publish(app, "crash", 100, id)?;
        }
        buf.clear();
    }
    Ok(())
}

pub(crate) async fn run(
    app: &AppHandle,
    store: &Store,
    prefs: &crate::Preferences,
    play: bool,
    optifine_jar: Option<&[u8]>,
) -> Result<()> {
    run_session(app, store, prefs, play, optifine_jar, None).await
}

// On first run the accessibility introduction consumes the Quick Play request.
// Only seed an empty profile. Existing game settings always take precedence.
fn prepare_quick_play(dir: &std::path::Path) -> Result<()> {
    use std::io::Write;
    match std::fs::File::create_new(dir.join("options.txt")) {
        Ok(mut file) => file.write_all(b"onboardAccessibility:false\n")?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

async fn run_session(
    app: &AppHandle,
    store: &Store,
    prefs: &crate::Preferences,
    play: bool,
    optifine_jar: Option<&[u8]>,
    multiplayer: Option<&str>,
) -> Result<()> {
    if play {
        mods::check_no_public_tunnel(&store.minecraft, prefs)?;
    }
    let key = loaders::id(prefs);
    let id = key.as_str();
    publish(app, "downloading", 0, id)?;
    let http = download::client()?;
    let root = &store.minecraft;
    let mut game = install::prepare_profile(
        |p| {
            publish(
                app,
                "downloading",
                if prefs.loader == "vanilla" {
                    p
                } else {
                    p / 4 * 3
                },
                id,
            )
        },
        &http,
        root,
        &prefs.version,
        &mods::directory(root, prefs)?,
        prefs.loader == "local" && loaders::profile_path(root, &prefs.version).is_file(),
    )
    .await?;
    let major = java::required(&game.meta);
    app.emit("game:log", format!("Java {major} · {id}"))?;
    publish(
        app,
        "downloading",
        if prefs.loader == "vanilla" { 96 } else { 73 },
        id,
    )?;
    let exe = java::find(&http, root, major).await?;
    if prefs.loader != "vanilla" {
        publish(app, "downloading", 78, id)?;
        if let Some(bytes) = optifine_jar {
            loaders::optifine::install(&http, root, prefs, &exe, Some(bytes)).await?;
        }
        loaders::apply(&http, root, prefs, &exe, &mut game, |p| {
            publish(app, "downloading", 79 + p / 5, id)
        })
        .await?;
    }
    // Quick Play and world hosting also install missing versions on first launch.
    if prefs.loader != "local" {
        let mut state = store.lock().map_err(anyhow::Error::msg)?;
        if !state.profile.installed.contains(id) {
            let mut next = state.profile.clone();
            next.installed.insert(id.into());
            store.commit(&mut state, next).map_err(anyhow::Error::msg)?;
        }
    }
    if !play {
        return publish(app, "ready", 100, id);
    }
    publish(app, "starting", 99, id)?;
    let proxy = match skin::start(store, prefs).await {
        Ok(value) => value,
        Err(error) => {
            app.emit("game:log", format!("Skin unavailable: {error:#}"))?;
            None
        }
    };
    let reports = mods::directory(root, prefs)?.join("crash-reports");
    let started = std::time::SystemTime::now();
    let extra = proxy
        .as_ref()
        .map(|s| s.arguments.to_vec())
        .unwrap_or_default();
    let mut cmd = java::launch_with_agent(&exe, &game, root, prefs, Some(&extra))?;
    if let Some(address) = multiplayer {
        let mut numbers = prefs
            .version
            .split('.')
            .filter_map(|v| v.parse::<u32>().ok());
        if (numbers.next(), numbers.next()) >= (Some(1), Some(20)) {
            prepare_quick_play(&mods::directory(root, prefs)?)?;
            cmd.args(["--quickPlayMultiplayer", address]);
        } else {
            let (host, port) = address.split_once(':').unwrap_or((address, "25565"));
            cmd.args(["--server", host, "--port", port]);
        }
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .context("Minecraft")?;
    app.state::<Social>().update(app, |s| {
        s.game = Some(Activity::new(store, prefs));
    });
    let session = app.state::<SkinSession>();
    session.serving.store(proxy.is_some(), Ordering::Relaxed);
    let _ = app.emit("game:skin-active", proxy.is_some());
    let _ = publish(app, "launching", 100, id);
    if let Some(window) = app.get_webview_window("main") {
        if prefs.close_on_launch {
            session.unloaded.store(true, Ordering::Release);
            if let Err(err) = window.destroy() {
                session.unloaded.store(false, Ordering::Release);
                let _ = app.emit("game:log", err.to_string());
            }
        } else if prefs.minimize {
            let _ = window.minimize();
        }
    }
    let stdout = child.stdout.take().context("stdout")?;
    let stderr = child.stderr.take().context("stderr")?;
    let tail = Mutex::new(crash::Tail::default());
    let (status, log_result) = {
        let drain = async {
            tokio::join!(
                logs(stdout, "stdout", app, id, &tail),
                logs(stderr, "stderr", app, id, &tail)
            )
        };
        tokio::pin!(drain);
        // A helper spawned by Java may inherit the pipes and outlive Minecraft.
        tokio::select! {
            status = child.wait() => {
                let result = tokio::time::timeout(std::time::Duration::from_secs(2), drain).await;
                (status, result.ok())
            }
            result = &mut drain => (child.wait().await, Some(result)),
        }
    };
    app.state::<Social>().update(app, |s| s.game = None);
    if let Some(proxy) = proxy {
        proxy.stop().await;
    }
    let status = status?;
    if let Some((stdout, stderr)) = log_result {
        for error in [stdout, stderr].into_iter().filter_map(Result::err) {
            let _ = app.emit("game:log", error.to_string());
        }
    }
    let _ = app.emit("game:log", format!("Minecraft · {status}"));
    let tail = tail.into_inner().map_err(|_| anyhow::anyhow!("log lock"))?;
    let report = crash::fresh_report(&reports, started);
    if !status.success() || tail.triggered || report.is_some() {
        let diagnosis = crash::analyze(
            &tail,
            report.as_deref().unwrap_or_default(),
            &status.to_string(),
        );
        send_status(
            app,
            Status {
                stage: "crash",
                percent: 100,
                version: id.into(),
                diagnosis: Some(diagnosis),
            },
        )
    } else {
        publish(app, "idle", 0, id)
    }
}

#[tauri::command]
pub(crate) async fn run_minecraft(
    app: AppHandle,
    store: State<'_, Store>,
    friend: Option<String>,
    world: Option<bool>,
) -> crate::Result<()> {
    let social = app.state::<Social>();
    if world.unwrap_or_default() {
        return Err("Public hosting is disabled for offline Minecraft accounts".into());
    }
    let mut prefs = store.lock()?.profile.prefs.clone();
    let mut address = None;
    let mut invite = None;
    if let Some(tag) = friend {
        social.live.lock().map_err(|_| "social lock")?.queued = None;
        let g = if tag == "local" {
            let l = social.live.lock().map_err(|_| "social lock")?;
            let mut g = l.server.clone().filter(|_| l.port != 0).ok_or("Server offline")?;
            g.address = format!("127.0.0.1:{}", l.port);
            g
        } else {
            let (game, pending) = social.target(&tag).await?;
            invite = pending;
            game
        };
        crate::profiles::match_game(&store, &mut prefs, &g)?;
        address = Some(g.address);
    }
    let play = {
        let mut state = store.lock()?;
        if state.busy {
            return Err("busy".into());
        }
        validate_settings(&prefs)?;
        if !(3..=16).contains(&prefs.nickname.len())
            || !prefs
                .nickname
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err("invalid_profile".into());
        }
        let play =
            prefs.loader == "local" || state.profile.installed.contains(&loaders::id(&prefs));
        state.busy = true;
        play || address.is_some()
    };
    let result = async {
        if let Some((id, sent)) = invite {
            social.acknowledge(&app, &id, &sent).await;
        }

        run_session(
            &app,
            &store,
            &prefs,
            play,
            None,
            address.as_deref(),
        )
        .await
    }
    .await;
    if let Err(e) = &result {
        let _ = app.emit("game:log", format!("{e:#}"));
        let _ = publish(&app, "error", 0, &loaders::id(&prefs));
    }
    store.lock()?.busy = false;
    let session = app.state::<SkinSession>();
    let serving = session.serving.swap(false, Ordering::Relaxed);
    if window_unloaded(&app) {
        // load_profile returns the final status (including the crash diagnosis).
        let restored = restore_window(&app).await;
        session.unloaded.store(false, Ordering::Release);
        if let Err(error) = restored {
            if app.get_webview_window("main").is_none() {
                app.exit(1);
            }
            return Err(format!("{error:#}"));
        }
    } else if serving {
        if let Some(window) = app.get_webview_window("main") {
            let _ = app.run_on_main_thread(move || {
                if matches!(window.is_visible(), Ok(false)) {
                    let _ = window.close();
                }
            });
        }
    }
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_profile_and_launch_options() -> Result<()> {
        let mut prefs: crate::Preferences = serde_json::from_str(
            r#"{"nickname":"FoxPlayer","version":"1.21.1","language":"ru","festive":true,"arms":"classic"}"#,
        )?;
        assert_eq!(prefs.memory, 2048);
        assert!(!prefs.minimize);
        assert!(prefs.close_on_launch);
        assert!(validate_settings(&prefs).is_ok());
        prefs.jvm = "-Xmx4G".into();
        assert!(validate_settings(&prefs).is_err());
        prefs.jvm = "-XX:+UseG1GC \"-Dlabel=FoxyLauncher Test\"".into();
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("My Game");
        prefs.game_dir = dir.to_string_lossy().into_owned();
        prefs.memory = 4096;
        assert!(validate_settings(&prefs).is_ok());
        let game = install::Game {
            meta: serde_json::json!({
                "mainClass": "Main",
                "arguments": {"jvm": ["-Dlauncher=${launcher_name}"]},
                "minecraftArguments": "--gameDir ${game_directory}"
            }),
            classpath: vec![temp.path().join("client.jar")],
            natives: temp.path().join("natives"),
            index: "1".into(),
        };
        let cmd = java::launch(std::path::Path::new("java.exe"), &game, temp.path(), &prefs)?;
        assert_eq!(cmd.as_std().get_current_dir(), Some(dir.as_path()));
        let args = cmd.as_std().get_args().collect::<Vec<_>>();
        assert!(args.iter().any(|a| *a == "-Xmx4096M"));
        assert!(args.iter().any(|a| *a == "-Dlabel=FoxyLauncher Test"));
        assert!(args.iter().any(|a| *a == "-Dlauncher=FoxyLauncher"));
        assert_eq!(args.last(), Some(&dir.as_os_str()));
        Ok(())
    }

    #[tokio::test]
    async fn catalog_keeps_four_channels() -> Result<()> {
        let root = tempfile::tempdir()?;
        let catalog = serde_json::json!({"versions":[
            {"id":"1.21.1","type":"release"},{"id":"24w14a","type":"snapshot"},
            {"id":"b1.7.3","type":"old_beta"},{"id":"a1.2.6","type":"old_alpha"},
            {"id":"../bad","type":"release"}
        ]});
        std::fs::write(
            root.path().join("version_manifest_v2.json"),
            catalog.to_string(),
        )?;
        let entries = install::versions(root.path(), false).await?;
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[3]["type"], "old_alpha");
        Ok(())
    }

    #[test]
    fn quick_play_preserves_options() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("options.txt");
        prepare_quick_play(dir.path())?;
        assert_eq!(
            std::fs::read_to_string(&file)?,
            "onboardAccessibility:false\n"
        );
        std::fs::write(&file, "onboardAccessibility:true\nlang:uk_ua")?;
        prepare_quick_play(dir.path())?;
        assert_eq!(
            std::fs::read_to_string(file)?,
            "onboardAccessibility:true\nlang:uk_ua"
        );
        Ok(())
    }

    #[test]
    fn status_and_paths() {
        assert!(crash_line("[FATAL] error") && crash_line("Crash report saved"));
        assert!(!crash_line("Stopping!"));
        assert!(valid_id("1.21.1") && !valid_id("../escape"));
    }
}
