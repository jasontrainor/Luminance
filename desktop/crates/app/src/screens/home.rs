//! Home: hero for the focused item, then rows (Continue Watching, Next Up, Latest per library).

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::nav::Nav;
use crate::{CardVm, HeroVm, HomeState, RowVm};
use jellyfin_client::{JellyfinClient, Source};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::rc::Rc;

pub struct HomeRow {
    pub title: String,
    pub wide: bool,
    pub items: Vec<Media>,
    pub keys: Vec<Option<ImageKey>>,
    pub model: Rc<VecModel<CardVm>>,
    pub focused_col: usize,
    pub scroll_col: usize,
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
    pub rows: Vec<(String, bool, Vec<Media>)>,
}

pub async fn fetch_home(client: JellyfinClient, source: Source) -> Result<HomeFetch, String> {
    let views = client.user_views(source).await.map_err(|e| e.to_string())?;
    let views: Vec<Media> = views.iter().map(Media::from).collect();
    let (resume, next_up) = tokio::join!(client.resume(24, source), client.next_up(24, source));
    let mut rows = Vec::new();
    let resume: Vec<Media> = resume.map(|v| v.iter().map(Media::from).collect()).unwrap_or_default();
    let next_up: Vec<Media> = next_up
        .map(|v| v.iter().map(Media::from).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        // Don't repeat what's already in Continue Watching.
        .filter(|n| !resume.iter().any(|r| r.id == n.id))
        .collect();
    if !resume.is_empty() {
        rows.push(("Continue Watching".to_string(), true, resume));
    }
    if !next_up.is_empty() {
        rows.push(("Next Up".to_string(), true, next_up));
    }
    let mut latest = tokio::task::JoinSet::new();
    for (i, v) in views.iter().enumerate() {
        if !matches!(v.collection_type.as_str(), "movies" | "tvshows" | "homevideos" | "boxsets" | "") {
            continue;
        }
        let (c, id, name) = (client.clone(), v.id.clone(), v.name.clone());
        latest.spawn(async move { (i, name, c.latest(&id, 24, source).await) });
    }
    let mut lat: Vec<(usize, String, Vec<Media>)> = Vec::new();
    while let Some(Ok((i, name, r))) = latest.join_next().await {
        if let Ok(items) = r {
            let items: Vec<Media> = items.iter().map(Media::from).collect();
            if !items.is_empty() {
                lat.push((i, name, items));
            }
        }
    }
    lat.sort_by_key(|(i, ..)| *i);
    for (_, name, items) in lat {
        rows.push((format!("Latest in {name}"), false, items));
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
            self.spawn_for_screen(fetch_home(c, Source::Cache), |app, r| {
                if let Ok(f) = r
                    && !app.home.loaded_once
                {
                    crate::app::timing("home from cache");
                    app.apply_home(f);
                }
            });
        }
        self.spawn_for_screen(fetch_home(client, Source::Network), |app, r| {
            app.home.loading = false;
            match r {
                Ok(f) => {
                    crate::app::timing("home from server");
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
        let old_cols: Vec<(String, usize)> = self.home.rows.iter().map(|r| (r.title.clone(), r.focused_col)).collect();

        let mut rows = Vec::new();
        for (title, wide, items) in f.rows {
            let mut cards = Vec::new();
            let mut keys = Vec::new();
            for m in &items {
                let (c, k) = self.card(m, wide);
                cards.push(c);
                keys.push(k);
            }
            let mut focused_col = old_cols.iter().find(|(t, _)| *t == title).map(|(_, c)| *c).unwrap_or(0);
            if let Some(id) = &focused_id
                && let Some(i) = items.iter().position(|m| &m.id == id)
            {
                focused_col = i;
            }
            focused_col = focused_col.min(items.len().saturating_sub(1));
            let mut row = HomeRow { title, wide, items, keys, model: Rc::new(VecModel::from(cards)), focused_col, scroll_col: 0 };
            row.scroll_col = keep_visible(0, focused_col, self.visible_cards(wide));
            rows.push(row);
        }
        // Wide rows first (fetch_home already orders them that way).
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
        let rows: Vec<RowVm> = self
            .home
            .rows
            .iter()
            .map(|r| RowVm {
                title: r.title.clone().into(),
                cards: ModelRc::from(r.model.clone()),
                wide: r.wide,
                focused_col: r.focused_col as i32,
                scroll_col: r.scroll_col as i32,
            })
            .collect();
        h.set_leading_wide_rows(self.home.rows.iter().take_while(|r| r.wide).count() as i32);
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
                && (vm.focused_col != r.focused_col as i32 || vm.scroll_col != r.scroll_col as i32)
            {
                vm.focused_col = r.focused_col as i32;
                vm.scroll_col = r.scroll_col as i32;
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
                let visible = self.visible_cards(self.home.rows[r].wide);
                let row = &mut self.home.rows[r];
                row.focused_col = if nav == Nav::Left {
                    row.focused_col.saturating_sub(1)
                } else {
                    (row.focused_col + 1).min(row.items.len().saturating_sub(1))
                };
                row.scroll_col = keep_visible(row.scroll_col, row.focused_col, visible);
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
    }

    /// Mouse hover focuses cards in the focused row only, so rows never scroll under a still pointer.
    pub fn home_card_hovered(&mut self, r: usize, c: usize) {
        if r as i32 == self.home.focus_row && c < self.home.rows[r].items.len() && self.home.rows[r].focused_col != c {
            let visible = self.visible_cards(self.home.rows[r].wide);
            let row = &mut self.home.rows[r];
            row.focused_col = c;
            row.scroll_col = keep_visible(row.scroll_col, c, visible);
            self.sync_home_focus();
            self.update_hero();
        }
    }

    pub fn home_card_clicked(&mut self, r: usize, c: usize) {
        if let Some(m) = self.home.rows.get(r).and_then(|row| row.items.get(c)).cloned() {
            self.open_item(&m);
        }
    }

    pub fn home_wheel(&mut self, delta: i32) {
        if delta > 0 {
            self.home_nav(Nav::Down);
        } else if self.home.focus_row > 0 {
            self.home_nav(Nav::Up);
        }
    }

    /// How many cards of a row fit across the window.
    pub fn visible_cards(&self, wide: bool) -> usize {
        let (w, _, s) = self.logical_metrics();
        let card = (if wide { 290.0 } else { 150.0 } + 16.0) * s;
        (((w - 48.0 * s) / card).floor() as usize).max(1)
    }

    /// Window size in logical px and the UI scale (`Theme.s`).
    pub fn logical_metrics(&self) -> (f32, f32, f32) {
        let Some(ui) = self.ui() else { return (1280.0, 720.0, 1.0) };
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let s = (size.width / 1280.0).clamp(0.7, 3.0);
        (size.width, size.height, s)
    }
}

/// New first-visible index so `focus` stays within `visible` slots, moving as little as possible.
pub fn keep_visible(first: usize, focus: usize, visible: usize) -> usize {
    if focus < first {
        focus
    } else if focus >= first + visible {
        focus + 1 - visible
    } else {
        first
    }
}

#[cfg(test)]
mod tests {
    use super::keep_visible;

    #[test]
    fn scrolls_only_when_needed() {
        assert_eq!(keep_visible(0, 3, 5), 0);
        assert_eq!(keep_visible(0, 5, 5), 1);
        assert_eq!(keep_visible(4, 2, 5), 2);
        assert_eq!(keep_visible(2, 6, 5), 2);
    }
}
