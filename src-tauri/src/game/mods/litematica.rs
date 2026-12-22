use super::{content_files, download, install_jars, resolve};
use crate::{profiles::library::instance_child, Preferences, Store};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;
use tauri::State;

const FABRIC: (&str, &str) = ("bEpr0Arc", "GcWjdA9I");
const NEOFORGE: (&str, &str) = ("dCKRaeBC", "SKI34J7B");

pub(super) fn project(id: &Value, neo: bool) -> Option<&'static str> {
    let (main, library) = if neo { NEOFORGE } else { FABRIC };
    match id.as_str()? {
        "litematica" | "forgematica" => Some(main),
        "malilib" | "mafglib" => Some(library),
        _ => None,
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Installed {
    litematica: bool,
    malilib: bool,
}

fn projects(p: &Preferences) -> (&'static str, &'static str) {
    if p.loader == "neoforge" {
        NEOFORGE
    } else {
        FABRIC
    }
}

fn installed(dir: &Path, p: &Preferences) -> Result<Installed> {
    let (main, library) = projects(p);
    let mut found = Installed::default();
    for (name, id) in content_files(dir, false)? {
        if !name.ends_with(".disabled") {
            found.litematica |= id.as_deref() == Some(main);
            found.malilib |= id.as_deref() == Some(library);
        }
    }
    Ok(found)
}

pub(crate) fn needs_litematica(root: &Path, p: &Preferences) -> Result<bool> {
    let status = installed(&instance_child(root, &p.instance, "mods")?, p)?;
    Ok(!status.litematica || !status.malilib)
}

#[tauri::command]
pub(crate) async fn check_litematica_installed(
    store: State<'_, Store>,
    instance_id: String,
) -> crate::Result<Installed> {
    let p = store.lock()?.profile.prefs.clone();
    if p.instance != instance_id {
        return Err("Profile changed".into());
    }
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || installed(&instance_child(&root, &p.instance, "mods")?, &p))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn install(root: &Path, p: &Preferences) -> Result<()> {
    let dir = instance_child(root, &p.instance, "mods")?;
    ensure!(
        matches!(p.loader.as_str(), "fabric" | "neoforge"),
        "Unsupported loader"
    );
    let status = installed(&dir, p)?;
    if status.litematica && status.malilib {
        return Ok(());
    }
    let (main, library) = projects(p);
    let http = download::client()?;
    let mut version = resolve(
        &http,
        p,
        if status.litematica { library } else { main },
        None,
    )
    .await?;
    // Keep Modrinth's pinned dependencies. Older releases sometimes omit the library.
    if !status.litematica && !status.malilib {
        let deps = &mut version["dependencies"];
        if deps.is_null() {
            *deps = json!([]);
        }
        let deps = deps.as_array_mut().context("Invalid dependencies")?;
        if !deps
            .iter()
            .any(|d| d["project_id"] == library && d["dependency_type"] == "required")
        {
            deps.push(json!({"project_id":library, "dependency_type":"required"}));
        }
    }
    install_jars(&http, p, &dir, version, |_| Ok(())).await
}

#[tauri::command]
pub(crate) async fn install_litematica(
    store: State<'_, Store>,
    instance_id: String,
) -> crate::Result<()> {
    let p = {
        let mut state = store.lock()?;
        let p = state.profile.prefs.clone();
        if state.busy || p.instance != instance_id {
            return Err("Profile busy or changed".into());
        }
        crate::game::validate_settings(&p)?;
        state.busy = true;
        p
    };
    let result = install(&store.minecraft, &p).await;
    store.lock()?.busy = false;
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[tokio::test]
    #[ignore = "Downloads real Modrinth dependencies to temporary instances"]
    async fn litematica_live() -> Result<()> {
        let root = tempfile::tempdir()?;
        for (loader, build) in [("fabric", "0.16.10"), ("neoforge", "21.1.100")] {
            let prefs = Preferences {
                instance: uuid::Uuid::new_v4().to_string(),
                version: "1.21.1".into(),
                loader: loader.into(),
                build: build.into(),
                ..Default::default()
            };
            let dir = root
                .path()
                .join("instances")
                .join(&prefs.instance)
                .join("mods");
            fs::create_dir_all(&dir)?;
            install(root.path(), &prefs).await?;
            let pair = installed(&dir, &prefs)?;
            assert!(pair.litematica && pair.malilib);
            fs::remove_file(dir.join(".foxy.json"))?;
            let pair = installed(&dir, &prefs)?;
            assert!(pair.litematica && pair.malilib, "Manual {loader} install");
            let library = content_files(&dir, false)?
                .into_iter()
                .find(|(_, id)| id.as_deref() == Some(projects(&prefs).1))
                .unwrap()
                .0;
            fs::rename(dir.join(&library), dir.join(format!("{library}.disabled")))?;
            assert!(!installed(&dir, &prefs)?.malilib);
            install(root.path(), &prefs).await?;
            assert!(installed(&dir, &prefs)?.malilib);
        }
        Ok(())
    }
}
