use super::check;
use crate::Store;
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
};
use tauri::State;
use zip::ZipArchive;

fn names(ids: &[String]) -> HashSet<String> {
    let mut names = HashSet::new();
    for id in ids {
        let Some(name) = id.strip_prefix("minecraft:") else {
            continue;
        };
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            continue;
        }
        if name == "grass_block" {
            names.extend(["grass_block_side", "grass_block_top", "dirt"].map(String::from));
            continue;
        }
        if name == "basalt" {
            names.extend(["basalt_side", "basalt_top"].map(String::from));
            continue;
        }
        names.insert(name.to_owned());
        if name.ends_with("_log") || name.ends_with("_stem") || name.ends_with("_pillar") {
            names.insert(format!("{name}_top"));
        }
    }
    names
}

fn read_png(jar: &mut ZipArchive<fs::File>, name: &str) -> Result<String> {
    let path = match name {
        "chest" => "entity/chest/normal".to_owned(),
        "trapped_chest" => "entity/chest/trapped".to_owned(),
        "item_redstone" | "item_repeater" | "item_comparator" | "item_hopper" => {
            format!("item/{}", &name[5..])
        }
        _ => format!("block/{name}"),
    };
    let entry = jar.by_name(&format!("assets/minecraft/textures/{path}.png"))?;
    ensure!(entry.size() <= 65536, "Oversized block texture");
    let mut bytes = Vec::new();
    entry.take(65537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65536 && bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "Invalid PNG"
    );
    let reader = png::Decoder::new(bytes.as_slice()).read_info()?;
    let info = reader.info();
    ensure!(
        if matches!(name, "chest" | "trapped_chest") {
            info.width == 64 && info.height == 64
        } else {
            info.width == 16 && (16..=2048).contains(&info.height) && info.height % 16 == 0
        },
        "Unexpected texture size"
    );
    Ok(STANDARD.encode(bytes))
}

fn load(versions: &Path, ids: &[String]) -> Result<HashMap<String, String>> {
    let mut textures = HashMap::new();
    let mut pending = names(ids);
    if pending.is_empty() || !versions.is_dir() {
        return Ok(textures);
    }
    check(versions)?;
    let mut jars = Vec::new();
    for dir in fs::read_dir(versions)?.flatten() {
        let path = dir.path();
        if !path.is_dir() || check(&path).is_err() {
            continue;
        }
        let mut version = dir.file_name();
        version.push(".jar");
        for file in [path.join("client.jar"), path.join(version)] {
            if file.is_file() && check(&file).is_ok() {
                jars.push(file);
            }
        }
    }
    jars.sort_by_cached_key(|file| {
        std::cmp::Reverse(file.metadata().and_then(|m| m.modified()).ok())
    });
    for file in jars {
        let Ok(file) = fs::File::open(file) else {
            continue;
        };
        let Ok(mut jar) = ZipArchive::new(file) else {
            continue;
        };
        pending.retain(|name| {
            let Ok(encoded) = read_png(&mut jar, name) else {
                return true;
            };
            textures.insert(name.clone(), encoded);
            false
        });
        if pending.is_empty() {
            break;
        }
    }
    Ok(textures)
}

#[tauri::command]
pub(crate) async fn get_block_textures(
    store: State<'_, Store>,
    block_ids: Vec<String>,
) -> crate::Result<HashMap<String, String>> {
    if block_ids.len() > 4096 {
        return Err("Too many block IDs".into());
    }
    let versions = store.minecraft.join("versions");
    tokio::task::spawn_blocking(move || load(&versions, &block_ids))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn missing_and_local_jars() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ids = [
            "minecraft:grass_block",
            "minecraft:glass",
            "other:glass",
            "minecraft:../invalid",
        ]
        .map(String::from);
        assert!(load(dir.path(), &ids)?.is_empty());
        assert!(!names(&ids).contains("../invalid"));
        let version = dir.path().join("test");
        fs::create_dir(&version)?;
        fs::write(version.join("client.jar"), b"broken")?;
        let mut zip = zip::ZipWriter::new(fs::File::create(version.join("test.jar"))?);
        let mut png = Vec::new();
        png::Encoder::new(&mut png, 16, 16)
            .write_header()?
            .write_image_data(&[42; 256])?;
        for name in [
            "grass_block_side",
            "grass_block_top",
            "dirt",
            "glass",
            "unused",
        ] {
            zip.start_file(
                format!("assets/minecraft/textures/block/{name}.png"),
                zip::write::SimpleFileOptions::default(),
            )?;
            zip.write_all(&png)?;
        }
        zip.finish()?;
        let result = load(dir.path(), &ids)?;
        assert_eq!(result.len(), 4);
        assert_eq!(STANDARD.decode(&result["grass_block_top"])?, png);
        Ok(())
    }

    #[test]
    #[ignore = "Requires a local vanilla client"]
    fn local_client() -> Result<()> {
        let root = crate::minecraft_dir(std::path::Path::new(&std::env::var("APPDATA")?))?
            .join("versions");
        let ids = [
            "oak_planks",
            "glass",
            "stone_bricks",
            "blue_wool",
            "grass_block",
            "cobblestone",
            "chest",
            "trapped_chest",
            "item_repeater",
            "redstone_dust_line0",
            "magma",
        ]
        .map(|name| format!("minecraft:{name}"));
        let result = load(&root, &ids)?;
        for name in [
            "oak_planks",
            "glass",
            "stone_bricks",
            "blue_wool",
            "grass_block_top",
            "grass_block_side",
            "dirt",
            "cobblestone",
            "chest",
            "trapped_chest",
            "item_repeater",
            "redstone_dust_line0",
            "magma",
        ] {
            assert!(result.contains_key(name), "{name}");
        }
        Ok(())
    }
}
