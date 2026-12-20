//! Home: hero for the focused item, then rows (Continue Watching, Next Up, Latest per library).

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::nav::Nav;
use crate::{CardVm, HeroVm, HomeState, RowVm};
use crate::settings::HomeSettings;
use jellyfin_client::{JellyfinClient, Source};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::rc::Rc;

pub struct HomeRow {
    /// Layout key ("resume", "latest:<id>", …).
    pub key: String,
    pub title: String,
    pub wide: bool,
    pub items: Vec<Media>,
    pub keys: Vec<Option<ImageKey>>,
    pub model: Rc<VecModel<CardVm>>,
    pub focused_col: usize,
}

#[derive(Default)]
pub struct HomeData {
    pub rows: Vec<HomeRow>,
    /// -1: tab bar.
    pub focus_row: i32,
    pub loading: bool,
    pub loaded_once: bool,
    hero_backdrop: Option<ImageKey>,
    hero_logo: Option<ImageKey>,
}

/// Everything the home screen shows, fetched in one go.
pub struct HomeFetch {
    pub views: Vec<Media>,
    /// (key, title, wide, items)
    pub rows: Vec<(String, String, bool, Vec<Media>)>,
}

/// The Home layout the phone remote's browse uses too (it runs off the UI thread).
pub static HOME_PREFS: std::sync::Mutex<Option<HomeSettings>> = std::sync::Mutex::new(None);

/// Libraries that get a tab and a Latest row (video ones; music belongs to the music app).
pub fn is_video_library(collection_type: &str) -> bool {
    matches!(collection_type, "movies" | "tvshows" | "homevideos" | "boxsets" | "musicvideos" | "")
}

/// A Home row: key, title, shown.
#[derive(Clone, Debug, PartialEq)]
pub struct RowDef {
    pub key: String,
    pub title: String,
    pub shown: bool,
}

/// Rows in the user's order: the ones they arranged first, then the rest in the usual order.
/// Upcoming and Favourites start hidden; rows of hidden libraries are left out.
pub fn home_layout(prefs: &HomeSettings, views: &[Media]) -> Vec<RowDef> {
    let suggestion = |key: &str| {
        crate::screens::suggest::ROWS
            .iter()
            .find(|(k, ..)| *k == key)
            .map(|(k, t, shown)| RowDef { key: k.to_string(), title: t.to_string(), shown: *shown })
            .unwrap()
    };
    let mut defaults: Vec<RowDef> = vec![
        RowDef { key: "resume".into(), title: "Continue Watching".into(), shown: true },
        RowDef { key: "nextup".into(), title: "Next Up".into(), shown: true },
        suggestion("suggest:because"),
        suggestion("suggest:picked"),
        RowDef { key: "upcoming".into(), title: "Upcoming episodes".into(), shown: false },
        RowDef { key: "favourites".into(), title: "Favourites".into(), shown: false },
    ];
    for v in views {
        if is_video_library(&v.collection_type) && v.collection_type != "musicvideos" && !prefs.hidden_libraries.contains(&v.id) {
            defaults.push(RowDef { key: format!("latest:{}", v.id), title: format!("Latest in {}", v.name), shown: true });
        }
    }
    for key in ["mood:short", "mood:rated", "mood:fresh", "mood:again"] {
        defaults.push(suggestion(key));
    }
    let mut out: Vec<RowDef> = Vec::new();
    for p in &prefs.rows {
        if let Some(d) = defaults.iter().find(|d| d.key == p.key) {
            out.push(RowDef { shown: p.shown, ..d.clone() });
        }
    }
    for d in defaults {
        if !out.iter().any(|o| o.key == d.key) {
            out.push(d);
        }
    }
    out
}

pub async fn fetch_home(client: JellyfinClient, source: Source, prefs: HomeSettings) -> Result<HomeFetch, String> {
    let views = client.user_views(source).await.map_err(|e| e.to_string())?;
    let views: Vec<Media> = views.iter().map(Media::from).collect();
    let layout: Vec<RowDef> = home_layout(&prefs, &views).into_iter().filter(|r| r.shown).collect();
    let mut jobs = tokio::task::JoinSet::new();
    for (i, row) in layout.iter().enumerate() {
        let (c, key) = (client.clone(), row.key.clone());
        jobs.spawn(async move {
            if key.starts_with("mood:") || key.starts_with("suggest:") {
                let (title, items) = crate::screens::suggest::row(&c, &key, source).await.unwrap_or_default();
                return (i, title, items.iter().map(Media::from).collect::<Vec<_>>());
            }
            let items = match key.as_str() {
                "resume" => c.resume(24, source).await,
                "nextup" => c.next_up(24, source).await,
                "upcoming" => c.upcoming(24, source).await,
                "favourites" => {
                    let q = jellyfin_client::ItemsQuery {
                        recursive: true,
                        include_item_types: vec!["Movie".into(), "Series".into(), "Episode".into()],
                        filters: vec!["IsFavorite".into()],
                        sort_by: vec!["DateCreated".into()],
                        sort_order: Some(jellyfin_client::SortOrder::Descending),
                        limit: Some(24),
                        ..Default::default()
                    };
                    c.items(&q, source).await.map(|p| p.items)
                }
                k => match k.strip_prefix("latest:") {
                    Some(id) => c.latest(id, 24, source).await,
                    None => Ok(Vec::new()),
                },
            };
            (i, None, items.map(|v| v.iter().map(Media::from).collect::<Vec<_>>()).unwrap_or_default())
        });
    }
    let mut got: Vec<(usize, Option<String>, Vec<Media>)> = Vec::new();
    while let Some(Ok(r)) = jobs.join_next().await {
        got.push(r);
    }
    got.sort_by_key(|(i, ..)| *i);
    let resume_ids: Vec<String> = layout
        .iter()
        .position(|r| r.key == "resume")
        .and_then(|i| got.iter().find(|(j, ..)| *j == i))
        .map(|(_, _, items)| items.iter().map(|m| m.id.clone()).collect())
        .unwrap_or_default();
    let mut rows = Vec::new();
    for (i, title, mut items) in got {
        let def = &layout[i];
        if def.key == "nextup" {
            // Don't repeat what's already in Continue Watching.
            items.retain(|n| !resume_ids.contains(&n.id));
        }
        if items.is_empty() {
            continue;
        }
        let wide = matches!(def.key.as_str(), "resume" | "nextup" | "upcoming");
        rows.push((def.key.clone(), title.unwrap_or_else(|| def.title.clone()), wide, items));
    }
    Ok(HomeFetch { views, rows })
}

impl App {
    /// Shows cached home data at once (if any), then refreshes from the server.
    pub fn load_home(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.home.loading = true;
        self.sync_home_flags();
        if !self.home.loaded_once {
            let c = client.clone();
            self.spawn_for_screen(fetch_home(c, Source::Cache, self.settings.home.clone()), |app, r| {
                if let Ok(f) = r
                    && !app.home.loaded_once
                {
                    crate::startup::step("home-cache");
                    app.apply_home(f);
                }
            });
        }
        self.spawn_for_screen(fetch_home(client, Source::Network, self.settings.home.clone()), |app, r| {
            app.home.loading = false;
            match r {
                Ok(f) => {
                    crate::startup::step("home-server");
                    app.home.loaded_once = true;
                    app.apply_home(f);
                }
                Err(e) => {
                    app.sync_home_flags();
                    app.notify(format!("Couldn't load home: {e}"));
                }
            }
        });
    }

    fn sync_home_flags(&self) {
        if let Some(ui) = self.ui() {
            let h = ui.global::<HomeState>();
            h.set_loading(self.home.loading);
            h.set_empty_text(if self.home.rows.is_empty() { "Nothing here yet. Add some media to your server." } else { "" }.into());
        }
    }

    fn apply_home(&mut self, f: HomeFetch) {
        crate::app::timing(&format!("home: {} rows", f.rows.len()));
        self.set_tabs(f.views);
        // Keep focus on the same item if it's still there.
        let focused_id = self.focused_home_item().map(|m| m.id.clone());
        let old_cols: Vec<(String, usize)> = self.home.rows.iter().map(|r| (r.key.clone(), r.focused_col)).collect();

        let mut rows = Vec::new();
        for (key, title, wide, items) in f.rows {
            let mut cards = Vec::new();
            let mut keys = Vec::new();
            for m in &items {
                let (c, k) = self.card(m, wide);
                cards.push(c);
                keys.push(k);
            }
            let mut focused_col = old_cols.iter().find(|(k, _)| *k == key).map(|(_, c)| *c).unwrap_or(0);
            if let Some(id) = &focused_id
                && let Some(i) = items.iter().position(|m| &m.id == id)
            {
                focused_col = i;
            }
            focused_col = focused_col.min(items.len().saturating_sub(1));
            rows.push(HomeRow { key, title, wide, items, keys, model: Rc::new(VecModel::from(cards)), focused_col });
        }
        self.home.rows = rows;
        if self.home.focus_row >= self.home.rows.len() as i32 {
            self.home.focus_row = self.home.rows.len() as i32 - 1;
        }
        if self.home.rows.is_empty() {
            self.home.focus_row = -1;
        }
        self.sync_home_rows();
        self.update_hero();
        self.sync_home_flags();
    }

    fn sync_home_rows(&self) {
        let Some(ui) = self.ui() else { return };
        let h = ui.global::<HomeState>();
        let mut wide_before = 0;
        let rows: Vec<RowVm> = self
            .home
            .rows
            .iter()
            .map(|r| {
                let vm = RowVm {
                    title: r.title.clone().into(),
                    cards: ModelRc::from(r.model.clone()),
                    wide: r.wide,
                    focused_col: r.focused_col as i32,
                    wide_before,
                };
                wide_before += r.wide as i32;
                vm
            })
            .collect();
        h.set_rows(ModelRc::new(VecModel::from(rows)));
        h.set_focus_row(self.home.focus_row);
    }

    /// Updates only the focus fields (cheap; no model rebuild).
    fn sync_home_focus(&self) {
        let Some(ui) = self.ui() else { return };
        let h = ui.global::<HomeState>();
        h.set_focus_row(self.home.focus_row);
        let rows = h.get_rows();
        for (i, r) in self.home.rows.iter().enumerate() {
            if let Some(mut vm) = rows.row_data(i)
                && vm.focused_col != r.focused_col as i32
            {
                vm.focused_col = r.focused_col as i32;
                rows.set_row_data(i, vm);
            }
        }
        self.sync_tabs();
    }

    pub fn focused_home_item(&self) -> Option<&Media> {
        let r = self.home.rows.get(usize::try_from(self.home.focus_row).ok()?)?;
        r.items.get(r.focused_col)
    }

    fn update_hero(&mut self) {
        let Some(m) = self.focused_home_item().cloned() else { return };
        let backdrop = m.backdrop_key(1920);
        let logo = m.logo_key(800);
        let backdrop_img = backdrop.as_ref().and_then(|k| self.image(k));
        let logo_img = logo.as_ref().and_then(|k| self.image(k));
        self.home.hero_backdrop = backdrop;
        self.home.hero_logo = logo;
        let Some(ui) = self.ui() else { return };
        let h = ui.global::<HomeState>();
        let old = h.get_hero();
        h.set_hero(HeroVm {
            title: m.hero_title().into(),
            has_logo: logo_img.is_some(),
            logo: logo_img.unwrap_or_default(),
            meta: m.meta_line().into(),
            overview: m.overview.clone().into(),
            // Keep the previous backdrop on screen until the new one has loaded.
            has_backdrop: backdrop_img.is_some() || old.has_backdrop,
            backdrop: backdrop_img.unwrap_or(old.backdrop),
        });
    }

    pub fn home_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        for r in &self.home.rows {
            App::patch_cards(&r.model, &r.keys, key, img);
        }
        let Some(ui) = self.ui() else { return };
        let h = ui.global::<HomeState>();
        if self.home.hero_backdrop.as_ref() == Some(key) {
            let mut hero = h.get_hero();
            hero.backdrop = img.clone();
            hero.has_backdrop = true;
            h.set_hero(hero);
        }
        if self.home.hero_logo.as_ref() == Some(key) {
            let mut hero = h.get_hero();
            hero.logo = img.clone();
            hero.has_logo = true;
            h.set_hero(hero);
        }
    }

    pub fn home_nav(&mut self, nav: Nav) {
        let n_rows = self.home.rows.len() as i32;
        if self.home.focus_row < 0 {
            if nav == Nav::Down && n_rows > 0 {
                self.home.focus_row = 0;
                self.sync_home_focus();
                self.update_hero();
            } else {
                self.tab_nav(nav);
            }
            return;
        }
        let r = self.home.focus_row as usize;
        match nav {
            Nav::Up => {
                self.home.focus_row -= 1;
                if self.home.focus_row < 0 {
                    self.tab_focus = self.active_tab;
                }
            }
            Nav::Down => self.home.focus_row = (self.home.focus_row + 1).min(n_rows - 1),
            Nav::Left | Nav::Right => {
                let row = &mut self.home.rows[r];
                row.focused_col = if nav == Nav::Left {
                    row.focused_col.saturating_sub(1)
                } else {
                    (row.focused_col + 1).min(row.items.len().saturating_sub(1))
                };
            }
            Nav::Select => {
                if let Some(m) = self.focused_home_item().cloned() {
                    self.open_item(&m);
                }
                return;
            }
            Nav::PlayPause => {
                if let Some(m) = self.focused_home_item().cloned()
                    && m.is_playable()
                {
                    self.play_media(&m, true, Vec::new());
                }
                return;
            }
            Nav::Back => {
                if self.home.focus_row > 0 {
                    self.home.focus_row = 0;
                } else {
                    self.home.focus_row = -1;
                    self.tab_focus = self.active_tab;
                }
            }
            _ => return,
        }
        self.sync_home_focus();
        self.update_hero();
        self.reveal_home();
    }

    /// Scrolls the focused row to its focused card (keys, gamepad, remote; never hover).
    fn reveal_home(&self) {
        if let Some(ui) = self.ui() {
            let h = ui.global::<HomeState>();
            h.set_reveal(h.get_reveal() + 1);
        }
    }

    /// Mouse hover focuses cards in the focused row only, so rows never scroll under a still pointer.
    pub fn home_card_hovered(&mut self, r: usize, c: usize) {
        if r as i32 == self.home.focus_row && c < self.home.rows[r].items.len() && self.home.rows[r].focused_col != c {
            self.home.rows[r].focused_col = c;
            self.sync_home_focus();
            self.update_hero();
        }
    }

    pub fn home_card_clicked(&mut self, r: usize, c: usize) {
        if let Some(m) = self.home.rows.get(r).and_then(|row| row.items.get(c)).cloned() {
            self.open_item(&m);
        }
    }

    /// The play button on a card: plays it (resuming) without opening its page.
    pub fn home_card_play(&mut self, r: usize, c: usize) {
        if let Some(m) = self.home.rows.get(r).and_then(|row| row.items.get(c)).cloned()
            && m.is_playable()
        {
            self.play_media(&m, true, Vec::new());
        }
    }

    pub fn home_wheel(&mut self, delta: i32) {
        if delta > 0 {
            self.home_nav(Nav::Down);
        } else if self.home.focus_row > 0 {
            self.home_nav(Nav::Up);
        }
    }
}
