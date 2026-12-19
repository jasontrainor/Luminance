//! Poster grid: a library, a folder/collection, or search results.

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::nav::Nav;
use crate::{CardVm, GridState, Screen};
use jellyfin_client::{ItemsQuery, SortOrder, Source};
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::rc::Rc;
use std::time::{Duration, Instant};

const PAGE: u32 = 120;
const SEARCH_DELAY: Duration = Duration::from_millis(350);

#[derive(Default)]
pub struct GridData {
    pub search: bool,
    pub query: ItemsQuery,
    pub title: String,
    pub items: Vec<Media>,
    pub keys: Vec<Option<ImageKey>>,
    pub model: Rc<VecModel<CardVm>>,
    /// -1: header (tab bar or search box).
    pub focus: i32,
    pub total: u32,
    pub loading: bool,
    pub search_text: String,
    pub search_edited_at: Option<Instant>,
    pub searched_for: String,
}

impl App {
    pub fn open_library(&mut self, id: &str, name: &str, collection_type: &str) {
        let types: Vec<String> = match collection_type {
            "movies" => vec!["Movie".into()],
            "tvshows" => vec!["Series".into()],
            "boxsets" => vec!["BoxSet".into()],
            "musicvideos" => vec!["MusicVideo".into()],
            _ => vec![],
        };
        let query = ItemsQuery {
            parent_id: Some(id.to_string()),
            recursive: !types.is_empty(),
            include_item_types: types,
            sort_by: vec!["SortName".into()],
            sort_order: Some(SortOrder::Ascending),
            start: 0,
            limit: Some(PAGE),
            ..Default::default()
        };
        self.start_grid(name.to_string(), query, false);
        self.show(Screen::Grid, false);
        self.load_grid_page(true);
    }

    /// A folder, collection or season opened from another screen.
    pub fn open_folder(&mut self, m: &Media) {
        let query = ItemsQuery {
            parent_id: Some(m.id.clone()),
            sort_by: vec!["SortName".into()],
            sort_order: Some(SortOrder::Ascending),
            start: 0,
            limit: Some(PAGE),
            ..Default::default()
        };
        self.start_grid(m.name.clone(), query, false);
        self.show(Screen::Grid, true);
        self.load_grid_page(true);
    }

    pub fn open_search(&mut self) {
        let keep = std::mem::take(&mut self.grid.search_text);
        self.start_grid("Search".into(), ItemsQuery::default(), true);
        self.grid.search_text = keep;
        self.show(Screen::Grid, false);
        if let Some(ui) = self.ui() {
            let g = ui.global::<GridState>();
            g.set_search_text(self.grid.search_text.clone().into());
            g.set_search_focus_request(g.get_search_focus_request() + 1);
        }
        if !self.grid.search_text.is_empty() {
            self.grid.search_edited_at = Some(Instant::now() - SEARCH_DELAY);
        }
    }

    fn start_grid(&mut self, title: String, query: ItemsQuery, search: bool) {
        self.grid = GridData {
            search,
            query,
            title,
            model: Rc::new(VecModel::default()),
            focus: if search { -1 } else { 0 },
            ..Default::default()
        };
        self.sync_grid(true);
    }

    fn load_grid_page(&mut self, first: bool) {
        let Some(client) = self.client.clone() else { return };
        if self.grid.loading {
            return;
        }
        self.grid.loading = true;
        let mut q = self.grid.query.clone();
        q.start = if first { 0 } else { self.grid.items.len() as u32 };
        if first {
            let (c, q2) = (client.clone(), q.clone());
            self.spawn_for_screen(async move { c.items(&q2, Source::Cache).await }, |app, r| {
                if let Ok(page) = r
                    && app.grid.items.is_empty()
                {
                    app.append_grid(page.items.iter().map(Media::from).collect(), page.total);
                }
            });
        }
        self.spawn_for_screen(async move { client.items(&q, Source::Network).await }, move |app, r| {
            app.grid.loading = false;
            match r {
                Ok(page) => {
                    if first {
                        app.grid.items.clear();
                        app.grid.keys.clear();
                        app.grid.model.set_vec(Vec::new());
                    }
                    app.append_grid(page.items.iter().map(Media::from).collect(), page.total);
                }
                Err(e) => app.notify(format!("Couldn't load: {e}")),
            }
            app.sync_grid(false);
        });
    }

    fn append_grid(&mut self, items: Vec<Media>, total: u32) {
        let wide = self.grid_wide();
        for m in items {
            let (c, k) = self.card(&m, wide);
            self.grid.model.push(c);
            self.grid.keys.push(k);
            self.grid.items.push(m);
        }
        self.grid.total = total;
        if self.grid.focus >= self.grid.items.len() as i32 {
            self.grid.focus = self.grid.items.len() as i32 - 1;
        }
        self.sync_grid(false);
    }

    /// Search results mix posters and episodes; episodes look better wide, but one grid
    /// can only have one card shape, so search uses posters.
    fn grid_wide(&self) -> bool {
        false
    }

    fn sync_grid(&self, full: bool) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<GridState>();
        if full {
            g.set_cards(ModelRc::from(self.grid.model.clone()));
            g.set_title(self.grid.title.clone().into());
            g.set_show_search(self.grid.search);
            g.set_wide(self.grid_wide());
        }
        let subtitle = if self.grid.total > 0 { format!("{} items", self.grid.total) } else { String::new() };
        g.set_subtitle(subtitle.into());
        g.set_focus_index(self.grid.focus);
        g.set_loading(self.grid.loading);
        self.sync_tabs();
    }

    pub fn grid_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        App::patch_cards(&self.grid.model, &self.grid.keys, key, img);
    }

    fn grid_columns(&self) -> i32 {
        self.ui().map(|ui| ui.global::<GridState>().get_columns()).unwrap_or(6).max(1)
    }

    pub fn grid_nav(&mut self, nav: Nav) {
        let n = self.grid.items.len() as i32;
        let cols = self.grid_columns();
        if self.grid.focus < 0 {
            match nav {
                Nav::Down if n > 0 => {
                    self.grid.focus = 0;
                    if let Some(ui) = self.ui() {
                        ui.invoke_focus_root();
                    }
                }
                Nav::Select if self.grid.search => {
                    if let Some(ui) = self.ui() {
                        let g = ui.global::<GridState>();
                        g.set_search_focus_request(g.get_search_focus_request() + 1);
                    }
                    self.osk_open(crate::osk::OskTarget::Search);
                }
                Nav::Back if self.grid.search => {
                    if !self.grid.search_text.is_empty() {
                        self.search_text(String::new());
                    } else {
                        self.open_tab(0);
                    }
                    return;
                }
                Nav::Back => self.back(),
                _ if !self.grid.search => {
                    self.tab_nav(nav);
                }
                _ => {}
            }
            self.sync_grid(false);
            return;
        }
        let f = self.grid.focus;
        match nav {
            Nav::Up => {
                if f < cols {
                    self.grid.focus = -1;
                    self.tab_focus = self.active_tab;
                } else {
                    self.grid.focus = f - cols;
                }
            }
            Nav::Down => {
                if f + cols < n {
                    self.grid.focus = f + cols;
                } else if f / cols < (n - 1) / cols {
                    // Partial last line: land on its last card.
                    self.grid.focus = n - 1;
                }
            }
            Nav::Left => {
                if f % cols > 0 {
                    self.grid.focus = f - 1;
                }
            }
            Nav::Right => {
                if f % cols < cols - 1 && f + 1 < n {
                    self.grid.focus = f + 1;
                }
            }
            Nav::Select => {
                if let Some(m) = self.grid.items.get(f as usize).cloned() {
                    self.open_item(&m);
                }
                return;
            }
            Nav::PlayPause => {
                if let Some(m) = self.grid.items.get(f as usize).cloned()
                    && m.is_playable()
                {
                    self.play_media(&m, true, Vec::new());
                }
                return;
            }
            Nav::Back => {
                if f >= cols {
                    self.grid.focus = 0;
                } else if self.history.is_empty() {
                    self.grid.focus = -1;
                    self.tab_focus = self.active_tab;
                } else {
                    return self.back();
                }
            }
            _ => return,
        }
        // Load the next page before the user reaches the end.
        if !self.grid.search && (self.grid.items.len() as u32) < self.grid.total && self.grid.focus + cols * 3 >= n {
            self.load_grid_page(false);
        }
        self.sync_grid(false);
    }

    pub fn grid_card_hovered(&mut self, i: usize) {
        if i < self.grid.items.len() && self.grid.focus != i as i32 {
            self.grid.focus = i as i32;
            self.sync_grid(false);
        }
    }

    pub fn grid_card_clicked(&mut self, i: usize) {
        if let Some(m) = self.grid.items.get(i).cloned() {
            self.open_item(&m);
        }
    }

    /// Search box edited (keyboard) or text sent from the phone.
    pub fn search_text(&mut self, text: String) {
        self.grid.search_text = text.clone();
        self.grid.search_edited_at = Some(Instant::now());
        if let Some(ui) = self.ui() {
            let g = ui.global::<GridState>();
            if g.get_search_text().as_str() != text {
                g.set_search_text(text.into());
            }
        }
    }

    pub fn search_tick(&mut self) {
        let Some(at) = self.grid.search_edited_at else { return };
        if self.screen != Screen::Grid || !self.grid.search || at.elapsed() < SEARCH_DELAY {
            return;
        }
        self.grid.search_edited_at = None;
        let term = self.grid.search_text.trim().to_string();
        if term == self.grid.searched_for {
            return;
        }
        self.grid.searched_for = term.clone();
        self.grid.items.clear();
        self.grid.keys.clear();
        self.grid.model.set_vec(Vec::new());
        self.grid.total = 0;
        if term.is_empty() {
            self.sync_grid(false);
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.grid.loading = true;
        self.sync_grid(false);
        self.spawn_for_screen(async move { (term.clone(), client.search(&term, 60).await) }, |app, (term, r)| {
            if term != app.grid.searched_for {
                return;
            }
            app.grid.loading = false;
            match r {
                Ok(items) => {
                    let n = items.len() as u32;
                    app.append_grid(items.iter().map(Media::from).collect(), n);
                }
                Err(e) => app.notify(format!("Search failed: {e}")),
            }
            app.sync_grid(false);
        });
    }
}
