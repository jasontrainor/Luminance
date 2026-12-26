//! Connects the phone remote server to the app: commands become navigation/player actions,
//! browse requests are answered straight from the Jellyfin client, and app state is pushed back.

use crate::app::{App, with_app};
use crate::data::Media;
use crate::nav::Nav;
use crate::settings::Settings;
use crate::{PlayerState, Screen};
use jellyfin_client::{ImageType, ItemsQuery, JellyfinClient, SortOrder, Source};
use player::{AudioPreset, TrackKind};
use remote_server::{
    AudioPresetName, BrowseItem, BrowsePath, BrowseRequest, BrowseResult, BrowseRow, Config, Details, DetailsLink,
    DetailsPerson, ErrorCode, Event, ImageFuture,
    ImageSource, NavAction, NowPlaying, PlaybackAction, RemoteCommand, RemoteServer, State, Track,
};
use slint::{ComponentHandle, SharedString};
use std::sync::{Arc, Mutex};

/// Tries at binding the phone port, half a second apart, while another copy still has it.
const BIND_TRIES: u32 = 20;

/// The signed-in client, shared with the server's tasks (images, browse).
pub type SharedClient = Arc<Mutex<Option<JellyfinClient>>>;

struct Images(SharedClient);

impl ImageSource for Images {
    fn fetch(&self, item_id: String, image_type: String, width: u32) -> ImageFuture {
        let client = self.0.lock().unwrap().clone();
        Box::pin(async move {
            let client = client?;
            let kind = match image_type.as_str() {
                "Backdrop" => ImageType::Backdrop,
                "Thumb" => ImageType::Thumb,
                "Logo" => ImageType::Logo,
                _ => ImageType::Primary,
            };
            let bytes = client.image_bytes(&item_id, kind, None, width).await.ok()?;
            let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                "image/png"
            } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
                "image/webp"
            } else {
                "image/jpeg"
            };
            Some((bytes.as_ref().clone(), mime.to_string()))
        })
    }
}

fn browse_item(m: &Media) -> BrowseItem {
    let mut b = BrowseItem::new(m.id.clone(), m.name.clone(), m.kind.clone(), !m.is_playable());
    b.subtitle = Some(if m.is_episode() { m.wide_subtitle() } else { m.poster_subtitle() }).filter(|s| !s.is_empty());
    b.year = m.year;
    b.runtime_seconds = m.runtime;
    b.played = Some(m.played);
    b.progress = Some(m.progress as f64).filter(|p| *p > 0.0);
    b
}

/// Cast, crew and links of an item. An episode gets its show's cast and links as well.
async fn answer_details(client: Option<JellyfinClient>, item_id: String) -> Result<Details, (ErrorCode, String)> {
    let client = client.ok_or((ErrorCode::Unavailable, "Not signed in to Jellyfin".to_string()))?;
    let item = client.item(&item_id, Source::Network).await.map_err(|e| (ErrorCode::NotFound, e.to_string()))?;
    let series = match item.series_id.as_deref() {
        Some(id) if item.item_type.as_deref() == Some("Episode") => client.item(id, Source::Network).await.ok(),
        _ => None,
    };
    let mut people: Vec<DetailsPerson> = Vec::new();
    let mut add = |p: &jellyfin_client::Person, show_cast: bool| {
        let (Some(id), Some(name), Some(kind)) = (p.id.clone(), p.name.clone(), p.kind.clone()) else { return };
        // The show's regulars only when the episode doesn't list them already.
        if people.iter().any(|q| q.id == id && (show_cast || q.kind == kind)) {
            return;
        }
        let role = p.role.clone().filter(|r| !r.trim().is_empty());
        people.push(DetailsPerson { id, name, role, kind, has_image: p.primary_image_tag.is_some(), show_cast });
    };
    let is_cast = |p: &&jellyfin_client::Person| matches!(p.kind.as_deref(), Some("Actor" | "GuestStar"));
    // The episode's own cast and crew first, then the show's regular cast.
    item.people.iter().filter(is_cast).for_each(|p| add(p, false));
    item.people.iter().filter(|p| !is_cast(p)).for_each(|p| add(p, false));
    if let Some(series) = &series {
        series.people.iter().filter(|p| p.kind.as_deref() == Some("Actor")).for_each(|p| add(p, true));
    }
    let mut links = item_links(&item, "");
    if let Some(series) = &series {
        links.extend(item_links(series, " · show"));
    }
    Ok(Details {
        id: item.id.clone(),
        name: item.name.clone().unwrap_or_default(),
        item_type: item.item_type.clone().unwrap_or_default(),
        overview: item.overview.clone().filter(|o| !o.trim().is_empty()),
        year: item.production_year,
        premiere_date: item.premiere_date.as_deref().and_then(|d| d.get(..10)).map(str::to_string),
        official_rating: item.official_rating.clone(),
        community_rating: item.community_rating.map(|r| (f64::from(r) * 10.0).round() / 10.0),
        genres: item.genres.clone(),
        people,
        links,
    })
}

/// The pages the server lists for an item, plus IMDb from its id when the server left it out.
fn item_links(item: &jellyfin_client::Item, suffix: &str) -> Vec<DetailsLink> {
    let mut links: Vec<DetailsLink> = item
        .external_urls
        .iter()
        .filter_map(|u| {
            let url = u.url.clone().filter(|u| u.starts_with("https://") || u.starts_with("http://"))?;
            Some(DetailsLink { name: format!("{}{suffix}", u.name.clone()?), url })
        })
        .collect();
    if let Some(imdb) = item.provider_ids.get("Imdb").filter(|id| id.starts_with("tt"))
        && !links.iter().any(|l| l.url.contains("imdb.com"))
    {
        links.insert(0, DetailsLink { name: format!("IMDb{suffix}"), url: format!("https://www.imdb.com/title/{imdb}/") });
    }
    links
}

async fn answer_browse(client: Option<JellyfinClient>, req: BrowseRequest) -> Result<BrowseResult, (ErrorCode, String)> {
    let client = client.ok_or((ErrorCode::Unavailable, "Not signed in to Jellyfin".to_string()))?;
    let err = |e: jellyfin_client::Error| (ErrorCode::Unavailable, e.to_string());
    match req.path {
        BrowsePath::Home => {
            let prefs = crate::screens::home::HOME_PREFS.lock().ok().and_then(|p| p.clone()).unwrap_or_default();
            let f = crate::screens::home::fetch_home(client, Source::Network, prefs).await.map_err(|e| (ErrorCode::Unavailable, e))?;
            let rows = f
                .rows
                .into_iter()
                .map(|(_, title, _, items)| BrowseRow { title, items: items.iter().map(browse_item).collect() })
                .collect();
            Ok(BrowseResult { rows: Some(rows), items: None, total: None })
        }
        BrowsePath::Views => {
            let v = client.user_views(Source::Network).await.map_err(err)?;
            let items: Vec<BrowseItem> = v.iter().map(Media::from).map(|m| browse_item(&m)).collect();
            let n = items.len() as u64;
            Ok(BrowseResult { rows: None, items: Some(items), total: Some(n) })
        }
        BrowsePath::Items => {
            if let (Some(term), None) = (&req.search, &req.parent_id) {
                let r = client.search(term, req.limit.unwrap_or(60)).await.map_err(err)?;
                let items: Vec<BrowseItem> = r.iter().map(Media::from).map(|m| browse_item(&m)).collect();
                let n = items.len() as u64;
                return Ok(BrowseResult { rows: None, items: Some(items), total: Some(n) });
            }
            let parent = req.parent_id.clone().ok_or((ErrorCode::BadRequest, "parent_id needed".to_string()))?;
            // Libraries list their top-level titles; everything else its children.
            let parent_item = client.item(&parent, Source::Network).await.map_err(|e| match e {
                jellyfin_client::Error::NotFound(_) => (ErrorCode::NotFound, "No such item".into()),
                e => err(e),
            })?;
            let m = Media::from(&parent_item);
            let types: Vec<String> = match m.collection_type.as_str() {
                "movies" => vec!["Movie".into()],
                "tvshows" => vec!["Series".into()],
                "boxsets" => vec!["BoxSet".into()],
                _ => vec![],
            };
            let items = if m.is_series() {
                client.seasons(&parent, Source::Network).await.map_err(err)?
            } else if m.kind == "Season" {
                client.episodes(m.series_id.as_deref().unwrap_or_default(), Some(&parent), Source::Network).await.map_err(err)?
            } else {
                let q = ItemsQuery {
                    parent_id: Some(parent),
                    recursive: !types.is_empty(),
                    include_item_types: types,
                    sort_by: vec!["SortName".into()],
                    sort_order: Some(SortOrder::Ascending),
                    start: req.start.unwrap_or(0),
                    limit: Some(req.limit.unwrap_or(100)),
                    search_term: req.search.clone(),
                    ..Default::default()
                };
                let page = client.items(&q, Source::Network).await.map_err(err)?;
                let items: Vec<BrowseItem> = page.items.iter().map(Media::from).map(|m| browse_item(&m)).collect();
                return Ok(BrowseResult { rows: None, items: Some(items), total: Some(page.total as u64) });
            };
            let items: Vec<BrowseItem> = items.iter().map(Media::from).map(|m| browse_item(&m)).collect();
            let n = items.len() as u64;
            Ok(BrowseResult { rows: None, items: Some(items), total: Some(n) })
        }
    }
}

pub(crate) fn preset_name(p: AudioPreset) -> AudioPresetName {
    match p {
        AudioPreset::Normalize => AudioPresetName::Normalize,
        AudioPreset::Night => AudioPresetName::Night,
        AudioPreset::DialogBoost => AudioPresetName::DialogBoost,
        AudioPreset::Custom(_) => AudioPresetName::Custom,
        AudioPreset::Off => AudioPresetName::Off,
    }
}

impl App {
    pub fn start_remote(&mut self) {
        if self.remote.is_some() {
            return;
        }
        let Some(dir) = Settings::config_dir() else { return };
        let mut config = Config::new(self.settings.device_id.clone(), dir.join("remote-pairings.json"));
        config.display_name = crate::app::hostname_or("Desktop");
        // For running a test copy beside the real one.
        if let Some(port) = std::env::var("LUMINANCE_REMOTE_PORT").ok().and_then(|p| p.parse().ok()) {
            config.port = port;
            // A test copy stays off the LAN's list, so phones don't offer it.
            config.advertise_mdns = false;
        }
        let shared = self.remote_shared.clone();
        let images: Arc<dyn ImageSource> = Arc::new(Images(shared.clone()));
        self.remote_status = "Starting…".into();
        self.spawn(
            async move {
                // The port can still be held for a moment by a copy that's closing (the
                // one that just installed an update and started this one): keep trying.
                let mut tries = 0;
                let started = loop {
                    match RemoteServer::start(config.clone(), images.clone()).await {
                        Err(remote_server::Error::Bind { source, .. })
                            if source.kind() == std::io::ErrorKind::AddrInUse && tries < BIND_TRIES =>
                        {
                            tries += 1;
                            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        }
                        other => break other,
                    }
                };
                match started {
                    Ok((handle, mut events)) => {
                        let h2 = handle.clone();
                        tokio::spawn(async move {
                            while let Some(ev) = events.recv().await {
                                match ev {
                                    Event::Browse { request, reply } => {
                                        let client = shared.lock().unwrap().clone();
                                        tokio::spawn(async move {
                                            let _ = reply.send(answer_browse(client, request).await);
                                        });
                                    }
                                    Event::Details { item_id, reply } => {
                                        let client = shared.lock().unwrap().clone();
                                        tokio::spawn(async move {
                                            let _ = reply.send(answer_details(client, item_id).await);
                                        });
                                    }
                                    other => {
                                        let _ = slint::invoke_from_event_loop(move || with_app(move |app| app.remote_event(other)));
                                    }
                                }
                            }
                        });
                        Ok(h2)
                    }
                    Err(e) => Err(e.to_string()),
                }
            },
            |app, r| match r {
                Ok(handle) => {
                    app.remote_status = format!("Ready on port {} · pair from the phone app", handle.port());
                    app.remote = Some(handle);
                    app.push_remote_state();
                    if app.screen == Screen::Settings {
                        app.refresh_settings();
                    }
                }
                Err(e) => {
                    app.remote_status = format!("Couldn't start: {e}");
                    eprintln!("remote: {e}");
                }
            },
        );
    }

    /// Stops the phone server and waits (up to four seconds) until its port is free, so a
    /// copy started next can have it.
    pub fn stop_remote_now(&mut self) {
        if let Some(h) = self.remote.take() {
            let _ = self.rt.block_on(async move { tokio::time::timeout(std::time::Duration::from_secs(4), h.shutdown()).await });
        }
    }

    pub fn stop_remote(&mut self) {
        if let Some(h) = self.remote.take() {
            self.rt.spawn(async move { h.shutdown().await });
        }
        self.remote_status = "Off".into();
        if let Some(ui) = self.ui() {
            ui.set_pairing_pin(SharedString::new());
        }
    }

    /// Keeps the server's copy of the client in step with sign-in/out.
    pub fn remote_client_changed(&self) {
        *self.remote_shared.lock().unwrap() = self.client.clone();
    }

    fn remote_event(&mut self, ev: Event) {
        match ev {
            Event::ShowPairingPin(pin) => {
                if let Some(ui) = self.ui() {
                    ui.set_pairing_pin(pin.unwrap_or_default().into());
                }
            }
            Event::DeviceConnected { device_name, .. } => {
                self.notify(format!("{device_name} connected"));
                if self.screen == Screen::Settings {
                    self.refresh_settings();
                }
            }
            Event::DeviceDisconnected { .. } => {
                if self.screen == Screen::Settings {
                    self.refresh_settings();
                }
            }
            Event::Command(cmd) => self.remote_command(cmd),
            Event::Settings { page, change, reply } => {
                let _ = reply.send(self.remote_settings(page, change));
            }
            Event::PlaybackInfo { reply } => {
                let _ = reply.send(Ok(self.remote_playback_info()));
            }
            Event::Sound { values, reset, reply } => {
                let _ = reply.send(self.remote_sound(values, reset));
            }
            Event::SetProfileImage { bytes, content_type, reply } => {
                // Answered when the server has it (or refused it).
                self.set_profile_image(bytes, content_type, Some(reply));
            }
            Event::Browse { .. } | Event::Details { .. } => {}
        }
    }

    fn remote_command(&mut self, cmd: RemoteCommand) {
        self.last_activity = std::time::Instant::now();
        match cmd {
            RemoteCommand::Nav(a) => self.nav(match a {
                NavAction::Up => Nav::Up,
                NavAction::Down => Nav::Down,
                NavAction::Left => Nav::Left,
                NavAction::Right => Nav::Right,
                NavAction::Select => Nav::Select,
                NavAction::Back => Nav::Back,
                NavAction::Home => Nav::Home,
                NavAction::Menu => Nav::Menu,
            }),
            RemoteCommand::Text { text, submit } => self.remote_text(&text, submit),
            RemoteCommand::Playback { action, value } => {
                let p = self.player.clone();
                let playing = self.playback.is_some();
                match action {
                    PlaybackAction::PlayPause if playing => {
                        let _ = p.toggle_pause();
                    }
                    PlaybackAction::Play => {
                        let _ = p.set_pause(false);
                    }
                    PlaybackAction::Pause => {
                        let _ = p.set_pause(true);
                    }
                    PlaybackAction::Stop if playing => self.stop_playback(),
                    PlaybackAction::SeekRelative => {
                        let _ = p.seek_relative(value.unwrap_or(0.0));
                    }
                    PlaybackAction::SeekAbsolute => {
                        let _ = p.seek_absolute(value.unwrap_or(0.0));
                    }
                    PlaybackAction::Next if playing => self.nav_next_episode(),
                    PlaybackAction::Previous => {
                        let _ = p.seek_absolute(0.0);
                    }
                    _ => {}
                }
                self.sync_player_controls();
            }
            RemoteCommand::SetVolume(v) => self.set_volume(v as f64),
            RemoteCommand::SetMute(m) => {
                let _ = self.player.set_mute(m);
            }
            RemoteCommand::SetAudioPreset(name) => {
                let p = match name {
                    AudioPresetName::Off => AudioPreset::Off,
                    AudioPresetName::Normalize => AudioPreset::Normalize,
                    AudioPresetName::Night => AudioPreset::Night,
                    AudioPresetName::DialogBoost => AudioPreset::DialogBoost,
                    AudioPresetName::Custom => AudioPreset::Custom(self.settings.custom_sound),
                };
                self.set_audio_preset(p);
            }
            RemoteCommand::SetAudioTrack(id) => {
                let _ = self.player.set_audio_track(id);
            }
            RemoteCommand::SetSubtitleTrack(id) => {
                let _ = self.player.set_subtitle_track(id);
            }
            RemoteCommand::PlayItem { item_id, resume } => {
                let Some(client) = self.client.clone() else { return };
                self.spawn(async move { client.item(&item_id, Source::Network).await }, move |app, r| match r {
                    Ok(item) => {
                        let m = Media::from(&item);
                        if m.is_playable() {
                            app.play_media(&m, resume, Vec::new());
                        } else {
                            app.open_item(&m);
                        }
                    }
                    Err(e) => app.notify(format!("Couldn't play from the remote: {e}")),
                });
            }
        }
        self.push_remote_state();
    }

    fn nav_next_episode(&mut self) {
        if self.playback.as_ref().is_some_and(|pb| !pb.queue.is_empty())
            && let Some(i) = self.playback.as_ref().and_then(|pb| pb.controls.iter().position(|c| *c == "next"))
        {
            self.player_control_clicked(i as i32);
        }
    }

    /// Sends the current screen and player state to connected remotes (they throttle).
    pub fn push_remote_state(&self) {
        let Some(remote) = &self.remote else { return };
        let screen = match self.screen {
            Screen::Login => remote_server::Screen::Login,
            Screen::Home => remote_server::Screen::Home,
            Screen::Grid => remote_server::Screen::Library,
            Screen::Item => remote_server::Screen::Item,
            Screen::Player => remote_server::Screen::Player,
            Screen::Settings => remote_server::Screen::Settings,
        };
        let now_playing = self.playback.as_ref().map(|pb| {
            let st = self.player.state();
            let tracks = self.player.tracks();
            let list = |kind: TrackKind| -> Vec<Track> {
                tracks
                    .iter()
                    .filter(|t| t.kind == kind)
                    .map(|t| Track { index: t.id, label: t.label(), selected: t.selected })
                    .collect()
            };
            let duration = if st.duration > 0.0 {
                st.duration
            } else if let Some(ui) = self.ui() {
                ui.global::<PlayerState>().get_duration() as f64
            } else {
                0.0
            };
            NowPlaying {
                item_id: pb.media.id.clone(),
                title: pb.media.wide_title(),
                subtitle: Some(if pb.media.is_episode() { pb.media.wide_subtitle() } else { pb.media.meta_line() }),
                position: if pb.loaded { st.position } else { pb.start_at },
                duration,
                paused: st.paused,
                volume: st.volume.round().clamp(0.0, 100.0) as u8,
                muted: st.muted,
                audio_preset: preset_name(self.player.audio_preset()),
                audio_tracks: list(TrackKind::Audio),
                subtitle_tracks: list(TrackKind::Subtitle),
            }
        });
        let text_field = self.remote_text_field();
        remote.set_state(State { screen, now_playing, text_field });
    }
}
