use crate::{game, Preferences, Store};
use anyhow::{ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::Path, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use uuid::Uuid;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Game {
    pub version: String,
    pub loader: String,
    pub build: String,
    pub pack: String,
    pub instance: String,
    pub address: String,
    #[serde(default)]
    pub server_name: String,
}
impl Game {
    pub fn new(store: &Store, p: &Preferences) -> Self {
        Self {
            version: p.version.clone(),
            loader: p.loader.clone(),
            build: p.build.clone(),
            pack: p.pack.clone(),
            instance: crate::profiles::instance_name(&store.minecraft, &p.instance),
            address: String::new(),
            server_name: String::new(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Friend {
    tag: String,
    friend_id: String,
    relation: String,
    status: String,
    game: Option<Game>,
    invite: Option<String>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    #[serde(skip)]
    revision: u64,
    friend_id: String,
    digits: u16,
    project: String,
    #[serde(rename = "refresh", skip_serializing)]
    legacy_refresh: String,
    people: Vec<Friend>,
    // Supabase keeps an invite visible for five minutes, even after Quick Play.
    handled: std::collections::HashMap<String, String>,
}

impl Cache {
    fn begin_sync(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }

    fn accept_reply(&mut self, revision: u64, mutation: bool) -> bool {
        if mutation {
            // Invalidate polls started while the mutation was in flight.
            self.revision += 1;
        }
        mutation || self.revision == revision
    }

    fn acknowledge(&mut self, id: &str, sent: &str) {
        if let Some(friend) = self
            .people
            .iter_mut()
            .find(|p| p.friend_id == id && p.invite.as_deref() == Some(sent))
        {
            self.handled.insert(id.to_owned(), sent.to_owned());
            friend.invite = None;
        }
    }

    fn filter_invites(&mut self, people: &mut [Friend]) {
        self.handled
            .retain(|id, _| people.iter().any(|p| &p.friend_id == id));
        for friend in people {
            if let Some(sent) = self.handled.get(&friend.friend_id) {
                if friend.invite.as_ref() == Some(sent) {
                    friend.invite = None;
                }
            }
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", default)]
struct Config {
    bore_host: String,
    supabase_url: String,
    supabase_anon_key: String,
}

#[derive(Default)]
pub(crate) struct Live {
    pub game: Option<Game>,
    pub server: Option<Game>,
    pub playit: Option<String>,
    pub start_playit: Option<tokio::sync::oneshot::Sender<()>>,
    pub hosting: bool,
    pub exiting: bool,
    pub stop: Option<tokio::sync::oneshot::Sender<()>>,
    pub queued: Option<(String, String)>,
    #[cfg(windows)]
    toast: Option<windows::UI::Notifications::ToastNotification>,
    pub error: String,
    pub port: u16,
}
impl Live {
    fn queued_tag<'a>(&self, people: &'a [Friend]) -> Option<&'a str> {
        let (id, sent) = self.queued.as_ref()?;
        people
            .iter()
            .find(|p| {
                p.friend_id == *id && p.invite.as_ref() == Some(sent) && p.relation == "friend"
            })
            .map(|p| p.tag.as_str())
    }

    fn public_game(&self) -> Option<&Game> {
        self.server
            .as_ref()
            .filter(|g| !g.address.is_empty())
            .or(self.game.as_ref())
    }

    fn playit_step(&self) -> Option<&'static str> {
        if self.start_playit.is_some() {
            return Some("manual");
        }
        if let Some(url) = &self.playit {
            return Some(if url.contains("/claim/") {
                "claim"
            } else {
                "setup"
            });
        }
        self.server
            .as_ref()
            .filter(|g| g.address.is_empty())
            .map(|_| "starting")
    }

    fn enable_playit(&mut self) -> crate::Result<()> {
        self.start_playit
            .take()
            .ok_or("playit unavailable")?
            .send(())
            .map_err(|_| "Server offline".to_owned())
    }
}

pub(crate) struct Social {
    http: reqwest::Client,
    actions: AsyncMutex<()>,
    config: Config,
    cache: AsyncMutex<Cache>,
    pub live: Mutex<Live>,
    wake: Notify,
    session: AsyncMutex<(String, i64, Option<tauri::async_runtime::JoinHandle<()>>)>,
}
impl Social {
    pub fn relay(&self) -> &str {
        &self.config.bore_host
    }
    pub fn changed(&self, app: &AppHandle) {
        self.wake.notify_one();
        let _ = app.emit("social:changed", ());
    }
    pub fn update(&self, app: &AppHandle, f: impl FnOnce(&mut Live)) {
        if let Ok(mut s) = self.live.lock() {
            f(&mut s);
        }
        self.changed(app);
    }
    pub async fn acknowledge(&self, app: &AppHandle, id: &str, sent: &str) {
        let mut cache = self.cache.lock().await;
        cache.acknowledge(id, sent);
        if let Err(err) = save(&app.state::<Store>().folder, &cache) {
            let _ = app.emit("game:log", format!("Invite cache: {err}"));
        }
        drop(cache);
        self.changed(app);
    }

    pub async fn target(&self, tag: &str) -> crate::Result<(Game, Option<(String, String)>)> {
        let c = self.cache.lock().await;
        let friend = c
            .people
            .iter()
            .find(|p| p.tag == tag && p.relation == "friend" && p.status == "in_game")
            .ok_or("offline")?;
        let g = friend.game.clone().ok_or("offline")?;
        if !valid_address(&g.address, self.relay()) {
            return Err("Invalid address".into());
        }
        let sent = friend.invite.as_ref().ok_or("Invite required")?;
        let sent_at =
            chrono::DateTime::parse_from_rfc3339(sent).map_err(|_| "Invalid invite date")?;
        if chrono::Utc::now().signed_duration_since(sent_at) >= chrono::Duration::minutes(5) {
            return Err("Invite expired".into());
        }
        Ok((g, Some((friend.friend_id.clone(), sent.clone()))))
    }
}
pub(crate) fn public_ip(ip: std::net::IpAddr) -> bool {
    let std::net::IpAddr::V4(ip) = ip else {
        return false;
    };
    let [a, b, c, _] = ip.octets();
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && a != 0
        && a < 224
        && !(a == 100 && (64..128).contains(&b))
        && !(a == 198 && matches!(b, 18 | 19))
        && !(a == 192 && b == 0 && c == 0)
}
fn domain(host: &str, suffix: &str) -> bool {
    host.strip_suffix(suffix).is_some_and(|n| {
        n.len() <= 230
            && n.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
    })
}
pub(crate) fn playit_address(s: &str) -> bool {
    let host = match s.split_once(':') {
        Some((host, port)) if valid_port(port) => host,
        Some(_) => return false,
        None => s,
    };
    [".joinmc.link", ".ply.gg", ".playit.gg"]
        .iter()
        .any(|suffix| domain(host, suffix))
}
fn valid_port(port: &str) -> bool {
    port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|n| n >= 1024)
}
fn valid_address(s: &str, relay: &str) -> bool {
    domain(s, ".e4mc.link")
        || playit_address(s)
        || s.split_once(':').is_some_and(|(host, port)| {
            (!relay.is_empty() && host == relay && valid_port(port))
                || (port == "25565" && host.parse().is_ok_and(public_ip))
        })
}
fn load_cache(dir: &Path, project: &str) -> Result<Cache> {
    let path = dir.join("friends.json");
    // Only save() may seed the backup, after migration removes legacy refresh tokens.
    if let Some(cache) = crate::recovery::recover(
        &path,
        |bytes| {
            let cache: Cache = serde_json::from_slice(bytes)?;
            Uuid::parse_str(&cache.friend_id)?;
            ensure!(cache.digits < 10000, "Invalid friend code");
            Ok(cache)
        },
        false,
    )? {
        return Ok(cache);
    }
    let id = Uuid::new_v4();
    Ok(Cache {
        friend_id: id.to_string(),
        digits: (id.as_u128() % 10000) as u16,
        // A missing cache is not a project switch. DPAPI binds the session to its project.
        project: project.to_owned(),
        ..Cache::default()
    })
}

fn save(path: &Path, cache: &Cache) -> Result<()> {
    let mut disk = Cache {
        friend_id: cache.friend_id.clone(),
        digits: cache.digits,
        project: cache.project.clone(),
        people: cache.people.clone(),
        handled: cache.handled.clone(),
        ..Cache::default()
    };
    offline(&mut disk);
    crate::recovery::save(&path.join("friends.json"), &serde_json::to_vec(&disk)?)
}
fn code(c: &Cache, store: &Store) -> crate::Result<String> {
    Ok(format!(
        "{}#{:04}",
        store.lock()?.profile.prefs.nickname,
        c.digits
    ))
}
fn offline(c: &mut Cache) {
    for p in &mut c.people {
        p.status = "offline".into();
        p.game = None;
        p.invite = None;
    }
}
#[cfg(windows)]
mod protected {
    use anyhow::{ensure, Context, Result};
    use std::{ffi::c_void, fs, io::Write, path::Path, ptr};

    #[repr(C)]
    struct Blob {
        size: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    const UI_FORBIDDEN: u32 = 1;
    const FILE: &str = "friends-session.dpapi";

    fn blob(bytes: &[u8]) -> Result<Blob> {
        Ok(Blob {
            size: u32::try_from(bytes.len())?,
            data: bytes.as_ptr().cast_mut(),
        })
    }

    fn transform(bytes: &[u8], project: &str, encrypt: bool) -> Result<Vec<u8>> {
        ensure!(
            !bytes.is_empty() && bytes.len() <= 64 * 1024,
            "Invalid social credential length"
        );
        let input = blob(bytes)?;
        let binding = format!("FoxyLauncher.SupabaseRefresh.v1:{project}");
        let entropy = blob(binding.as_bytes())?;
        let mut output = Blob {
            size: 0,
            data: ptr::null_mut(),
        };
        // DPAPI only reads the provided blobs. Output is allocated by the OS and
        // freed by LocalFree after copying; user scope is the default.
        unsafe {
            let result = if encrypt {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    &entropy,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    &entropy,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    UI_FORBIDDEN,
                    &mut output,
                )
            };
            if result == 0 {
                return Err(std::io::Error::last_os_error())
                    .context("Windows social credential storage");
            }
            ensure!(!output.data.is_null(), "Missing Windows social credential");
            let decoded = std::slice::from_raw_parts(output.data, output.size as usize).to_vec();
            if !encrypt {
                for i in 0..output.size as usize {
                    ptr::write_volatile(output.data.add(i), 0);
                }
            }
            LocalFree(output.data.cast());
            Ok(decoded)
        }
    }

    pub(super) fn store(dir: &Path, project: &str, token: &str) -> Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&transform(token.as_bytes(), project, true)?)?;
        temp.as_file().sync_all()?;
        temp.persist(dir.join(FILE))?;
        Ok(())
    }

    pub(super) fn load(dir: &Path, project: &str) -> Result<Option<String>> {
        let path = dir.join(FILE);
        match fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
            Ok(meta) => ensure!(
                meta.is_file() && meta.len() <= 64 * 1024,
                "Invalid social credential file"
            ),
        }
        Ok(Some(String::from_utf8(transform(
            &fs::read(path)?,
            project,
            false,
        )?)?))
    }

    pub(super) fn migrate(
        dir: &Path,
        old_project: &str,
        new_project: &str,
        legacy: &str,
    ) -> Result<()> {
        if !new_project.is_empty() && old_project != new_project {
            match fs::remove_file(dir.join(FILE)) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        } else if !legacy.is_empty()
            && super::valid_project(old_project)
            && !dir.join(FILE).try_exists()?
        {
            store(dir, old_project, legacy)?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod protected {
    use anyhow::Result;
    use std::path::Path;
    pub(super) fn store(_: &Path, _: &str, _: &str) -> Result<()> {
        anyhow::bail!("Windows social credential storage is unavailable")
    }
    pub(super) fn load(_: &Path, _: &str) -> Result<Option<String>> {
        anyhow::bail!("Windows social credential storage is unavailable")
    }
    pub(super) fn migrate(_: &Path, _: &str, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

// This checks key type, not authentication. Supabase verifies a legacy JWT's signature.
fn public_project_key(key: &str) -> bool {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    if key.len() > 4096
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    if let Some(suffix) = key.strip_prefix("sb_publishable_") {
        return !suffix.is_empty() && !suffix.contains('.');
    }
    let mut parts = key.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if header.is_empty() || signature.is_empty() {
        return false;
    }
    URL_SAFE_NO_PAD
        .decode(payload)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|claims| claims["role"].as_str() == Some("anon"))
}

fn valid_project(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.path() == "/"
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && u.scheme() == "https"
    })
}
pub fn start(app: AppHandle) -> Result<()> {
    let store = app.state::<Store>();
    let dir = &store.folder;
    let mut config: Config = fs::read(dir.join("supabase.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    // Only a public project key may be bundled. An explicit config overrides the pair.
    if !dir.join("supabase.json").exists()
        && std::env::var_os("SUPABASE_URL").is_none()
        && std::env::var_os("SUPABASE_ANON_KEY").is_none()
    {
        if let (Some(url), Some(key)) = (
            option_env!("FOXY_PROJECT_URL"),
            option_env!("FOXY_PUBLISHABLE_KEY"),
        ) {
            if key.starts_with("sb_publishable_") && url.starts_with("https://") {
                config.supabase_url = url.into();
                config.supabase_anon_key = key.into();
            }
        }
    }
    config.bore_host = std::env::var("BORE_HOST").unwrap_or(config.bore_host);

    config.supabase_url = std::env::var("SUPABASE_URL")
        .unwrap_or(config.supabase_url)
        .trim_end_matches('/')
        .into();
    config.supabase_anon_key =
        std::env::var("SUPABASE_ANON_KEY").unwrap_or(config.supabase_anon_key);
    let configured_project =
        if valid_project(&config.supabase_url) && public_project_key(&config.supabase_anon_key) {
            config.supabase_url.as_str()
        } else {
            ""
        };
    let mut cache = load_cache(dir, configured_project)?;
    offline(&mut cache);
    protected::migrate(
        dir,
        &cache.project,
        configured_project,
        &cache.legacy_refresh,
    )?;
    cache.legacy_refresh.clear();
    if !configured_project.is_empty() && cache.project != configured_project {
        cache.project = configured_project.to_owned();
        cache.people.clear();
        cache.handled.clear();
    }
    save(dir, &cache)?;
    app.manage(Social {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()?,
        actions: AsyncMutex::new(()),
        config,
        cache: AsyncMutex::new(cache),
        live: Mutex::default(),
        wake: Notify::new(),
        session: AsyncMutex::default(),
    });
    tauri::async_runtime::spawn(async move {
        let social = app.state::<Social>();
        loop {
            let revision = social.cache.lock().await.begin_sync();
            if let Err(e) = sync(&app, "sync", "", revision).await {
                let mut cache = social.cache.lock().await;
                if cache.revision == revision {
                    offline(&mut cache);
                    if let Ok(mut l) = social.live.lock() {
                        l.error = e.to_string();
                    }
                }
            }
            let _ = app.emit("social:changed", ());
            let _ = tokio::time::timeout(Duration::from_secs(30), social.wake.notified()).await;
        }
    });
    Ok(())
}

async fn realtime(app: AppHandle, url: String, jwt: String) -> Result<()> {
    use tokio_tungstenite::tungstenite::Message;
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await?;
    let join = json!({"topic":"realtime:public:foxy_signal","event":"phx_join","ref":"1","payload":{
 "access_token":jwt,"config":{"broadcast":{"self":false},"presence":{"key":""},"postgres_changes":[{"event":"*","schema":"public","table":"foxy_signal"}]}}});
    ws.send(Message::Text(join.to_string().into())).await?;
    let mut tick = tokio::time::interval(Duration::from_secs(24));
    tick.tick().await;
    let mut pending = false;
    loop {
        tokio::select! {
        msg=ws.next()=>{
        let Some(msg)=msg else{break};
        if let Message::Text(data)=msg?{
        let v:Value=serde_json::from_str(&data)?;
        if v["event"]=="postgres_changes"{app.state::<Social>().wake.notify_one();}
        if v["event"]=="phx_reply"{
            ensure!(v["payload"]["status"]=="ok","Realtime");
            if v["ref"]=="1"{app.state::<Social>().wake.notify_one();}
            if v["ref"]=="2"{pending=false;}
        }
        if v["event"]=="phx_error"||v["event"]=="phx_close"{break}
        }
        }
        _=tick.tick()=>{
        if pending{break}
        pending=true;
        ws.send(Message::Text(json!({"topic":"phoenix","event":"heartbeat","payload":{},"ref":"2"}).to_string().into())).await?;
        }
        }
    }
    Ok(())
}

async fn sync(app: &AppHandle, action: &str, target: &str, revision: u64) -> Result<()> {
    let s = app.state::<Social>();
    let store = app.state::<Store>();
    let url = &s.config.supabase_url;
    let key = &s.config.supabase_anon_key;
    ensure!(!url.is_empty() && !key.is_empty(), "local");
    ensure!(
        valid_project(url) && public_project_key(key),
        "Supabase config"
    );
    let http = &s.http;
    let mutation = action != "sync";
    let mut session = s.session.lock().await;
    let now = chrono::Utc::now().timestamp();
    if session.1 <= now + 60 {
        let (route, data) = match protected::load(&store.folder, url)? {
            Some(refresh) => (
                "token?grant_type=refresh_token",
                json!({"refresh_token": refresh}),
            ),
            None => ("signup", json!({})),
        };
        let v: Value = http
            .post(format!("{url}/auth/v1/{route}"))
            .header("apikey", key)
            .json(&data)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let refresh = v["refresh_token"].as_str().context("Supabase Auth")?;
        protected::store(&store.folder, url, refresh)?;
        session.0 = v["access_token"].as_str().context("Supabase JWT")?.into();
        session.1 = now + v["expires_in"].as_i64().unwrap_or(3600);
        if let Some(task) = session.2.take() {
            task.abort();
        }
    }
    if session.2.as_ref().is_none_or(|t| t.inner().is_finished()) {
        let endpoint = format!(
            "{}/realtime/v1/websocket?apikey={key}&vsn=1.0.0",
            url.replacen("https://", "wss://", 1)
        );
        let a = app.clone();
        let jwt = session.0.clone();
        session.2 = Some(tauri::async_runtime::spawn(async move {
            let _ = realtime(a, endpoint, jwt).await;
        }));
    }
    let token = session.0.clone();
    drop(session);
    let playing = {
        let l = s.live.lock().map_err(|_| anyhow::anyhow!("social lock"))?;
        l.public_game().cloned().map(|mut presence| {
            // The socket visited as a guest is not ours to distribute.
            presence.server_name.clear();
            presence
        })
    };
    let body = {
        let c = s.cache.lock().await;
        json!({"fid":c.friend_id,"code":code(&c,&store).map_err(anyhow::Error::msg)?,"playing":playing,"action":action,"target":target})
    };
    let response = http
        .post(format!("{url}/rest/v1/rpc/foxy_sync"))
        .header("apikey", key)
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await?;
    if response.status() == 401 {
        let mut session = s.session.lock().await;
        if session.0 == token {
            session.1 = 0;
        }
    }
    if response.status() == 409 && action == "sync" {
        let mut c = s.cache.lock().await;
        if c.revision != revision {
            return Ok(());
        }
        c.digits = (c.digits + 1) % 10000;
        save(&store.folder, &c)?;
    }
    let mut people: Vec<Friend> = response.error_for_status()?.json().await?;
    let mut cache = s.cache.lock().await;
    if !cache.accept_reply(revision, mutation) {
        return Ok(());
    }
    cache.filter_invites(&mut people);
    for friend in &mut people {
        if let Some(presence) = &mut friend.game {
            presence.server_name.clear();
            if friend.invite.is_none() {
                presence.address.clear();
            }
        }
    }
    if game::window_unloaded(app) {
        for p in &people {
            let Some(sent) = &p.invite else { continue };
            if !cache
                .people
                .iter()
                .any(|old| old.friend_id == p.friend_id && old.invite == p.invite)
            {
                if let Err(err) = toast(app, p, sent) {
                    let _ = app.emit("game:log", format!("Windows Toast: {err}"));
                }
            }
        }
    }
    cache.people = people;
    save(&store.folder, &cache)?;
    if let Ok(mut l) = s.live.lock() {
        l.error.clear();
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn friends(
    app: AppHandle,
    action: Option<String>,
    target: Option<String>,
) -> crate::Result<Value> {
    let s = app.state::<Social>();
    let store = app.state::<Store>();
    if action.as_deref() == Some("dismiss") {
        let (id, sent) = target
            .as_deref()
            .and_then(|t| t.split_once('|'))
            .ok_or("Invalid invite")?;
        s.acknowledge(&app, id, sent).await;
    } else if action.as_deref() == Some("start_playit") {
        s.live.lock().map_err(|_| "social lock")?.enable_playit()?;
        s.changed(&app);
    } else if action.as_deref() == Some("playit") {
        let url = s
            .live
            .lock()
            .map_err(|_| "social lock")?
            .playit
            .clone()
            .ok_or("playit unavailable")?;
        let root = std::env::var_os("SystemRoot").ok_or("Windows unavailable")?;
        std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe"))
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else if let Some(action) = action {
        if !matches!(
            action.as_str(),
            "sync" | "request" | "accept" | "reject" | "cancel" | "invite" | "remove"
        ) {
            return Err("Unknown social action".into());
        }
        // Serialize user changes, but never wait for a background poll.
        let _action = if action == "sync" {
            None
        } else {
            Some(s.actions.lock().await)
        };
        let revision = s.cache.lock().await.begin_sync();
        sync(&app, &action, &target.unwrap_or_default(), revision)
            .await
            .map_err(|e| e.to_string())?;
    }
    let c = s.cache.lock().await;
    let l = s.live.lock().map_err(|_| "social lock")?;
    Ok(
        json!({"tag":code(&c,&store)?,"friend_id":c.friend_id,"people":c.people,"error":l.error,
            "playit":l.playit_step(),"queued":l.queued_tag(&c.people),"hosting":l.hosting,
            "local_ready":l.port != 0 && l.server.as_ref().is_some_and(|g| g.address.is_empty()),
            "host":l.public_game().filter(|g|!g.address.is_empty())}),
    )
}

pub(crate) fn defer_exit(app: &AppHandle) -> bool {
    let social = app.state::<Social>();
    let Ok(mut live) = social.live.lock() else {
        return false;
    };
    if !live.hosting {
        return false;
    }
    live.exiting = true;
    if let Some(stop) = live.stop.take() {
        let _ = stop.send(());
    }
    true
}

#[cfg(windows)]
fn toast(app: &AppHandle, friend: &Friend, sent: &str) -> Result<()> {
    use windows::{
        core::{IInspectable, HSTRING},
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
    };
    let ru = matches!(
        app.state::<Store>()
            .lock()
            .map_err(anyhow::Error::msg)?
            .profile
            .prefs
            .language,
        crate::Language::Ru
    );
    let (title, join) = if ru {
        (
            "зовёт в мир. Нажмите, чтобы присоединиться после выхода из игры.",
            "Присоединиться",
        )
    } else {
        ("invited you. Click to join after exiting the game.", "Join")
    };
    let doc = XmlDocument::new()?;
    let tag = &friend.tag;
    doc.LoadXml(&HSTRING::from(format!(r#"<toast launch="join"><visual><binding template="ToastGeneric"><text>FoxyLauncher</text><text>{tag} {title}</text></binding></visual><actions><action content="{join}" arguments="join" activationType="foreground"/></actions></toast>"#)))?;
    let notification = ToastNotification::CreateToastNotification(&doc)?;
    notification.SetTag(&HSTRING::from("FoxyInvite"))?;
    let handle = app.clone();
    let invite = (friend.friend_id.clone(), sent.to_owned());
    notification.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            // The banner and its only button both mean "join".
            handle.state::<Social>().update(&handle, |s| {
                s.queued = Some(invite.clone());
            });
            Ok(())
        },
    ))?;
    let app_id = &app.config().identifier;
    let registration = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{app_id}"))?;
    registration.set_string("DisplayName", "FoxyLauncher")?;
    let id = HSTRING::from(app_id);
    ToastNotificationManager::CreateToastNotifierWithId(&id)?.Show(&notification)?;
    // Keep the in-process activation handler alive while WebView2 is gone.
    app.state::<Social>()
        .live
        .lock()
        .map_err(|_| anyhow::anyhow!("social lock"))?
        .toast = Some(notification);
    Ok(())
}
#[cfg(not(windows))]
fn toast(_: &AppHandle, _: &Friend, _: &str) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_server_requires_explicit_playit_request() {
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let mut live = Live {
            server: Some(Game::default()),
            start_playit: Some(tx),
            ..Live::default()
        };
        assert_eq!(live.playit_step(), Some("manual"));
        assert!(live.public_game().is_none());
        assert_eq!(
            rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        );
        live.enable_playit().unwrap();
        assert!(rx.try_recv().is_ok());
        assert!(live.enable_playit().is_err());
        assert_eq!(live.playit_step(), Some("starting"));
        live.playit = Some("https://playit.gg/claim/example".into());
        assert_eq!(live.playit_step(), Some("claim"));
        assert!(live.public_game().is_none());
    }
    #[test]
    fn trusted_endpoints() {
        assert!(valid_project("https://project.supabase.co"));
        assert!(!valid_project("https://user@example.com"));
        assert!(!valid_project("https://example.com/path"));
        assert!(!valid_project("http://example.com"));
        assert!(valid_address("relay.example:41017", "relay.example"));
        assert!(!valid_address("relay.example:41017", ""));
    }
    #[test]
    fn join_targets() {
        for s in [
            "8.8.8.8:25565",
            "fox.joinmc.link",
            "fox.ply.gg:12345",
            "pink-fox.eu.e4mc.link",
        ] {
            assert!(valid_address(s, ""))
        }
        for s in [
            "localhost:22",
            "bore.pub:2048",
            "fox.ply.gg:0",
            "10.0.0.2:25565",
            "100.64.1.1:25565",
            "8.8.8.8:22",
            "x.e4mc.link.evil",
            "--server foo.e4mc.link",
            "127.0.0.1",
        ] {
            assert!(!valid_address(s, ""))
        }
    }
    #[test]
    fn accepted_invite_stays_hidden_after_restore() -> Result<()> {
        let friend = Friend {
            tag: "Fox#0001".into(),
            friend_id: "1".into(),
            relation: "friend".into(),
            status: "in_game".into(),
            game: Some(Game::default()),
            invite: Some("first".into()),
        };
        let mut other = friend.clone();
        other.friend_id = "2".into();
        let mut people = vec![friend, other];
        let live = Live {
            queued: Some(("1".into(), "first".into())),
            ..Live::default()
        };
        assert_eq!(live.queued_tag(&people), Some("Fox#0001"));
        let mut cache = Cache {
            people: people.clone(),
            ..Cache::default()
        };
        cache.acknowledge("1", "first");
        assert!(cache.people[0].invite.is_none());
        let mut restored: Cache = serde_json::from_slice(&serde_json::to_vec(&cache)?)?;
        offline(&mut restored);
        restored.filter_invites(&mut people);
        assert_eq!(live.queued_tag(&people), None);
        assert!(people[0].invite.is_none() && people[0].game.is_some());
        assert_eq!(people[1].invite.as_deref(), Some("first"));
        people[0].invite = Some("second".into());
        restored.filter_invites(&mut people);
        assert_eq!(live.queued_tag(&people), None);
        assert_eq!(people[0].invite.as_deref(), Some("second"));
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    fn migrates_legacy_token_to_user_protected_storage() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = "https://test.invalid";
        let fixture = "synthetic-fixture-token";
        let cache: Cache = serde_json::from_value(json!({"refresh": fixture}))?;
        assert_eq!(cache.legacy_refresh, fixture);
        protected::migrate(dir.path(), original, original, &cache.legacy_refresh)?;
        assert_eq!(
            protected::load(dir.path(), original)?.as_deref(),
            Some(fixture)
        );
        assert!(protected::load(dir.path(), "https://other.invalid").is_err());
        save(dir.path(), &cache)?;
        let sanitized = fs::read_to_string(dir.path().join("friends.json"))?;
        assert!(!sanitized.contains("refresh") && !sanitized.contains(fixture));
        assert_eq!(
            fs::read_to_string(dir.path().join("friends.json.bak"))?,
            sanitized
        );
        Ok(())
    }

    #[test]
    fn only_public_supabase_keys_are_accepted() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let local_key = |role| {
            let payload = URL_SAFE_NO_PAD.encode(json!({"role": role}).to_string());
            format!("header.{payload}.signature")
        };
        assert!(public_project_key("sb_publishable_fixture"));
        assert!(public_project_key(&local_key("anon")));
        assert!(!public_project_key("sb_secret_fixture"));
        assert!(!public_project_key(&local_key("service_role")));
        assert!(!public_project_key("sb_publishable_"));
    }

    #[test]
    fn late_poll_cannot_overwrite_invitation() {
        let mut c = Cache::default();
        let slow_poll = c.begin_sync();
        let invitation = c.begin_sync();
        let second_poll = c.begin_sync();
        assert!(c.accept_reply(invitation, true));
        assert!(!c.accept_reply(slow_poll, false));
        assert!(!c.accept_reply(second_poll, false));
        let latest = c.begin_sync();
        assert!(c.accept_reply(latest, false));
    }

    #[test]
    fn damaged_cache_is_backed_up_and_rebuilt_once() -> Result<()> {
        for bytes in [&[0_u8; 169][..], b"", br#"{"people":["#] {
            let dir = tempfile::tempdir()?;
            let path = dir.path();
            fs::write(path.join("friends.json"), bytes)?;
            let project = "https://test.invalid";
            let cache = load_cache(path, project)?;
            assert_eq!(cache.project, project);
            assert!(cache.people.is_empty() && cache.digits < 10000);
            Uuid::parse_str(&cache.friend_id)?;
            let backup = fs::read_dir(path)?.next().context("missing backup")??;
            assert!(backup
                .file_name()
                .to_string_lossy()
                .starts_with("friends.corrupt-"));
            assert_eq!(fs::read(backup.path())?, bytes);
            save(path, &cache)?;
            assert_eq!(load_cache(path, project)?.friend_id, cache.friend_id);
            assert_eq!(fs::read_dir(path)?.count(), 3);
            fs::write(path.join("friends.json"), b"{}")?;
            assert_eq!(load_cache(path, project)?.friend_id, cache.friend_id);
        }
        Ok(())
    }

    #[test]
    fn unreadable_cache_is_not_replaced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("friends.json");
        fs::create_dir(&path)?;
        assert!(load_cache(dir.path(), "").is_err());
        assert!(path.is_dir());
        Ok(())
    }

    #[test]
    fn offline_keeps_contacts_only() -> Result<()> {
        let c = Cache {
            people: vec![Friend {
                tag: "Fox#0001".into(),
                friend_id: "1".into(),
                relation: "friend".into(),
                status: "in_game".into(),
                game: Some(Game::default()),
                invite: Some("now".into()),
            }],
            ..Cache::default()
        };
        let dir = tempfile::tempdir()?;
        save(dir.path(), &c)?;
        let c: Cache = serde_json::from_slice(&fs::read(dir.path().join("friends.json"))?)?;
        assert_eq!(c.people[0].status, "offline");
        assert!(c.people[0].invite.is_none() && c.people[0].game.is_none());
        Ok(())
    }
}
