use super::{
    download::{self, File},
    install::{allowed, relative, Game},
    java, valid_id,
};
use crate::Preferences;
use anyhow::{ensure, Context, Result};
use reqwest::Client;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub(crate) mod optifine;
const FORGE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const QUILT: &str = "https://meta.quiltmc.org/v3/versions/loader";
const FABRIC: &str = "https://meta.fabricmc.net/v2/versions/loader";
const NEO: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

pub(super) fn id(p: &Preferences) -> String {
    match p.loader.as_str() {
        "fabric" | "quilt" => format!("{}-loader-{}-{}", p.loader, p.build, p.version),
        "forge" => format!("{}-forge-{}", p.version, p.build),
        "optifine" => format!("{}-OptiFine_{}", p.version, p.build),
        "local" => p.build.clone(),
        "neoforge" => format!("neoforge-{}", p.build),
        _ => p.version.clone(),
    }
}

fn neo_matches(game: &str, build: &str) -> bool {
    let game = game.strip_prefix("1.").unwrap_or(game);
    let mut parts = game.split('.').collect::<Vec<_>>();
    let major = parts[0].parse::<u32>().unwrap_or(0);
    if major < 20 {
        return false;
    }
    let count = if major >= 26 { 3 } else { 2 };
    if parts.len() > count {
        return false;
    }
    parts.resize(count, "0");
    build.starts_with(&format!("{}.", parts.join(".")))
}

fn local_id(s: &str) -> bool {
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && s.encode_utf16().count() <= 200
        && s.chars()
            .all(|c| !c.is_control() && !r#"<>:"/\|?*;"#.contains(c))
}
pub(super) fn validate(p: &Preferences) -> Result<()> {
    if p.loader == "local" {
        ensure!(
            local_id(&p.version)
                && local_id(&p.build)
                && p.pack.is_empty()
                && p.instance.is_empty(),
            "Invalid local profile"
        );
        return Ok(());
    }
    ensure!(
        valid_id(&p.version) && valid_id(&id(p)),
        "Invalid game version"
    );
    ensure!(
        match p.loader.as_str() {
            "vanilla" => p.pack.is_empty() && p.build.is_empty(),
            "fabric" | "quilt" | "forge" => valid_id(&p.build),
            "optifine" => valid_id(&p.build) && p.pack.is_empty(),
            "neoforge" => valid_id(&p.build) && neo_matches(&p.version, &p.build),
            _ => false,
        } && (p.pack.is_empty() || valid_id(&p.pack)),
        "Invalid loader profile"
    );
    Ok(())
}

fn newest(builds: &mut [String]) {
    builds.sort_by_cached_key(|s| {
        (
            s.contains('-'),
            std::cmp::Reverse(
                s.split(|c: char| !c.is_ascii_digit())
                    .filter_map(|v| v.parse::<u32>().ok())
                    .collect::<Vec<_>>(),
            ),
        )
    });
}

async fn forge_versions(http: &Client, game: &str) -> Result<Vec<String>> {
    let xml = http
        .get(format!("{FORGE}/maven-metadata.xml"))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let prefix = format!("{game}-");
    let mut builds = xml
        .split("<version>")
        .skip(1)
        .filter_map(|s| s.split_once("</version>")?.0.strip_prefix(&prefix))
        .filter(|s| valid_id(s))
        .map(String::from)
        .collect::<Vec<_>>();
    newest(&mut builds);
    let promos = async {
        http.get("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json")
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await
    }
    .await;
    if let Ok(data) = promos {
        for channel in ["latest", "recommended"] {
            if let Some(v) = data["promos"][format!("{game}-{channel}")].as_str() {
                if let Some(i) = builds
                    .iter()
                    .position(|b| b == v || b.starts_with(&format!("{v}-")))
                {
                    let chosen = builds.remove(i);
                    builds.insert(0, chosen);
                }
            }
        }
    }
    Ok(builds)
}

async fn available(game: &str, loader: &str) -> Result<Vec<String>> {
    ensure!(valid_id(game), "Invalid game version");
    let http = download::client()?;
    let mut builds = Vec::new();
    match loader {
        "forge" => return forge_versions(&http, game).await,
        "optifine" => return optifine::versions(game).await,
        "fabric" | "quilt" => {
            let api = if loader == "fabric" { FABRIC } else { QUILT };
            let mut rows = http
                .get(format!("{api}/{game}"))
                .send()
                .await?
                .error_for_status()?
                .json::<Vec<Value>>()
                .await?;
            rows.sort_by_key(|v| v["loader"]["stable"] != true);
            for row in rows {
                if let Some(v) = row["loader"]["version"].as_str().filter(|v| valid_id(v)) {
                    builds.push(v.to_owned());
                }
            }
            if loader == "quilt" {
                newest(&mut builds);
            }
        }
        "neoforge" => {
            let url =
                "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
            let data = http
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?;
            for v in data["versions"]
                .as_array()
                .context("NeoForge versions")?
                .iter()
                .rev()
                .filter_map(Value::as_str)
            {
                if valid_id(v) && neo_matches(game, v) {
                    builds.push(v.to_owned());
                }
            }
            builds.sort_by_key(|v| v.contains('-'));
        }
        _ => anyhow::bail!("Unsupported loader"),
    }
    Ok(builds)
}

#[tauri::command]
pub(crate) async fn list_loaders(
    game_version: String,
    loader: String,
) -> crate::Result<Vec<String>> {
    available(&game_version, &loader)
        .await
        .map_err(|e| format!("{e:#}"))
}

pub(super) async fn checksum(http: &Client, url: &str) -> Result<String> {
    let text = http
        .get(format!("{url}.sha1"))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let hash = text.split_whitespace().next().context("Empty SHA-1")?;
    ensure!(
        hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid SHA-1"
    );
    Ok(hash.to_ascii_lowercase())
}

async fn installer(http: &Client, root: &Path, p: &Preferences, exe: &Path) -> Result<()> {
    let build = &p.build;
    let profiles = root.join("launcher_profiles.json");
    if !profiles.exists() {
        fs::write(profiles, br#"{"profiles":{}}"#)?;
    }
    let base = root.join("versions").join(&p.version);
    let vanilla = base.join(format!("{}.jar", p.version));
    if !vanilla.exists() {
        fs::copy(base.join("client.jar"), vanilla)?;
    }
    if p.loader == "optifine" {
        return optifine::install(http, root, p, exe, None).await;
    }
    let (repo, file) = if p.loader == "forge" {
        let v = format!("{}-{build}", p.version);
        (format!("{FORGE}/{v}"), format!("forge-{v}-installer.jar"))
    } else {
        (
            format!("{NEO}/{build}"),
            format!("neoforge-{build}-installer.jar"),
        )
    };
    let url = format!("{repo}/{file}");
    let installer = root.join("installers").join(file);
    download::fetch(http, &url, &checksum(http, &url).await?, &installer).await?;
    let out = super::crash::installer_output(
        java::command(exe)
            .current_dir(root)
            .args(["-Djava.awt.headless=true", "-jar"])
            .arg(&installer)
            .arg("--installClient")
            .arg(root),
    )
    .await?;
    if !out.status.success() {
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        anyhow::bail!(
            "{} {}: {}",
            p.loader,
            out.status,
            log.lines().rev().take(12).collect::<Vec<_>>().join("\n")
        )
    }
    // Older Forge installers use a different ID. Preserve the generated profile.
    if p.loader == "forge" && !profile_path(root, &id(p)).exists() {
        let mut jar = zip::ZipArchive::new(fs::File::open(&installer)?)?;
        let meta: Value = serde_json::from_reader(jar.by_name("install_profile.json")?)?;
        let original = meta["version"]
            .as_str()
            .or_else(|| meta["versionInfo"]["id"].as_str())
            .filter(|v| valid_id(v))
            .context("Forge profile ID")?;
        let mut profile: Value = serde_json::from_slice(&fs::read(profile_path(root, original))?)?;
        profile["id"] = json!(id(p));
        let path = profile_path(root, &id(p));
        fs::create_dir_all(path.parent().context("profile directory")?)?;
        fs::write(path, serde_json::to_vec_pretty(&profile)?)?;
    }
    Ok(())
}

fn coordinate(name: &str) -> Result<(String, String)> {
    let mut parts = name.split(':');
    let group = parts.next().context("group")?;
    let artifact = parts.next().context("artifact")?;
    let version = parts.next().context("version")?;
    let suffix = parts.next().map(|s| format!("-{s}")).unwrap_or_default();
    let path = format!(
        "{}/{artifact}/{version}/{artifact}-{version}{suffix}.jar",
        group.replace('.', "/")
    );
    relative(&path)?;
    Ok((format!("{group}:{artifact}:{suffix}"), path))
}

fn merge(game: &mut Game, profile: &Value) -> Result<()> {
    ensure!(
        profile["inheritsFrom"] == game.meta["id"],
        "Wrong parent version"
    );
    if profile["mainClass"].is_string() {
        game.meta["mainClass"] = profile["mainClass"].clone();
    }
    if profile["minecraftArguments"].is_string() {
        game.meta["minecraftArguments"] = profile["minecraftArguments"].clone();
        game.meta["arguments"]["game"] = json!([]);
    }
    game.meta["id"] = profile["id"].clone();
    for key in ["jvm", "game"] {
        let mut args = game.meta["arguments"][key]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(extra) = profile["arguments"][key].as_array() {
            args.extend_from_slice(extra);
        }
        game.meta["arguments"][key] = Value::Array(args);
    }
    let mut keys = HashSet::new();
    let mut libs = Vec::new();
    for source in [profile, &game.meta] {
        for lib in source["libraries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|l| allowed(l))
        {
            let (key, _) = coordinate(lib["name"].as_str().context("Library name")?)?;
            if keys.insert(key) {
                libs.push(lib.clone());
            }
        }
    }
    game.meta["libraries"] = Value::Array(libs);
    Ok(())
}

pub(super) fn profile_path(root: &Path, id: &str) -> PathBuf {
    root.join("versions").join(id).join(format!("{id}.json"))
}

fn chain(root: &Path, id: &str) -> Result<(String, Vec<Value>, &'static str)> {
    let mut key = id.to_owned();
    let mut parents = Vec::new();
    let mut kind = "custom";
    let mut visited = HashSet::new();
    loop {
        ensure!(
            local_id(&key) && visited.insert(key.clone()) && visited.len() <= 32,
            "Invalid profile inheritance"
        );
        let path = profile_path(root, &key);
        if !path.exists() && !parents.is_empty() {
            break;
        }
        ensure!(
            fs::metadata(&path)?.len() <= 16 * 1024 * 1024,
            "Oversized profile"
        );
        let data: Value = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(data["id"] == key, "Profile ID mismatch");
        if parents.is_empty() {
            kind = detect(id, &data);
        }
        let Some(parent) = data["inheritsFrom"].as_str() else {
            break;
        };
        key = parent.to_owned();
        parents.push(data);
    }
    parents.reverse();
    Ok((key, parents, kind))
}

fn detect(id: &str, meta: &Value) -> &'static str {
    let text = format!("{} {}", id, meta["mainClass"].as_str().unwrap_or_default()).to_lowercase();
    for name in [
        "optifine", "neoforge", "quilt", "fabric", "labymod", "forge",
    ] {
        if text.contains(name) {
            return name;
        }
    }
    if text.contains("modlauncher")
        || text.contains("bootstraplauncher")
        || text.contains("cpw.mods.fml")
    {
        return "forge";
    }
    if meta["inheritsFrom"].is_null() && meta["mainClass"] == "net.minecraft.client.main.Main" {
        "vanilla"
    } else {
        "custom"
    }
}

fn scan(root: &Path) -> Result<Vec<(String, String, String)>> {
    let mut items = vec![];
    if !root.join("versions").is_dir() {
        return Ok(items);
    }
    for entry in fs::read_dir(root.join("versions"))?.flatten() {
        let Some(id) = entry
            .file_name()
            .to_str()
            .filter(|n| local_id(n))
            .map(String::from)
        else {
            continue;
        };
        let Ok((base, _, kind)) = chain(root, &id) else {
            continue;
        };
        items.push((id, base, kind.into()));
    }
    items.sort();
    Ok(items)
}

#[tauri::command]
pub(crate) async fn local_profiles(
    store: tauri::State<'_, crate::Store>,
) -> crate::Result<Vec<(String, String, String)>> {
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || scan(&root))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

pub(super) async fn apply(
    http: &Client,
    root: &Path,
    p: &Preferences,
    exe: &Path,
    game: &mut Game,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<()> {
    validate(p)?;
    let name = id(p);
    let dir = root.join("versions").join(&name);
    let path = dir.join(format!("{name}.json"));
    let api = match p.loader.as_str() {
        "fabric" => Some(FABRIC),
        "quilt" => Some(QUILT),
        _ => None,
    };
    let parent = root.join("versions").join(&p.version);
    let mut client = game
        .classpath
        .last()
        .cloned()
        .unwrap_or_else(|| parent.join("client.jar"));
    if p.loader != "local" && !path.is_file() {
        if let Some(api) = api {
            let profile: Value = http
                .get(format!("{api}/{}/{}/profile/json", p.version, p.build))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            ensure!(
                profile["id"] == name && profile["inheritsFrom"] == p.version,
                "Unexpected loader profile"
            );
            fs::create_dir_all(&dir)?;
            crate::atomic_file(&dir, &path, &serde_json::to_vec_pretty(&profile)?)
                .map_err(anyhow::Error::msg)?;
        } else {
            installer(http, root, p, exe).await?;
        }
    }
    let (base, profiles, _) = chain(root, &name)?;
    ensure!(base == p.version, "Unexpected parent profile");
    if api.is_none() && !profiles.is_empty() {
        let vanilla = parent.join(format!("{}.jar", p.version));
        if !vanilla.exists() {
            fs::copy(&client, &vanilla)?;
        }
        client = vanilla;
    }
    for profile in profiles {
        if let Some(jar) = profile["jar"].as_str().filter(|s| valid_id(s)) {
            let path = profile_path(root, jar).with_extension("jar");
            if path.is_file() {
                client = path;
            }
        }
        merge(game, &profile)?;
    }
    let mut files = Vec::new();
    let mut cp = Vec::<PathBuf>::new();
    for lib in game.meta["libraries"].as_array().context("libraries")? {
        let art = &lib["downloads"]["artifact"];
        if art.is_null() {
            if lib["natives"].is_object() {
                continue;
            }
            let (_, maven) = coordinate(lib["name"].as_str().context("Library name")?)?;
            let dest = root.join("libraries").join(&maven);
            if !dest.is_file() || lib["sha1"].is_string() {
                let repo = lib["url"].as_str().unwrap_or(match p.loader.as_str() {
                    "quilt" => "https://maven.quiltmc.org/repository/release",
                    "fabric" => "https://maven.fabricmc.net",
                    _ => "https://libraries.minecraft.net",
                });
                let url = format!("{}/{maven}", repo.trim_end_matches('/'));
                let sha1 = match lib["sha1"].as_str() {
                    Some(s) => s.to_owned(),
                    None => checksum(http, &url).await?,
                };
                files.push((
                    File {
                        url,
                        sha1,
                        path: maven,
                        size: 0,
                    },
                    dest.clone(),
                ));
            }
            if !cp.contains(&dest) {
                cp.push(dest);
            }
            continue;
        }
        let dest = root
            .join("libraries")
            .join(relative(art["path"].as_str().context("Artifact path")?)?);
        if dest.to_string_lossy().contains("natives-windows-arm64")
            || dest.to_string_lossy().contains("natives-windows-x86.")
        {
            continue;
        }
        if !game.classpath.contains(&dest) {
            if art["url"].as_str().is_none_or(str::is_empty) {
                ensure!(
                    dest.is_file(),
                    "Missing installer output {}",
                    dest.display()
                );
            } else {
                files.push((serde_json::from_value::<File>(art.clone())?, dest.clone()));
            }
        }
        if !cp.contains(&dest) {
            cp.push(dest);
        }
    }
    download::batch(progress, http, files).await?;
    cp.push(client);
    game.classpath = cp;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Game {
        Game {
            meta: json!({"id":"1.21.1","libraries":[{"name":"a:b:1"},{"name":"a:b:1:natives-windows"}],"arguments":{"jvm":["-cp","${classpath}"],"game":["--demo"]}}),
            classpath: vec![],
            natives: PathBuf::new(),
            index: "17".into(),
        }
    }
    #[test]
    fn local_scan() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for (key, parent, main) in [
            ("Quilt+1", "1.21.1", "KnotClient"),
            ("other", "Quilt+1", "net.labymod.launch"),
            ("loop", "loop", "Bad"),
            ("invalid", "../other", "Bad"),
            ("modded", "1.21.1", "cpw.mods.modlauncher.Launcher"),
        ] {
            let path = profile_path(root, key);
            fs::create_dir_all(path.parent().context("version")?)?;
            fs::write(
                path,
                json!({"id":key,"inheritsFrom":parent,"mainClass":main}).to_string(),
            )?;
        }
        let items = scan(root)?;
        assert_eq!(items.len(), 3);
        assert!(local_id("Моя сборка [1.21.1]"));
        assert!(!local_id("..") && !local_id("x:y") && !local_id("a\\b"));
        assert_eq!(items[0].2, "quilt");
        assert_eq!(items[1].2, "forge");
        assert_eq!(
            items[2],
            ("other".into(), "1.21.1".into(), "labymod".into())
        );
        Ok(())
    }
    #[test]
    fn inherited_profile() -> Result<()> {
        let mut game = base();
        merge(
            &mut game,
            &json!({"inheritsFrom":"1.21.1","id":"custom","mainClass":"Main","libraries":[{"name":"a:b:2"}],"arguments":{"jvm":["-Dcustom"],"game":["--extra"]}}),
        )?;
        assert_eq!(
            game.meta["libraries"],
            json!([{"name":"a:b:2"},{"name":"a:b:1:natives-windows"}])
        );
        assert_eq!(
            game.meta["arguments"]["jvm"],
            json!(["-cp", "${classpath}", "-Dcustom"])
        );
        assert_eq!(game.meta["arguments"]["game"], json!(["--demo", "--extra"]));
        assert_eq!(game.meta["mainClass"], "Main");
        assert!(neo_matches("1.21.1", "21.1.172"));
        assert!(!neo_matches("1.21", "21.1.172"));
        assert!(neo_matches("26.1.2", "26.1.2.130"));
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Installs Quilt, OptiFine, Forge, Fabric and NeoForge in a temporary directory"]
    async fn loader_install() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let http = download::client()?;
        let exe = java::find(
            &http,
            &crate::minecraft_dir(Path::new(&std::env::var("APPDATA")?))?,
            21,
        )
        .await?;
        let entry = super::super::install::versions(root, false)
            .await?
            .into_iter()
            .find(|v| v["id"] == "1.21.1")
            .context("Minecraft")?;
        let dir = root.join("versions/1.21.1");
        let path = dir.join("1.21.1.json");
        let version: File = serde_json::from_value(entry)?;
        download::fetch(&http, &version.url, &version.sha1, &path).await?;
        let meta: Value = serde_json::from_slice(&fs::read(path)?)?;
        let client: File = serde_json::from_value(meta["downloads"]["client"].clone())?;
        download::fetch(&http, &client.url, &client.sha1, &dir.join("client.jar")).await?;
        let cases = [
            ("quilt", "0.27.1"),
            ("optifine", "HD_U_J1"),
            ("forge", "52.0.16"),
            ("fabric", "0.16.14"),
            ("neoforge", "21.1.172"),
        ];
        for (loader, build) in cases {
            if std::env::var("TEST_LOADER").is_ok_and(|v| v != loader) {
                continue;
            }
            let p = Preferences {
                loader: loader.into(),
                build: build.into(),
                ..Default::default()
            };
            assert!(available(&p.version, loader).await?.contains(&p.build));
            let mut g = base();
            g.meta = meta.clone();
            apply(&http, root, &p, &exe, &mut g, |_| Ok(())).await?;
            assert!(g.classpath.iter().all(|path| path.is_file()));
            let cmd = java::launch(&exe, &g, root, &p)?;
            assert!(!cmd
                .as_std()
                .get_args()
                .any(|a| a.to_string_lossy().contains("${")));
            println!("{loader} {}", g.meta["mainClass"]);
        }
        Ok(())
    }
}
