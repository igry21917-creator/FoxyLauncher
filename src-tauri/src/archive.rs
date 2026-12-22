use crate::game::mods::safe_path;
use anyhow::{ensure, Result};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use zip::{read::ZipFile, ZipArchive};

// All extraction roots are fresh staging directories. Never materialize links.
pub(crate) fn entry_name<R: Read>(entry: &ZipFile<'_, R>) -> Result<String> {
    let mut raw = entry.name()?.into_owned();
    ensure!(
        entry.enclosed_name().is_some()
            && !entry.is_symlink()
            && !raw.contains('\\')
            && !raw.contains('\0'),
        "Invalid archive entry"
    );
    if raw.ends_with('/') {
        raw.pop();
    }
    safe_path(&raw)?;
    Ok(raw)
}

pub(crate) fn destination(dir: &Path, name: &str) -> Result<PathBuf> {
    let dest = dir.join(safe_path(name)?);
    ensure!(dest.starts_with(dir), "Outside extraction directory");
    Ok(dest)
}

pub(crate) fn pack_file(name: &str) -> Result<()> {
    let ext = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        !matches!(
            ext.as_str(),
            "exe"
                | "msi"
                | "bat"
                | "cmd"
                | "ps1"
                | "vbs"
                | "scr"
                | "dll"
                | "so"
                | "dylib"
                | "com"
                | "pif"
                | "hta"
                | "lnk"
                | "sh"
                | "vbe"
                | "wsf"
                | "wsh"
                | "psm1"
                | "reg"
                | "msix"
                | "cpl"
                | "js"
                | "jse"
        ),
        "Executable or script in pack: {name}"
    );
    Ok(())
}

pub(crate) enum ZipKind {
    External(String),
    Content(&'static str),
}

pub(crate) fn check_zip(path: &Path) -> Result<ZipKind> {
    let mut root = None;
    let (mut shaders, mut resource) = (false, false);
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    ensure!(zip.len() <= 200_000, "Too many files");
    for i in 0..zip.len() {
        let file = zip.by_index(i)?;
        let name = entry_name(&file)?;
        if file.is_file() {
            pack_file(&name)?;
            let (folder, base) = name.rsplit_once('/').unwrap_or(("", &name));
            if !folder.contains('/') && matches!(base, "mmc-pack.json" | "instance.cfg") {
                ensure!(
                    root.as_deref().is_none_or(|r| r == folder),
                    "Multiple instances in ZIP"
                );
                root = Some(folder.to_owned());
            }
            resource |= name == "pack.mcmeta";
        }
        shaders |= name.starts_with("shaders/") || (file.is_dir() && name == "shaders");
    }
    if let Some(folder) = root {
        return Ok(ZipKind::External(folder));
    }
    Ok(ZipKind::Content(match (shaders, resource) {
        (true, false) => "shader",
        (false, true) => "resourcepack",
        _ => "unknown",
    }))
}

pub(crate) fn check_content(base: &Path) -> Result<()> {
    for dir in ["shaderpacks", "resourcepacks"] {
        let path = base.join(dir);
        if path.is_dir() {
            for entry in fs::read_dir(path)? {
                let file = entry?.path();
                if file.is_file()
                    && file
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                {
                    check_zip(&file)?;
                }
            }
        }
    }
    Ok(())
}
