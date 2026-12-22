use super::*;
use sha1::{Digest, Sha1};

// Stable Modrinth IDs are also the keys used in .foxy.json.
// The requested entity-texture-features is published as entitytexturefeatures.
const PROJECTS: &[(&str, &str, &str)] = &[
    ("sodium", "AANobbMI", "Sodium"),
    ("lithium", "gvQqBUqZ", "Lithium"),
    ("ferrite-core", "uXXizFIs", "FerriteCore"),
    ("immediatelyfast", "5ZwdcRci", "ImmediatelyFast"),
    ("entityculling", "NNAgCjsB", "Entity Culling"),
    ("modernfix", "nmDcB62a", "ModernFix"),
    ("moreculling", "51shyZVL", "More Culling"),
    ("dynamic-fps", "LQ3K71Q1", "Dynamic FPS"),
    ("language-reload", "uLbm7CG6", "Language Reload"),
    ("zakoopt", "kis3AnZl", "ZakoOpt"),
    (
        "reeses-sodium-options",
        "Bh37bMuy",
        "Reese’s Sodium Options",
    ),
    ("sodium-extra", "PtjYWJkn", "Sodium Extra"),
    ("iris", "YL57xq9U", "Iris"),
    ("c2me-fabric", "VSNURh3q", "C2ME Fabric"),
    ("scalablelux", "Ps1zyz6x", "ScalableLux"),
    ("noisiumed", "M8MasaZG", "Noisiumed"),
    ("krypton", "fQEb0iXm", "Krypton"),
    ("c2me-neoforge", "COlSi5iR", "C2ME NeoForge"),
    ("modmenu", "mOgUt4GM", "Mod Menu"),
    ("jei", "u6dRKJwZ", "JEI"),
    ("jade", "nvQzSEkH", "Jade"),
    ("appleskin", "EsAfCjCV", "AppleSkin"),
    ("mouse-tweaks", "aC3cM3Vq", "Mouse Tweaks"),
    (
        "inventory-profiles-next",
        "O7RBXm3n",
        "Inventory Profiles Next",
    ),
    ("shulkerboxtooltip", "2M01OLQq", "ShulkerBoxTooltip"),
    ("controlling", "xv94TkTM", "Controlling"),
    ("zoomify", "w7ThoJFB", "Zoomify"),
    ("lambdynamiclights", "yBW8D80W", "LambDynamicLights"),
    ("xaeros-minimap", "1bokaNcj", "Xaero’s Minimap"),
    ("xaeros-world-map", "NcUtCpym", "Xaero’s World Map"),
    ("simple-voice-chat", "9eGKb6K1", "Simple Voice Chat"),
    ("voxy", "fxxUqruK", "Voxy"),
    ("bobby", "M08ruV16", "Bobby"),
    ("distanthorizons", "uCdwusMi", "Distant Horizons"),
    ("3dskinlayers", "zV5r3pPn", "3D Skin Layers"),
    ("not-enough-animations", "MPCX6s5C", "Not Enough Animations"),
    (
        "entity-texture-features",
        "BVzZfTc1",
        "Entity Texture Features",
    ),
    ("entity-model-features", "4I1XuqiY", "Entity Model Features"),
    ("visuality", "rI0hvYcd", "Visuality"),
    ("falling-leaves", "ALTwwcC5", "Falling Leaves"),
    (
        "sound-physics-remastered",
        "qyVF9oeo",
        "Sound Physics Remastered",
    ),
    ("presence-footsteps", "rcTfTZr3", "Presence Footsteps"),
    ("better-clouds", "5srFLIaK", "Better Clouds"),
    ("bsl-shaders", "Q1vvjJYV", "BSL"),
    (
        "complementary-reimagined",
        "HVnmMxH1",
        "Complementary Reimagined",
    ),
    ("kappa-shader", "Y8161YLz", "Kappa"),
    ("makeup-ultra-fast-shaders", "izsIPI7a", "MakeUp Ultra Fast"),
];

const FPS: &[&str] = &[
    "sodium",
    "lithium",
    "ferrite-core",
    "immediatelyfast",
    "entityculling",
    "modernfix",
    "moreculling",
    "dynamic-fps",
    "language-reload",
    "zakoopt",
    "reeses-sodium-options",
    "sodium-extra",
    "iris",
    "c2me-fabric",
    "scalablelux",
    "noisiumed",
    "krypton",
];
const QOL: &[&str] = &[
    "modmenu",
    "jei",
    "jade",
    "appleskin",
    "mouse-tweaks",
    "inventory-profiles-next",
    "shulkerboxtooltip",
    "controlling",
    "zoomify",
    "lambdynamiclights",
    "xaeros-minimap",
    "xaeros-world-map",
    "simple-voice-chat",
];
const FAR: &[&str] = &[
    "sodium",
    "iris",
    "voxy",
    "bobby",
    "c2me-fabric",
    "scalablelux",
    "lithium",
    "ferrite-core",
];
const VISUAL: &[&str] = &[
    "sodium",
    "iris",
    "distanthorizons",
    "lambdynamiclights",
    "3dskinlayers",
    "not-enough-animations",
    "entity-texture-features",
    "entity-model-features",
    "visuality",
    "falling-leaves",
    "sound-physics-remastered",
    "presence-footsteps",
    "better-clouds",
];
const SHADERS: &[&str] = &[
    "bsl-shaders",
    "complementary-reimagined",
    "kappa-shader",
    "makeup-ultra-fast-shaders",
];

#[derive(Serialize, Clone)]
pub(crate) struct Item {
    slug: &'static str,
    id: &'static str,
    title: &'static str,
    shader: bool,
}

fn items(preset: &str, loader: &str) -> crate::Result<Vec<Item>> {
    let (mods, extra): (&[&str], &[&str]) = match preset {
        "fps_boost" => (FPS, &[]),
        "foxy_complete" => (FPS, QOL),
        "far_render_voxy" => (FAR, &[]),
        "visual_shaders" => (VISUAL, SHADERS),
        _ => return Err("Unknown preset".into()),
    };
    mods.iter()
        .chain(extra)
        .map(|&slug| {
            let slug = if slug == "c2me-fabric" && loader == "neoforge" {
                "c2me-neoforge"
            } else {
                slug
            };
            let &(_, id, title) = PROJECTS
                .iter()
                .find(|p| p.0 == slug)
                .ok_or("Missing preset project")?;
            Ok(Item {
                slug,
                id,
                title,
                shader: SHADERS.contains(&slug),
            })
        })
        .collect()
}

#[tauri::command]
pub(crate) fn mod_preset(preset_id: String, loader: String) -> crate::Result<Vec<Item>> {
    items(&preset_id, &loader)
}

#[derive(Default, Serialize)]
pub(crate) struct Report {
    installed: usize,
    existing: usize,
    skipped: Vec<&'static str>,
}

// Identify unregistered files (including renamed ZIPs) by content before resolving dependencies.
async fn inventory(http: &Client, dir: &Path, shader: bool) -> Result<HashSet<String>> {
    let mut ids = HashSet::new();
    let mut unknown = BTreeMap::new();
    for (name, id) in content_files(dir, shader)? {
        if let Some(id) = id {
            ids.insert(id);
        } else {
            let mut sha = Sha1::new();
            std::io::copy(&mut fs::File::open(dir.join(&name))?, &mut sha)?;
            unknown.insert(name, format!("{:x}", sha.finalize()));
        }
    }
    if !unknown.is_empty() {
        let versions = compat::lookup(http, &unknown).await?;
        let mut map = registry(dir)?;
        for (name, digest) in unknown {
            if let Some(v) = versions.get(&digest) {
                let id = field(v, "project_id")?;
                ids.insert(id.to_owned());
                map.insert(name.trim_end_matches(".disabled").into(), id.into());
            }
        }
        save(dir, &map)?;
    }
    Ok(ids)
}

async fn run(
    root: &Path,
    p: &Preferences,
    list: &[Item],
    progress: impl Fn(usize, u8) -> Result<()>,
    log: impl Fn(String),
) -> Result<Report> {
    progress(0, 0)?;
    let http = download::client()?;
    let mods = mods_dir(root, p)?;
    let existing = inventory(&http, &mods, false).await?;
    let mut shaders = HashSet::new();
    if list.iter().any(|item| item.shader) {
        shaders = inventory(&http, &shader_dir(root, p)?, true).await?;
    }
    let mut report = Report::default();
    for (i, item) in list.iter().enumerate() {
        let progress = |n: u8| progress(i, n);
        if i > 0 {
            progress(0)?;
        }
        let installed = if item.shader { &shaders } else { &existing };
        if installed.contains(item.id) {
            report.existing += 1;
            continue;
        }
        let result = async {
            if item.shader {
                return install_zip(
                    &http,
                    &shader_dir(root, p)?,
                    p,
                    item.id,
                    None,
                    "iris",
                    progress,
                )
                .await;
            }
            // A preceding project may already have installed this entry as a dependency.
            if content_files(&mods, false)?
                .iter()
                .any(|(_, id)| id.as_deref() == Some(item.id))
            {
                return Ok(());
            }
            let v = resolve(&http, p, item.id, None).await?;
            install_jars(&http, p, &mods, v, progress).await
        }
        .await;
        match result {
            Ok(()) => report.installed += 1,
            Err(e) => {
                report.skipped.push(item.slug);
                log(format!("{}: {e:#}", item.slug));
            }
        }
    }
    Ok(report)
}

#[tauri::command]
pub(crate) async fn install_mod_preset(
    app: AppHandle,
    store: State<'_, Store>,
    preset_id: String,
    instance_id: String,
) -> crate::Result<Report> {
    let (prefs, list) = {
        let mut state = store.lock()?;
        let p = state.profile.prefs.clone();
        crate::game::validate_settings(&p)?;
        let target = if p.instance.is_empty() {
            token(&p)
        } else {
            p.instance.clone()
        };
        if state.busy
            || target != instance_id
            || !matches!(p.loader.as_str(), "fabric" | "neoforge" | "forge" | "quilt")
        {
            return Err("Profile busy or changed".into());
        }
        let list = items(&preset_id, &p.loader)?;
        state.busy = true;
        (p, list)
    };
    let version = loaders::id(&prefs);
    let total = list.len();
    let result = run(
        &store.minecraft,
        &prefs,
        &list,
        |i, n| {
            if n == 0 {
                app.emit(
                    "mods:preset-progress",
                    json!({"current":i+1,"total":total,"title":list[i].title}),
                )?;
            }
            publish(
                &app,
                "downloading",
                ((100 * i + usize::from(n)) / total) as u8,
                &version,
            )
        },
        |msg| {
            let _ = app.emit("game:log", msg);
        },
    )
    .await;
    let (stage, percent) = if result.is_ok() {
        ("idle", 100)
    } else {
        ("error", 0)
    };
    let status = publish(&app, stage, percent, &version);
    store.lock()?.busy = false;
    status.map_err(|e| e.to_string())?;
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "Downloads mods and a shader from Modrinth"]
    async fn preset_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = Preferences {
            loader: "fabric".into(),
            version: "1.21.1".into(),
            build: "0.16.10".into(),
            ..Default::default()
        };
        let root = tmp.path();
        let mut list = items("visual_shaders", "fabric").map_err(anyhow::Error::msg)?;
        list.retain(|item| matches!(item.slug, "sodium" | "iris" | "bsl-shaders"));
        list.insert(
            1,
            Item {
                slug: "unsupported",
                id: "COlSi5iR",
                title: "NeoForge only",
                shader: false,
            },
        );
        for repeat in [false, true] {
            let result = run(root, &p, &list, |_, _| Ok(()), |msg| eprintln!("{msg}")).await?;
            assert_eq!(result.skipped, ["unsupported"]);
            assert_eq!(result.existing, if repeat { 3 } else { 0 });
            assert_eq!(result.installed, if repeat { 0 } else { 3 });
            assert_eq!(content_files(&shader_dir(root, &p)?, true)?.len(), 1);
            assert!(content_files(&mods_dir(root, &p)?, false)?.len() >= 2);
        }
        Ok(())
    }

    #[test]
    fn preset_contents() {
        for (key, size, shaders) in [
            ("fps_boost", 17, 0),
            ("foxy_complete", 30, 0),
            ("far_render_voxy", 8, 0),
            ("visual_shaders", 17, 4),
        ] {
            for loader in ["fabric", "neoforge"] {
                let list = items(key, loader).unwrap();
                assert_eq!(list.len(), size);
                assert_eq!(
                    list.iter().map(|p| p.id).collect::<HashSet<_>>().len(),
                    size
                );
                assert_eq!(list.iter().filter(|p| p.shader).count(), shaders);
                if shaders == 0 {
                    assert!(list.iter().any(|p| p.slug == format!("c2me-{loader}")));
                }
            }
        }
        assert!(items("unknown", "fabric").is_err());
    }
}
