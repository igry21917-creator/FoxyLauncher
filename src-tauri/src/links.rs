use crate::{
    profiles::{
        packs,
        schematics::{self, catalog},
    },
    Store,
};
use anyhow::{ensure, Context, Result};
use reqwest::{Client, Url};
use serde::Serialize;
use std::{collections::VecDeque, net::IpAddr, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;
use tokio::io::AsyncWriteExt;

#[derive(Clone, Serialize)]
pub(crate) struct Request {
    id: String,
    kind: String,
    name: String,
    domain: String,
    #[serde(skip)]
    url: Url,
}

#[derive(Default)]
pub(crate) struct Pending(Mutex<VecDeque<Request>>);

fn parse(link: &Url) -> Option<Request> {
    if link.as_str().len() > 8192
        || link.scheme() != "foxylauncher"
        || link.host_str() != Some("install")
        || !matches!(link.path(), "" | "/")
        || link.fragment().is_some()
        || !link.username().is_empty()
        || link.password().is_some()
        || link.port().is_some()
    {
        return None;
    }
    let (mut kind, mut name, mut source) = (None, None, None);
    for (key, value) in link.query_pairs() {
        let slot = match key.as_ref() {
            "name" => &mut name,
            "type" => &mut kind,
            "url" => &mut source,
            _ => return None,
        };
        if slot.replace(value.into_owned()).is_some() {
            return None;
        }
    }
    let kind = kind?;
    let name = name?.trim().to_owned();
    let source = source?;
    let url = Url::parse(&source).ok()?;
    let domain = url.domain()?.to_owned();
    if !matches!(kind.as_str(), "pack" | "schematic")
        || name.is_empty()
        || name.chars().count() > 120
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || !source.get(..8)?.eq_ignore_ascii_case("https://")
        || source.contains(['\\', '\r', '\n', '\t'])
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || !domain.contains('.')
        || domain.ends_with('.')
    {
        return None;
    }
    if kind == "schematic"
        && (name.contains(['/', '\\'])
            || !name.rsplit_once('.').is_some_and(|(_, ext)| {
                ["litematic", "schem", "schematic", "nbt"]
                    .iter()
                    .any(|allowed| ext.eq_ignore_ascii_case(allowed))
            }))
    {
        return None;
    }
    Some(Request {
        id: uuid::Uuid::new_v4().to_string(),
        kind,
        name,
        domain,
        url,
    })
}

fn enqueue(app: &AppHandle, urls: Vec<Url>) {
    let state = app.state::<Pending>();
    if let Ok(mut queue) = state.0.lock() {
        for url in urls {
            if queue.len() >= 8 {
                break;
            }
            if let Some(request) = parse(&url) {
                if !queue
                    .iter()
                    .any(|r| r.url == request.url && r.kind == request.kind)
                {
                    queue.push_back(request);
                }
            }
        }
    }
    let _ = app.emit("install-pending", ());
}

pub(crate) fn setup(app: &AppHandle) -> Result<()> {
    let links = app.deep_link();
    #[cfg(any(windows, target_os = "linux"))]
    if !links.is_registered("foxylauncher").unwrap_or(false) {
        if let Err(error) = links.register_all() {
            eprintln!("Could not register foxylauncher: {error}");
        }
    }
    let handle = app.clone();
    links.on_open_url(move |event| enqueue(&handle, event.urls()));
    if let Some(urls) = links.get_current()? {
        enqueue(app, urls);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn pending_install(state: State<Pending>) -> crate::Result<Option<Request>> {
    Ok(state.0.lock().map_err(|e| e.to_string())?.front().cloned())
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, _, _] = v.octets();
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !matches!((a, b), (100, 64..=127) | (198, 18..=19) | (192, 0))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(a, 0x2002 | 0x3fff)
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
        }
    }
}

async fn download(request: &Request, limit: u64) -> Result<tempfile::TempPath> {
    // Resolve only after consent. Pin the checked addresses and keep the displayed origin.
    let host = request.domain.as_str();
    let addresses: Vec<_> = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::lookup_host((host, 443)),
    )
    .await??
    .collect();
    ensure!(
        !addresses.is_empty() && addresses.iter().all(|a| public_ip(a.ip())),
        "Invalid source address"
    );
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()?;
    let mut response = client
        .get(request.url.clone())
        .send()
        .await
        .map_err(|e| e.without_url())?;
    ensure!(
        response.status().is_success(),
        "Download failed: {}",
        response.status()
    );
    ensure!(
        response.content_length().unwrap_or_default() <= limit,
        "Download too large"
    );
    let (file, path) = tempfile::NamedTempFile::new()?.into_parts();
    let mut out = tokio::fs::File::from_std(file);
    let mut remaining = limit;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .context("Download too large")?;
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    Ok(path)
}

async fn install(app: &AppHandle, store: &Store, request: Request, instance: String) -> Result<()> {
    if request.kind == "pack" {
        let path = download(&request, 2_u64 << 30).await?;
        // Compare the label approved in the dialog with the manifest of these exact bytes.
        let result = packs::import_confirmed(
            app,
            store,
            path.to_path_buf(),
            Some(request.name),
        )
        .await;
        drop(path);
        return result;
    }
    let path = download(&request, catalog::MAX_FILE).await?;
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || {
        let data = std::fs::read(path)?;
        // A link authorizes one explicitly shown schematic, never unnamed archive members.
        ensure!(
            !data.starts_with(b"PK"),
            "Schematic ZIPs must be imported through the catalog or from a local file"
        );
        catalog::save(&schematics::folder(&root, &instance)?, &request.name, &data)
    })
    .await?
}

#[tauri::command]
pub(crate) async fn answer_install(
    app: AppHandle,
    store: State<'_, Store>,
    state: State<'_, Pending>,
    id: String,
    accept: bool,
    instance: String,
) -> crate::Result<()> {
    let request = state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .pop_front_if(|r| r.id == id)
        .ok_or("Expired installation")?;
    if !accept {
        return Ok(());
    }
    {
        let mut current = store.lock()?;
        if current.busy
            || (request.kind == "schematic"
                && (instance.is_empty() || instance != current.profile.prefs.instance))
        {
            return Err("Profile busy or changed".into());
        }
        current.busy = true;
    }
    let result = install(&app, &store, request, instance).await;
    store.lock()?.busy = false;
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_install_links() -> Result<()> {
        for (kind, name) in [("pack", "My House"), ("schematic", "My House.schem")] {
            let link = Url::parse(&format!("foxylauncher://install?type={kind}&url=https%3A%2F%2Ffiles.example.org%2Fa.zip%3Fx%3D1%26y%3D2&name={}", name.replace(' ', "+")))?;
            let r = parse(&link).context("Valid link")?;
            assert_eq!(r.name, name);
            assert_eq!(r.domain, "files.example.org");
            assert_eq!(r.url.query(), Some("x=1&y=2"));
            assert!(serde_json::to_value(&r)?.get("url").is_none());
        }
        for query in [
            "type=pack&url=http://example.org/a",
            "type=pack&url=https://a@evil.org",
            "type=pack&url=https://127.0.0.1",
            "type=pack&type=schematic&url=https://example.org",
            "type=exe&url=https://example.org",
            "type=pack&url=file:///C:/x",
        ] {
            assert!(parse(&Url::parse(&format!(
                "foxylauncher://install?name=x&{query}"
            ))?)
            .is_none());
        }
        for ip in [
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "fc00::1",
        ] {
            assert!(!public_ip(ip.parse()?));
        }
        Ok(())
    }
}
