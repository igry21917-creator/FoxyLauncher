use super::{
    library::{check, extract, options},
    *,
};
use crate::game::{
    download,
    mods::{self, safe_path},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha512};
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Write},
};
use zip::ZipWriter;

const CONTENT: [&str; 3] = ["mods", "shaderpacks", "resourcepacks"];
#[derive(Serialize, Deserialize)]
struct Pack {
    format: u8,
    files: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
struct Item {
    path: String,
    sha512: String,
    embedded: bool,
}

fn content_path(path: &str) -> Result<(&str, &str)> {
    safe_path(path)?;
    let (dir, name) = path.split_once('/').context("Content path")?;
    ensure!(
        !name.contains(['/', '\\'])
            && match dir {
                "mods" => name.ends_with(".jar") || name.ends_with(".jar.disabled"),
                "resourcepacks" | "shaderpacks" => name.to_ascii_lowercase().ends_with(".zip"),
                _ => false,
            },
        "Invalid content file: {path}"
    );
    Ok((dir, name))
}

fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha512::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn inventory(base: &Path) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for dir in CONTENT {
        let folder = base.join(dir);
        check(&folder)?;
        if !folder.is_dir() {
            continue;
        }
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = format!("{dir}/{}", entry.file_name().to_string_lossy());
            if content_path(&path).is_err() {
                continue;
            }
            check(&entry.path())?;
            if entry.path().is_file() {
                items.push(Item {
                    path,
                    sha512: digest(&entry.path())?,
                    embedded: false,
                });
            }
        }
    }
    Ok(items)
}

// Resolve exact bytes instead of choosing the latest release. No URLs from archives.
async fn resolve(items: &[Item]) -> Result<BTreeMap<String, (String, String)>> {
    let client = download::client()?;
    let mut result = BTreeMap::new();
    let hashes = items
        .iter()
        .filter(|i| !i.embedded)
        .map(|i| i.sha512.as_str())
        .collect::<Vec<_>>();
    for chunk in hashes.chunks(100) {
        let response = client
            .post("https://api.modrinth.com/v2/version_files")
            .json(&json!({"algorithm":"sha512","hashes":chunk}))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        for hash in chunk {
            let row = &response[*hash];
            let Some(project) = row["project_id"].as_str().filter(|id| game::valid_id(id)) else {
                continue;
            };
            let Some(files) = row["files"].as_array() else {
                continue;
            };
            if let Some(url) = files
                .iter()
                .find(|f| f["hashes"]["sha512"] == *hash)
                .and_then(|f| f["url"].as_str())
                .filter(|s| s.starts_with("https://cdn.modrinth.com/"))
            {
                result.insert(hash.to_string(), (project.into(), url.into()));
            }
        }
    }
    Ok(result)
}

fn package(base: &Path, spec: &Instance, items: Vec<Item>, path: &Path) -> Result<()> {
    let parent = path.parent().context("Export folder")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    zip.start_file("instance.json", options())?;
    zip.write_all(&serde_json::to_vec_pretty(spec)?)?;
    let index = Pack {
        format: 1,
        files: items,
    };
    zip.start_file("foxpack.json", options())?;
    zip.write_all(&serde_json::to_vec_pretty(&index)?)?;
    for item in index.files.iter().filter(|i| i.embedded) {
        let file = crate::archive::destination(base, &item.path)?;
        check(&file)?;
        zip.start_file(&item.path, options())?;
        io::copy(&mut fs::File::open(file)?, &mut zip)?;
    }
    // Do not share mod configurations automatically: they can contain private data.
    zip.finish()?.sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub(super) async fn export(root: &Path, spec: Instance) -> Result<()> {
    let base = game_dir(root, &spec.id)?;
    check(&base)?;
    let filename = spec
        .name
        .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let path = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .add_filter("FoxyLauncher", &["foxpack", "zip"])
            .set_file_name(format!("{filename}.foxpack"))
            .save_file()
    })
    .await?
    .context("cancelled")?;
    ensure!(
        path.extension()
            .is_some_and(|s| s == "foxpack" || s == "zip")
            && !path.starts_with(&base),
        "Choose a .foxpack or .zip outside this instance"
    );
    let folder = base.clone();
    let mut items = tokio::task::spawn_blocking(move || inventory(&folder)).await??;
    let resolved = resolve(&items).await?;
    for item in &mut items {
        item.embedded = !resolved.contains_key(&item.sha512);
    }
    tokio::task::spawn_blocking(move || package(&base, &spec, items, &path)).await?
}

fn unpack(path: &Path, base: &Path) -> Result<(Instance, Vec<Item>)> {
    extract(
        path,
        base,
        |s| {
            crate::archive::pack_file(s).is_ok()
                && (matches!(s, "instance.json" | "foxpack.json" | "config")
                    || s.starts_with("config/")
                    || content_path(s).is_ok())
        },
        8 * 1024 * 1024 * 1024,
    )?;
    let read = |name: &str| -> Result<Vec<u8>> {
        let file = base.join(name);
        ensure!(
            file.metadata()?.len() <= 8 * 1024 * 1024,
            "Oversized metadata"
        );
        Ok(fs::read(file)?)
    };
    let mut spec: Instance = serde_json::from_slice(&read("instance.json")?)?;
    spec.id = Uuid::new_v4().to_string();
    ensure!(
        !spec.name.trim().is_empty()
            && spec.name.chars().count() <= 48
            && matches!(spec.icon.as_str(), "box" | "trees" | "flame" | "paw-print")
            && spec.loader != "local",
        "Invalid instance"
    );
    let mut p = Preferences::default();
    spec.apply(&mut p);
    game::validate_settings(&p).map_err(anyhow::Error::msg)?;
    let index: Pack = serde_json::from_slice(&read("foxpack.json")?)?;
    ensure!(
        index.format == 1 && index.files.len() <= 10000,
        "Unsupported Foxpack"
    );
    let mut seen = HashSet::new();
    for item in &index.files {
        content_path(&item.path)?;
        crate::archive::pack_file(&item.path)?;
        ensure!(
            seen.insert(item.path.to_lowercase())
                && item.sha512.len() == 128
                && item.sha512.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid file index"
        );
        let file = crate::archive::destination(base, &item.path)?;
        if item.embedded {
            ensure!(
                digest(&file)? == item.sha512,
                "Invalid checksum: {}",
                item.path
            );
        } else {
            ensure!(!file.exists(), "Unexpected file: {}", item.path);
        }
    }
    for dir in CONTENT.into_iter().chain(["saves", "config"]) {
        fs::create_dir_all(base.join(dir))?;
    }
    for dir in CONTENT {
        for entry in fs::read_dir(base.join(dir))? {
            let name = format!("{dir}/{}", entry?.file_name().to_string_lossy());
            ensure!(seen.contains(&name.to_lowercase()), "Unlisted file: {name}");
        }
    }
    fs::remove_file(base.join("foxpack.json"))?;
    write(base, "instance.json", &spec)?;
    Ok((spec, index.files))
}

async fn populate(base: &Path, items: &[Item], progress: impl Fn(u8) -> Result<()>) -> Result<()> {
    let resolved = resolve(items).await?;
    let mut files = vec![];
    let mut maps: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for item in items.iter().filter(|i| !i.embedded) {
        let (dir, name) = content_path(&item.path)?;
        let (project, url) = resolved
            .get(&item.sha512)
            .with_context(|| format!("Unavailable on Modrinth: {}", item.path))?;
        maps.entry(dir).or_default().insert(name, project);
        files.push((
            download::File {
                url: url.clone(),
                sha1: item.sha512.clone(),
                size: 0,
                path: item.path.clone(),
            },
            crate::archive::destination(base, &item.path)?,
        ));
    }
    download::batch(progress, &download::client()?, files).await?;
    let folder = base.to_owned();
    tokio::task::spawn_blocking(move || crate::archive::check_content(&folder)).await??;
    for (dir, map) in maps {
        write(&base.join(dir), ".foxy.json", &map)?;
    }
    Ok(())
}

enum PackSource {
    Foxy(Vec<Item>),
    Modrinth(Value),
}

fn read_pack(path: &Path, base: &Path, memory: u32) -> Result<(Instance, PackSource)> {
    let archive = zip::ZipArchive::new(fs::File::open(path)?)?;
    let modrinth = archive.index_for_name("modrinth.index.json").is_some();
    drop(archive);
    if !modrinth {
        let (spec, items) = unpack(path, base)?;
        return Ok((spec, PackSource::Foxy(items)));
    }
    let index = mods::unpack(path, base)?;
    let deps = index["dependencies"]
        .as_object()
        .context("Missing dependencies")?;
    let mut spec = Instance {
        id: Uuid::new_v4().to_string(),
        name: index["name"]
            .as_str()
            .context("Missing name")?
            .trim()
            .chars()
            .take(48)
            .collect::<String>()
            .trim_end()
            .to_owned(),
        icon: "box".into(),
        game_version: index["dependencies"]["minecraft"]
            .as_str()
            .context("Missing Minecraft version")?
            .into(),
        loader: "vanilla".into(),
        loader_version: String::new(),
        memory,
    };
    ensure!(!spec.name.is_empty(), "Empty pack name");
    for (key, version) in deps {
        let loader = match key.as_str() {
            "minecraft" => continue,
            "fabric-loader" => "fabric",
            "quilt-loader" => "quilt",
            "forge" | "neoforge" => key,
            _ => anyhow::bail!("Unsupported dependency: {key}"),
        };
        ensure!(spec.loader == "vanilla", "Multiple mod loaders");
        spec.loader = loader.into();
        spec.loader_version = version.as_str().context("Invalid loader version")?.into();
    }
    let mut prefs = Preferences::default();
    spec.apply(&mut prefs);
    game::validate_settings(&prefs).map_err(anyhow::Error::msg)?;
    for dir in CONTENT.into_iter().chain(["saves", "config"]) {
        fs::create_dir_all(base.join(dir))?;
    }
    Ok((spec, PackSource::Modrinth(index)))
}

pub(super) async fn import(app: &AppHandle, store: &Store) -> Result<()> {
    let path = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("FoxyLauncher / Modrinth", &["foxpack", "zip", "mrpack"])
            .pick_file()
    })
    .await?
    .context("cancelled")?;
    import_path(app, store, path).await
}

pub(crate) async fn import_path(app: &AppHandle, store: &Store, path: PathBuf) -> Result<()> {
    import_confirmed(app, store, path, None).await
}

pub(crate) async fn import_confirmed(
    app: &AppHandle,
    store: &Store,
    path: PathBuf,
    expected: Option<String>,
) -> Result<()> {
    let parent = store.minecraft.join("instances");
    check(&parent)?;
    fs::create_dir_all(&parent)?;
    let tmp = tempfile::tempdir_in(&parent)?;
    let base = tmp.path().join("content");
    fs::create_dir(&base)?;
    let folder = base.clone();
    let mut prefs = store
        .lock()
        .map_err(anyhow::Error::msg)?
        .profile
        .prefs
        .clone();
    let memory = prefs.base_memory;
    let (spec, source) =
        tokio::task::spawn_blocking(move || read_pack(&path, &folder, memory)).await??;
    if let Some(name) = expected {
        ensure!(spec.name == name, "Pack name changed");
    }
    spec.apply(&mut prefs);
    if spec.loader != "vanilla" {
        let builds = game::loaders::list_loaders(spec.game_version.clone(), spec.loader.clone())
            .await
            .map_err(anyhow::Error::msg)?;
        ensure!(
            builds.contains(&spec.loader_version),
            "Unknown loader build"
        );
    }
    game::publish(app, "downloading", 0, &spec.game_version)?;
    let result = async {
        let progress = |n| game::publish(app, "downloading", n, &spec.game_version);
        match source {
            PackSource::Foxy(items) => populate(&base, &items, progress).await?,
            PackSource::Modrinth(index) => {
                mods::populate_pack(&download::client()?, &index, &base, progress).await?;
                write(&base, "instance.json", &spec)?;
            }
        }
        let dest = parent.join(&spec.id);
        fs::rename(&base, &dest)?;
        let installed = game::run(app, store, &prefs, false, None)
            .await
            .and_then(|_| select(store, &spec));
        if installed.is_err() {
            fs::rename(dest, base)?;
        }
        installed
    }
    .await;
    if let Err(e) = &result {
        let _ = game::publish(app, "error", 0, &spec.game_version);
        let _ = app.emit("game:log", format!("{e:#}"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Instance {
        Instance {
            id: Uuid::new_v4().to_string(),
            name: "Forest".into(),
            icon: "trees".into(),
            game_version: "1.21.1".into(),
            loader: "fabric".into(),
            loader_version: "0.16.14".into(),
            memory: 4096,
        }
    }
    #[tokio::test]
    async fn local_mrpack() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("sample.MRPACK");
        let mut zip = ZipWriter::new(fs::File::create(&path)?);
        zip.start_file("modrinth.index.json", options())?;
        serde_json::to_writer(
            &mut zip,
            &json!({
                "formatVersion": 1, "game": "minecraft", "name": "Forest",
                "dependencies": {"minecraft":"1.21.1", "fabric-loader":"0.16.14"},
                "files": [{"path":"mods/server.jar","env":{"client":"unsupported"}}]
            }),
        )?;
        zip.start_file("overrides/config/test.txt", options())?;
        zip.write_all(b"default")?;
        zip.start_file("client-overrides/config/test.txt", options())?;
        zip.write_all(b"client")?;
        zip.finish()?;
        let base = tmp.path().join("content");
        let (spec, source) = read_pack(&path, &base, 4096)?;
        assert_eq!(spec.name, "Forest");
        assert_eq!(spec.game_version, "1.21.1");
        assert_eq!(spec.loader, "fabric");
        assert_eq!(spec.loader_version, "0.16.14");
        assert_eq!(spec.memory, 4096);
        let PackSource::Modrinth(index) = source else {
            anyhow::bail!("Expected Modrinth pack");
        };
        mods::populate_pack(&download::client()?, &index, &base, |_| Ok(())).await?;
        assert_eq!(fs::read(base.join("config/test.txt"))?, b"client");
        assert!(!base.join("mods/server.jar").exists());
        Ok(())
    }

    #[test]
    fn hub_pack_names_and_invalid_manifests() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.mrpack");
        let mut zip = ZipWriter::new(fs::File::create(&path)?);
        zip.start_file("modrinth.index.json", options())?;
        serde_json::to_writer(
            &mut zip,
            &json!({
                "formatVersion": 1, "game":"minecraft", "files":[],
                "name":format!("  {} хвост", "я".repeat(47)), "dependencies":{"minecraft":"1.21.1"}
            }),
        )?;
        zip.finish()?;
        let (spec, _) = read_pack(&path, &tmp.path().join("out"), 2048)?;
        assert_eq!(spec.name, "я".repeat(47));
        for (i, index) in [json!({"format":1,"files":[]}), json!({"files":[]})]
            .iter()
            .enumerate()
        {
            let path = tmp.path().join("bad.foxpack");
            let mut zip = ZipWriter::new(fs::File::create(&path)?);
            zip.start_file("foxpack.json", options())?;
            serde_json::to_writer(&mut zip, index)?;
            if i == 1 {
                zip.start_file("instance.json", options())?;
                serde_json::to_writer(&mut zip, &sample())?;
            }
            zip.finish()?;
            assert!(unpack(&path, &tmp.path().join(i.to_string())).is_err());
        }
        Ok(())
    }

    #[test]
    fn rejects_executable_in_packs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.foxpack");
        let mut zip = ZipWriter::new(fs::File::create(&path)?);
        zip.start_file("config/tool.ExE", options())?;
        zip.finish()?;
        let dest = tmp.path().join("out");
        let error = unpack(&path, &dest).err().context("Executable accepted")?;
        assert!(error.to_string().contains("config/tool.ExE"));
        assert!(!dest.join("config/tool.ExE").exists());

        let path = tmp.path().join("test.mrpack");
        let mut zip = ZipWriter::new(fs::File::create(&path)?);
        zip.start_file("modrinth.index.json", options())?;
        zip.write_all(br#"{"formatVersion":1,"game":"minecraft","files":[]}"#)?;
        zip.start_file("overrides/config/tool.exe", options())?;
        zip.finish()?;
        assert!(mods::unpack(&path, &dest).is_err());
        assert!(!dest.join("config/tool.exe").exists());
        Ok(())
    }

    #[test]
    fn local_pack() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("source");
        let spec = sample();
        for name in [
            "config/test/a.cfg",
            "mods/local.jar.disabled",
            "shaderpacks/a.zip",
            "resourcepacks/test.zip",
            "saves/test",
            "screenshots/a.png",
            "assets/test",
            "libraries/lib.jar",
        ] {
            let path = src.join(name);
            fs::create_dir_all(path.parent().context("dir")?)?;
            fs::write(path, b"file")?;
        }
        let mut items = inventory(&src)?;
        assert_eq!(items.len(), 3);
        for item in &mut items {
            item.embedded = true;
        }
        let path = tmp.path().join("sample.foxpack");
        package(&src, &spec, items, &path)?;
        let dest = tmp.path().join("copy");
        let (new, mut items) = unpack(&path, &dest)?;
        assert_ne!(spec.id, new.id);
        assert_eq!(new.loader_version, spec.loader_version);
        for name in [
            "mods/local.jar.disabled",
            "shaderpacks/a.zip",
            "resourcepacks/test.zip",
        ] {
            assert_eq!(fs::read(dest.join(name))?, b"file");
        }
        for name in [
            "config/test/a.cfg",
            "assets",
            "screenshots",
            "saves/test",
            "libraries",
        ] {
            assert!(!dest.join(name).exists());
        }
        items[0].sha512 = "0".repeat(128);
        let corrupt = tmp.path().join("bad.zip");
        package(&src, &spec, items, &corrupt)?;
        assert!(unpack(&corrupt, &tmp.path().join("bad")).is_err());
        Ok(())
    }
    #[tokio::test]
    #[ignore = "Round-trip with a real Modrinth file in a temporary directory"]
    async fn share_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("src");
        let client = download::client()?;
        let versions=client.get("https://api.modrinth.com/v2/project/sodium/version?game_versions=%5B%221.21.1%22%5D&loaders=%5B%22fabric%22%5D").send().await?.error_for_status()?.json::<Value>().await?;
        let artifact = &versions[0]["files"][0];
        let jar = "mods/test.jar.disabled";
        download::fetch(
            &client,
            artifact["url"].as_str().context("URL")?,
            artifact["hashes"]["sha512"].as_str().context("hash")?,
            &src.join(jar),
        )
        .await?;
        let items = inventory(&src)?;
        let known = resolve(&items).await?;
        assert!(known.contains_key(&items[0].sha512));
        let pack = tmp.path().join("test.foxpack");
        package(&src, &sample(), items, &pack)?;
        assert!(pack.metadata()?.len() < 4096);
        let dest = tmp.path().join("dest");
        let (_, items) = unpack(&pack, &dest)?;
        populate(&dest, &items, |_| Ok(())).await?;
        assert_eq!(digest(&src.join(jar))?, digest(&dest.join(jar))?);
        assert!(dest.join("mods/.foxy.json").exists());
        Ok(())
    }
}
