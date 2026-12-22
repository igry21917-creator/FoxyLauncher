use crate::{Language, Preferences, Store};
use discord_rich_presence::{
    activity::{Activity, Timestamps},
    DiscordIpc, DiscordIpcClient,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

fn details(p: &Preferences, playing: bool) -> String {
    let ru = matches!(p.language, Language::Ru);
    if !playing {
        return if ru {
            "В меню FoxyLauncher"
        } else {
            "In FoxyLauncher menu"
        }
        .into();
    }
    let loader = match p.loader.as_str() {
        "neoforge" => "NeoForge",
        "forge" => "Forge",
        "fabric" => "Fabric",
        "optifine" => "OptiFine",
        "quilt" => "Quilt",
        "local" => "Local",
        _ => "Vanilla",
    };
    let verb = if ru { "Играет в" } else { "Playing" };
    format!("{verb} Minecraft {} ({loader})", p.version)
}

// Named-pipe IPC can block, so never hold the launcher lock while talking to Discord.
pub(crate) fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut client: Option<DiscordIpcClient> = None;
        let mut enabled = false;
        let mut previous = String::new();
        let mut started = None;
        let mut refresh = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let store = app.state::<Store>();
            let Ok(state) = store.lock() else {
                return;
            };
            let p = &state.profile.prefs;
            let playing = state.status.stage == "launching";
            if playing {
                started.get_or_insert_with(|| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs() as i64
                });
            } else {
                started = None;
            }
            let active = p.discord;
            let text = details(p, playing);
            drop(state);
            if enabled != active {
                if let Some(mut c) = client.take() {
                    let _ = c.clear_activity();
                    let _ = c.close();
                }
                enabled = active;
                refresh = 0;
            }
            if !enabled {
                continue;
            }
            if previous == text && refresh > 0 {
                refresh -= 1;
                continue;
            }
            previous = text.clone();
            refresh = 6;
            if client.is_none() {
                let mut c = DiscordIpcClient::new("1581354692863070453");
                if c.connect().is_err() {
                    continue;
                }
                client = Some(c);
            }
            let mut activity = Activity::new().details(text);
            if let Some(t) = started {
                activity = activity.timestamps(Timestamps::new().start(t));
            }
            if client
                .as_mut()
                .is_some_and(|c| c.set_activity(activity).is_err())
            {
                client = None;
                refresh = 0;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_and_game() -> serde_json::Result<()> {
        let mut p: Preferences =
            serde_json::from_str(r#"{"version":"1.21.1","loader":"neoforge"}"#)?;
        assert!(p.discord && p.show_skin);
        assert_eq!(details(&p, false), "В меню FoxyLauncher");
        assert_eq!(details(&p, true), "Играет в Minecraft 1.21.1 (NeoForge)");
        p.language = Language::En;
        assert_eq!(details(&p, true), "Playing Minecraft 1.21.1 (NeoForge)");
        Ok(())
    }
}
