use super::*;
use igd_next::{
    aio::{
        tokio::{search_gateway, Tokio},
        Gateway,
    },
    PortMappingProtocol::TCP,
};
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    task::JoinSet,
};

pub(super) type Router = Gateway<Tokio>;
const SETUP: &str = r"https://playit\.gg/(?:claim|account/agents)/[a-zA-Z0-9_-]+";
const PORT: u16 = 25565;
const WAIT: Duration = Duration::from_secs(5);
const URL: &str = "https://github.com/playit-cloud/playit-agent/releases/download/v0.16.5/playit-windows-x86_64-signed.exe";
const HASH: &str = "278610a5e707d8b56e06d444b7fde189b409be9c520c0b840baf1363bfe919b6";

pub(super) async fn close(router: &mut Option<Router>) {
    if let Some(gateway) = router.take() {
        let _ = timeout(WAIT, gateway.remove_port(TCP, PORT)).await;
    }
}

// Java stays loopback-only. Expose a LAN listener only for the lifetime of the lease.
async fn map() -> Result<(Router, TcpListener, String)> {
    let gateway = search_gateway(Default::default()).await?;
    let ip = gateway.get_external_ip().await?;
    ensure!(crate::social::public_ip(ip), "No public IPv4");
    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    socket.connect(gateway.addr).await?;
    let listener = TcpListener::bind((socket.local_addr()?.ip(), PORT)).await?;
    gateway
        .add_port(TCP, PORT, listener.local_addr()?, 120, "FoxyLauncher")
        .await?;
    Ok((gateway, listener, format!("{ip}:{PORT}")))
}

async fn forward(gateway: &Router, listener: TcpListener) -> Result<()> {
    let mut clients = JoinSet::new();
    let mut renew = tokio::time::interval(Duration::from_secs(60));
    renew.tick().await;
    loop {
        tokio::select! {
            _ = renew.tick() => {
                timeout(WAIT, gateway.add_port(TCP,PORT,listener.local_addr()?,120,"FoxyLauncher")).await??;
            }
            incoming = listener.accept(), if clients.len()<128 => {
                let (mut peer,_) = incoming?;
                clients.spawn(async move {
                    let mut java = TcpStream::connect(("127.0.0.1", PORT)).await?;
                    tokio::io::copy_bidirectional(&mut peer,&mut java).await
                });
            }
            _ = clients.join_next(), if !clients.is_empty() => {}
        }
    }
}

fn mapping(line: &str) -> Option<&str> {
    let (source, target) = line.split_once(" => ")?;
    let address = source.split_whitespace().last()?;
    if !matches!(
        target.split_whitespace().next()?,
        "127.0.0.1:25565" | "localhost:25565"
    ) || target.contains("(disabled)")
        || target.contains("Udp")
        || !crate::social::playit_address(address)
    {
        return None;
    }
    Some(address)
}

pub(super) async fn run(
    app: &AppHandle,
    p: &Preferences,
    port: u16,
    router: &mut Option<Router>,
) -> Result<()> {
    let store = app.state::<Store>();
    let social = app.state::<Social>();
    let local = Game::new(&store, p);
    let publish = |address: String| {
        let mut game = local.clone();
        game.address = address;
        social.update(app, |s| {
            s.server = Some(game);
            s.port = port;
            s.playit = None;
        });
    };
    let relay = social.relay();
    if !relay.is_empty() {
        let connect = bore_cli::client::Client::new("127.0.0.1", port, relay, 0, None);
        let client = timeout(Duration::from_secs(15), connect)
            .await
            .context("Bore timeout")??;
        publish(format!("{relay}:{}", client.remote_port()));
        client.listen().await?;
        anyhow::bail!("Bore disconnected");
    }
    if let Ok(Ok((gateway, listener, address))) = timeout(WAIT, map()).await {
        let gateway = router.insert(gateway);
        publish(address);
        let _ = forward(gateway, listener).await;
        social.update(app, |s| s.server = None);
        close(router).await;
    }
    let _ = app.emit("game:log", "[server] UPnP unavailable. Local server ready.");
    loop {
        let (tx, rx) = oneshot::channel();
        social.update(app, |s| {
            s.server = Some(local.clone());
            s.port = port;
            s.playit = None;
            s.start_playit = Some(tx);
        });
        // The outer select can stop Java while waiting for the user's choice.
        rx.await?;
        if let Err(error) = playit(app, &local, publish).await {
            let _ = app.emit("game:log", format!("[server] playit.gg: {error:#}"));
        }
    }
}

async fn playit(app: &AppHandle, local: &Game, publish: impl Fn(String)) -> Result<()> {
    let store = app.state::<Store>();
    let social = app.state::<Social>();
    let dir = store.folder.join("tools");
    let exe = dir.join("playit-0.16.5.exe");
    download::fetch(&download::client()?, URL, HASH, &exe).await?;
    let mut cmd = tokio::process::Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .current_dir(dir)
        .args(["--stdout", "--secret_path", "foxy-playit.toml"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut lines = BufReader::new(child.stdout.take().context("playit stdout")?).lines();
    // Agent logs may include guest session credentials. Never forward them to the UI or cloud.
    let setup = regex::Regex::new(SETUP)?;
    let mut last = String::new();
    let mut found = false;
    while let Some(line) = lines.next_line().await? {
        // Each TUNNELS header starts a fresh screen. Retire stale addresses
        // after a complete screen without an active mapping for our port.
        if line.trim_end().ends_with("TUNNELS") {
            if !found && crate::social::playit_address(&last) {
                last = "https://playit.gg/account/tunnels".into();
                social.update(app, |s| {
                    s.server = Some(local.clone());
                    s.playit = Some(last.clone());
                });
            }
            found = false;
        } else if let Some(address) = mapping(&line) {
            found = true;
            if address != last {
                publish(address.to_owned());
                last = address.to_owned();
            }
        } else if let Some(url) = setup.find(&line) {
            if url.as_str() != last {
                last = url.as_str().to_owned();
                social.update(app, |s| {
                    s.server = Some(local.clone());
                    s.playit = Some(last.clone())
                });
            }
        } else if line.contains("tunnel running") && !last.starts_with("https://playit.gg/account/")
        {
            last = "https://playit.gg/account/tunnels".into();
            social.update(app, |s| {
                s.server = Some(local.clone());
                s.playit = Some(last.clone())
            });
        }
    }
    anyhow::bail!("playit.gg agent exited")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claim_links_exclude_guest_sessions() -> Result<()> {
        let setup = regex::Regex::new(SETUP)?;
        assert_eq!(
            setup
                .find(" INFO playit_cli::ui: Visit link to setup https://playit.gg/claim/abc123")
                .map(|m| m.as_str()),
            Some("https://playit.gg/claim/abc123")
        );
        assert!(!setup.is_match("https://playit.gg/login/guest-account/private"));
        assert!(!setup.is_match("https://playit.gg.example.org/claim/x"));
        Ok(())
    }

    #[test]
    fn only_our_minecraft_endpoint() {
        assert_eq!(
            mapping("INFO fox.joinmc.link => 127.0.0.1:25565 (minecraft-java)"),
            Some("fox.joinmc.link")
        );
        assert_eq!(
            mapping("fox.ply.gg:12345 => localhost:25565 (proto: Tcp)"),
            Some("fox.ply.gg:12345")
        );
        for line in [
            "fox.ply.gg => 127.0.0.1:25565 (disabled)",
            "fox.ply.gg => 127.0.0.1:25566",
            "fake.ply.gg.org => localhost:25565",
        ] {
            assert!(mapping(line).is_none());
        }
    }
}
