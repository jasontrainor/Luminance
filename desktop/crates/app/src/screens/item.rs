//! Item details: backdrop, logo, metadata, actions; for series, seasons and episodes.

use crate::app::{App, format_time};
use crate::data::Media;
use crate::images::ImageKey;
use crate::nav::Nav;
use crate::{CardVm, DetailVm, ItemState, Screen};
use jellyfin_client::Source;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::rc::Rc;

#[derive(Default)]
pub struct ItemData {
    pub media: Option<Media>,
    pub buttons: Vec<(&'static str, String, &'static str)>,
    pub seasons: Vec<Media>,
    pub active_season: usize,
    pub episodes: Vec<Media>,
    pub ep_keys: Vec<Option<ImageKey>>,
    pub ep_model: Rc<VecModel<CardVm>>,
    /// 0: buttons, 1: seasons, 2: episodes, 3+: sections (cast, extras, similar).
    pub zone: i32,
    pub sections: Vec<crate::screens::item_extra::Section>,
    pub local_trailers: Vec<Media>,
    pub remote_trailers: Vec<crate::screens::item_extra::Entry>,
    pub index: i32,
    backdrop: Option<ImageKey>,
    logo: Option<ImageKey>,
    /// The item as the server sent it (file and stream details for the information panel).
    pub full: Option<Box<jellyfin_client::Item>>,
    /// The information panel is open.
    pub info_open: bool,
    /// Season to open once seasons load, when coming back to a show.
    restore_season: Option<String>,
}

/// An item page to go back to, with where its focus was.
pub struct ItemReturn {
    media: Media,
    season: Option<String>,
    zone: i32,
    index: i32,
}

impl App {
    pub fn open_item(&mut self, m: &Media) {
        if m.kind == "Person" {
            return self.open_person(&m.id, &m.name);
        }
        if m.kind == "TvChannel" {
            return self.play_media(m, false, Vec::new());
        }
        if m.is_container() {
            return self.open_folder(m);
        }
        // From another item page (an episode of this show, a similar film): Back returns there.
        let same_show = |cur: &Media| cur.kind == "Episode" && m.kind == "Episode" && cur.series_id.is_some() && cur.series_id == m.series_id;
        match self.item.media.clone().filter(|_| self.screen == Screen::Item) {
            // Moving along a show's episodes: Back still goes to where they came from.
            Some(cur) if same_show(&cur) => {}
            Some(media) => {
                let season = self.item.seasons.get(self.item.active_season).map(|s| s.id.clone());
                self.item_stack.push(ItemReturn { media, season, zone: self.item.zone, index: self.item.index });
                if self.item_stack.len() > 20 {
                    self.item_stack.remove(0);
                }
            }
            None => self.item_stack.clear(),
        }
        self.show_item(m, None);
    }

    /// Back from an item page opened from another one.
    pub(crate) fn item_back(&mut self) -> bool {
        let Some(r) = self.item_stack.pop() else { return false };
        self.show_item(&r.media, Some(&r));
        true
    }

    fn show_item(&mut self, m: &Media, restore: Option<&ItemReturn>) {
        self.item = ItemData { ep_model: Rc::new(VecModel::default()), ..Default::default() };
        if let Some(r) = restore {
            self.item.zone = r.zone;
            self.item.index = r.index;
            self.item.restore_season = r.season.clone();
        } else if m.kind == "Episode" {
            // An episode's row shows its own season.
            self.item.restore_season = m.season_id.clone();
        }
        self.show(Screen::Item, true);
        self.sync_item_sections();
        self.set_item_media(m.clone());
        self.fetch_item(m.id.clone());
        if m.is_series() || m.kind == "Movie" {
            self.start_theme_music(&m.id);
        }
    }

    /// Re-fetch after coming back (watched state and resume point may have changed).
    pub fn reload_item(&mut self) {
        if let Some(m) = &self.item.media {
            let id = m.id.clone();
            self.fetch_item(id);
        }
    }

    fn fetch_item(&mut self, id: String) {
        let Some(client) = self.client.clone() else { return };
        let c = client.clone();
        let id2 = id.clone();
        self.spawn_for_screen(async move { c.item(&id2, Source::Cache).await }, |app, r| {
            if let Ok(item) = r {
                app.set_item_media(Media::from(&item));
            }
        });
        self.spawn_for_screen(async move { client.item(&id, Source::Network).await }, |app, r| match r {
            Ok(item) => {
                let m = Media::from(&item);
                app.item.full = Some(Box::new(item.clone()));
                let episodes = m.is_series() || m.kind == "Episode";
                app.set_item_media(m);
                if episodes {
                    app.load_seasons();
                }
                if app.item.sections.is_empty() {
                    app.load_item_sections(&item);
                }
            }
            Err(e) => app.notify(format!("Couldn't load details: {e}")),
        });
    }

    /// Rebuilds the buttons (the Trailer button appears once trailers are known).
    pub(crate) fn refresh_item_buttons(&mut self) {
        if let Some(m) = self.item.media.clone() {
            self.set_item_media(m);
        }
    }

    fn set_item_media(&mut self, m: Media) {
        let mut buttons: Vec<(&'static str, String, &'static str)> = Vec::new();
        if m.is_playable() {
            if m.progress > 0.0 {
                buttons.push(("resume", format!("Resume from {}", format_time(m.resume)), "▶"));
                buttons.push(("start", "From start".into(), "↺"));
            } else {
                buttons.push(("play", "Play".into(), "▶"));
            }
        } else if m.is_series() {
            buttons.push(("play", "Play".into(), "▶"));
        }
        if self.has_trailer() {
            buttons.push(("trailer", "Trailer".into(), "▶"));
        }
        buttons.push(("watched", if m.played { "Watched".into() } else { "Mark watched".into() }, if m.played { "✓" } else { "○" }));
        buttons.push(("favorite", "Favourite".into(), if m.favorite { "♥" } else { "♡" }));
        if m.is_playable() || m.is_series() {
            buttons.push(("playlist", "Playlist".into(), "+"));
        }
        if m.is_playable() {
            buttons.push(("send", "Play on…".into(), "⇥"));
            buttons.push(("info", "Info".into(), "ⓘ"));
        }
        self.item.buttons = buttons;
        if self.item.zone == 0 && self.item.index >= self.item.buttons.len() as i32 {
            self.item.index = 0;
        }

        self.item.backdrop = m.backdrop_key(1920);
        self.item.logo = m.logo_key(800);
        let backdrop = self.item.backdrop.clone().and_then(|k| self.image(&k));
        let logo = self.item.logo.clone().and_then(|k| self.image(&k));
        let mut cast = Vec::new();
        if !m.directors.is_empty() {
            cast.push(format!("Directed by {}", m.directors.join(", ")));
        }
        if !m.cast.is_empty() {
            cast.push(format!("Starring {}", m.cast.join(", ")));
        }
        if let Some(ui) = self.ui() {
            let s = ui.global::<ItemState>();
            let old = s.get_detail();
            s.set_detail(DetailVm {
                title: m.hero_title().into(),
                has_logo: logo.is_some(),
                logo: logo.unwrap_or_default(),
                has_backdrop: backdrop.is_some() || (old.has_backdrop && old.title.as_str() == m.hero_title()),
                backdrop: backdrop.unwrap_or(old.backdrop),
                meta: m.meta_line().into(),
                tagline: m.tagline.clone().into(),
                overview: m.overview.clone().into(),
                genres: m.genres.join(" · ").into(),
                cast: cast.join("   ").into(),
                is_series: m.is_series(),
                has_episodes: m.is_series() || (m.kind == "Episode" && m.series_id.is_some()),
            });
        }
        self.item.media = Some(m);
        self.sync_item();
    }

    fn load_seasons(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let Some(series_id) = self.item_series_id() else { return };
        self.spawn_for_screen(async move { client.seasons(&series_id, Source::Network).await }, |app, r| {
            let Ok(seasons) = r else { return };
            let keep = app.item.seasons.get(app.item.active_season).map(|s| s.id.clone()).or(app.item.restore_season.take());
            app.item.seasons = seasons.iter().map(Media::from).collect();
            // Open the season the viewer is in: kept selection, else first with unwatched episodes.
            app.item.active_season = keep
                .and_then(|id| app.item.seasons.iter().position(|s| s.id == id))
                .or_else(|| app.item.seasons.iter().position(|s| !s.played))
                .unwrap_or(0);
            app.load_episodes();
            app.sync_item();
        });
    }

    fn load_episodes(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let Some(series_id) = self.item_series_id() else { return };
        let Some(season_id) = self.item.seasons.get(self.item.active_season).map(|s| s.id.clone()) else { return };
        self.spawn_for_screen(
            async move { (season_id.clone(), client.episodes(&series_id, Some(&season_id), Source::Network).await) },
            |app, (season_id, r)| {
                if app.item.seasons.get(app.item.active_season).map(|s| &s.id) != Some(&season_id) {
                    return;
                }
                let Ok(eps) = r else { return };
                let keep_focus = app.item.zone == 2;
                app.item.episodes = eps.iter().map(Media::from).collect();
                let mut cards = Vec::new();
                let mut keys = Vec::new();
                for e in app.item.episodes.clone() {
                    let (mut c, k) = app.card(&e, true);
                    // Within a season the show name is redundant: title is the episode.
                    c.title = format!("{} · {}", e.index.map(|i| format!("E{i}")).unwrap_or_default(), e.name).into();
                    c.subtitle = e.runtime.map(crate::app::format_runtime).unwrap_or_default().into();
                    cards.push(c);
                    keys.push(k);
                }
                app.item.ep_model.set_vec(cards);
                app.item.ep_keys = keys;
                if !keep_focus {
                    app.item.index = 0;
                } else {
                    app.item.index = app.item.index.min(app.item.episodes.len() as i32 - 1).max(0);
                }
                app.sync_item();
                app.reveal_episode();
            },
        );
    }

    fn sync_item(&self) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<ItemState>();
        let buttons = App::buttons(&self.item.buttons.iter().map(|(id, l, i)| (*id, l.as_str(), *i)).collect::<Vec<_>>());
        crate::app::sync_list(s.get_buttons(), buttons, |m| s.set_buttons(m));
        let seasons: Vec<SharedString> = self.item.seasons.iter().map(|s| s.name.clone().into()).collect();
        crate::app::sync_list(s.get_seasons(), seasons, |m| s.set_seasons(m));
        s.set_active_season(self.item.active_season as i32);
        s.set_episodes(ModelRc::from(self.item.ep_model.clone()));
        s.set_focus_zone(self.item.zone);
        s.set_current_episode(self.current_episode().map(|i| i as i32).unwrap_or(-1));
        s.set_focus_index(self.item.index);
        let ep = if self.item.zone == 2 { self.item.episodes.get(self.item.index as usize) } else { None };
        s.set_episode_title(ep.map(|e| format!("{} · {}", e.episode_label.clone().unwrap_or_default(), e.name)).unwrap_or_default().into());
        s.set_episode_overview(ep.map(|e| e.overview.clone()).unwrap_or_default().into());
    }

    pub fn item_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        App::patch_cards(&self.item.ep_model, &self.item.ep_keys, key, img);
        self.item_sections_image_arrived(key, img);
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<ItemState>();
        if self.item.backdrop.as_ref() == Some(key) {
            let mut d = s.get_detail();
            d.backdrop = img.clone();
            d.has_backdrop = true;
            s.set_detail(d);
        }
        if self.item.logo.as_ref() == Some(key) {
            let mut d = s.get_detail();
            d.logo = img.clone();
            d.has_logo = true;
            s.set_detail(d);
        }
    }

    /// The show whose seasons and episodes the page lists: the show itself, or an episode's.
    fn item_series_id(&self) -> Option<String> {
        let m = self.item.media.as_ref()?;
        if m.is_series() { Some(m.id.clone()) } else { m.series_id.clone().filter(|_| m.kind == "Episode") }
    }

    /// On an episode's page, where it is in the episode row (if that season is showing).
    fn current_episode(&self) -> Option<usize> {
        let m = self.item.media.as_ref().filter(|m| m.kind == "Episode")?;
        self.item.episodes.iter().position(|e| e.id == m.id)
    }

    /// Where focus lands in the episode row: this page's episode, else the first unwatched.
    fn episode_focus(&self) -> i32 {
        self.current_episode().or_else(|| self.item.episodes.iter().position(|e| !e.played)).unwrap_or(0) as i32
    }

    pub fn item_nav(&mut self, nav: Nav) {
        if self.item.info_open {
            return self.item_info_nav(nav);
        }
        let series = self.item_series_id().is_some();
        let len = |app: &App, zone: i32| -> i32 {
            match zone {
                0 => app.item.buttons.len() as i32,
                1 => app.item.seasons.len() as i32,
                2 => app.item.episodes.len() as i32,
                z => app.item.sections.get((z - 3) as usize).map(|s| s.entries.len() as i32).unwrap_or(0),
            }
        };
        // The next zone down / up that has something in it.
        let zones: Vec<i32> = (0..3 + self.item.sections.len() as i32).filter(|z| len(self, *z) > 0 && (series || *z == 0 || *z >= 3)).collect();
        let here = zones.iter().position(|z| *z == self.item.zone).unwrap_or(0);
        match nav {
            Nav::Left => self.item.index = (self.item.index - 1).max(0),
            Nav::Right => self.item.index = (self.item.index + 1).min(len(self, self.item.zone) - 1).max(0),
            Nav::Down if here + 1 < zones.len() => {
                let next = zones[here + 1];
                self.item.zone = next;
                self.item.index = match next {
                    1 => self.item.active_season as i32,
                    2 => self.episode_focus(),
                    _ => 0,
                };
            }
            Nav::Up if here > 0 => {
                let prev = zones[here - 1];
                self.item.zone = prev;
                self.item.index = match prev {
                    1 => self.item.active_season as i32,
                    2 => self.episode_focus(),
                    _ => 0,
                };
            }
            Nav::Select => return self.item_activate(),
            Nav::PlayPause => {
                if self.item.zone == 2 {
                    return self.item_play_episode(self.item.index as usize);
                }
                self.item.zone = 0;
                self.item.index = 0;
                return self.item_activate();
            }
            Nav::Back => {
                if self.item.zone > 0 {
                    self.item.zone = 0;
                    self.item.index = 0;
                } else {
                    return self.back();
                }
            }
            _ => return,
        }
        self.sync_item();
        self.reveal_episode();
    }

    /// Scrolls the episode strip to the focused episode, or back to the start when focus
    /// isn't on it (keys, gamepad, remote, new season; never hover).
    fn reveal_episode(&self) {
        if let Some(ui) = self.ui() {
            let s = ui.global::<ItemState>();
            s.set_reveal(s.get_reveal() + 1);
        }
    }

    fn item_activate(&mut self) {
        let Some(m) = self.item.media.clone() else { return };
        match self.item.zone {
            0 => {
                let Some((id, ..)) = self.item.buttons.get(self.item.index as usize).cloned() else { return };
                match id {
                    "resume" => self.play_media(&m, true, Vec::new()),
                    "play" | "start" if m.is_playable() => self.play_media(&m, false, Vec::new()),
                    "play" => self.play_series(&m),
                    "watched" => self.toggle_flag(&m, true),
                    "trailer" => self.play_trailer(),
                    "playlist" => self.open_add_to_playlist(vec![m.id.clone()]),
                    "send" => self.open_send_to(vec![m.id.clone()], if m.progress > 0.0 { m.resume } else { 0.0 }),
                    "favorite" => self.toggle_flag(&m, false),
                    "info" => self.open_item_info(),
                    _ => {}
                }
            }
            1 => {
                let i = self.item.index as usize;
                if i != self.item.active_season {
                    self.item.active_season = i;
                    self.item.episodes.clear();
                    self.item.ep_model.set_vec(Vec::new());
                    self.load_episodes();
                }
                self.sync_item();
            }
            z if z >= crate::screens::item_extra::FIRST_SECTION_ZONE => {
                self.item_section_activate((z - 3) as usize, self.item.index as usize);
            }
            _ => {
                // The episode's own page; its play button (or Play) plays it.
                if self.current_episode() == Some(self.item.index as usize) {
                    // Already here: up to its buttons.
                    self.item.zone = 0;
                    self.item.index = 0;
                    self.sync_item();
                    self.reveal_episode();
                } else if let Some(ep) = self.item.episodes.get(self.item.index as usize).cloned() {
                    self.open_item(&ep);
                }
            }
        }
    }

    /// Plays an episode of the show's page, with the rest of the season after it.
    pub fn item_play_episode(&mut self, i: usize) {
        if let Some(ep) = self.item.episodes.get(i).cloned() {
            let queue = self.item.episodes[i + 1..].iter().map(|e| e.id.clone()).collect();
            self.play_media(&ep, true, queue);
        }
    }

    /// The play button on a section's card (similar titles, extras).
    pub fn item_section_play(&mut self, section: usize, i: usize) {
        if let Some(crate::screens::item_extra::Entry::Media(m)) =
            self.item.sections.get(section).and_then(|s| s.entries.get(i)).cloned()
            && m.is_playable()
        {
            self.play_media(&m, true, Vec::new());
        }
    }

    /// Play a series: resume the in-progress episode, else the first unwatched one.
    pub(crate) fn play_series(&mut self, series: &Media) {
        let Some(client) = self.client.clone() else { return };
        let id = series.id.clone();
        self.spawn(async move { client.episodes(&id, None, Source::Network).await }, |app, r| {
            let Ok(eps) = r else { return app.notify("Couldn't load episodes") };
            let eps: Vec<Media> = eps.iter().map(Media::from).collect();
            let start = eps
                .iter()
                .position(|e| e.progress > 0.0)
                .or_else(|| eps.iter().position(|e| !e.played))
                .unwrap_or(0);
            if let Some(ep) = eps.get(start).cloned() {
                let queue = eps[start + 1..].iter().map(|e| e.id.clone()).collect();
                app.play_media(&ep, true, queue);
            }
        });
    }

    fn toggle_flag(&mut self, m: &Media, watched: bool) {
        let Some(client) = self.client.clone() else { return };
        let mut updated = m.clone();
        if watched {
            updated.played = !m.played;
            updated.progress = 0.0;
        } else {
            updated.favorite = !m.favorite;
        }
        let (id, value) = (m.id.clone(), if watched { updated.played } else { updated.favorite });
        self.set_item_media(updated);
        self.spawn(
            async move {
                if watched { client.set_played(&id, value).await } else { client.set_favorite(&id, value).await }
            },
            |app, r| {
                if let Err(e) = r {
                    app.notify(format!("Couldn't update: {e}"));
                }
                app.reload_item();
            },
        );
    }

    pub fn item_hovered(&mut self, zone: i32, i: i32) {
        if self.item.zone != zone || self.item.index != i {
            self.item.zone = zone;
            self.item.index = i;
            self.sync_item();
        }
    }

    pub fn item_clicked(&mut self, zone: i32, i: i32) {
        self.item.zone = zone;
        self.item.index = i;
        self.item_activate();
    }
}
