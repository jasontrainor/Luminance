//! Jellyfin session socket: lets the official apps and the web UI cast to this player and
//! control it ("Play on Luminance"). Connects to `/socket`, keeps it alive, reconnects with backoff,
//! and turns server messages into [`SessionCommand`]s for the UI thread.

use crate::nav::Nav;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const TICKS: f64 = 10_000_000.0;

#[derive(Debug, Clone, PartialEq)]
pub enum SessionCommand {
    /// Play these items in order, the first from `start` seconds.
    Play { ids: Vec<String>, start: f64 },
    PlayPause,
    Pause,
    Unpause,
    Stop,
    SeekTo(f64),
    SeekBy(f64),
    Next,
    Previous,
    Nav(Nav),
    Volume(f64),
    VolumeStep(f64),
    Mute(Option<bool>),
    Message(String),
    Text(String),
    /// SyncPlay: do `command` ("Unpause", "Pause", "Seek", "Stop") at server time `when_ms`
    /// from `position` seconds.
    SyncCommand { command: String, when_ms: i64, position: f64, playlist_item_id: String },
    /// SyncPlay group news: `kind` ("GroupJoined", "UserJoined", "PlayQueue", …) and its data.
    SyncGroup { kind: String, data: Value },
}

/// Parses one server message; None for messages we don't act on.
pub fn parse(text: &str) -> Option<SessionCommand> {
    let v: Value = serde_json::from_str(text).ok()?;
    let data = v.get("Data");
    match v.get("MessageType")?.as_str()? {
        "Play" => {
            let d = data?;
            let ids: Vec<String> = d.get("ItemIds")?.as_array()?.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
            if ids.is_empty() {
                return None;
            }
            // PlayNext/PlayLast would need a queue manager; treat everything as play now.
            let start = d.get("StartPositionTicks").and_then(Value::as_f64).unwrap_or(0.0) / TICKS;
            let index = d.get("StartIndex").and_then(Value::as_u64).unwrap_or(0) as usize;
            let ids = ids.into_iter().skip(index).collect::<Vec<_>>();
            Some(SessionCommand::Play { ids, start })
        }
        "Playstate" => {
            let d = data?;
            Some(match d.get("Command")?.as_str()? {
                "PlayPause" => SessionCommand::PlayPause,
                "Pause" => SessionCommand::Pause,
                "Unpause" => SessionCommand::Unpause,
                "Stop" => SessionCommand::Stop,
                "Seek" => SessionCommand::SeekTo(d.get("SeekPositionTicks").and_then(Value::as_f64).unwrap_or(0.0) / TICKS),
                "Rewind" => SessionCommand::SeekBy(-10.0),
                "FastForward" => SessionCommand::SeekBy(30.0),
                "NextTrack" => SessionCommand::Next,
                "PreviousTrack" => SessionCommand::Previous,
                _ => return None,
            })
        }
        "GeneralCommand" => {
            let d = data?;
            let args = d.get("Arguments");
            let arg = |k: &str| args.and_then(|a| a.get(k)).and_then(Value::as_str).map(str::to_string);
            Some(match d.get("Name")?.as_str()? {
                "MoveUp" => SessionCommand::Nav(Nav::Up),
                "MoveDown" => SessionCommand::Nav(Nav::Down),
                "MoveLeft" => SessionCommand::Nav(Nav::Left),
                "MoveRight" => SessionCommand::Nav(Nav::Right),
                "Select" => SessionCommand::Nav(Nav::Select),
                "Back" => SessionCommand::Nav(Nav::Back),
                "GoHome" => SessionCommand::Nav(Nav::Home),
                "GoToSearch" => SessionCommand::Nav(Nav::Search),
                "GoToSettings" => SessionCommand::Nav(Nav::Settings),
                "ToggleFullscreen" => SessionCommand::Nav(Nav::Fullscreen),
                "ToggleContextMenu" | "ToggleOsdMenu" => SessionCommand::Nav(Nav::Menu),
                "VolumeUp" => SessionCommand::VolumeStep(5.0),
                "VolumeDown" => SessionCommand::VolumeStep(-5.0),
                "Mute" => SessionCommand::Mute(Some(true)),
                "Unmute" => SessionCommand::Mute(Some(false)),
                "ToggleMute" => SessionCommand::Mute(None),
                "SetVolume" => SessionCommand::Volume(arg("Volume")?.parse().ok()?),
                "DisplayMessage" => {
                    let header = arg("Header").unwrap_or_default();
                    let text = arg("Text").unwrap_or_default();
                    SessionCommand::Message(if header.is_empty() { text } else { format!("{header}: {text}") })
                }
                "SendString" => SessionCommand::Text(arg("String")?),
                _ => return None,
            })
        }
        "SyncPlayCommand" => {
            let d = data?;
            Some(SessionCommand::SyncCommand {
                command: d.get("Command")?.as_str()?.to_string(),
                when_ms: d.get("When").and_then(Value::as_str).and_then(jellyfin_client::parse_iso_ms).unwrap_or(0),
                position: d.get("PositionTicks").and_then(Value::as_f64).unwrap_or(0.0) / TICKS,
                playlist_item_id: d.get("PlaylistItemId").and_then(Value::as_str).unwrap_or_default().to_string(),
            })
        }
        "SyncPlayGroupUpdate" => {
            let d = data?;
            Some(SessionCommand::SyncGroup {
                kind: d.get("Type")?.as_str()?.to_string(),
                data: d.get("Data").cloned().unwrap_or(Value::Null),
            })
        }
        _ => None,
    }
}

/// `ws(s)://host/socket?ApiKey=..&deviceId=..` for an `http(s)://` server URL.
pub fn socket_url(server: &str, token: &str, device_id: &str) -> String {
    let base = server.trim_end_matches('/');
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    };
    format!("{ws}/socket?ApiKey={token}&deviceId={device_id}")
}

/// Runs until aborted: connect, keep alive, deliver commands, reconnect on failure.
pub async fn run(url: String, deliver: impl Fn(SessionCommand) + Send + 'static) {
    let mut backoff = Duration::from_secs(2);
    let mut last_error: Option<String> = None;
    loop {
        match tokio_tungstenite::connect_async(url.as_str()).await {
            Ok((ws, _)) => {
                backoff = Duration::from_secs(2);
                last_error = None;
                let (mut tx, mut rx) = ws.split();
                let mut keepalive = tokio::time::interval(Duration::from_secs(30));
                loop {
                    tokio::select! {
                        msg = rx.next() => match msg {
                            Some(Ok(Message::Text(t))) => {
                                let t = t.to_string();
                                if t.contains("\"ForceKeepAlive\"") {
                                    // Data = server timeout in seconds; ping at half of it.
                                    let secs = serde_json::from_str::<Value>(&t).ok()
                                        .and_then(|v| v.get("Data").and_then(Value::as_u64)).unwrap_or(60);
                                    keepalive = tokio::time::interval(Duration::from_secs((secs / 2).max(5)));
                                    let _ = tx.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await;
                                } else if let Some(cmd) = parse(&t) {
                                    deliver(cmd);
                                }
                            }
                            Some(Ok(Message::Ping(p))) => { let _ = tx.send(Message::Pong(p)).await; }
                            Some(Ok(_)) => {}
                            Some(Err(_)) | None => break,
                        },
                        _ = keepalive.tick() => {
                            if tx.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            Err(e) => {
                // Log each distinct failure once, not on every retry.
                let e = e.to_string();
                if last_error.as_deref() != Some(e.as_str()) {
                    eprintln!("session socket: {e}");
                    last_error = Some(e);
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

impl crate::app::App {
    /// Connects to the server's session socket so other Jellyfin apps can cast here.
    pub fn start_session_socket(&mut self) {
        if let Some(t) = self.session_task.take() {
            t.abort();
        }
        let Some(session) = self.client.as_ref().and_then(|c| c.session()) else { return };
        let url = socket_url(&session.server_url, &session.access_token, &self.device.device_id);
        let task = self.rt.spawn(run(url, |cmd| {
            let _ = slint::invoke_from_event_loop(move || crate::app::with_app(move |a| a.session_command(cmd)));
        }));
        self.session_task = Some(task.abort_handle());
    }

    fn session_command(&mut self, cmd: SessionCommand) {
        let playing = self.playback.is_some();
        match cmd {
            SessionCommand::Play { ids, start } => {
                let Some(client) = self.client.clone() else { return };
                let mut ids = ids.into_iter();
                let Some(first) = ids.next() else { return };
                let queue: Vec<String> = ids.collect();
                self.spawn(
                    async move { client.item(&first, jellyfin_client::Source::Network).await },
                    move |app, r| match r {
                        Ok(item) => {
                            let mut m = crate::data::Media::from(&item);
                            m.resume = start;
                            app.play_media(&m, start > 0.0, queue);
                        }
                        Err(e) => app.notify(format!("Couldn't play what was sent: {e}")),
                    },
                );
            }
            SessionCommand::PlayPause if playing => {
                self.user_toggle_pause();
            }
            SessionCommand::Pause => {
                let _ = self.player.set_pause(true);
            }
            SessionCommand::Unpause => {
                let _ = self.player.set_pause(false);
            }
            SessionCommand::Stop if playing => self.stop_playback(),
            SessionCommand::SeekTo(s) => self.mpris_seek_to(s),
            SessionCommand::SeekBy(s) => self.mpris_seek_by(s),
            SessionCommand::Next => self.mpris_next(),
            SessionCommand::Previous => self.mpris_seek_to(0.0),
            SessionCommand::Nav(n) => self.nav(n),
            SessionCommand::Volume(v) => self.set_volume(v),
            SessionCommand::VolumeStep(d) => self.set_volume(self.player.state().volume + d),
            SessionCommand::Mute(m) => {
                let muted = m.unwrap_or(!self.player.state().muted);
                let _ = self.player.set_mute(muted);
            }
            SessionCommand::Message(t) => self.notify(t),
            SessionCommand::Text(t) => self.remote_text(&t, false),
            SessionCommand::SyncCommand { command, when_ms, position, playlist_item_id } => {
                self.syncplay_command(&command, when_ms, position, &playlist_item_id)
            }
            SessionCommand::SyncGroup { kind, data } => self.syncplay_group(&kind, &data),
            _ => {}
        }
        self.push_remote_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_play() {
        let m = r#"{"MessageType":"Play","Data":{"ItemIds":["a","b","c"],"StartPositionTicks":600000000,"PlayCommand":"PlayNow","StartIndex":1}}"#;
        assert_eq!(parse(m), Some(SessionCommand::Play { ids: vec!["b".into(), "c".into()], start: 60.0 }));
    }

    #[test]
    fn parses_playstate_and_commands() {
        assert_eq!(parse(r#"{"MessageType":"Playstate","Data":{"Command":"Seek","SeekPositionTicks":100000000}}"#), Some(SessionCommand::SeekTo(10.0)));
        assert_eq!(parse(r#"{"MessageType":"Playstate","Data":{"Command":"PlayPause"}}"#), Some(SessionCommand::PlayPause));
        assert_eq!(parse(r#"{"MessageType":"GeneralCommand","Data":{"Name":"MoveDown","Arguments":{}}}"#), Some(SessionCommand::Nav(Nav::Down)));
        assert_eq!(parse(r#"{"MessageType":"GeneralCommand","Data":{"Name":"SetVolume","Arguments":{"Volume":"40"}}}"#), Some(SessionCommand::Volume(40.0)));
        assert_eq!(
            parse(r#"{"MessageType":"GeneralCommand","Data":{"Name":"DisplayMessage","Arguments":{"Header":"Hi","Text":"there"}}}"#),
            Some(SessionCommand::Message("Hi: there".into()))
        );
        assert_eq!(parse(r#"{"MessageType":"UserDataChanged","Data":{}}"#), None);
        assert_eq!(parse("not json"), None);
    }

    #[test]
    fn builds_socket_urls() {
        assert_eq!(socket_url("http://h:8096/", "t", "d"), "ws://h:8096/socket?ApiKey=t&deviceId=d");
        assert_eq!(socket_url("https://h.example", "t", "d"), "wss://h.example/socket?ApiKey=t&deviceId=d");
    }
}
