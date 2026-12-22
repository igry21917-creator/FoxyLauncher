use super::{download, java};
use crate::{Arms, Preferences, Store};
use anyhow::{ensure, Result};
use axum::{
    body::Bytes,
    http::{header::CONTENT_TYPE, StatusCode},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rsa::{
    pkcs8::{EncodePublicKey, LineEnding},
    rand_core::OsRng,
    Pkcs1v15Sign, RsaPrivateKey,
};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) struct Proxy {
    pub arguments: [String; 2],
    // Dropping the sender stops the listener and closes idle keep-alive connections.
    shutdown: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

impl Proxy {
    pub(super) async fn stop(self) {
        let _ = self.shutdown.send(());
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), self.task).await;
    }
}

fn supported(version: &str) -> bool {
    let mut parts = version.split('.');
    match parts.next().and_then(|s| s.parse::<u32>().ok()) {
        Some(1) => parts
            .next()
            .and_then(|v| v.split('-').next()?.parse::<u32>().ok())
            .is_some_and(|n| n >= 8),
        Some(n) => n >= 2,
        None => version
            .split_once('w')
            .and_then(|(y, _)| y.parse::<u32>().ok())
            .is_some_and(|y| y >= 15),
    }
}

async fn agent(root: &Path) -> Result<PathBuf> {
    // Reviewed release asset. Trust the build-time digest, never a mutable
    // cache sidecar or GitHub's "latest" response at runtime.
    // https://github.com/yushijinhun/authlib-injector/releases/expanded_assets/v1.2.8
    const URL: &str = "https://github.com/yushijinhun/authlib-injector/releases/download/v1.2.8/authlib-injector-1.2.8.jar";
    const SHA256: &str = "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10";
    let dir = root.join("runtime");
    let jar = dir.join("authlib-injector-1.2.8.jar");
    if fs::metadata(&jar).is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)
        && download::verified(jar.clone(), SHA256.into()).await?
    {
        return Ok(jar);
    }
    let old = dir.join("authlib-injector.jar");
    if let Ok(file) = fs::File::open(old) {
        // Migrate only the exact trusted bytes, without a fresh download.
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take(1024 * 1024).read_to_end(&mut bytes)?;
        if format!("{:x}", sha2::Sha256::digest(&bytes)) == SHA256 {
            crate::atomic_file(&dir, &jar, &bytes).map_err(anyhow::Error::msg)?;
            return Ok(jar);
        }
    }
    let http = download::client()?;
    download::fetch(&http, URL, SHA256, &jar).await?;
    Ok(jar)
}

fn signed(
    name: &str,
    base: &str,
    slim: bool,
    skin: &str,
    cape: Option<String>,
) -> Result<(Value, Value)> {
    let key = RsaPrivateKey::new(&mut OsRng, 2048)?;
    let public = key.to_public_key().to_public_key_pem(LineEnding::LF)?;
    let meta = json!({"meta":{"implementationName":"FoxyLauncher","serverName":"FoxyLauncher","feature.non_email_login":true},
        "skinDomains":["127.0.0.1","localhost"],"signaturePublickey":public});
    let id = java::offline_uuid(name);
    let model = if slim { "slim" } else { "default" };
    let mut textures = json!({"SKIN":{"url":format!("{base}/{skin}"),"metadata":{"model":model}}});
    if let Some(cape) = cape {
        textures["CAPE"] = json!({"url":format!("{base}/{cape}")});
    }
    let payload = json!({"timestamp":SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64,"profileId":id,"profileName":name,"signatureRequired":true,"textures":textures});
    let value = STANDARD.encode(serde_json::to_vec(&payload)?);
    let sig = key.sign(Pkcs1v15Sign::new::<Sha1>(), &Sha1::digest(value.as_bytes()))?;
    let profile = json!({"id":id,"name":name,"properties":[{"name":"textures","value":value,"signature":STANDARD.encode(sig)}]});
    Ok((meta, profile))
}

async fn serve(jar: &Path, p: &Preferences, skin: Vec<u8>, cape: Option<Vec<u8>>) -> Result<Proxy> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let base = format!("http://{}", listener.local_addr()?);
    let name = p.nickname.clone();
    let id = java::offline_uuid(&name);
    let slim = matches!(p.arms, Arms::Slim);
    let skin_path = format!("/textures/{:x}.png", sha2::Sha256::digest(&skin));
    let cape_path = cape
        .as_ref()
        .map(|c| format!("/textures/{:x}", sha2::Sha256::digest(c)));
    let skin_url = skin_path[1..].to_string();
    let cape_url = cape_path.as_ref().map(|s| s[1..].to_string());
    let url = base.clone();
    let (meta, profile) =
        tokio::task::spawn_blocking(move || signed(&name, &url, slim, &skin_url, cape_url))
            .await??;
    let user = json!({"id":id,"name":p.nickname});
    let prefetched = STANDARD.encode(serde_json::to_vec(&meta)?);
    let lookup = user.clone();
    let by_name = get(
        move |axum::extract::Path(name): axum::extract::Path<String>| async move {
            if user["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(&name))
            {
                Ok(Json(user))
            } else {
                Err(StatusCode::NO_CONTENT)
            }
        },
    );
    let png = Bytes::from(skin);
    let mut routes = Router::new()
        .route("/", get(move || async move { Json(meta) }))
        .route(
            &format!("/sessionserver/session/minecraft/profile/{id}"),
            get(move || async move { Json(profile) }),
        )
        .route("/api/users/profiles/minecraft/{name}", by_name.clone())
        .route("/api/profiles/minecraft/{name}", by_name)
        .route(
            "/api/profiles/minecraft",
            post(move |Json(names): Json<Vec<String>>| async move {
                Json(
                    if names.iter().any(|s| {
                        lookup["name"]
                            .as_str()
                            .is_some_and(|n| n.eq_ignore_ascii_case(s))
                    }) {
                        vec![lookup]
                    } else {
                        vec![]
                    },
                )
            }),
        )
        .route(
            &skin_path,
            get(move || async move { ([(CONTENT_TYPE, "image/png")], png) }),
        )
        .fallback(|| async { StatusCode::NO_CONTENT });
    if let (Some(bytes), Some(path)) = (cape, cape_path) {
        let png = Bytes::from(bytes);
        routes = routes.route(
            &path,
            get(move || async move { ([(CONTENT_TYPE, "image/png")], png) }),
        );
    }
    let (shutdown, closed) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, routes)
            .with_graceful_shutdown(async move {
                let _ = closed.await;
            })
            .await;
    });
    Ok(Proxy {
        arguments: [
            format!("-Dauthlibinjector.yggdrasil.prefetched={prefetched}"),
            format!("-javaagent:{}={base}", jar.display()),
        ],
        shutdown,
        task,
    })
}

pub(super) async fn start(store: &Store, p: &Preferences) -> Result<Option<Proxy>> {
    if !p.show_skin || !supported(&p.version) {
        return Ok(None);
    }
    let Some(file) = store
        .lock()
        .map_err(anyhow::Error::msg)?
        .profile
        .skin
        .clone()
    else {
        return Ok(None);
    };
    let path = store
        .folder
        .join(crate::local_skin(&file).map_err(anyhow::Error::msg)?);
    let skin = fs::read(path)?;
    crate::validate_png(&skin).map_err(anyhow::Error::msg)?;
    let cape = store
        .folder
        .join("capes")
        .join(format!("{}.png", java::offline_uuid(&p.nickname)));
    let cape = if cape.is_file() {
        ensure!(fs::metadata(&cape)?.len() <= 1024 * 1024, "Oversized cape");
        Some(fs::read(cape)?)
    } else {
        None
    };
    let jar = agent(&store.minecraft).await?;
    Ok(Some(serve(&jar, p, skin, cape).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    use rsa::pkcs8::DecodePublicKey;
    #[tokio::test]
    async fn yggdrasil_serves_active_skin_with_launch_identity() -> Result<()> {
        assert!(
            !supported("1.7.10") && supported("1.8") && supported("1.21.1") && supported("26.1")
        );
        let p = Preferences {
            nickname: "Steve".into(),
            show_skin: true,
            arms: Arms::Slim,
            ..Default::default()
        };
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 64, 64);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()?
                .write_image_data(&[255; 64 * 64 * 4])?;
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let id = "5627dd98e6be3c21b8a8e92344183641";
        // Exercise the local proxy without requesting or executing a Java agent.
        let proxy = serve(
            &root.join("authlib-fixture.jar"),
            &p,
            png.clone(),
            Some(vec![3]),
        )
        .await?;
        let game = crate::game::install::Game {
            meta: json!({"mainClass":"Main","arguments":{"game":["--uuid","${auth_uuid}"]}}),
            classpath: vec![root.join("client.jar")],
            natives: root.join("natives"),
            index: "1".into(),
        };
        let cmd = java::launch_with_agent(
            Path::new("java.exe"),
            &game,
            root,
            &p,
            Some(&proxy.arguments),
        )?;
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        assert!(args.windows(2).any(|pair| pair == ["--uuid", id]));
        let prefetched = args[0]
            .strip_prefix("-Dauthlibinjector.yggdrasil.prefetched=")
            .context("prefetch")?;
        let base = args[1]
            .strip_prefix("-javaagent:")
            .context("agent")?
            .rsplit_once('=')
            .context("URL")?
            .1;
        let http = reqwest::Client::builder().no_proxy().build()?;
        let meta = http.get(base).send().await?.json::<Value>().await?;
        let public = rsa::RsaPublicKey::from_public_key_pem(
            meta["signaturePublickey"].as_str().context("key")?,
        )?;
        assert_eq!(
            meta,
            serde_json::from_slice::<Value>(&STANDARD.decode(prefetched)?)?
        );
        assert_eq!(meta["meta"]["implementationName"], "FoxyLauncher");
        assert_eq!(meta["skinDomains"], json!(["127.0.0.1", "localhost"]));
        for path in [
            "api/profiles/minecraft/Steve",
            "api/users/profiles/minecraft/steve",
        ] {
            let user = http
                .get(format!("{base}/{path}"))
                .send()
                .await?
                .json::<Value>()
                .await?;
            assert_eq!(user, json!({"id":id,"name":p.nickname}));
        }
        let profile = http
            .get(format!(
                "{base}/sessionserver/session/minecraft/profile/{id}?unsigned=false"
            ))
            .send()
            .await?
            .json::<Value>()
            .await?;
        assert_eq!(profile["id"], id);
        assert_eq!(profile["name"], p.nickname);
        let prop = &profile["properties"][0];
        assert_eq!(prop["name"], "textures");
        let data = prop["value"].as_str().context("texture")?;
        public.verify(
            Pkcs1v15Sign::new::<Sha1>(),
            &Sha1::digest(data.as_bytes()),
            &STANDARD.decode(prop["signature"].as_str().context("signature")?)?,
        )?;
        let value: Value = serde_json::from_slice(&STANDARD.decode(data)?)?;
        assert!(value["timestamp"].is_u64());
        assert_eq!(value["profileId"], id);
        assert_eq!(value["profileName"], p.nickname);
        assert_eq!(value["signatureRequired"], true);
        assert_eq!(
            value["textures"]["SKIN"]["url"],
            format!("{base}/textures/{:x}.png", sha2::Sha256::digest(&png))
        );
        assert_eq!(value["textures"]["SKIN"]["metadata"]["model"], "slim");
        for (key, bytes) in [("SKIN", png), ("CAPE", vec![3])] {
            let url = value["textures"][key]["url"]
                .as_str()
                .context("texture URL")?;
            let response = http.get(url).send().await?;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[CONTENT_TYPE], "image/png");
            assert_eq!(response.bytes().await?, bytes);
        }
        let addr = base.strip_prefix("http://").context("http")?.to_owned();
        proxy.stop().await;
        let _listener = tokio::net::TcpListener::bind(&addr).await?;
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Downloads the verified release and starts Java with the local agent"]
    async fn agent_live() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let jar = agent(tmp.path()).await?;
        let http = download::client()?;
        let java = java::find(
            &http,
            &crate::minecraft_dir(Path::new(&std::env::var("APPDATA")?))?,
            21,
        )
        .await?;
        let server = serve(&jar, &Preferences::default(), vec![1], None).await?;
        let output = java::command(&java)
            .current_dir(tmp.path())
            .args(&server.arguments)
            .arg("-version")
            .output()
            .await?;
        println!(
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success());
        Ok(())
    }
}
