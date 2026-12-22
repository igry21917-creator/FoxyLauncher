use super::{
    download,
    install::{allowed, Game},
};
use anyhow::{ensure, Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

pub(super) fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd
}

async fn probe(exe: &Path) -> Option<u64> {
    if !exe.is_file() {
        return None;
    }
    let mut cmd = command(exe);
    cmd.kill_on_drop(true)
        .args(["-XshowSettings:properties", "-version"]);
    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(8), cmd.output()).await else {
        return None;
    };
    let props = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() || !props.contains("sun.arch.data.model = 64") {
        return None;
    }
    let spec = props
        .lines()
        .find_map(|line| line.trim().strip_prefix("java.specification.version = "))?;
    spec.strip_prefix("1.").unwrap_or(spec).parse().ok()
}

async fn compatible(exe: &Path, major: u64) -> bool {
    probe(exe).await == Some(major)
}

fn candidates(root: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("runtime")) {
        candidates.extend(
            entries
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().parse::<u64>().is_ok())
                .map(|e| e.path().join("bin/java.exe")),
        );
    }
    if let Some(home) = env::var_os("JAVA_HOME") {
        candidates.push(PathBuf::from(home).join("bin/java.exe"));
    }
    if let Some(path) = env::var_os("PATH") {
        candidates.extend(
            env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("java.exe")),
        );
    }
    if let Some(pf) = env::var_os("ProgramFiles") {
        for vendor in [
            "Java",
            "Eclipse Adoptium",
            "Microsoft",
            "Amazon Corretto",
            "BellSoft",
            "Zulu",
        ] {
            if let Ok(entries) = fs::read_dir(Path::new(&pf).join(vendor)) {
                candidates.extend(entries.flatten().map(|e| e.path().join("bin/java.exe")));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|p| p.is_file() && seen.insert(p.to_string_lossy().to_lowercase()));
    candidates
}

pub(super) async fn installed(root: &Path) -> Vec<(u64, PathBuf, bool)> {
    let mut result = Vec::new();
    for candidate in candidates(root) {
        if let Some(major) = probe(&candidate).await {
            let portable = candidate.starts_with(root.join("runtime"));
            result.push((major, candidate, portable));
        }
    }
    result.sort();
    result
}

pub(super) async fn find(http: &Client, root: &Path, major: u64) -> Result<PathBuf> {
    let mut paths = candidates(root);
    paths.sort_by_key(|p| !p.starts_with(root.join("runtime").join(major.to_string())));
    for candidate in paths {
        if compatible(&candidate, major).await {
            return Ok(candidate);
        }
    }
    install(http, root, major).await
}

pub(super) async fn install(http: &Client, root: &Path, major: u64) -> Result<PathBuf> {
    let runtime = root.join("runtime");
    let target = runtime.join(major.to_string());
    let exe = target.join("bin/java.exe");
    if compatible(&exe, major).await {
        return Ok(exe);
    }
    let url = format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type=jre&os=windows");
    let data = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let package = &data[0]["binary"]["package"];
    let hash = package["checksum"].as_str().context("Temurin SHA-256")?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid Temurin checksum"
    );
    let zip = runtime.join(format!("temurin-{major}.zip"));
    download::fetch(
        http,
        package["link"].as_str().context("Temurin URL")?,
        hash,
        &zip,
    )
    .await?;
    let (_temp, home) = tokio::task::spawn_blocking(move || -> Result<_> {
        let temp = tempfile::tempdir_in(&runtime)?;
        crate::profiles::library::extract(&zip, temp.path(), |_| true, 2_u64 << 30)?;
        let home = fs::read_dir(temp.path())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.join("bin/java.exe").is_file())
            .context("Missing java.exe")?;
        Ok((temp, home))
    })
    .await??;
    ensure!(
        compatible(&home.join("bin/java.exe"), major).await,
        "Incompatible Java {major}"
    );
    if target.exists() {
        let backup = target.with_file_name(format!("{major}-previous"));
        fs::rename(&target, &backup).with_context(|| format!("Backup {}", target.display()))?;
    }
    fs::rename(home, target)?;
    Ok(exe)
}

pub(super) fn offline_uuid(name: &str) -> String {
    use md5::Digest;
    use uuid::Builder;
    // Java UUID.nameUUIDFromBytes hashes the raw bytes without a namespace.
    Builder::from_md5_bytes(md5::Md5::digest(format!("OfflinePlayer:{name}")).into())
        .into_uuid()
        .simple()
        .to_string()
}

pub(super) fn required(meta: &Value) -> u64 {
    match meta["javaVersion"]["majorVersion"].as_u64() {
        Some(16) => 17,
        Some(n) if n >= 17 => n,
        _ => 8,
    }
}

#[cfg(test)]
pub(super) fn launch(
    java: &Path,
    game: &Game,
    root: &Path,
    prefs: &crate::Preferences,
) -> Result<Command> {
    launch_with_agent(java, game, root, prefs, None)
}
pub(super) fn launch_with_agent(
    java: &Path,
    game: &Game,
    root: &Path,
    prefs: &crate::Preferences,
    agent: Option<&[String]>,
) -> Result<Command> {
    let mut cmd = command(java);
    if let Some(args) = agent {
        cmd.args(args);
    }
    let name = &prefs.nickname;
    let id = &super::loaders::id(prefs);
    let dir = super::mods::directory(root, prefs)?;
    fs::create_dir_all(&dir)?;
    cmd.current_dir(&dir)
        .kill_on_drop(true)
        .args(shlex::split(&prefs.jvm).context("Invalid JVM options")?)
        .arg(format!("-Xmx{}M", prefs.memory));
    let meta = &game.meta;
    let cp = env::join_paths(&game.classpath)?
        .into_string()
        .map_err(|_| anyhow::anyhow!("Invalid classpath"))?;
    let assets = root.join("assets");
    let game_assets = if meta["map_to_resources"] == true {
        dir.join("resources")
    } else {
        assets.join("virtual").join(&game.index)
    };
    let uuid = offline_uuid(name);
    let expand = |s: &str| {
        s.replace("${auth_player_name}", name)
            .replace("${auth_uuid}", &uuid)
            .replace("${auth_access_token}", "0")
            .replace("${auth_session}", "0")
            .replace("${user_type}", "legacy")
            .replace("${user_properties}", "{}")
            .replace("${clientid}", "0")
            .replace("${auth_xuid}", "0")
            .replace("${version_name}", id)
            .replace(
                "${version_type}",
                meta["type"].as_str().unwrap_or("release"),
            )
            .replace("${launcher_name}", "FoxyLauncher")
            .replace("${launcher_version}", env!("CARGO_PKG_VERSION"))
            .replace("${assets_index_name}", &game.index)
            .replace("${assets_root}", &assets.to_string_lossy())
            .replace("${game_assets}", &game_assets.to_string_lossy())
            .replace("${game_directory}", &dir.to_string_lossy())
            .replace("${natives_directory}", &game.natives.to_string_lossy())
            .replace(
                "${library_directory}",
                &root.join("libraries").to_string_lossy(),
            )
            .replace("${classpath_separator}", ";")
            .replace("${classpath}", &cp)
    };
    let args = |key: &str| {
        let mut list = Vec::new();
        if let Some(items) = meta["arguments"][key].as_array() {
            for arg in items.iter().filter(|v| allowed(v)) {
                if let Some(s) = arg.as_str().or_else(|| arg["value"].as_str()) {
                    list.push(expand(s))
                } else if let Some(values) = arg["value"].as_array() {
                    list.extend(values.iter().filter_map(Value::as_str).map(expand))
                }
            }
        }
        list
    };
    let jvm = args("jvm");
    if !jvm.iter().any(|v| v == "-cp" || v == "-classpath") {
        cmd.arg(format!("-Djava.library.path={}", game.natives.display()))
            .arg("-cp")
            .arg(&cp);
    }
    cmd.args(jvm);
    cmd.arg(meta["mainClass"].as_str().context("mainClass")?);
    if let Some(legacy) = meta["minecraftArguments"].as_str() {
        cmd.args(legacy.split_whitespace().map(expand));
    }
    cmd.args(args("game"));
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "May download and run the verified Windows Temurin JRE"]
    async fn java_21_probe() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let client = super::download::client()?;
        let exe = super::find(&client, root.path(), 21).await?;
        assert!(super::compatible(&exe, 21).await);
        assert_eq!(exe, super::find(&client, root.path(), 21).await?);
        Ok(())
    }

    #[test]
    fn steve_uuid() {
        assert_eq!(
            super::offline_uuid("Steve"),
            "5627dd98e6be3c21b8a8e92344183641"
        );
    }
}
