mod sources;

use super::{change, check, filename, materials};
use crate::{game::mods::litematica::needs_litematica, Store};
use anyhow::{ensure, Context, Result};
use reqwest::Client;
use serde::Serialize;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    sync::Mutex,
    time::Duration,
};
use tauri::State;
use zip::ZipArchive;

pub(crate) const MAX_FILE: u64 = 32 * 1024 * 1024;

#[derive(Clone, Serialize)]
pub(crate) struct Build {
    title: String,
    author: String,
    preview: String,
    url: String,
    filename: String,
    files: Vec<String>,
    #[serde(skip)]
    hash: String,
}

#[derive(Serialize)]
pub(crate) struct Page {
    hits: Vec<Build>,
    has_more: bool,
}

#[derive(Serialize)]
pub(crate) struct Installation {
    needs_litematica: bool,
}

// IPC may only install a recently verified result, with its original name and digest.
#[derive(Default)]
pub(crate) struct Catalog(Mutex<VecDeque<Build>>);

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("FoxyLauncher/0.1 (schematics catalog)")
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?)
}

async fn download(http: &Client, build: &Build) -> Result<Vec<u8>> {
    let mut response = http.get(&build.url).send().await?.error_for_status()?;
    ensure!(
        response.status().is_success() && response.content_length().unwrap_or_default() <= MAX_FILE,
        "Invalid download"
    );
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            data.len() + chunk.len() <= MAX_FILE as usize,
            "Schematic is too large"
        );
        data.extend_from_slice(&chunk);
    }
    let digest = if build.hash.len() == 64 {
        format!("{:x}", Sha256::digest(&data))
    } else {
        format!("{:x}", Sha512::digest(&data))
    };
    ensure!(digest == build.hash, "Schematic checksum mismatch");
    Ok(data)
}

fn nbt(data: &[u8]) -> Result<()> {
    let mut decoded = Vec::new();
    let data = if data.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(data)
            .take(4 * MAX_FILE + 1)
            .read_to_end(&mut decoded)?;
        ensure!(decoded.len() as u64 <= 4 * MAX_FILE, "NBT too large");
        decoded.as_slice()
    } else {
        data
    };
    ensure!(data.first() == Some(&10), "Invalid NBT header");
    fastnbt::from_bytes::<serde::de::IgnoredAny>(data)?;
    Ok(())
}

// Flatten only supported regular files. Never pass an archive path to the filesystem.
fn unpack(data: &[u8], mut emit: impl FnMut(&str, &[u8]) -> Result<()>) -> Result<Vec<String>> {
    let mut archive = ZipArchive::new(Cursor::new(data))?;
    ensure!(archive.len() <= 1024, "Too many ZIP entries");
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let raw = crate::archive::entry_name(&entry)?;
        if !entry.is_file() {
            continue;
        }
        let name = raw.rsplit('/').next().context("Missing name")?;
        if filename(name).is_err() {
            continue;
        }
        let (stem, ext) = name.rsplit_once('.').context("Missing extension")?;
        let mut output = name.to_owned();
        let mut index = 1;
        while !seen.insert(output.to_lowercase()) {
            index += 1;
            output = format!("{stem}-{index}.{ext}");
        }
        let mut bytes = Vec::new();
        ensure!(entry.size() <= MAX_FILE, "ZIP entry too large");
        entry.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        total += bytes.len() as u64;
        ensure!(
            bytes.len() as u64 <= MAX_FILE && total <= 4 * MAX_FILE,
            "ZIP too large"
        );
        nbt(&bytes)?;
        emit(&output, &bytes)?;
        names.push(output);
    }
    ensure!(!names.is_empty(), "No schematics in ZIP");
    Ok(names)
}

pub(crate) fn save(dir: &Path, source: &str, data: &[u8]) -> Result<()> {
    let mut staged = Vec::new();
    let mut stage = |name: &str, bytes: &[u8]| -> Result<()> {
        let dest = crate::archive::destination(dir, filename(name)?)?;
        check(&dest)?;
        if dest.try_exists()? {
            ensure!(
                dest.metadata()?.len() == bytes.len() as u64 && fs::read(&dest)? == bytes,
                "schematic_exists"
            );
            return Ok(());
        }
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        staged.push((temp, dest));
        Ok(())
    };
    if source.to_ascii_lowercase().ends_with(".zip") {
        unpack(data, &mut stage)?;
    } else {
        nbt(data)?;
        stage(source, data)?;
    }
    for (file, dest) in staged {
        file.persist_noclobber(dest)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn search_schematics_catalog(
    catalog: State<'_, Catalog>,
    query: String,
    category: String,
    page: u32,
) -> crate::Result<Page> {
    let result = sources::search(&query, &category, page)
        .await
        .map_err(|e| format!("{e:#}"))?;
    let mut recent = catalog.0.lock().map_err(|e| e.to_string())?;
    for hit in &result.hits {
        recent.push_back(hit.clone());
    }
    while recent.len() > 256 {
        recent.pop_front();
    }
    Ok(result)
}

#[tauri::command]
pub(crate) async fn preview_catalog_schematic(
    catalog: State<'_, Catalog>,
    url: String,
    member: String,
) -> crate::Result<materials::Materials> {
    let build = catalog
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .iter()
        .rev()
        .find(|b| b.url == url && b.files.contains(&member))
        .cloned()
        .ok_or("catalog_expired")?;
    let http = client().map_err(|e| e.to_string())?;
    let data = download(&http, &build)
        .await
        .map_err(|_| "preview_download")?;
    tokio::task::spawn_blocking(move || preview(&build.filename, &member, &data))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn preview(file: &str, member: &str, data: &[u8]) -> Result<materials::Materials> {
    let path = Path::new(member);
    if !file.to_ascii_lowercase().ends_with(".zip") {
        return materials::read(path, data);
    }
    let mut result = None;
    unpack(data, |name, bytes| {
        if name == member {
            result = Some(materials::read(path, bytes)?);
        }
        Ok(())
    })?;
    result.context("Missing schematic in archive")
}

#[tauri::command]
pub(crate) async fn install_catalog_schematic(
    store: State<'_, Store>,
    catalog: State<'_, Catalog>,
    url: String,
    filename: String,
    title: String,
    instance_id: String,
) -> crate::Result<Installation> {
    let prefs = store.lock()?.profile.prefs.clone();
    if prefs.instance.is_empty() || prefs.instance != instance_id {
        return Err("Profile changed".into());
    }
    let build = catalog
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .iter()
        .rev()
        .find(|b| b.url == url && b.filename == filename && b.title == title)
        .cloned()
        .ok_or("catalog_expired")?;
    let http = client().map_err(|e| e.to_string())?;
    let data = download(&http, &build)
        .await
        .map_err(|e| format!("{e:#}"))?;
    change(&store, instance_id, move |root, dir| {
        let needs_litematica = needs_litematica(root, &prefs)?;
        save(dir, &build.filename, &data)?;
        Ok(Installation { needs_litematica })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn archive(names: &[&str]) -> Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            zip.start_file(*name, SimpleFileOptions::default())?;
            zip.write_all(&[10, 0, 0, 0])?;
        }
        Ok(zip.finish()?.into_inner())
    }

    #[test]
    fn preview_in_memory() -> Result<()> {
        let nbt = fastnbt::nbt!({"Width":1i16,"Height":1i16,"Length":1i16,
            "Palette":{"minecraft:glass":0},"BlockData":fastnbt::ByteArray::new(vec![0])});
        let bytes = fastnbt::to_bytes(&nbt)?;
        let direct = preview("house.schem", "house.schem", &bytes)?;
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("town/house.schem", SimpleFileOptions::default())?;
        zip.write_all(&bytes)?;
        let data = zip.finish()?.into_inner();
        let archived = preview("town.zip", "house.schem", &data)?;
        assert_eq!(
            serde_json::to_value(direct)?,
            serde_json::to_value(archived)?
        );
        assert!(preview("town.zip", "missing.schem", &data).is_err());
        Ok(())
    }

    #[test]
    fn catalog_archive() -> Result<()> {
        let data = archive(&[
            "a/x.schem",
            "b/x.schem",
            "test.litematic",
            "house.SCHEMATIC",
            "c/tree.nbt",
            "tool.jar",
        ])?;
        assert!(unpack(&archive(&["good.schem", "../bad.nbt"])?, |_, _| Ok(())).is_err());
        let names = unpack(&data, |_, _| Ok(()))?;
        assert_eq!(
            names,
            [
                "x.schem",
                "x-2.schem",
                "test.litematic",
                "house.SCHEMATIC",
                "tree.nbt"
            ]
        );
        assert!(unpack(
            &archive(&["pack.mcmeta", "assets/icon.png"])?,
            |_, _| Ok(())
        )
        .is_err());
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("tree.nbt"), b"keep me")?;
        assert!(save(dir.path(), "builds.zip", &data).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(fs::read(dir.path().join("tree.nbt"))?, b"keep me");
        let dir = tempfile::tempdir()?;
        save(dir.path(), "builds.zip", &data)?;
        assert_eq!(super::super::scan(dir.path())?.len(), 5);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Queries public schematic indexes and installs one build into a temporary folder"]
    async fn catalog_live() -> Result<()> {
        let page = sources::search("ферма железа", "farms", 0).await?;
        println!("Iron farms: {}", page.hits.len());
        let build = page.hits.first().context("No iron farms found")?;
        let data = download(&client()?, build).await?;
        let dir = tempfile::tempdir()?;
        save(dir.path(), &build.filename, &data)?;
        let rows = super::super::scan(dir.path())?;
        assert!(rows[0].metadata.is_some());
        println!(
            "Installed {} by {} ({} bytes)",
            build.title, build.author, rows[0].size
        );
        let first = sources::search("", "all", 0).await?;
        let second = sources::search("", "all", 1).await?;
        assert!(first.has_more && !first.hits.is_empty() && !second.hits.is_empty());
        assert_ne!(first.hits[0].url, second.hits[0].url);
        for (term, category) in [
            ("дом", "houses"),
            ("", "redstone"),
            ("", "decor"),
            ("замок", "all"),
            ("сортировщик", "all"),
        ] {
            let results = sources::search(term, category, 0).await?;
            println!("{term}/{category}: {}", results.hits.len());
            assert!(!results.hits.is_empty());
        }
        Ok(())
    }
}
