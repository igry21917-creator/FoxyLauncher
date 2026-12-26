use anyhow::{ensure, Result};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
};
use tauri::{ipc::Response, State};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    Forest,
    Aurora,
    Sunset,
    Midnight,
    Custom,
}

fn read_image(path: &Path) -> Result<Vec<u8>> {
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    validate_image(&bytes)?;
    Ok(bytes)
}

fn validate_image(bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= 32 * 1024 * 1024, "Background exceeds 32 MiB");
    let format = image::guess_format(bytes)?;
    ensure!(
        matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ),
        "Unsupported background"
    );
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader().into_dimensions()?;
    ensure!(
        u64::from(width) * u64::from(height) <= 40_000_000,
        "Background exceeds 40 MP"
    );
    reader().decode()?;
    Ok(())
}

pub fn directory(store: &super::Store) -> std::path::PathBuf {
    store.minecraft.with_file_name("backgrounds")
}

pub const FILE: &str = "custom.img";

fn load(dir: &Path, pick: bool) -> Result<Vec<u8>> {
    let saved = dir.join(FILE);
    if !pick {
        return crate::recovery::load(&saved, |bytes| {
            validate_image(bytes)?;
            Ok(bytes.to_vec())
        })?
        .ok_or_else(|| anyhow::anyhow!("Missing background"));
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
    else {
        return Ok(Vec::new());
    };
    let bytes = read_image(&path)?;
    fs::create_dir_all(dir)?;
    crate::recovery::save(&saved, &bytes)?;
    Ok(bytes)
}

#[tauri::command]
pub async fn background_image(
    store: State<'_, super::Store>,
    pick: bool,
) -> super::Result<Response> {
    let dir = directory(&store);
    tokio::task::spawn_blocking(move || load(&dir, pick))
        .await
        .map_err(|e| e.to_string())?
        .map(Response::new)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_saved_background_by_content() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let image = image::RgbImage::new(8, 8);
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            image.save_with_format(&path, format)?;
            assert_eq!(load(dir.path(), false)?, fs::read(&path)?);
        }
        fs::write(&path, b"RIFF\x10\x00\x00\x00WEBP")?;
        assert_eq!(
            load(dir.path(), false)?,
            fs::read(path.with_added_extension("bak"))?
        );
        assert!(image::load_from_memory(&fs::read(path)?)?.width() == 8);
        Ok(())
    }

    #[test]
    fn old_settings_default_to_forest() -> Result<()> {
        let mut prefs: crate::Preferences = serde_json::from_str("{}")?;
        assert!(matches!(prefs.background, Background::Forest));
        assert_eq!(prefs.dimming, 20);
        prefs.background = Background::Custom;
        prefs.dimming = 85;
        let saved = serde_json::to_value(prefs)?;
        assert_eq!(saved["background"], "custom");
        assert_eq!(saved["dimming"], 85);
        Ok(())
    }
}
