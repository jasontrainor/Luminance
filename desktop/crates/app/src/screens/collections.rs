//! Favourites, Playlists and Collections tabs; adding to playlists; Play all; sending
//! playback to another Jellyfin app.

use crate::app::App;
use crate::data::Media;
use crate::picker::Purpose;
use crate::ChoiceVm;
use jellyfin_client::{ItemsQuery, Source};

impl App {
    fn type_query(types: &[&str], filters: &[&str]) -> ItemsQuery {
        ItemsQuery {
            recursive: true,
            include_item_types: types.iter().map(|t| t.to_string()).collect(),
            filters: filters.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        }
    }

    pub fn open_favourites(&mut self) {
        let q = Self::type_query(&["Movie", "Series", "Episode"], &["IsFavorite"]);
        self.open_tab_grid("Favourites", q, "Nothing marked as a favourite yet: use ♡ on a film or show.");
    }

    pub fn open_playlists(&mut self) {
        let q = Self::type_query(&["Playlist"], &[]);
        self.open_tab_grid("Playlists", q, "No playlists yet: use Add to playlist on a film or episode.");
    }

    pub fn open_collections(&mut self) {
        let q = Self::type_query(&["BoxSet"], &[]);
        self.open_tab_grid("Collections", q, "No collections");
    }

    /// Checks once after sign-in whether there are collections without a Collections
    /// library, so the tab only shows when it has something.
    pub(crate) fn check_collections(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let q = ItemsQuery { limit: Some(1), ..Self::type_query(&["BoxSet"], &[]) };
        self.spawn(async move { client.items(&q, Source::Network).await.map(|p| p.total > 0).unwrap_or(false) }, |app, has| {
            if has != app.has_collections {
                app.has_collections = has;
                let libs = app.libraries.clone();
                app.set_tabs(libs);
            }
        });
    }

    // ------------------------------------------------------------ playlists

    /// Opens the picker: New playlist, or one of the user's playlists.
    pub fn open_add_to_playlist(&mut self, item_ids: Vec<String>) {
        let Some(client) = self.client.clone() else { return };
        let q = ItemsQuery { sort_by: vec!["SortName".into()], ..Self::type_query(&["Playlist"], &[]) };
        self.spawn(async move { client.items(&q, Source::Network).await }, move |app, r| {
            let playlists: Vec<(String, String)> =
                r.map(|p| p.items.iter().map(|i| (i.id.clone(), i.name.clone().unwrap_or_default())).collect()).unwrap_or_default();
            let mut choices = vec![ChoiceVm { label: "New playlist…".into(), ..Default::default() }];
            choices.extend(playlists.iter().map(|(_, n)| ChoiceVm { label: n.clone().into(), ..Default::default() }));
            app.open_picker(Purpose::AddToPlaylist { item_ids, playlists }, "Add to playlist", "", choices);
        });
    }

    pub(crate) fn add_to_playlist(&mut self, playlist_id: String, name: String, item_ids: Vec<String>) {
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.add_to_playlist(&playlist_id, &item_ids).await }, move |app, r| match r {
            Ok(()) => app.notify(format!("Added to {name}")),
            Err(e) => app.notify(format!("Couldn't add: {e}")),
        });
    }

    /// The on-screen keyboard finished the new playlist's name.
    pub(crate) fn create_playlist_from_osk(&mut self) {
        let name = self.new_playlist_name.trim().to_string();
        let ids = std::mem::take(&mut self.pending_playlist_items);
        if name.is_empty() || ids.is_empty() {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.create_playlist(&name, &ids).await.map(|_| name) }, |app, r| match r {
            Ok(name) => app.notify(format!("Made the playlist {name}")),
            Err(e) => app.notify(format!("Couldn't make the playlist: {e}")),
        });
    }

    /// Play all: a playlist's or collection's playable items in order.
    pub fn play_all(&mut self, items: Vec<Media>) {
        let playable: Vec<Media> = items.into_iter().filter(|m| m.is_playable()).collect();
        let Some(first) = playable.first().cloned() else { return self.notify("Nothing here to play") };
        let queue = playable[1..].iter().map(|m| m.id.clone()).collect();
        self.play_media(&first, false, queue);
    }

    // ------------------------------------------------------------ send to device

    /// Picker of other Jellyfin apps (phones, TVs, browsers) to play `item_ids` on.
    pub fn open_send_to(&mut self, item_ids: Vec<String>, start: f64) {
        let Some(client) = self.client.clone() else { return };
        let me = self.settings.device_id.clone();
        self.spawn(async move { client.controllable_sessions().await }, move |app, r| {
            let sessions: Vec<_> = r.unwrap_or_default().into_iter().filter(|s| s.device_id.as_deref() != Some(me.as_str())).collect();
            if sessions.is_empty() {
                return app.notify("No other Jellyfin apps are open to play on");
            }
            let choices = sessions
                .iter()
                .map(|s| ChoiceVm {
                    label: s.device_name.clone().unwrap_or_else(|| "Device".into()).into(),
                    detail: match &s.now_playing_item {
                        Some(i) => format!("{} · playing {}", s.client.clone().unwrap_or_default(), i.name.clone().unwrap_or_default()),
                        None => s.client.clone().unwrap_or_default(),
                    }
                    .into(),
                    ..Default::default()
                })
                .collect();
            let ids = sessions.iter().map(|s| s.id.clone()).collect();
            app.open_picker(Purpose::SendTo { item_ids, start, sessions: ids }, "Play on", "Another Jellyfin app signed in as you", choices);
        });
    }

    pub(crate) fn send_to_session(&mut self, session: String, item_ids: Vec<String>, start: f64) {
        let Some(client) = self.client.clone() else { return };
        // Hand over: stop here first when it's what's playing.
        let handing_over = self.playback.as_ref().is_some_and(|pb| item_ids.first() == Some(&pb.media.id));
        self.spawn(async move { client.play_on_session(&session, &item_ids, start).await }, move |app, r| match r {
            Ok(()) => {
                app.notify("Sent");
                if handing_over {
                    app.stop_playback();
                }
            }
            Err(e) => app.notify(format!("Couldn't send it: {e}")),
        });
    }
}
