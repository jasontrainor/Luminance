//! SyncPlay: watching together with other Jellyfin apps. The server runs the group: while
//! in one, play / pause / seek here become requests, and the server's commands (each with
//! a server-clock time to act at) drive the player. The clock offset comes from
//! `/GetUtcTime`.

use crate::app::App;
use crate::data::Media;
use crate::picker::Purpose;
use crate::ChoiceVm;
use jellyfin_client::{Source, iso_from_ms, now_ms, seconds_to_ticks};
use serde_json::{Value, json};

#[derive(Default)]
pub struct SyncState {
    pub group_name: String,
    /// Server clock minus ours, in ms.
    pub offset_ms: i64,
    /// Playlist entry id of what's playing (the server's id, not the item's).
    pub playlist_item_id: String,
    /// A command waiting for its time: (local ms, command, position).
    pub pending: Option<(i64, String, f64)>,
    /// Last time the clock was checked.
    pub last_sync_ms: i64,
    /// Ready has been sent for the current item/seek.
    pub ready_sent: bool,
}

impl App {
    pub fn in_syncplay(&self) -> bool {
        self.syncplay.is_some()
    }

    /// The SyncPlay picker: leave, or start / join a group.
    pub fn open_syncplay(&mut self) {
        let Some(client) = self.client.clone() else { return };
        if let Some(s) = &self.syncplay {
            let choices = vec![ChoiceVm {
                label: "Leave the group".into(),
                detail: format!("Watching together in {}", s.group_name).into(),
                ..Default::default()
            }];
            return self.open_picker(Purpose::SyncPlay { groups: vec![] }, "Watch together", "", choices);
        }
        self.spawn(async move { client.syncplay_groups().await }, |app, r| {
            let groups = match r {
                Ok(g) => g,
                Err(jellyfin_client::Error::Http(403, _)) => return app.notify("Your account isn't allowed to use SyncPlay (a server setting)"),
                Err(e) => return app.notify(format!("SyncPlay: {e}")),
            };
            let mut choices = vec![ChoiceVm {
                label: "Start a group".into(),
                detail: "Others join from their Jellyfin apps".into(),
                ..Default::default()
            }];
            choices.extend(groups.iter().map(|g| ChoiceVm {
                label: g.group_name.clone().unwrap_or_else(|| "Group".into()).into(),
                detail: format!("{} · {}", g.participants.join(", "), g.state.clone().unwrap_or_default()).into(),
                ..Default::default()
            }));
            let ids = groups.into_iter().map(|g| g.group_id).collect();
            app.open_picker(Purpose::SyncPlay { groups: ids }, "Watch together", "SyncPlay keeps everyone at the same point", choices);
        });
    }

    pub(crate) fn syncplay_chosen(&mut self, i: usize, groups: Vec<String>) {
        let Some(client) = self.client.clone() else { return };
        if self.syncplay.is_some() {
            self.syncplay = None;
            self.spawn(async move { client.syncplay("Leave", json!({})).await }, |app, _| app.notify("Left the group"));
            return;
        }
        if i == 0 {
            let name = client.session().map(|s| format!("{}'s group", s.user_name)).unwrap_or_else(|| "Luminance".into());
            // Start with what's playing, from here.
            let start = self
                .playback
                .as_ref()
                .map(|pb| (pb.media.id.clone(), self.player.state().position, !self.player.state().paused));
            self.spawn(
                async move {
                    client.syncplay("New", json!({ "GroupName": name })).await?;
                    if let Some((id, pos, _)) = start {
                        client
                            .syncplay(
                                "SetNewQueue",
                                json!({ "PlayingQueue": [id], "PlayingItemPosition": 0, "StartPositionTicks": seconds_to_ticks(pos) }),
                            )
                            .await?;
                    }
                    Ok::<_, jellyfin_client::Error>(())
                },
                |app, r| {
                    if let Err(e) = r {
                        app.notify(format!("Couldn't start a group: {e}"));
                    }
                },
            );
        } else if let Some(gid) = groups.get(i - 1).cloned() {
            self.spawn(async move { client.syncplay("Join", json!({ "GroupId": gid })).await }, |app, r| {
                if let Err(e) = r {
                    app.notify(format!("Couldn't join: {e}"));
                }
            });
        }
        self.sync_clock();
    }

    /// Works out the server clock offset (NTP style, from `/GetUtcTime`).
    fn sync_clock(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.spawn(
            async move {
                let t0 = now_ms();
                let r = client.server_time().await;
                let t1 = now_ms();
                r.map(|(rx, tx)| ((rx - t0) + (tx - t1)) / 2)
            },
            |app, r| {
                if let (Ok(offset), Some(s)) = (r, app.syncplay.as_mut()) {
                    s.offset_ms = offset;
                    s.last_sync_ms = now_ms();
                }
            },
        );
    }

    fn server_now_iso(&self) -> String {
        let off = self.syncplay.as_ref().map(|s| s.offset_ms).unwrap_or(0);
        iso_from_ms(now_ms() + off)
    }

    /// Group news from the server.
    pub(crate) fn syncplay_group(&mut self, kind: &str, data: &Value) {
        match kind {
            "GroupJoined" => {
                let name = data.get("GroupName").and_then(Value::as_str).unwrap_or("the group").to_string();
                self.syncplay = Some(SyncState { group_name: name.clone(), ..Default::default() });
                self.sync_clock();
                self.notify(format!("Watching together: {name}"));
            }
            "UserJoined" => self.notify(format!("{} joined", data.as_str().unwrap_or("Someone"))),
            "UserLeft" => self.notify(format!("{} left", data.as_str().unwrap_or("Someone"))),
            "GroupLeft" | "NotInGroup" => {
                if self.syncplay.take().is_some() {
                    self.notify("Left the group");
                }
            }
            "GroupDoesNotExist" => {
                self.syncplay = None;
                self.notify("That group has ended");
            }
            "LibraryAccessDenied" => self.notify("Someone in the group can't see this item"),
            "PlayQueue" => self.syncplay_queue(data),
            _ => {}
        }
    }

    /// The group's queue changed: play its current item from its position.
    fn syncplay_queue(&mut self, data: &Value) {
        let Some(list) = data.get("Playlist").and_then(Value::as_array) else { return };
        let index = data.get("PlayingItemIndex").and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
        let Some(entry) = list.get(index) else { return };
        let item_id = entry.get("ItemId").and_then(Value::as_str).unwrap_or_default().to_string();
        let entry_id = entry.get("PlaylistItemId").and_then(Value::as_str).unwrap_or_default().to_string();
        let start = data.get("StartPositionTicks").and_then(Value::as_f64).unwrap_or(0.0) / 10_000_000.0;
        let Some(s) = self.syncplay.as_mut() else { return };
        s.playlist_item_id = entry_id;
        s.ready_sent = false;
        if self.playback.as_ref().is_some_and(|pb| pb.media.id == item_id) {
            let _ = self.player.seek_absolute(start);
            let _ = self.player.set_pause(true);
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.item(&item_id, Source::Network).await }, move |app, r| {
            if let Ok(item) = r {
                // The group's queue decides what follows, not the show's episodes.
                app.queued_after = Some(None);
                app.play_media_from(&Media::from(&item), start, Vec::new(), None);
            }
        });
    }

    /// A timed command from the server.
    pub(crate) fn syncplay_command(&mut self, command: &str, when_ms: i64, position: f64, entry: &str) {
        let Some(s) = self.syncplay.as_mut() else { return };
        if !entry.is_empty() {
            s.playlist_item_id = entry.to_string();
        }
        let local = when_ms - s.offset_ms;
        s.pending = Some((local, command.to_string(), position));
        self.syncplay_tick();
    }

    /// Every tick: run a due command, report Ready / Buffering, keep the clock fresh.
    pub(crate) fn syncplay_tick(&mut self) {
        let Some(s) = self.syncplay.as_ref() else { return };
        let now = now_ms();
        if now - s.last_sync_ms > 60_000 {
            if let Some(s) = self.syncplay.as_mut() {
                s.last_sync_ms = now;
            }
            self.sync_clock();
        }
        if let Some((at, cmd, pos)) = self.syncplay.as_ref().and_then(|s| s.pending.clone())
            && now >= at
        {
            if let Some(s) = self.syncplay.as_mut() {
                s.pending = None;
            }
            let late = (now - at) as f64 / 1000.0;
            match cmd.as_str() {
                "Unpause" => {
                    let _ = self.player.seek_absolute(pos + late);
                    let _ = self.player.set_pause(false);
                }
                "Pause" => {
                    let _ = self.player.set_pause(true);
                    let _ = self.player.seek_absolute(pos);
                }
                "Seek" => {
                    let _ = self.player.set_pause(true);
                    let _ = self.player.seek_absolute(pos);
                    if let Some(s) = self.syncplay.as_mut() {
                        s.ready_sent = false;
                    }
                }
                "Stop" => self.stop_playback(),
                _ => {}
            }
        }
        // Tell the group when this player has loaded / caught up.
        let st = self.player.state();
        let loaded = self.playback.as_ref().is_some_and(|pb| pb.loaded);
        let Some(s) = self.syncplay.as_ref() else { return };
        if loaded && !st.buffering && !s.ready_sent && !s.playlist_item_id.is_empty() {
            let body = json!({
                "When": self.server_now_iso(),
                "PositionTicks": seconds_to_ticks(st.position),
                "IsPlaying": !st.paused,
                "PlaylistItemId": s.playlist_item_id,
            });
            if let Some(s) = self.syncplay.as_mut() {
                s.ready_sent = true;
            }
            if let Some(client) = self.client.clone() {
                self.rt.spawn(async move {
                    let _ = client.syncplay("Ready", body).await;
                });
            }
        }
    }

    /// Play/pause pressed while in a group: ask the server, which tells everyone.
    pub(crate) fn syncplay_request_toggle(&mut self) {
        let paused = self.player.state().paused;
        self.syncplay_request(if paused { "Unpause" } else { "Pause" }, json!({}));
    }

    pub(crate) fn syncplay_request_seek(&mut self, seconds: f64) {
        self.syncplay_request("Seek", json!({ "PositionTicks": seconds_to_ticks(seconds.max(0.0)) }));
    }

    fn syncplay_request(&mut self, action: &'static str, body: Value) {
        let Some(client) = self.client.clone() else { return };
        self.rt.spawn(async move {
            let _ = client.syncplay(action, body).await;
        });
    }
}
