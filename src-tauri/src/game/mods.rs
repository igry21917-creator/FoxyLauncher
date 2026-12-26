pub(crate) mod compat;
pub(crate) mod litematica;
pub(crate) mod presets;

use super::{download, loaders, publish, valid_id};
use crate::{Preferences, Store};
use anyhow::{ensure, Context, Result};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, State};

const DISTANT_HORIZONS: &str = "uCdwusMi";
const IRIS: &str = "YL57xq9U";
const RECOMMENDED: [(&str, &str); 8] = [
    ("sodium", "AANobbMI"),
    ("lithium", "gvQqBUqZ"),
    ("iris", IRIS),
    ("modmenu", "mOgUt4GM"),
    ("jade", "nvQzSEkH"),
    ("appleskin", "EsAfCjCV"),
    ("zoomify", "w7ThoJFB"),
    ("mousetweaks", "aC3cM3Vq"),
];

const API: &str = "https://api.modrinth.com/v2";

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Pack {
    id: String,
    project: String,
    name: String,
    version: String,
    loader: String,
    build: String,
}

impl Pack {
    pub(crate) fn matches_game(&self, g: &crate::social::Game) -> bool {
        self.id == g.pack
            && self.version == g.version
            && self.loader == g.loader
            && self.build == g.build
    }
}

pub(crate) fn token(p: &Preferences) -> String {
    if !p.instance.is_empty() {
        return format!("instance-{}", p.instance);
    }
    if p.pack.is_empty() {
        format!("{}-{}", p.loader, p.version)
    } else {
        format!("pack-{}", p.pack)
    }
}

pub(crate) fn directory(root: &Path, p: &Preferences) -> Result<PathBuf> {
    loaders::validate(p)?;
    if !p.instance.is_empty() {
        return crate::profiles::game_dir(root, &p.instance);
    }
    let base = if p.game_dir.is_empty() {
        root.to_owned()
    } else {
        PathBuf::from(&p.game_dir)
    };
    if p.loader == "vanilla" {
        return Ok(base);
    }
    let dir = base.join("profiles").join(token(p));
    if !p.pack.is_empty() {
        ensure!(dir.is_dir(), "Pack profile missing: {}", dir.display());
    }
    Ok(dir)
}

pub(crate) fn api_url(route: &str, params: &[(&str, String)]) -> Result<Url> {
    Ok(Url::parse_with_params(&format!("{API}/{route}"), params)?)
}

async fn search(
    query: String,
    kind: String,
    game: String,
    loader: String,
    offset: u32,
) -> Result<Value> {
    ensure!(
        matches!(
            kind.as_str(),
            "mod" | "modpack" | "shader" | "resourcepack" | "recommendations"
        ) && valid_id(&game)
            && (kind == "resourcepack"
                || matches!(loader.as_str(), "fabric" | "neoforge" | "forge" | "quilt")),
        "Invalid filters"
    );
    let recommendations = kind == "recommendations";
    let kind = if recommendations { "mod" } else { &kind };
    let loader = if kind == "shader" { "iris" } else { &loader };
    let mut facets = vec![
        vec![format!("project_type:{kind}")],
        vec![format!("versions:{game}")],
        vec!["client_side:required".into(), "client_side:optional".into()],
    ];
    if kind != "resourcepack" {
        facets.push(vec![format!("categories:{loader}")]);
    }
    if recommendations {
        facets.push(
            RECOMMENDED
                .iter()
                .map(|(_, id)| format!("project_id:{id}"))
                .collect(),
        );
    }
    let url = api_url(
        "search",
        &[
            ("query", query),
            ("facets", serde_json::to_string(&facets)?),
            ("limit", "12".into()),
            ("offset", offset.to_string()),
        ],
    )?;
    Ok(download::client()?
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

#[tauri::command]
pub(crate) async fn search_modrinth(
    query: String,
    project_type: String,
    game_version: String,
    loader: String,
    offset: u32,
) -> crate::Result<Value> {
    search(query, project_type, game_version, loader, offset)
        .await
        .map_err(|e| format!("{e:#}"))
}

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().with_context(|| format!("Missing {key}"))
}

async fn resolve(
    http: &Client,
    p: &Preferences,
    project: &str,
    version: Option<&str>,
) -> Result<Value> {
    resolve_for(http, &p.version, &p.loader, project, version).await
}

async fn resolve_for(
    http: &Client,
    game: &str,
    loader: &str,
    project: &str,
    version: Option<&str>,
) -> Result<Value> {
    compatible_version(http, game, loader, project, version)
        .await?
        .with_context(|| format!("No compatible version: {project}"))
}

fn supports(v: &Value, game: &str, loader: &str) -> bool {
    v["loaders"]
        .as_array()
        .is_some_and(|a| a.iter().any(|l| l == loader))
        && v["game_versions"]
            .as_array()
            .is_some_and(|a| a.iter().any(|g| g == game))
}

async fn compatible_version(
    http: &Client,
    game: &str,
    loader: &str,
    project: &str,
    version: Option<&str>,
) -> Result<Option<Value>> {
    let versions = compatible_versions(http, game, loader, project).await?;
    Ok(versions
        .into_iter()
        .filter(|v| version.is_none_or(|id| v["id"] == id))
        .max_by(|a, b| {
            a["date_published"]
                .as_str()
                .cmp(&b["date_published"].as_str())
        }))
}

async fn compatible_versions(
    http: &Client,
    game: &str,
    loader: &str,
    project: &str,
) -> Result<Vec<Value>> {
    ensure!(valid_id(project), "Invalid project ID");
    let url = api_url(
        &format!("project/{project}/version"),
        &[
            ("game_versions", json!([game]).to_string()),
            ("loaders", json!([loader]).to_string()),
        ],
    )?;
    let versions = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Value>>()
        .await?;
    Ok(versions
        .into_iter()
        .filter(|v| v["project_id"] == project && supports(v, game, loader))
        .collect())
}

fn primary(v: &Value) -> Result<&Value> {
    let files = v["files"].as_array().context("Modrinth files")?;
    files
        .iter()
        .find(|f| f["primary"] == true)
        .or_else(|| files.first())
        .context("No project file")
}

fn hash(file: &Value) -> Result<String> {
    for (key, n) in [("sha512", 128), ("sha1", 40)] {
        if let Some(s) = file["hashes"][key].as_str() {
            ensure!(
                s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid {key}"
            );
            return Ok(s.to_ascii_lowercase());
        }
    }
    anyhow::bail!("Missing Modrinth checksum")
}

pub(crate) fn safe_path(s: &str) -> Result<&Path> {
    let path = super::install::relative(s)?;
    for part in s.split(['/', '\\']) {
        let name = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        ensure!(
            !part.is_empty()
                && !part.contains(['\0', '<', '>', '"', '|', '?', '*'])
                && !part.ends_with([' ', '.'])
                && !matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(name.len() == 4
                    && (name.starts_with("COM") || name.starts_with("LPT"))
                    && name.ends_with(|c: char| c.is_ascii_digit())),
            "Invalid filename"
        );
    }
    Ok(path)
}

fn jar(name: &str) -> Result<&str> {
    let base = name.strip_suffix(".disabled").unwrap_or(name);
    ensure!(
        !name.contains(['/', '\\']) && base.to_ascii_lowercase().ends_with(".jar"),
        "Invalid JAR name"
    );
    safe_path(name)?;
    Ok(name)
}

type Registry = BTreeMap<String, String>;
fn registry(dir: &Path) -> Result<Registry> {
    Ok(crate::recovery::load(&dir.join(".foxy.json"), |bytes| {
        Ok(serde_json::from_slice::<Registry>(bytes)?)
    })?
    .unwrap_or_default())
}
fn save(dir: &Path, map: &Registry) -> Result<()> {
    crate::recovery::save(&dir.join(".foxy.json"), &serde_json::to_vec(map)?)
}

fn mods_dir(root: &Path, p: &Preferences) -> Result<PathBuf> {
    ensure!(p.loader != "vanilla", "Select Fabric or NeoForge");
    let dir = directory(root, p)?.join("mods");
    ensure!(!dir.is_symlink(), "Linked mods folder");
    Ok(dir)
}

// Identify manually copied mods without trusting the filename or running a JAR.
fn identify_mod(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    for (name, key) in [
        ("fabric.mod.json", "id"),
        ("META-INF/neoforge.mods.toml", "modId"),
        ("META-INF/mods.toml", "modId"),
    ] {
        let Ok(entry) = archive.by_name(name) else {
            continue;
        };
        if entry.size() > 1024 * 1024 {
            continue;
        }
        let mut text = String::new();
        entry.take(1024 * 1024).read_to_string(&mut text).ok()?;
        let data: Value = if key == "id" {
            serde_json::from_str(&text).ok()?
        } else {
            let meta: Value = toml::from_str(&text).ok()?;
            meta["mods"][0].clone()
        };
        if let Some(project) = litematica::project(&data[key], key == "modId") {
            return Some(project.into());
        }
        if data[key] == "e4mc" || data[key] == "e4mc_minecraft" {
            return Some(E4MC.into());
        }
        if data[key] == "offlinelan" {
            return Some(OFFLINE_LAN.into());
        }
        if data[key] == "distanthorizons" {
            return Some(DISTANT_HORIZONS.into());
        }
        if let Some((_, project)) = RECOMMENDED.iter().find(|(id, _)| data[key] == *id) {
            return Some((*project).into());
        }
    }
    None
}

fn zip_name(name: &str) -> Result<&str> {
    ensure!(
        !name.contains(['/', '\\'])
            && name.len() > 4
            && name.to_ascii_lowercase().ends_with(".zip"),
        "Invalid ZIP name"
    );
    safe_path(name)?;
    Ok(name)
}

fn shader_dir(root: &Path, p: &Preferences) -> Result<PathBuf> {
    ensure!(
        matches!(p.loader.as_str(), "fabric" | "neoforge" | "forge" | "quilt"),
        "Select a mod loader"
    );
    let dir = directory(root, p)?.join("shaderpacks");
    ensure!(!dir.is_symlink(), "Linked shader folder");
    Ok(dir)
}

#[tauri::command]
pub(crate) async fn list_shaders(
    store: State<'_, Store>,
) -> crate::Result<Vec<(String, Option<String>)>> {
    let prefs = store.lock()?.profile.prefs.clone();
    shader_dir(&store.minecraft, &prefs)
        .and_then(|dir| content_files(&dir, true))
        .map_err(|e| e.to_string())
}

fn resource_dir(root: &Path, p: &Preferences) -> Result<PathBuf> {
    let dir = directory(root, p)?.join("resourcepacks");
    ensure!(!dir.is_symlink(), "Linked resource pack folder");
    Ok(dir)
}

#[tauri::command]
pub(crate) async fn list_resourcepacks(
    store: State<'_, Store>,
) -> crate::Result<Vec<(String, Option<String>)>> {
    let prefs = store.lock()?.profile.prefs.clone();
    resource_dir(&store.minecraft, &prefs)
        .and_then(|dir| content_files(&dir, true))
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub(crate) fn delete_resourcepack(
    store: State<Store>,
    target_profile_dir: String,
    name: String,
) -> crate::Result<()> {
    remove_zip(&store, &target_profile_dir, &name, true).map_err(|e| e.to_string())
}
fn remove_zip(store: &Store, target: &str, name: &str, resource: bool) -> Result<()> {
    let state = store.lock().map_err(anyhow::Error::msg)?;
    let p = &state.profile.prefs;
    ensure!(!state.busy && token(p) == target, "Profile busy or changed");
    let dir = if resource {
        resource_dir(&store.minecraft, p)?
    } else {
        shader_dir(&store.minecraft, p)?
    };
    let path = dir.join(zip_name(name)?);
    ensure!(path.symlink_metadata()?.is_file(), "Invalid ZIP file");
    let mut map = registry(&dir)?;
    fs::remove_file(path)?;
    map.remove(name);
    save(&dir, &map)
}

#[tauri::command]
pub(crate) fn delete_shader(
    store: State<Store>,
    target_profile_dir: String,
    name: String,
) -> crate::Result<()> {
    remove_zip(&store, &target_profile_dir, &name, false).map_err(|e| e.to_string())
}

fn content_files(dir: &Path, shaders: bool) -> Result<Vec<(String, Option<String>)>> {
    let mut files = Vec::new();
    if !dir.is_dir() {
        return Ok(files);
    }
    let map = registry(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        let valid = if shaders { zip_name(&file) } else { jar(&file) };
        if valid.is_err() || !entry.file_type()?.is_file() {
            continue;
        }
        let key = file.strip_suffix(".disabled").unwrap_or(&file);
        let mut id = map.get(key).cloned();
        if !shaders && id.is_none() {
            id = identify_mod(&entry.path());
        }
        files.push((file, id));
    }
    files.sort();
    Ok(files)
}

#[tauri::command]
pub(crate) async fn list_mods(
    store: State<'_, Store>,
) -> crate::Result<Vec<(String, Option<String>)>> {
    let prefs = store.lock()?.profile.prefs.clone();
    mods_dir(&store.minecraft, &prefs)
        .and_then(|dir| content_files(&dir, false))
        .map_err(|e| e.to_string())
}

fn change(store: &Store, target: String, name: String, remove: bool) -> Result<()> {
    let state = store.lock().map_err(anyhow::Error::msg)?;
    let p = &state.profile.prefs;
    ensure!(!state.busy && token(p) == target, "Profile busy or changed");
    let dir = mods_dir(&store.minecraft, p)?;
    let src = dir.join(jar(&name)?);
    ensure!(src.symlink_metadata()?.is_file(), "Invalid mod file");
    if remove {
        let mut map = registry(&dir)?;
        fs::remove_file(src)?;
        map.remove(name.strip_suffix(".disabled").unwrap_or(&name));
        save(&dir, &map)?;
    } else {
        let other = name
            .strip_suffix(".disabled")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name}.disabled"));
        let dest = dir.join(other);
        ensure!(!dest.try_exists()?, "Target exists");
        fs::rename(src, dest)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn toggle_mod(
    store: State<Store>,
    target_profile_dir: String,
    name: String,
) -> crate::Result<()> {
    change(&store, target_profile_dir, name, false).map_err(|e| e.to_string())
}
#[tauri::command]
pub(crate) fn delete_mod(
    store: State<Store>,
    target_profile_dir: String,
    name: String,
) -> crate::Result<()> {
    change(&store, target_profile_dir, name, true).map_err(|e| e.to_string())
}

fn fabric_manifest(path: &Path) -> Result<Value> {
    use std::io::Read;
    let mut jar = zip::ZipArchive::new(fs::File::open(path)?)?;
    let manifest = jar.by_name("fabric.mod.json")?;
    ensure!(manifest.size() <= 1024 * 1024, "Oversized fabric.mod.json");
    Ok(serde_json::from_reader(manifest.take(1024 * 1024))?)
}

fn version_segment_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn split(part: &str) -> (&str, &str) {
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        let (n, suffix) = part.split_at(digits);
        (n.trim_start_matches('0'), suffix)
    }
    let (an, ar) = split(a);
    let (bn, br) = split(b);
    (an.len(), an, ar).cmp(&(bn.len(), bn, br))
}

fn parse_version(v: &str) -> (Vec<&str>, Option<&str>, &str) {
    let (core, build) = match v.split_once('+') {
        Some((core, build)) => (core, build),
        None => (v, ""),
    };
    let (main, qualifier) = match core.split_once('-') {
        Some((main, qualifier)) if !qualifier.is_empty() => (main, Some(qualifier)),
        Some((main, _)) => (main, None),
        None => (core, None),
    };
    (main.split('.').collect(), qualifier, build)
}

// Build metadata is only significant for explicit build pins.
fn cmp_version(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let (am, aq, _) = parse_version(a);
    let (bm, bq, _) = parse_version(b);
    for i in 0..am.len().max(bm.len()) {
        let ord = version_segment_cmp(
            am.get(i).copied().unwrap_or("0"),
            bm.get(i).copied().unwrap_or("0"),
        );
        if ord != Ordering::Equal {
            return Some(ord);
        }
    }
    match (aq, bq) {
        (None, None) => {}
        (Some(_), None) => return Some(Ordering::Less),
        (None, Some(_)) => return Some(Ordering::Greater),
        (Some(x), Some(y)) => {
            let xs: Vec<_> = x.split('.').collect();
            let ys: Vec<_> = y.split('.').collect();
            for i in 0..xs.len().max(ys.len()) {
                match (xs.get(i), ys.get(i)) {
                    (Some(s), Some(t)) => {
                        let ord = version_segment_cmp(s, t);
                        if ord != Ordering::Equal {
                            return Some(ord);
                        }
                    }
                    (Some(_), None) => return Some(Ordering::Greater),
                    (None, Some(_)) => return Some(Ordering::Less),
                    (None, None) => {}
                }
            }
        }
    }
    Some(Ordering::Equal)
}

fn accepts_version(requirement: &Value, version: &str) -> bool {
    use std::cmp::Ordering;
    if let Some(options) = requirement.as_array() {
        return options.iter().any(|r| accepts_version(r, version));
    }
    let Some(pattern) = requirement.as_str() else {
        return false;
    };
    let pattern = pattern.trim();
    if pattern == "*" {
        return true;
    }
    let eq = |bound: &str| {
        let bound = bound.trim().trim_start_matches('=').trim();
        (!bound.contains('+')
            || bound.split_once('+').map(|v| v.1) == version.split_once('+').map(|v| v.1))
            && cmp_version(bound, version) == Some(Ordering::Equal)
    };
    // Bracket range: `[0.8.15+mc1.21.1]`, `[1.0,2.0)`, `(,1.0]`.
    if (pattern.starts_with('[') || pattern.starts_with('('))
        && (pattern.ends_with(']') || pattern.ends_with(')'))
    {
        let inner = &pattern[1..pattern.len() - 1];
        let parts: Vec<&str> = inner.split(',').collect();
        return match parts.as_slice() {
            [single] => pattern.starts_with('[') && pattern.ends_with(']') && eq(single),
            [lo, hi] => {
                let lo_ok = lo.trim().is_empty() || {
                    let ord = cmp_version(version, lo.trim());
                    matches!(ord, Some(Ordering::Greater) | Some(Ordering::Equal))
                        && (pattern.starts_with('[') || ord != Some(Ordering::Equal))
                };
                let hi_ok = hi.trim().is_empty() || {
                    let ord = cmp_version(version, hi.trim());
                    matches!(ord, Some(Ordering::Less) | Some(Ordering::Equal))
                        && (pattern.ends_with(']') || ord != Some(Ordering::Equal))
                };
                lo_ok && hi_ok
            }
            _ => false,
        };
    }
    // Space-separated predicates are a conjunction: `>=6.6.3 <6.7`.
    if pattern.contains(char::is_whitespace) {
        let mut parts = pattern.split_whitespace();
        while let Some(part) = parts.next() {
            let pred = if matches!(part, ">" | ">=" | "<" | "<=" | "=" | "==" | "~" | "^") {
                let Some(bound) = parts.next() else {
                    return false;
                };
                format!("{part}{bound}")
            } else {
                part.to_owned()
            };
            if !accepts_version(&Value::String(pred), version) {
                return false;
            }
        }
        return true;
    }
    for op in [">=", "<=", ">", "<"] {
        if let Some(bound) = pattern.strip_prefix(op) {
            let bound = bound.trim();
            let ord = cmp_version(version, bound);
            return match op {
                ">=" => matches!(ord, Some(Ordering::Greater) | Some(Ordering::Equal)),
                "<=" => matches!(ord, Some(Ordering::Less) | Some(Ordering::Equal)),
                ">" => ord == Some(Ordering::Greater),
                _ => ord == Some(Ordering::Less),
            };
        }
    }
    if pattern.starts_with(['^', '~']) {
        let base = pattern[1..].trim();
        let Some(nums) = parse_version(base)
            .0
            .into_iter()
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let last = nums.len().saturating_sub(1);
        let bump = if pattern.starts_with('^') {
            nums.iter().position(|n| *n != 0).unwrap_or(last)
        } else {
            last.min(1)
        };
        // Compare the fixed prefix directly. No upper-bound addition can overflow.
        return matches!(
            cmp_version(version, base),
            Some(Ordering::Equal | Ordering::Greater)
        ) && parse_version(version)
            .0
            .iter()
            .copied()
            .chain(std::iter::repeat("0"))
            .zip(&nums[..=bump])
            .all(|(part, n)| part.parse::<u64>() == Ok(*n));
    }
    let pattern = pattern
        .strip_prefix("==")
        .or_else(|| pattern.strip_prefix('='))
        .unwrap_or(pattern);
    let core = version.split('+').next().unwrap_or_default();
    if pattern == "*" || pattern == version || pattern == core {
        return true;
    }
    if let Some(prefix) = pattern
        .strip_suffix(".x")
        .or_else(|| pattern.strip_suffix(".X"))
        .or_else(|| pattern.strip_suffix(".*"))
    {
        let (parts, _, _) = parse_version(version);
        let mut components = parts.iter().copied();
        return parts.len() >= 2
            && parts.iter().all(|part| part.parse::<u32>().is_ok())
            && prefix
                .split('.')
                .all(|part| components.next() == Some(part))
            && components.next().is_some()
            && cmp_version(version, &format!("{prefix}.0")) != Some(Ordering::Less);
    }
    eq(pattern)
}

fn compatible_fabric(parent: &Path, installed: &Path) -> Result<bool> {
    let manifest = fabric_manifest(parent)?;
    let local = fabric_manifest(installed)?;
    let id = field(&local, "id")?;
    Ok(manifest["breaks"][id].is_null()
        && manifest["conflicts"][id].is_null()
        && accepts_version(&manifest["depends"][id], field(&local, "version")?))
}

async fn install_jars(
    http: &Client,
    p: &Preferences,
    dir: &Path,
    first: Value,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut map = registry(dir)?;
    for (file, project) in content_files(dir, false)? {
        if let Some(id) = project {
            map.insert(file.trim_end_matches(".disabled").into(), id);
        }
    }
    let staging = tempfile::tempdir_in(dir)?;
    let mut queue = VecDeque::from([first]);
    let mut seen = BTreeMap::new();
    let mut files = Vec::new();
    let mut enable = Vec::new();
    while let Some(v) = queue.pop_front() {
        let project = field(&v, "project_id")?.to_owned();
        let ver = field(&v, "id")?.to_owned();
        if let Some(prev) = seen.insert(project.clone(), ver.clone()) {
            ensure!(prev == ver, "Conflicting dependency versions: {project}");
            continue;
        }
        let file = primary(&v)?;
        let name = jar(field(file, "filename")?)?;
        ensure!(name.ends_with(".jar"), "Expected JAR");
        let disabled = dir.join(format!("{name}.disabled"));
        let dest = dir.join(name);
        if let Some((existing, _)) = map.iter().find(|(existing, key)| {
            *key == &project
                && existing.as_str() != name
                && jar(existing).is_ok()
                && dir.join(existing).is_file()
        }) {
            anyhow::bail!("Mod conflict: {existing} / {name}");
        }
        ensure!(
            map.get(name).is_none_or(|id| id == &project),
            "Conflicting mod filename: {name}"
        );
        let digest = hash(file)?;
        let mut source = staging.path().join(name);
        if disabled.is_file() {
            ensure!(
                !dest.exists() && download::verified(disabled.clone(), digest.clone()).await?,
                "Conflicting disabled mod"
            );
            source = disabled.clone();
            enable.push((disabled, dest.clone()));
        } else {
            ensure!(!dest.is_symlink(), "Linked mod file");
            if dest.is_file() && download::verified(dest.clone(), digest.clone()).await? {
                source = dest;
            } else {
                ensure!(!dest.exists(), "Local file conflict: {name}");
                files.push((
                    download::File {
                        url: field(file, "url")?.into(),
                        sha1: digest.clone(),
                        path: String::new(),
                        size: file["size"].as_u64().unwrap_or(1),
                    },
                    source.clone(),
                ));
                enable.push((source.clone(), dest));
            }
        }
        map.insert(name.into(), project);
        if let Some(deps) = v["dependencies"].as_array() {
            for dep in deps.iter().filter(|d| d["dependency_type"] == "required") {
                let pinned = dep["version_id"].as_str();
                let id = if let Some(id) = dep["project_id"].as_str() {
                    id.to_owned()
                } else {
                    let pin = pinned
                        .filter(|s| valid_id(s))
                        .context("Missing dependency ID")?;
                    let info = http
                        .get(format!("{API}/version/{pin}"))
                        .send()
                        .await?
                        .error_for_status()?
                        .json::<Value>()
                        .await?;
                    field(&info, "project_id")?.to_owned()
                };
                if let Some(prev) = seen.get(&id) {
                    ensure!(
                        pinned.is_none_or(|s| s == prev),
                        "Conflicting dependency: {id}"
                    );
                    continue;
                }
                if let Some((existing, _)) = map.iter().find(|(key, project)| {
                    *project == &id && jar(key).is_ok() && dir.join(key).is_file()
                }) {
                    if pinned.is_none() {
                        continue;
                    }
                    if p.loader == "fabric" {
                        if !source.exists() {
                            download::fetch(http, field(file, "url")?, &digest, &source).await?;
                        }
                        if compatible_fabric(&source, &dir.join(existing)).unwrap_or(false) {
                            continue;
                        }
                    }
                }
                queue.push_back(resolve(http, p, &id, pinned).await?);
            }
        }
    }
    download::batch(progress, http, files).await?;
    for (src, dest) in enable {
        fs::rename(src, dest)?;
    }
    save(dir, &map)
}

pub(crate) fn unpack(path: &Path, dir: &Path) -> Result<Value> {
    use std::io::{self, Read};
    let mut archive = zip::ZipArchive::new(fs::File::open(path)?)?;
    let index: Value = serde_json::from_reader(
        archive
            .by_name("modrinth.index.json")?
            .take(16 * 1024 * 1024),
    )?;
    ensure!(
        index["formatVersion"] == 1 && index["game"] == "minecraft",
        "Invalid Modrinth pack"
    );
    ensure!(archive.len() <= 200_000, "Too many files");
    let mut remaining = 2_u64 << 30;
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let raw = crate::archive::entry_name(&file)?;
            if file.is_dir() {
                continue;
            }
            crate::archive::pack_file(&raw)?;
            let Some(name) = raw.strip_prefix(prefix) else {
                continue;
            };
            let dest = crate::archive::destination(dir, name)?;
            ensure!(
                !file.is_symlink() && file.size() <= remaining,
                "Unsafe override"
            );
            fs::create_dir_all(dest.parent().context("Override folder")?)?;
            let copied = io::copy(
                &mut file.by_ref().take(remaining + 1),
                &mut fs::File::create(dest)?,
            )?;
            remaining = remaining.checked_sub(copied).context("Oversized pack")?;
        }
    }
    Ok(index)
}

fn pack_files(index: &Value, dir: &Path) -> Result<Vec<(download::File, PathBuf)>> {
    let mut files = Vec::new();
    let mut paths = HashSet::new();
    let entries = index["files"].as_array().context("Pack files")?;
    ensure!(entries.len() <= 10_000, "Too many pack files");
    for f in entries {
        let name = field(f, "path")?;
        crate::archive::pack_file(name)?;
        let dest = crate::archive::destination(dir, name)?;
        if f["env"]["client"] == "unsupported" {
            continue;
        }
        ensure!(
            paths.insert(dest.to_string_lossy().to_lowercase()),
            "Duplicate pack file"
        );
        if dest.is_file() {
            continue;
        } // Overrides take precedence.
        let url = f["downloads"]
            .as_array()
            .context("downloads")?
            .iter()
            .filter_map(Value::as_str)
            .find(|s| {
                Url::parse(s).is_ok_and(|u| {
                    u.scheme() == "https"
                        && u.port().is_none()
                        && u.username().is_empty()
                        && u.password().is_none()
                        && matches!(
                            u.host_str(),
                            Some(
                                "cdn.modrinth.com"
                                    | "github.com"
                                    | "raw.githubusercontent.com"
                                    | "gitlab.com"
                                    | "cdn.discordapp.com"
                                    | "resources.download.minecraft.net"
                            )
                        )
                })
            })
            .context("No supported download mirror")?;
        files.push((
            download::File {
                url: url.into(),
                sha1: hash(f)?,
                path: String::new(),
                size: f["fileSize"].as_u64().unwrap_or(1),
            },
            dest,
        ));
    }
    Ok(files)
}

async fn install_pack(
    http: &Client,
    root: &Path,
    p: &Preferences,
    v: &Value,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<Pack> {
    let file = primary(v)?;
    let id = field(v, "id")?;
    ensure!(valid_id(id), "Invalid pack ID");
    let parent = if p.game_dir.is_empty() {
        root
    } else {
        Path::new(&p.game_dir)
    }
    .join("profiles");
    let dest = parent.join(format!("pack-{id}"));
    ensure!(!dest.exists(), "Pack already installed");
    fs::create_dir_all(&parent)?;
    let temp = tempfile::tempdir_in(&parent)?;
    let path = root.join(format!("modrinth/{id}.mrpack"));
    download::fetch(http, field(file, "url")?, &hash(file)?, &path).await?;
    let folder = temp.path().to_owned();
    let index = tokio::task::spawn_blocking(move || unpack(&path, &folder)).await??;
    let deps = &index["dependencies"];
    ensure!(
        deps["minecraft"] == p.version,
        "Incompatible Minecraft version"
    );
    let build = field(
        deps,
        match p.loader.as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            "forge" => "forge",
            _ => "neoforge",
        },
    )?;
    let mut prefs = p.clone();
    prefs.build = build.into();
    prefs.pack = id.into();
    loaders::validate(&prefs)?;
    let pack = Pack {
        id: id.into(),
        project: field(v, "project_id")?.into(),
        name: field(&index, "name")?.into(),
        version: p.version.clone(),
        loader: p.loader.clone(),
        build: build.into(),
    };
    populate_pack(http, &index, temp.path(), progress).await?;
    fs::rename(temp.path(), dest)?;
    Ok(pack)
}

pub(crate) async fn populate_pack(
    http: &Client,
    index: &Value,
    dir: &Path,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<()> {
    let files = pack_files(index, dir)?;
    let mods = dir.join("mods");
    let mut map = Registry::new();
    for (file, path) in &files {
        if path.parent() != Some(&mods) {
            continue;
        }
        let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| jar(s).is_ok())
        else {
            continue;
        };
        if let Some(project) = file
            .url
            .strip_prefix("https://cdn.modrinth.com/data/")
            .and_then(|s| s.split('/').next())
            .filter(|s| valid_id(s))
        {
            map.insert(name.into(), project.into());
        }
    }
    download::batch(progress, http, files).await?;
    let base = dir.to_owned();
    tokio::task::spawn_blocking(move || crate::archive::check_content(&base)).await??;
    if mods.is_dir() {
        save(&mods, &map)?;
    }
    Ok(())
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum IrisStatus {
    Present,
    Installed,
    Disabled,
    Required,
}

async fn ensure_iris(
    http: &Client,
    p: &Preferences,
    dir: &Path,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<IrisStatus> {
    let files = content_files(dir, false)?;
    let mut disabled = false;
    for (name, id) in files {
        if id.as_deref() != Some(IRIS) {
            continue;
        }
        if name.ends_with(".disabled") {
            disabled = true;
        } else {
            return Ok(IrisStatus::Present);
        }
    }
    if disabled {
        return Ok(IrisStatus::Disabled);
    }
    let iris = resolve(http, p, IRIS, None).await?;
    install_jars(http, p, dir, iris, progress).await?;
    Ok(IrisStatus::Installed)
}

async fn install_zip(
    http: &Client,
    dir: &Path,
    p: &Preferences,
    project: &str,
    version: Option<&str>,
    loader: &str,
    progress: impl Fn(u8) -> Result<()>,
) -> Result<()> {
    let v = resolve_for(http, &p.version, loader, project, version).await?;
    let file = primary(&v)?;
    let name = zip_name(field(file, "filename")?)?;
    fs::create_dir_all(dir)?;
    let dest = dir.join(name);
    let mut map = registry(dir)?;
    let digest = hash(file)?;
    ensure!(
        !dest.is_symlink() && map.get(name).is_none_or(|id| id == project),
        "ZIP filename conflict"
    );
    if dest.exists() && !map.contains_key(name) {
        ensure!(
            download::verified(dest.clone(), digest.clone()).await?,
            "Local file conflict: {name}"
        );
    }
    progress(5)?;
    let temp = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
    download::fetch(http, field(file, "url")?, &digest, &temp).await?;
    let path = temp.to_path_buf();
    tokio::task::spawn_blocking(move || crate::archive::check_zip(&path)).await??;
    temp.persist(&dest)?;
    map.insert(name.into(), project.into());
    save(dir, &map)?;
    progress(50)
}

async fn install_shader(
    http: &Client,
    root: &Path,
    p: &Preferences,
    project: &str,
    version: Option<&str>,
    progress: impl Fn(u8) -> Result<()>,
    log: impl Fn(String),
) -> Result<IrisStatus> {
    install_zip(
        http,
        &shader_dir(root, p)?,
        p,
        project,
        version,
        "iris",
        &progress,
    )
    .await?;
    // The ZIP remains usable if no compatible Iris build is available.
    let iris = ensure_iris(http, p, &mods_dir(root, p)?, |n| progress(50 + n / 2)).await;
    Ok(iris.unwrap_or_else(|e| {
        log(format!("Iris: {e:#}"));
        IrisStatus::Required
    }))
}

const E4MC: &str = "qANg5Jrr";
const OFFLINE_LAN: &str = "pimmstPB";

fn enabled_public_tunnel(name: &str, project: Option<&str>) -> bool {
    name.to_ascii_lowercase().ends_with(".jar") && project == Some(E4MC)
}

/// Refuse to load an enabled e4mc left by an earlier public-hosting flow.
pub(crate) fn check_no_public_tunnel(root: &Path, prefs: &Preferences) -> Result<()> {
    if prefs.loader != "vanilla" {
        let dir = mods_dir(root, prefs)?;
        for (name, project) in content_files(&dir, false)? {
            if enabled_public_tunnel(&name, project.as_deref()) {
                anyhow::bail!("Disable e4mc in this profile before playing: offline accounts cannot host publicly");
            }
        }
    }
    Ok(())
}

async fn install(
    app: &AppHandle,
    store: &Store,
    p: &Preferences,
    project: &str,
    version: Option<&str>,
    kind: &str,
) -> Result<Option<IrisStatus>> {
    let id = loaders::id(p);
    let progress = |n| publish(app, "downloading", n, &id);
    progress(0)?;
    let http = download::client()?;
    if kind == "resourcepack" {
        install_zip(
            &http,
            &resource_dir(&store.minecraft, p)?,
            p,
            project,
            version,
            "minecraft",
            progress,
        )
        .await?;
        publish(app, "idle", 100, &id)?;
        return Ok(None);
    }
    if kind == "shader" {
        let status = install_shader(
            &http,
            &store.minecraft,
            p,
            project,
            version,
            progress,
            |msg| {
                let _ = app.emit("game:log", msg);
            },
        )
        .await?;
        publish(app, "idle", 100, &id)?;
        return Ok(Some(status));
    }
    let v = resolve(&http, p, project, version).await?;
    let file = primary(&v)?;
    if field(file, "filename")?.ends_with(".mrpack") {
        let pack = install_pack(&http, &store.minecraft, p, &v, progress).await?;
        let mut state = store.lock().map_err(anyhow::Error::msg)?;
        let mut next = state.profile.clone();
        next.prefs.build = pack.build.clone();
        next.prefs.pack = pack.id.clone();
        next.prefs.instance.clear();
        next.prefs.memory = next.prefs.base_memory;
        next.packs.push(pack);
        store.commit(&mut state, next).map_err(anyhow::Error::msg)?;
    } else {
        install_jars(&http, p, &mods_dir(&store.minecraft, p)?, v, progress).await?;
    }
    publish(app, "idle", 100, &id)?;
    Ok(None)
}

#[tauri::command]
pub(crate) async fn install_modrinth_project(
    app: AppHandle,
    store: State<'_, Store>,
    project_id: String,
    version_id: Option<String>,
    project_type: Option<String>,
    target_profile_dir: String,
) -> crate::Result<Option<IrisStatus>> {
    let prefs = {
        let mut state = store.lock()?;
        let prefs = state.profile.prefs.clone();
        super::validate_settings(&prefs)?;
        if state.busy
            || token(&prefs) != target_profile_dir
            || (project_type.as_deref() != Some("resourcepack")
                && !matches!(
                    prefs.loader.as_str(),
                    "fabric" | "neoforge" | "forge" | "quilt"
                ))
        {
            return Err("Profile busy or changed".into());
        }
        state.busy = true;
        prefs
    };
    let result = install(
        &app,
        &store,
        &prefs,
        &project_id,
        version_id.as_deref(),
        project_type.as_deref().unwrap_or("mod"),
    )
    .await;
    store.lock()?.busy = false;
    if let Err(e) = &result {
        let _ = app.emit("game:log", format!("{e:#}"));
        let _ = publish(&app, "error", 0, &loaders::id(&prefs));
    }
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_tunnel_mod_does_not_block_normal_play() {
        assert!(enabled_public_tunnel("multiplayer.jar", Some(E4MC)));
        assert!(!enabled_public_tunnel("multiplayer.jar.disabled", Some(E4MC)));
        assert!(!enabled_public_tunnel("unrelated.jar", Some(OFFLINE_LAN)));
    }

    #[test]
    fn identifies_renamed_world_mods() -> Result<()> {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        for (id, project) in [("e4mc", E4MC), ("offlinelan", OFFLINE_LAN)] {
            let path = dir.path().join("renamed.jar");
            let mut archive = zip::ZipWriter::new(fs::File::create(&path)?);
            archive.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
            archive.write_all(json!({"id":id}).to_string().as_bytes())?;
            archive.finish()?;
            assert_eq!(identify_mod(&path).as_deref(), Some(project));
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Downloads a Modrinth modpack to a temporary profile"]
    async fn pack_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut p = Preferences {
            loader: "fabric".into(),
            build: "0.16.14".into(),
            ..Default::default()
        };
        let http = download::client()?;
        let v = resolve(&http, &p, "ddF4bxsz", None).await?;
        let pack = install_pack(&http, tmp.path(), &p, &v, |_| Ok(())).await?;
        let before = directory(tmp.path(), &p)?;
        p.pack = pack.id;
        p.build = pack.build;
        let after = directory(tmp.path(), &p)?;
        assert_ne!(before, after);
        let count = fs::read_dir(after.join("mods"))?.count();
        assert!(!registry(&after.join("mods"))?.is_empty());
        assert!(count > 1);
        println!("{}: {count} files, loader {}", pack.name, p.build);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Installs a shader, Iris and Sodium in temporary Fabric and NeoForge instances"]
    async fn shaders_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let http = download::client()?;
        for (loader, build) in [("fabric", "0.20.1"), ("neoforge", "21.1.262")] {
            let p = Preferences {
                loader: loader.into(),
                build: build.into(),
                instance: uuid::Uuid::new_v4().to_string(),
                ..Default::default()
            };
            let root = tmp.path();
            let base = root.join("instances").join(&p.instance);
            fs::create_dir_all(&base)?;
            let rec = search(
                String::new(),
                "recommendations".into(),
                p.version.clone(),
                p.loader.clone(),
                0,
            )
            .await?;
            let hits = rec["hits"].as_array().context("recommendations")?;
            assert!(hits.iter().any(|h| h["project_id"] == IRIS));
            assert!(hits
                .iter()
                .all(|h| RECOMMENDED.iter().any(|(_, id)| h["project_id"] == *id)));
            let result = search(
                "Complementary Reimagined".into(),
                "shader".into(),
                p.version.clone(),
                p.loader.clone(),
                0,
            )
            .await?;
            let project = field(&result["hits"][0], "project_id")?;
            let status = install_shader(
                &http,
                root,
                &p,
                project,
                None,
                |_| Ok(()),
                |msg| println!("{msg}"),
            )
            .await?;
            assert_eq!(status, IrisStatus::Installed);
            let shaders = content_files(&base.join("shaderpacks"), true)?;
            let mods = base.join("mods");
            let jars = content_files(&mods, false)?;
            println!(
                "{loader} {} recommendations, {jars:?}, {shaders:?}",
                hits.len()
            );
            assert_eq!(shaders.len(), 1);
            assert_eq!(shaders[0].1.as_deref(), Some(project));
            assert!(jars.iter().any(|(_, id)| id.as_deref() == Some("AANobbMI")));
            let iris = &jars
                .iter()
                .find(|(_, id)| id.as_deref() == Some(IRIS))
                .context("Iris")?
                .0;
            fs::remove_file(mods.join(".foxy.json"))?;
            assert_eq!(
                install_shader(&http, root, &p, project, None, |_| Ok(()), |_| {}).await?,
                IrisStatus::Present
            );
            fs::rename(mods.join(iris), mods.join(format!("{iris}.disabled")))?;
            assert_eq!(
                ensure_iris(&http, &p, &mods, |_| Ok(())).await?,
                IrisStatus::Disabled
            );
            let store = Store {
                minecraft: root.into(),
                folder: root.into(),
                inner: std::sync::Mutex::new(crate::Inner {
                    busy: false,
                    profile: crate::Profile {
                        prefs: p.clone(),
                        ..Default::default()
                    },
                    status: Default::default(),
                }),
            };
            let name = &shaders[0].0;
            assert!(remove_zip(&store, "wrong", name, false).is_err());
            remove_zip(&store, &token(&p), name, false)?;
            assert!(content_files(&base.join("shaderpacks"), true)?.is_empty());
            assert_eq!(content_files(&mods, false)?.len(), jars.len());
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Installs and removes a real resource pack in a temporary Vanilla instance"]
    async fn resources_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let p = Preferences {
            instance: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        let dir = root
            .join("instances")
            .join(&p.instance)
            .join("resourcepacks");
        fs::create_dir_all(&dir)?;
        let result = search(
            "Fresh Animations".into(),
            "resourcepack".into(),
            p.version.clone(),
            p.loader.clone(),
            0,
        )
        .await?;
        let project = field(&result["hits"][0], "project_id")?;
        assert_eq!(resource_dir(root, &p)?, dir);
        install_zip(
            &download::client()?,
            &dir,
            &p,
            project,
            None,
            "minecraft",
            |_| Ok(()),
        )
        .await?;
        let files = content_files(&dir, true)?;
        assert_eq!(files[0].1.as_deref(), Some(project));
        let store = Store {
            minecraft: root.into(),
            folder: root.into(),
            inner: std::sync::Mutex::new(crate::Inner {
                busy: false,
                profile: crate::Profile {
                    prefs: p.clone(),
                    ..Default::default()
                },
                status: Default::default(),
            }),
        };
        assert!(remove_zip(&store, "other", &files[0].0, true).is_err());
        remove_zip(&store, &token(&p), &files[0].0, true)?;
        assert!(content_files(&dir, true)?.is_empty());
        Ok(())
    }

    #[test]
    fn shader_paths() {
        for name in [
            "../other.zip",
            "nested/test.zip",
            "C:\\mods\\test.zip",
            "file.jar",
            "bad.zip:stream",
            "CON.zip",
        ] {
            assert!(zip_name(name).is_err(), "{name}");
        }
        assert!(zip_name("My shader (1).ZIP").is_ok());
    }

    #[test]
    fn registry_restores_deleted_index_without_changing_mods() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let map = Registry::from([("mod.jar".into(), "project".into())]);
        fs::write(root.join("mod.jar"), b"untouched")?;
        save(root, &map)?;
        fs::remove_file(root.join(".foxy.json"))?;
        assert_eq!(registry(root)?, map);
        assert_eq!(fs::read(root.join("mod.jar"))?, b"untouched");
        Ok(())
    }

    #[test]
    fn manage_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = Preferences {
            loader: "fabric".into(),
            build: "0.16.14".into(),
            ..Default::default()
        };
        let store = Store {
            minecraft: temp.path().to_owned(),
            folder: temp.path().to_owned(),
            inner: std::sync::Mutex::new(crate::Inner {
                busy: false,
                profile: crate::Profile {
                    prefs: p.clone(),
                    ..Default::default()
                },
                status: Default::default(),
            }),
        };
        let dir = mods_dir(temp.path(), &p)?;
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("a.jar"), "original")?;
        assert!(change(&store, "wrong".into(), "a.jar".into(), true).is_err());
        change(&store, token(&p), "a.jar".into(), false)?;
        assert!(dir.join("a.jar.disabled").exists());
        change(&store, token(&p), "a.jar.disabled".into(), false)?;
        assert_eq!(fs::read(dir.join("a.jar"))?, b"original");
        change(&store, token(&p), "a.jar".into(), true)?;
        assert!(!dir.join("a.jar").exists());
        Ok(())
    }

    #[test]
    fn rejects_pack_executables() {
        for ext in [
            "exe", "MSI", "bat", "cmd", "Ps1", "vbs", "scr", "dll", "so", "dylib",
        ] {
            let index = serde_json::json!({"files":[{
                "path":format!("config/bad.{ext}"),
                "env":{"client":"unsupported"}
            }]});
            assert!(pack_files(&index, Path::new("instance")).is_err());
        }
    }

    #[test]
    fn overrides() -> Result<()> {
        use std::io::Write;
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.mrpack");
        let mut archive = zip::ZipWriter::new(fs::File::create(&path)?);
        let opts = zip::write::SimpleFileOptions::default();
        archive.start_file("modrinth.index.json", opts)?;
        archive.write_all(br#"{"formatVersion":1,"game":"minecraft","files":[{"path":"server.jar","env":{"client":"unsupported"}}]}"#)?;
        for prefix in ["client-overrides", "overrides", "server-overrides"] {
            archive.start_file(format!("{prefix}/config/test.txt"), opts)?;
            archive.write_all(prefix.as_bytes())?;
        }
        archive.finish()?;
        let index = unpack(&path, tmp.path())?;
        assert!(pack_files(&index, tmp.path())?.is_empty());
        assert_eq!(
            fs::read_to_string(tmp.path().join("config/test.txt"))?,
            "client-overrides"
        );
        Ok(())
    }

    #[test]
    fn archive_paths() {
        for name in [
            "../outside",
            "C:/unsafe",
            "mods/a.jar:stream",
            "mods/.. /x",
            "mods/CON.txt",
            "/bad",
            "mods/../x",
        ] {
            assert!(safe_path(name).is_err(), "{name}");
        }
        assert!(jar("a.jar.disabled").is_ok());
        assert!(jar("mods/a.jar").is_err());
    }

    #[test]
    fn fabric_version_ranges() {
        assert!(accepts_version(&json!("=0.8.x"), "0.8.15+mc1.21.1"));
        assert!(accepts_version(&json!("3.X"), "3.6"));
        assert!(!accepts_version(&json!("3.X"), "30.6"));
        assert!(accepts_version(&json!(["0.5.x"]), "0.5.12-beta.2+mc1.20.1"));
        let req = json!(["0.8.x"]);
        assert!(accepts_version(&req, "0.8.15+mc1.21.1"));
        for v in ["0.80.15", "0.6.8", "0.8.0-beta", "0.8", "1.8.13"] {
            assert!(!accepts_version(&req, v));
        }
        assert!(!accepts_version(&Value::Null, "0.8.15"));
        for (pred, yes, no) in [
            ("=0.8.15+mc1.21.1", "0.8.15+mc1.21.1", "0.8.13+mc1.21.1"),
            ("[0.8.15+mc1.21.1]", "0.8.15+mc1.21.1", "0.8.13+mc1.21.1"),
            ("0.8.15", "0.8.15+mc1.21.1", "0.8.13+mc1.21.1"),
            (">=25", "25", "21"),
            (">=0.8.15", "0.8.16+mc1.21.1", "0.8.13+mc1.21.1"),
            ("*", "anything", "anything"),
        ] {
            assert!(accepts_version(&json!(pred), yes), "{pred} vs {yes}");
            if yes != no {
                assert!(!accepts_version(&json!(pred), no), "{pred} vs {no}");
            }
        }
        assert!(accepts_version(&json!("[0.8.0,0.9.0)"), "0.8.15+mc1.21.1"));
        assert!(!accepts_version(&json!("[0.8.0,0.9.0)"), "0.9.0"));
        assert!(!accepts_version(
            &json!("(0.8.15,0.9.0)"),
            "0.8.15+mc1.21.1"
        ));
        assert!(!accepts_version(&json!("=0.8.15+mc1.21.1"), "0.8.15"));
        assert!(!accepts_version(
            &json!("=0.8.15+mc1.21.1"),
            "0.8.15+mc1.21.2"
        ));
        assert!(accepts_version(&json!("~3.6"), "3.6.8"));
        assert!(!accepts_version(&json!("~3.6"), "3.7.0"));
        assert!(!accepts_version(&json!("^18446744073709551615"), "1"));
        assert!(!accepts_version(&json!("^3.6.0"), "4.0.0-beta"));
        assert!(accepts_version(&json!("~0.8.15"), "0.8.20"));
        assert!(!accepts_version(&json!("~0.8.15"), "0.9.0"));
        assert!(accepts_version(&json!("^3.6.0"), "3.8.2+1.21.1"));
        assert!(!accepts_version(&json!("^3.6.0"), "4.0.0"));
        assert!(accepts_version(&json!("^1.4.0"), "1.4.0+1.21"));
        assert!(accepts_version(&json!("^0.8.15"), "0.8.20"));
        assert!(!accepts_version(&json!("^0.8.15"), "0.9.0"));
        assert!(accepts_version(&json!(">= 6.6.3 < 6.7"), "6.6.3"));
        assert!(accepts_version(&json!(">=6.6.3 <6.7"), "6.6.3"));
        assert!(!accepts_version(&json!(">=6.6.3 <6.7"), "6.7.0"));
        assert!(!accepts_version(&json!(">=6.6.3 <6.7"), "6.6.2"));
        assert!(accepts_version(&json!(">=1.21.1 <1.22"), "1.21.1"));
    }

    #[tokio::test]
    #[ignore = "Downloads Iris and Sodium from Modrinth into a temporary test profile"]
    async fn iris_existing_sodium() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let prefs = Preferences {
            loader: "fabric".into(),
            build: "0.20.1".into(),
            ..Default::default()
        };
        let dir = mods_dir(tmp.path(), &prefs)?;
        let http = download::client()?;
        let sodium = resolve(&http, &prefs, "AANobbMI", Some("P6SEPTir")).await?;
        let sodium_name = field(primary(&sodium)?, "filename")?.to_owned();
        install_jars(&http, &prefs, &dir, sodium, |_| Ok(())).await?;
        let before = fs::read(dir.join(&sodium_name))?;
        // Iris 1.8.7 requires an older branch of Sodium.
        let old = resolve(&http, &prefs, "YL57xq9U", Some("A99vfwJc")).await?;
        let result = install_jars(&http, &prefs, &dir, old, |_| Ok(())).await;
        assert!(result.is_err_and(|e| e.to_string().contains("Mod conflict")));
        assert_eq!(fs::read_dir(&dir)?.count(), 2);
        let iris = resolve(&http, &prefs, "YL57xq9U", Some("bAo1Qhte")).await?;
        let iris_name = field(primary(&iris)?, "filename")?.to_owned();
        install_jars(&http, &prefs, &dir, iris, |_| Ok(())).await?;
        assert_eq!(before, fs::read(dir.join(&sodium_name))?);
        assert!(dir.join(iris_name).is_file());
        assert_eq!(registry(&dir)?.len(), 2);
        assert_eq!(fs::read_dir(&dir)?.count(), 3);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Downloads a real Modrinth project and dependencies to a temporary folder"]
    async fn modrinth_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = Preferences {
            loader: "fabric".into(),
            build: "0.16.14".into(),
            ..Default::default()
        };
        let data = search(
            "continuity".into(),
            "mod".into(),
            p.version.clone(),
            p.loader.clone(),
            0,
        )
        .await?;
        let http = download::client()?;
        let project = field(&data["hits"][0], "project_id")?;
        let v = resolve(&http, &p, project, None).await?;
        let dir = mods_dir(tmp.path(), &p)?;
        install_jars(&http, &p, &dir, v, |_| Ok(())).await?;
        let map = registry(&dir)?;
        println!("{map:?}");
        assert!(map.values().any(|id| id == project));
        assert!(map.values().any(|id| id == "P7dR8mSH"));
        Ok(())
    }
}
