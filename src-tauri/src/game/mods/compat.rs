use super::*;
use sha1::{Digest, Sha1};
use std::future::Future;
use std::io::{self, Cursor, Read};
use tokio::task::spawn_blocking;

#[derive(Default, Serialize, Clone, Debug, PartialEq)]
pub(crate) struct Report {
    warnings: Vec<String>,
    ready: Vec<String>,
    updated: Vec<String>,
    dependencies: Vec<String>,
    incompatible: Vec<String>,
    duplicates: Vec<String>,
    unknown: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub report: Report,
    hashes: BTreeMap<String, String>,
    // Preserve project IDs for renamed files, including disabled duplicates.
    projects: Registry,
    replaced: HashSet<String>,
    inspected: Option<tempfile::TempDir>,
    downloads: BTreeMap<String, download::File>,
}

fn scan(dir: &Path) -> Result<BTreeMap<String, String>> {
    scan_with_progress(dir, None)
}

fn scan_with_progress(dir: &Path, app: Option<&AppHandle>) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    if !dir.try_exists()? {
        return Ok(hashes);
    }
    let mut jars = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            continue;
        }
        ensure!(
            entry.file_type()?.is_file(),
            "Invalid JAR: {}",
            path.display()
        );
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid JAR name"))?;
        jars.push((name, path));
    }
    let total = jars.len();
    for (i, (name, path)) in jars.into_iter().enumerate() {
        if let Some(app) = app {
            let _ = app.emit(
                "mods:audit-progress",
                format!(
                    "Checking {}/{total}: {}...",
                    i + 1,
                    name.trim_end_matches(".jar")
                ),
            );
        }
        let mut sha = Sha1::new();
        io::copy(&mut fs::File::open(&path)?, &mut sha)?;
        hashes.insert(name, format!("{:x}", sha.finalize()));
    }
    Ok(hashes)
}

pub(crate) async fn lookup(
    http: &Client,
    hashes: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    let mut unique: Vec<_> = hashes.values().collect();
    unique.sort_unstable();
    unique.dedup();
    for chunk in unique.chunks(100) {
        let found = http
            .post(format!("{API}/version_files"))
            .json(&json!({"hashes":chunk, "algorithm":"sha1"}))
            .send()
            .await?
            .error_for_status()?
            .json::<BTreeMap<String, Value>>()
            .await?;
        result.extend(found);
    }
    Ok(result)
}

impl Plan {
    pub fn changes_files(&self) -> bool {
        !self.downloads.is_empty()
            || !self.report.duplicates.is_empty()
            || !self.report.incompatible.is_empty()
    }

    fn group(&mut self, versions: &BTreeMap<String, Value>, migrate: bool) -> Result<Registry> {
        let mut roots = Registry::new();
        for (name, digest) in &self.hashes {
            let Some(v) = versions.get(digest) else {
                self.report.unknown.push(name.clone());
                if migrate {
                    self.report.incompatible.push(name.clone());
                }
                continue;
            };
            let project = field(v, "project_id")?.to_owned();
            let published = chrono::DateTime::parse_from_rfc3339(field(v, "date_published")?)?;
            self.projects.insert(name.clone(), project.clone());
            if let Some(prev) = roots.get_mut(&project) {
                let other = &versions[&self.hashes[prev]];
                if published
                    > chrono::DateTime::parse_from_rfc3339(field(other, "date_published")?)?
                {
                    self.report
                        .duplicates
                        .push(std::mem::replace(prev, name.clone()));
                } else {
                    self.report.duplicates.push(name.clone());
                }
            } else {
                roots.insert(project, name.clone());
            }
        }
        Ok(roots)
    }

    fn install(&mut self, v: &Value, old: Option<&String>) -> Result<()> {
        let file = primary(v)?;
        let name = jar(field(file, "filename")?)?;
        ensure!(!name.ends_with(".disabled"), "Expected JAR");
        let project = field(v, "project_id")?;
        ensure!(
            !self.downloads.contains_key(name),
            "Conflicting mod filename: {name}"
        );
        self.downloads.insert(
            name.into(),
            download::File {
                url: field(file, "url")?.into(),
                sha1: hash(file)?,
                path: String::new(),
                size: file["size"].as_u64().unwrap_or(1),
            },
        );
        self.projects.insert(name.into(), project.into());
        if let Some(old) = old {
            self.replaced.insert(old.clone());
            self.report.updated.push(format!("{old} → {name}"));
        } else {
            self.report.dependencies.push(name.into());
        }
        Ok(())
    }

    pub async fn verify(&self, dir: PathBuf) -> Result<()> {
        ensure!(
            spawn_blocking(move || scan(&dir)).await?? == self.hashes,
            "Mods changed, preview again"
        );
        Ok(())
    }

    // Work only on a private copy. A failed download or a collision leaves the live folder intact.
    pub async fn stage(&self, dir: &Path) -> Result<()> {
        self.verify(dir.to_owned()).await?;
        let mut map = registry(dir)?;
        map.extend(self.projects.clone());
        for name in &self.replaced {
            fs::remove_file(dir.join(name))?;
            if !self.downloads.contains_key(name) {
                map.remove(name);
            }
        }
        for name in self
            .report
            .duplicates
            .iter()
            .chain(&self.report.incompatible)
        {
            let mut base = name.clone();
            let mut n = 1;
            while dir.join(format!("{base}.disabled")).try_exists()?
                || self.downloads.contains_key(&base)
                || (base != *name && dir.join(&base).try_exists()?)
            {
                base = format!("{}-{n}.jar", &name[..name.len() - 4]);
                n += 1;
            }
            fs::rename(dir.join(name), dir.join(format!("{base}.disabled")))?;
            if let Some(id) = self.projects.get(name) {
                map.insert(base, id.clone());
            }
        }
        let mut files = Vec::new();
        let mut names = HashSet::new();
        for (name, file) in &self.downloads {
            let path = dir.join(name);
            ensure!(
                !path.try_exists()? && names.insert(name.to_lowercase()),
                "Local file conflict: {name}"
            );
            let off = dir.join(format!("{name}.disabled"));
            if off.try_exists()? {
                ensure!(
                    download::verified(off.clone(), file.sha1.clone()).await?,
                    "Conflicting disabled mod: {name}"
                );
                fs::rename(off, path)?;
            } else if let Some(cached) = self
                .inspected
                .as_ref()
                .map(|dir| dir.path().join(&file.sha1))
                .filter(|p| p.is_file())
            {
                fs::copy(cached, &path)?;
                ensure!(
                    download::verified(path, file.sha1.clone()).await?,
                    "Checksum mismatch"
                );
            } else {
                files.push((file.clone(), path));
            }
        }
        download::batch(|_| Ok(()), &audit_client()?, files).await?;
        save(dir, &map)
    }
}

// Drop projects whose required libraries are unavailable, then prune libraries
// reachable only from dropped mods. Cycles with all members present are valid.
fn reachable(roots: &Registry, edges: &BTreeMap<String, Vec<String>>) -> HashSet<String> {
    let mut valid: HashSet<_> = edges.keys().cloned().collect();
    loop {
        let before = valid.len();
        for (project, required) in edges {
            if required.iter().any(|id| !valid.contains(id)) {
                valid.remove(project);
            }
        }
        if valid.len() == before {
            break;
        }
    }
    let mut keep = HashSet::new();
    let mut todo: Vec<_> = roots.keys().collect();
    while let Some(id) = todo.pop() {
        if valid.contains(id) && keep.insert(id.clone()) {
            todo.extend(&edges[id]);
        }
    }
    keep
}

async fn dependencies(
    http: &Client,
    p: &Preferences,
    roots: &Registry,
    selected: &mut BTreeMap<String, Value>,
    verified: &HashSet<(String, String)>,
    disabled: &HashSet<String>,
) -> Result<()> {
    let mut queue: VecDeque<_> = selected.keys().cloned().collect();
    let mut edges = BTreeMap::new();
    let mut pins = Registry::new();
    let mut missing = HashSet::new();
    while let Some(project) = queue.pop_front() {
        let Some(version) = selected.get(&project) else {
            continue;
        };
        let owner_version = field(version, "id")?.to_owned();
        let deps = version["dependencies"]
            .as_array()
            .context("Missing Modrinth dependencies")?
            .clone();
        let mut required = Vec::new();
        let mut unavailable = false;
        for dep in deps.iter().filter(|d| d["dependency_type"] == "required") {
            let pin = dep["version_id"].as_str();
            let mut id = dep["project_id"].as_str();
            let mut exact = None;
            if id.is_none() {
                let ver = pin
                    .filter(|s| valid_id(s))
                    .context("Missing dependency ID")?;
                exact = Some(
                    http.get(format!("{API}/version/{ver}"))
                        .send()
                        .await?
                        .error_for_status()?
                        .json::<Value>()
                        .await?,
                );
                id = exact.as_ref().and_then(|v| v["project_id"].as_str());
            }
            let id = id.context("Missing project ID")?.to_owned();
            required.push(id.clone());
            if disabled.contains(&id) {
                unavailable = true;
                continue;
            }
            // A Modrinth version_id can be narrower than the actual loader
            // predicate. Keep a pair validated against both JAR manifests.
            if let Some(target) = selected.get(&id) {
                let pair = (owner_version.clone(), field(target, "id")?.to_owned());
                if verified.contains(&pair) {
                    continue;
                }
            }
            if let Some(pin) = pin {
                if let Some(prev) = pins.insert(id.clone(), pin.to_owned()) {
                    ensure!(
                        prev == pin,
                        "Conflicting dependency versions: {id} ({prev}, {pin})"
                    );
                    unavailable |= missing.contains(&id);
                    continue;
                }
            } else if missing.contains(&id) || pins.contains_key(&id) {
                continue;
            }
            if selected
                .get(&id)
                .is_some_and(|v| pin.is_none_or(|s| v["id"] == s))
            {
                continue;
            }
            let candidate = match exact {
                Some(v) => Some(v)
                    .filter(|v| supports(v, &p.version, &p.loader) && v["id"] == dep["version_id"]),
                None => compatible_version(http, &p.version, &p.loader, &id, pin).await?,
            };
            if let Some(v) = candidate {
                missing.remove(&id);
                selected.insert(id.clone(), v);
                queue.push_back(id);
            } else {
                // An unavailable pin excludes its parent, even when a different version exists.
                unavailable |= pin.is_some();
                missing.insert(id);
            }
        }
        if unavailable {
            edges.remove(&project);
        } else {
            edges.insert(project, required);
        }
    }
    let keep = reachable(roots, &edges);
    selected.retain(|id, _| keep.contains(id));
    Ok(())
}

// Launcher Java by game era, mirroring `java::required` for the eras Mojang
// has shipped (1.17 is bumped from 16 to 17 there, 26.x moved to 25).
fn java_major(version: &str) -> u64 {
    let nums: Vec<u64> = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    let cmp = |target: &[u64]| -> std::cmp::Ordering {
        use std::cmp::Ordering;
        for i in 0..target.len().max(nums.len()) {
            let ord = nums
                .get(i)
                .copied()
                .unwrap_or(0)
                .cmp(&target.get(i).copied().unwrap_or(0));
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    };
    use std::cmp::Ordering::Less;
    if cmp(&[26]) != Less {
        25
    } else if cmp(&[1, 20, 5]) != Less {
        21
    } else if cmp(&[1, 17]) != Less {
        17
    } else {
        8
    }
}

#[derive(Default, Clone)]
struct FabricInfo {
    manifest: Value,
    java_preds: Vec<Value>,
    nested_ids: Vec<String>,
}

impl FabricInfo {
    fn supports_java(&self, java: &str) -> bool {
        self.java_preds.iter().all(|pred| accepts_version(pred, java))
    }
}

const MAX_JAR: u64 = 64 * 1024 * 1024;

fn read_fabric<R: Read + io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    depth: usize,
    remaining: &mut u64,
) -> Result<FabricInfo> {
    ensure!(depth <= 8, "Too many nested JAR levels");
    let outer = zip.by_name("fabric.mod.json")?;
    ensure!(outer.size() <= 1024 * 1024, "Oversized fabric.mod.json");
    let manifest: Value = serde_json::from_reader(outer.take(1024 * 1024))?;
    let mut info = FabricInfo {
        manifest,
        ..Default::default()
    };
    let java = &info.manifest["depends"]["java"];
    if !java.is_null() {
        info.java_preds.push(java.clone());
    }
    let names: Vec<_> = match info.manifest["jars"].as_array() {
        Some(jars) => jars
            .iter()
            .filter_map(|j| j["file"].as_str())
            .map(str::to_owned)
            .collect(),
        None => {
            let mut names = Vec::new();
            for name in zip.file_names() {
                let name = name?;
                if name.starts_with("META-INF/jars/") && name.ends_with(".jar") {
                    names.push(name.into_owned());
                }
            }
            names
        }
    };
    for name in names {
        let entry = zip.by_name(&name)?;
        let size = entry.size();
        ensure!(size <= *remaining, "Oversized nested JARs");
        *remaining -= size;
        let mut bytes = Vec::new();
        entry.take(size + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 == size, "Invalid nested JAR");
        let mut inner = zip::ZipArchive::new(Cursor::new(bytes))?;
        if inner.index_for_name("fabric.mod.json").is_none() {
            continue;
        }
        let child = read_fabric(&mut inner, depth + 1, remaining)?;
        if let Some(id) = child.manifest["id"].as_str() {
            info.nested_ids.push(id.to_owned());
        }
        info.nested_ids.extend(child.nested_ids);
        info.java_preds.extend(child.java_preds);
    }
    Ok(info)
}

fn local_fabric(path: &Path) -> Result<Option<FabricInfo>> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    if zip.index_for_name("fabric.mod.json").is_none() {
        return Ok(None);
    }
    read_fabric(&mut zip, 0, &mut (2 * MAX_JAR)).map(Some)
}

#[derive(Clone)]
struct Candidate {
    version: Value,
    info: FabricInfo,
}

struct Conflict {
    project: String,
    current: String,
    id: String,
    java: String,
    // (dependent project, predicate, is a breaks rule)
    rules: Vec<(String, Value, bool)>,
}

impl Conflict {
    fn accepts(&self, info: &FabricInfo) -> bool {
        info.manifest["id"] == self.id
            && info.manifest["version"].as_str().is_some_and(|v| {
                !v.is_empty()
                    && self
                        .rules
                        .iter()
                        .all(|(_, pred, breaks)| accepts_version(pred, v) != *breaks)
            })
            && info.supports_java(&self.java)
    }
}

fn audit_client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .user_agent("FoxyLauncher/1.0")
        .timeout(std::time::Duration::from_secs(8))
        .build()?)
}

fn newest(mut versions: Vec<Value>, current: &str) -> Vec<Value> {
    versions.retain(|v| v["id"] != current);
    versions.sort_by_cached_key(|v| {
        std::cmp::Reverse(
            v["date_published"]
                .as_str()
                .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok()),
        )
    });
    versions.truncate(5);
    versions
}

async fn inspect_candidate(http: &Client, version: &Value, cache: &Path) -> Result<FabricInfo> {
    let file = primary(version)?;
    let path = cache.join(hash(file)?);
    let mut response = http
        .get(field(file, "url")?)
        .send()
        .await?
        .error_for_status()?;
    ensure!(
        response.content_length().unwrap_or(0) <= MAX_JAR,
        "Oversized mod JAR"
    );
    use tokio::io::AsyncWriteExt;
    let mut out = tokio::fs::File::create(&path).await?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len();
        ensure!(size <= MAX_JAR as usize, "Oversized mod JAR");
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    drop(out);
    ensure!(
        download::verified(path.clone(), hash(file)?).await?,
        "Checksum mismatch"
    );
    spawn_blocking(move || local_fabric(&path)?.context("Missing fabric.mod.json")).await?
}

async fn modrinth_candidate(
    http: &Client,
    p: &Preferences,
    conflict: Conflict,
    cache: &Path,
    app: Option<&AppHandle>,
) -> Result<Option<Candidate>> {
    if let Some(app) = app {
        let _ = app.emit(
            "mods:audit-progress",
            format!("Modrinth: {}...", conflict.id),
        );
    }
    let versions = compatible_versions(http, &p.version, &p.loader, &conflict.project).await?;
    let versions = newest(versions, &conflict.current);
    let mut failure = None;
    for (i, version) in versions.iter().enumerate() {
        if let Some(app) = app {
            let _ = app.emit(
                "mods:audit-progress",
                format!("Checking {}/{}: {}...", i + 1, versions.len(), conflict.id),
            );
        }
        match inspect_candidate(http, version, cache).await {
            Ok(info) if conflict.accepts(&info) => {
                return Ok(Some(Candidate {
                    version: version.clone(),
                    info,
                }))
            }
            Ok(_) => {}
            Err(e) => failure = Some(e),
        }
        let _ = tokio::fs::remove_file(cache.join(hash(primary(version)?)?)).await;
    }
    // Never interpret a timeout or an unreadable manifest as proof of incompatibility.
    match failure {
        Some(e) => Err(e.context(conflict.id)),
        None => Ok(None),
    }
}

// Fabric predicates live in each JAR's fabric.mod.json, not in Modrinth
// metadata: exact/range pins between mods (`sodium =0.8.15+mc1.21.1`) and the
// `java` requirement. Update wins over disable: first look for a Modrinth
// version satisfying every pin and the launcher Java (submodules included,
// since replacing the parent JAR replaces its nested JARs); only when none
// exists, drop the mod itself (Java) or its dependents (pins) and cascade.
async fn fabric_fix<F: Future<Output = Result<Option<Candidate>>>>(
    p: &Preferences,
    dir: &Path,
    roots: &Registry,
    selected: &mut BTreeMap<String, Value>,
    mut fetch: impl FnMut(Conflict) -> F,
) -> Result<HashSet<(String, String)>> {
    let mut local = BTreeMap::new();
    let mut by_id = Registry::new();
    for (project, name) in roots {
        if !selected.contains_key(project) {
            continue;
        }
        if let Some(info) = local_fabric(&dir.join(name)).with_context(|| name.clone())? {
            if let Some(id) = info.manifest["id"].as_str() {
                by_id.insert(id.to_owned(), project.clone());
                local.insert(project.clone(), info);
            }
        }
    }
    let java = java_major(&p.version).to_string();
    let mut checked = HashSet::new();
    // Re-evaluate rules after each replacement. The new manifest may change
    // both the dependency pins and the set of bundled providers.
    loop {
        let mut changed = false;
        let mut constraints: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for (owner, source) in &local {
            if !selected.contains_key(owner) {
                continue;
            }
            for key in ["depends", "breaks"] {
                if let Some(entries) = source.manifest[key].as_object() {
                    for (id, pred) in entries {
                        if by_id.get(id).is_some_and(|target| target != owner) {
                            constraints.entry(id.clone()).or_default().push((
                                owner.clone(),
                                pred.clone(),
                                key == "breaks",
                            ));
                        }
                    }
                }
            }
        }
        // Resolve Java first: replacing a dependent can remove its pin entirely.
        let java_conflict = by_id.values().find(|project| {
            selected.contains_key(*project) && !local[*project].supports_java(&java)
        });
        for (id, project) in &by_id {
            if java_conflict.is_some_and(|target| target != project) {
                continue;
            }
            let Some(current) = selected.get(project) else {
                continue;
            };
            let info = &local[project];
            let version = field(&info.manifest, "version")?;
            ensure!(!version.is_empty(), "Missing Fabric version: {id}");
            let rules = constraints.remove(id.as_str()).unwrap_or_default();
            let conflict = Conflict {
                project: project.clone(),
                current: current["id"].as_str().unwrap_or_default().to_owned(),
                java: java.clone(),
                id: id.clone(),
                rules,
            };
            if conflict.accepts(info) {
                continue;
            }
            let java_ok = java_conflict.is_none();
            let bad: Vec<_> = conflict
                .rules
                .iter()
                .filter(|(_, pred, breaks)| accepts_version(pred, version) == *breaks)
                .map(|(owner, _, _)| owner.clone())
                .collect();
            if checked.insert(project.clone()) {
                if let Some(candidate) = fetch(conflict).await? {
                    selected.insert(project.clone(), candidate.version);
                    local.insert(project.clone(), candidate.info);
                    changed = true;
                    break;
                }
            }
            if java_ok {
                for owner in bad {
                    selected.remove(&owner);
                }
            } else {
                selected.remove(project);
            }
            changed = true;
            break;
        }
        if !changed {
            break;
        }
    }
    loop {
        // A dependency is also satisfied by a nested JAR of a selected mod
        // (e.g. `fabric-api` bundled inside another mod).
        let provided: HashSet<String> = local
            .iter()
            .filter(|(project, _)| selected.contains_key(*project))
            .flat_map(|(_, info)| {
                let mut ids = info.nested_ids.clone();
                if let Some(id) = info.manifest["id"].as_str() {
                    ids.push(id.to_owned());
                }
                ids
            })
            .collect();
        let mut bad = Vec::new();
        for (project, info) in &local {
            if !selected.contains_key(project) {
                continue;
            }
            if let Some(obj) = info.manifest["depends"].as_object() {
                if obj.keys().any(|fid| {
                    !provided.contains(fid)
                        && by_id
                            .get(fid)
                            .is_some_and(|target| !selected.contains_key(target))
                }) {
                    bad.push(project.clone());
                }
            }
        }
        if bad.is_empty() {
            break;
        }
        for project in bad {
            selected.remove(&project);
        }
    }
    let mut verified = HashSet::new();
    for (owner, info) in &local {
        let Some(source) = selected.get(owner) else {
            continue;
        };
        if let Some(deps) = info.manifest["depends"].as_object() {
            for id in deps.keys() {
                if let Some(target) = by_id.get(id).and_then(|project| selected.get(project)) {
                    verified.insert((
                        field(source, "id")?.to_owned(),
                        field(target, "id")?.to_owned(),
                    ));
                }
            }
        }
    }
    Ok(verified)
}

pub(crate) async fn analyze(
    dir: PathBuf,
    p: &Preferences,
    migrate: bool,
    app: Option<&AppHandle>,
) -> Result<Plan> {
    let http = audit_client()?;
    let scan_dir = dir.clone();
    let progress = app.cloned();
    let mut plan = Plan {
        hashes: spawn_blocking(move || scan_with_progress(&scan_dir, progress.as_ref())).await??,
        ..Plan::default()
    };
    let versions = lookup(&http, &plan.hashes).await?;
    let roots = plan.group(&versions, migrate)?;
    let mut selected = BTreeMap::new();
    if p.loader != "vanilla" {
        for (id, name) in &roots {
            let old = &versions[&plan.hashes[name]];
            if !migrate && supports(old, &p.version, &p.loader) {
                selected.insert(id.clone(), old.clone());
            } else if let Some(v) =
                compatible_version(&http, &p.version, &p.loader, id, None).await?
            {
                selected.insert(id.clone(), v);
            }
        }
        let mut verified = HashSet::new();
        let mut disabled = HashSet::new();
        if matches!(p.loader.as_str(), "fabric" | "quilt") {
            // Only use local manifests for versions still selected after loader
            // resolution. Migrated JARs can have different manifests.
            let installed: Registry = roots
                .iter()
                .filter(|(id, name)| {
                    selected
                        .get(*id)
                        .is_some_and(|v| v["id"] == versions[&plan.hashes[*name]]["id"])
                })
                .map(|(id, name)| (id.clone(), name.clone()))
                .collect();
            let cache = tempfile::tempdir()?;
            verified = fabric_fix(p, &dir, &installed, &mut selected, |conflict| {
                modrinth_candidate(&http, p, conflict, cache.path(), app)
            })
            .await?;
            plan.inspected = Some(cache);
            disabled.extend(
                installed
                    .into_keys()
                    .filter(|id| !selected.contains_key(id)),
            );
        }
        dependencies(&http, p, &roots, &mut selected, &verified, &disabled).await?;
    }
    if !migrate && matches!(p.loader.as_str(), "fabric" | "neoforge") {
        let unknown: HashSet<_> = plan
            .report
            .unknown
            .iter()
            .filter_map(|name| identify_mod(&dir.join(name)))
            .collect();
        let present = |id: &str| selected.contains_key(id) || unknown.contains(id);
        if present(DISTANT_HORIZONS) && !present(IRIS) {
            plan.report
                .warnings
                .push("distant_horizons_without_iris".into());
        }
    }
    for (id, name) in &roots {
        if selected.contains_key(id) {
            plan.report.ready.push(name.clone());
        } else {
            plan.report.incompatible.push(name.clone());
        }
    }
    for (id, v) in selected {
        let old = roots.get(&id);
        if let Some(name) = old {
            if field(&versions[&plan.hashes[name]], "id")? == field(&v, "id")? {
                continue;
            }
        }
        plan.install(&v, old)?;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn duplicates_and_unknowns() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        fs::write(dir.join("old.jar"), b"abc")?;
        fs::write(dir.join("old.jar.disabled"), b"preserved")?;
        fs::write(dir.join("another.jar"), b"abc")?;
        fs::write(dir.join("new.jar"), b"new")?;
        fs::write(dir.join("local.jar"), b"unknown")?;
        let hashes = scan(dir)?;
        assert_eq!(hashes.len(), 4);
        assert_eq!(
            hashes["old.jar"],
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        let versions = BTreeMap::from([
            (
                hashes["old.jar"].clone(),
                json!({"project_id":"P","date_published":"2023-01-01T00:00:00Z"}),
            ),
            (
                hashes["new.jar"].clone(),
                json!({"project_id":"P","date_published":"2025-01-01T00:00:00Z"}),
            ),
        ]);
        let mut migration = Plan {
            hashes: hashes.clone(),
            ..Plan::default()
        };
        migration.group(&versions, true)?;
        assert_eq!(migration.report.incompatible, ["local.jar"]);
        let mut plan = Plan {
            hashes,
            ..Plan::default()
        };
        assert_eq!(plan.group(&versions, false)?["P"], "new.jar");
        assert_eq!(plan.report.duplicates.len(), 2);
        plan.stage(dir).await?;
        assert_eq!(fs::read(dir.join("old.jar.disabled"))?, b"preserved");
        assert_eq!(fs::read(dir.join("old-1.jar.disabled"))?, b"abc");
        assert!(dir.join("new.jar").exists() && dir.join("local.jar").exists());
        assert!(plan.verify(dir.to_owned()).await.is_err());
        Ok(())
    }

    #[test]
    fn required_cycles_and_missing_transitive_dependency() {
        let roots = Registry::from([("A".into(), "a.jar".into()), ("C".into(), "c.jar".into())]);
        let edges = BTreeMap::from([
            ("A".into(), vec!["B".into()]),
            ("B".into(), vec!["A".into()]),
            ("C".into(), vec!["D".into(), "E".into()]),
            ("E".into(), vec![]),
            ("D".into(), vec!["missing".into()]),
        ]);
        assert_eq!(
            reachable(&roots, &edges),
            HashSet::from(["A".into(), "B".into()])
        );
    }

    #[test]
    fn java_by_era() {
        for (version, major) in [
            ("1.6.4", 8),
            ("1.12.2", 8),
            ("1.17.1", 17),
            ("1.20.4", 17),
            ("1.20.5", 21),
            ("1.21.1", 21),
            ("26.1", 25),
        ] {
            assert_eq!(java_major(version), major, "{version}");
        }
    }

    #[tokio::test]
    async fn fabric_java_gate_cascades() -> Result<()> {
        use std::io::Write;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let jar = |name: &str, manifest: &str| -> Result<()> {
            let mut archive = zip::ZipWriter::new(fs::File::create(dir.join(name))?);
            archive.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
            archive.write_all(manifest.as_bytes())?;
            archive.finish()?;
            Ok(())
        };
        jar(
            "c2me.jar",
            r#"{"id":"c2me-opts-natives-math","version":"0.4.0","depends":{"java":">=25","minecraft":"1.21.1","base":"=2"}}"#,
        )?;
        jar(
            "needs.jar",
            r#"{"id":"needs-c2me","version":"1.0","depends":{"c2me-opts-natives-math":"*"}}"#,
        )?;
        jar(
            "plain.jar",
            r#"{"id":"base","version":"1.0","depends":{}}"#,
        )?;
        let roots = Registry::from([
            ("C2ME".into(), "c2me.jar".into()),
            ("NEEDS".into(), "needs.jar".into()),
            ("PLAIN".into(), "plain.jar".into()),
        ]);
        let mut selected: BTreeMap<String, Value> =
            [("C2ME", "0.4.0"), ("NEEDS", "1.0"), ("PLAIN", "1.0")]
                .into_iter()
                .map(|(id, v)| (id.into(), json!({"version_number": v})))
                .collect();
        let prefs = Preferences {
            loader: "fabric".into(),
            version: "1.21.1".into(),
            ..Preferences::default()
        };
        let fetch = |conflict: Conflict| async move {
            assert_eq!(conflict.project, "C2ME");
            Ok(None)
        };
        fabric_fix(&prefs, dir, &roots, &mut selected, fetch).await?;
        assert_eq!(selected.keys().collect::<Vec<_>>(), vec!["PLAIN"]);
        Ok(())
    }

    fn write_test_jar(dir: &Path, name: &str, manifest: &str) -> Result<()> {
        use std::io::Write;
        let mut archive = zip::ZipWriter::new(fs::File::create(dir.join(name))?);
        archive.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        archive.write_all(manifest.as_bytes())?;
        archive.finish()?;
        Ok(())
    }

    #[test]
    fn declared_nested_java_is_checked_outside_meta_inf() -> Result<()> {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        write_test_jar(
            dir.path(),
            "inner.jar",
            r#"{"id":"inner","depends":{"java":">=25"}}"#,
        )?;
        let path = dir.path().join("outer.jar");
        let mut jar = zip::ZipWriter::new(fs::File::create(&path)?);
        let options = zip::write::SimpleFileOptions::default();
        jar.start_file("fabric.mod.json", options)?;
        jar.write_all(br#"{"id":"outer","jars":[{"file":"lib/sub.jar"}]}"#)?;
        jar.start_file("lib/sub.jar", options)?;
        jar.write_all(&fs::read(dir.path().join("inner.jar"))?)?;
        jar.finish()?;
        let info = local_fabric(&path)?.context("outer")?;
        assert_eq!(info.java_preds, [json!(">=25")]);
        assert_eq!(info.nested_ids, ["inner"]);
        Ok(())
    }

    #[test]
    fn newest_five_exclude_installed_and_compare_dates() {
        let mut all: Vec<_> = (1..=7)
            .map(|i| {
                json!({
                    "id": i.to_string(), "date_published": format!("2026-01-0{i}T00:00:00Z")
                })
            })
            .collect();
        all.push(json!({"id":"other","date_published":"2026-01-06T01:00:00+03:00"}));
        let versions = newest(all, "7");
        assert_eq!(
            versions
                .iter()
                .filter_map(|v| v["id"].as_str())
                .collect::<Vec<_>>(),
            ["6", "other", "5", "4", "3"]
        );
    }

    #[tokio::test]
    async fn disable_only_unsatisfied_dependents() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut roots = Registry::new();
        let mut selected = BTreeMap::new();
        for (id, depends) in [
            ("lib", json!({})),
            ("ok", json!({"lib":"^3.6.0"})),
            ("bad", json!({"lib":"=3.7.0"})),
        ] {
            let name = format!("{id}.jar");
            write_test_jar(
                dir.path(),
                &name,
                &json!({"id":id,"version":"3.6.1","depends":depends}).to_string(),
            )?;
            roots.insert(id.into(), name);
            selected.insert(id.into(), json!({"id":id}));
        }
        let prefs = Preferences {
            loader: "fabric".into(),
            ..Default::default()
        };
        let mut calls = 0;
        fabric_fix(&prefs, dir.path(), &roots, &mut selected, |c| {
            assert_eq!(c.id, "lib");
            calls += 1;
            async { Ok(None) }
        })
        .await?;
        assert_eq!(calls, 1);
        assert!(
            selected.contains_key("ok")
                && selected.contains_key("lib")
                && !selected.contains_key("bad")
        );
        fabric_fix(&prefs, dir.path(), &roots, &mut selected, |_| async {
            panic!("compatible mods must not fetch candidates")
        })
        .await?;
        Ok(())
    }

    #[tokio::test]
    async fn sodium_pin_updates_instead_of_disabling() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        write_test_jar(
            dir,
            "sodium.jar",
            r#"{"id":"sodium","version":"0.8.13+mc1.21.1","depends":{}}"#,
        )?;
        write_test_jar(
            dir,
            "reeses.jar",
            r#"{"id":"reeses-sodium-options","version":"2.2.9+mc1.21.1","depends":{"sodium":"=0.8.15+mc1.21.1"}}"#,
        )?;
        let roots = Registry::from([
            ("REESES".into(), "reeses.jar".into()),
            ("SODIUM".into(), "sodium.jar".into()),
        ]);
        let mut selected: BTreeMap<String, Value> = BTreeMap::from([
            (
                "SODIUM".into(),
                json!({"id":"SMxNOGZ6","version_number":"mc1.21.1-0.8.13-fabric"}),
            ),
            (
                "REESES".into(),
                json!({"id":"REESES","version_number":"2.2.9+mc1.21.1"}),
            ),
        ]);
        let candidates = [
            Candidate {
                version: json!({"id":"NEWER","version_number":"mc1.21.1-0.8.16-fabric"}),
                info: FabricInfo {
                    manifest: json!({"id":"sodium","version":"0.8.16+mc1.21.1"}),
                    java_preds: vec![json!(">=21")],
                    ..Default::default()
                },
            },
            Candidate {
                version: json!({"id":"P6SEPTir","version_number":"mc1.21.1-0.8.15-fabric"}),
                info: FabricInfo {
                    manifest: json!({"id":"sodium","version":"0.8.15+mc1.21.1"}),
                    java_preds: vec![json!(">=21")],
                    ..Default::default()
                },
            },
        ];
        let fetch = |conflict: Conflict| {
            let hit = candidates
                .iter()
                .find(|c| conflict.accepts(&c.info))
                .cloned();
            async move { Ok(hit) }
        };
        let prefs = Preferences {
            loader: "fabric".into(),
            version: "1.21.1".into(),
            ..Preferences::default()
        };
        let verified = fabric_fix(&prefs, dir, &roots, &mut selected, fetch).await?;
        assert!(verified.contains(&("REESES".into(), "P6SEPTir".into())));
        // Updated, not disabled: sodium stays selected with the pinned
        // version (analyze reports an id change against the root as Updated).
        assert_eq!(selected["SODIUM"]["id"], "P6SEPTir");
        assert!(selected.contains_key("REESES"));
        Ok(())
    }

    #[tokio::test]
    async fn java25_submodule_updates_instead_of_disabling() -> Result<()> {
        use std::io::Write;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut inner = zip::ZipWriter::new(Cursor::new(Vec::new()));
        inner.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        inner.write_all(
            br#"{"id":"c2me-opts-natives-math","version":"0.4.0-alpha.0.30+1.21.1","depends":{"java":">=25"}}"#,
        )?;
        let inner = inner.finish()?.into_inner();
        let mut archive = zip::ZipWriter::new(fs::File::create(dir.join("c2me.jar"))?);
        archive.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        archive.write_all(
            br#"{"id":"c2me","version":"0.4.0-alpha.0.30+1.21.1","depends":{"java":">=21"}}"#,
        )?;
        archive.start_file(
            "META-INF/jars/c2me-fabric-opts-natives-math.jar",
            zip::write::SimpleFileOptions::default(),
        )?;
        archive.write_all(&inner)?;
        archive.finish()?;
        write_test_jar(
            dir,
            "needs.jar",
            r#"{"id":"needs-c2me","version":"1.0","depends":{"c2me":"*"}}"#,
        )?;
        let roots = Registry::from([
            ("C2ME".into(), "c2me.jar".into()),
            ("NEEDS".into(), "needs.jar".into()),
        ]);
        let mut selected: BTreeMap<String, Value> = BTreeMap::from([
            (
                "C2ME".into(),
                json!({"id":"OLDC2ME","version_number":"0.4.0-alpha.0.30+1.21.1"}),
            ),
            ("NEEDS".into(), json!({"id":"NEEDS","version_number":"1.0"})),
        ]);
        let candidates = [
            Candidate {
                version: json!({"id":"NEWEST25","version_number":"0.4.0-alpha.0.30+1.21.1"}),
                info: FabricInfo {
                    manifest: json!({"id":"c2me","version":"0.4.0-alpha.0.30+1.21.1"}),
                    java_preds: vec![json!(">=21"), json!(">=25")],
                    ..Default::default()
                },
            },
            Candidate {
                version: json!({"id":"JAVA21","version_number":"0.4.0-alpha.0.29+1.21.1"}),
                info: FabricInfo {
                    manifest: json!({"id":"c2me","version":"0.4.0-alpha.0.29+1.21.1"}),
                    java_preds: vec![json!(">=21")],
                    ..Default::default()
                },
            },
        ];
        let fetch = |conflict: Conflict| {
            let hit = candidates
                .iter()
                .find(|c| conflict.accepts(&c.info))
                .cloned();
            async move { Ok(hit) }
        };
        let prefs = Preferences {
            loader: "fabric".into(),
            version: "1.21.1".into(),
            ..Preferences::default()
        };
        fabric_fix(&prefs, dir, &roots, &mut selected, fetch).await?;
        // The Java-21 build of the parent JAR replaces the old one (nested
        // submodule included) instead of disabling all of c2me.
        assert_eq!(selected["C2ME"]["id"], "JAVA21");
        assert!(selected.contains_key("NEEDS"));
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Uses Modrinth to verify real JAR hashes and mandatory dependencies"]
    async fn compatibility_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let http = download::client()?;
        let mut p = Preferences {
            loader: "fabric".into(),
            version: "1.21.1".into(),
            ..Preferences::default()
        };
        let iris = resolve(&http, &p, IRIS, None).await?;
        let file = primary(&iris)?;
        download::fetch(
            &http,
            field(file, "url")?,
            &hash(file)?,
            &dir.join("iris.jar"),
        )
        .await?;
        fs::copy(dir.join("iris.jar"), dir.join("duplicate.jar"))?;
        let plan = analyze(dir.to_owned(), &p, false, None).await?;
        assert_eq!(plan.report.duplicates.len(), 1);
        assert!(!plan.report.dependencies.is_empty());
        plan.stage(dir).await?;
        let before = scan(dir)?;
        p.version = "1.20.1".into();
        let migration = analyze(dir.to_owned(), &p, true, None).await?;
        assert_eq!(before, scan(dir)?);
        assert!(!migration.report.updated.is_empty());
        migration.stage(dir).await?;
        let checked = analyze(dir.to_owned(), &p, false, None).await?;
        assert!(checked.report.incompatible.is_empty() && checked.downloads.is_empty());
        p.loader = "vanilla".into();
        let vanilla = analyze(dir.to_owned(), &p, true, None).await?;
        assert!(vanilla.report.ready.is_empty());
        assert_eq!(vanilla.report.incompatible.len(), scan(dir)?.len());
        vanilla.stage(dir).await?;
        assert!(scan(dir)?.is_empty());
        Ok(())
    }
}
