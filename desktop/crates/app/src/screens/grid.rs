//! Poster grid: a library, a folder/collection, or search results.

use crate::app::{App, sync_list};
use crate::data::Media;
use crate::images::ImageKey;
use crate::nav::Nav;
use crate::screens::filters::{self, LibKind, LibraryView, Page, TopRow};
use crate::{ChoiceVm, CardVm, GridState, Screen};
use jellyfin_client::{ItemFilterValues, ItemsQuery, Source};
use slint::{ComponentHandle, Image, ModelRc, VecModel, Model};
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
    /// Sort and filters (libraries and folders; not search).
    pub view: LibraryView,
    pub kind: LibKind,
    /// Library id the view is saved under (None for folders: not saved).
    pub view_key: Option<String>,
    /// Genres, years, ratings and tags on offer.
    pub values: ItemFilterValues,
    /// Filter panel page, when open.
    pub panel: Option<Page>,
    pub panel_focus: i32,
    /// Top-page row to return to from a sub-page.
    pub panel_top_focus: i32,
    /// Toolbar button with focus when `focus == -2`.
    pub tool_focus: i32,
    /// First and last card on screen (from the UI).
    pub visible: (i32, i32),
    /// Bumped on every reload, so pages of an older query are dropped.
    pub query_gen: u64,
    /// A playlist: keep the server's order (no sort or filters) and offer Play all.
    pub keep_order: bool,
    /// Offer Play all (playlists, collections).
    pub play_all: bool,
    /// Shown when the list is empty (instead of the usual text).
    pub empty_text: Option<String>,
    /// Search: which kind of results ("all", "Movie", "Series", "Episode", "Person").
    pub search_type: String,
    /// Live TV channels or recordings, loaded all at once.
    pub custom: Option<crate::screens::livetv::CustomGrid>,
    /// Card to scroll to once enough pages have loaded (A–Z rail).
    pub jump_to: Option<i32>,
    /// The Studios / Networks page: which library.
    pub studios: crate::screens::studios::StudioScope,
    /// Episodes by theme: which library and theme.
    pub themes: crate::screens::themes::ThemeScope,
}

/// `GridData::focus` for the toolbar row.
const TOOLBAR: i32 = -2;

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
            start: 0,
            limit: Some(PAGE),
            ..Default::default()
        };
        self.start_grid(name.to_string(), query, false);
        self.grid.kind = LibKind::from_collection_type(collection_type);
        self.grid.view_key = Some(id.to_string());
        self.grid.view = self.settings.library_views.get(id).cloned().unwrap_or_default();
        self.show(Screen::Grid, false);
        self.load_filter_values();
        self.reload_grid();
    }

    /// A tab showing a fixed query (Favourites, Playlists, Collections).
    pub fn open_tab_grid(&mut self, title: &str, query: ItemsQuery, empty: &str) {
        let query = ItemsQuery { start: 0, limit: Some(PAGE), ..query };
        self.start_grid(title.to_string(), query, false);
        self.grid.empty_text = Some(empty.to_string());
        self.show(Screen::Grid, false);
        self.load_filter_values();
        self.reload_grid();
    }

    /// A grid of whatever `query` lists (a person's films, favourites, …), from another screen.
    pub fn open_query_grid(&mut self, title: String, query: ItemsQuery) {
        let query = ItemsQuery { start: 0, limit: Some(PAGE), ..query };
        self.start_grid(title, query, false);
        self.show(Screen::Grid, true);
        self.reload_grid();
    }

    /// A folder, collection or season opened from another screen.
    pub fn open_folder(&mut self, m: &Media) {
        let query = ItemsQuery {
            parent_id: Some(m.id.clone()),
            start: 0,
            limit: Some(PAGE),
            ..Default::default()
        };
        self.start_grid(m.name.clone(), query, false);
        self.grid.keep_order = m.kind == "Playlist";
        self.grid.play_all = matches!(m.kind.as_str(), "Playlist" | "BoxSet");
        self.show(Screen::Grid, true);
        self.load_filter_values();
        self.reload_grid();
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

    pub(crate) fn start_grid(&mut self, title: String, query: ItemsQuery, search: bool) {
        // A grid on screen or waiting in the history comes back after this one.
        let in_use = self.screen == Screen::Grid || self.history.contains(&Screen::Grid);
        let stack = in_use && !self.opening_tab && !search;
        let old = std::mem::replace(&mut self.grid, GridData {
            search,
            query,
            title,
            model: Rc::new(VecModel::default()),
            focus: if search { -1 } else { 0 },
            ..Default::default()
        });
        if stack {
            self.grid_stack.push(old);
            if self.grid_stack.len() > 10 {
                self.grid_stack.remove(0);
            }
            self.grid_stacked = self.screen == Screen::Grid;
        }
        self.sync_grid(true);
        self.sync_filter_panel();
        self.reveal_grid();
    }

    /// Puts back a grid from under the one on screen (Back).
    pub(crate) fn restore_grid(&mut self, g: GridData) {
        self.grid = g;
        self.grid.loading = false;
        self.sync_grid(true);
        self.sync_filter_panel();
        self.reveal_grid();
        self.grid_load_images();
    }

    /// Starts the list over with the current sort and filters.
    fn reload_grid(&mut self) {
        if self.grid.custom.is_some() {
            return self.load_custom_grid();
        }
        if !self.grid.search && !self.grid.keep_order {
            self.grid.view.apply(&mut self.grid.query, self.grid.kind);
        }
        self.grid.query_gen += 1;
        self.grid.loading = false;
        self.grid.jump_to = None;
        self.grid.visible = (0, 0);
        self.load_grid_page(true);
        self.sync_grid(false);
    }

    fn load_filter_values(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let Some(parent) = self.grid.query.parent_id.clone() else { return };
        let types = self.grid.query.include_item_types.clone();
        for source in [Source::Cache, Source::Network] {
            let (c, p, t) = (client.clone(), parent.clone(), types.clone());
            let want = parent.clone();
            self.spawn_for_screen(async move { c.item_filters(&p, &t, source).await }, move |app, r| {
                if let Ok(v) = r
                    && app.grid.query.parent_id.as_deref() == Some(want.as_str())
                {
                    app.grid.values = v;
                    app.sync_filter_panel();
                }
            });
        }
    }

    fn load_grid_page(&mut self, first: bool) {
        self.load_grid(first, None);
    }

    /// Loads the items up to `index`, and a page past it.
    fn load_grid_until(&mut self, index: u32) {
        let have = self.grid.items.len() as u32;
        self.load_grid(false, Some(index.saturating_sub(have) + PAGE));
    }

    fn load_grid(&mut self, first: bool, limit: Option<u32>) {
        let Some(client) = self.client.clone() else { return };
        if self.grid.loading {
            return;
        }
        self.grid.loading = true;
        let gen_ = self.grid.query_gen;
        let mut q = self.grid.query.clone();
        q.start = if first { 0 } else { self.grid.items.len() as u32 };
        if let Some(l) = limit {
            q.limit = Some(l);
        }
        // Random order differs every time: a cached first page would be replaced at once.
        let random = q.sort_by.iter().any(|s| s == "Random");
        if first && !random {
            let (c, q2) = (client.clone(), q.clone());
            self.spawn_for_screen(async move { c.items(&q2, Source::Cache).await }, move |app, r| {
                if let Ok(page) = r
                    && app.grid.query_gen == gen_
                    && app.grid.items.is_empty()
                {
                    app.append_grid(page.items.iter().map(Media::from).collect(), page.total);
                }
            });
        }
        self.spawn_for_screen(async move { client.items(&q, Source::Network).await }, move |app, r| {
            if app.grid.query_gen != gen_ {
                return;
            }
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

    /// Whether the A–Z rail shows: libraries and folders sorted by name.
    fn alpha_rail(&self) -> bool {
        !self.grid.search
            && !self.grid.keep_order
            && self.grid.custom.is_none()
            && matches!(self.grid.view.sort.as_str(), "" | "name")
            && self.grid.total > 20
    }

    /// A–Z rail: scroll to the first title starting with `letter` ("#" for digits).
    pub fn grid_letter(&mut self, letter: String) {
        let Some(client) = self.client.clone() else { return };
        let desc = self.grid.view.descending;
        // Titles before the letter's group: earlier letters (A→Z) or later ones (Z→A).
        let mut q = ItemsQuery { start: 0, limit: Some(1), ..self.grid.query.clone() };
        let before_is_empty = match (letter.as_str(), desc) {
            ("#", false) => true,
            ("#", true) => {
                q.name_starts_with_or_greater = Some("A".into());
                false
            }
            (l, false) => {
                q.name_less_than = Some(l.into());
                false
            }
            ("Z", true) => true,
            (l, true) => {
                let next = (l.as_bytes()[0] + 1) as char;
                q.name_starts_with_or_greater = Some(next.to_string());
                false
            }
        };
        if before_is_empty {
            return self.jump_to_card(0);
        }
        let gen_ = self.grid.query_gen;
        self.spawn_for_screen(async move { client.items(&q, Source::Network).await.map(|p| p.total) }, move |app, r| {
            if app.grid.query_gen != gen_ {
                return;
            }
            match r {
                Ok(n) => app.jump_to_card(n as i32),
                Err(e) => app.notify(format!("Couldn't jump: {e}")),
            }
        });
    }

    /// Focuses card `i` and scrolls it to the top, loading pages until it's there.
    fn jump_to_card(&mut self, i: i32) {
        let i = i.min(self.grid.total as i32 - 1).max(0);
        if i < self.grid.items.len() as i32 {
            self.grid.jump_to = None;
            self.grid.focus = i;
            self.sync_grid(false);
            if let Some(ui) = self.ui() {
                let g = ui.global::<GridState>();
                g.set_jump(g.get_jump() + 1);
            }
            // Its pictures first; the scroll report follows.
            let cols = self.grid_columns();
            let top = i - i % cols;
            self.grid.visible = (top, top + cols * 4 - 1);
            self.grid_load_images();
        } else {
            // Everything up to it in one request, rather than a page at a time.
            self.grid.jump_to = Some(i);
            self.load_grid_until(i as u32);
        }
    }

    pub(crate) fn append_grid(&mut self, items: Vec<Media>, total: u32) {
        let wide = self.grid_wide();
        let studios = self.grid.custom == Some(crate::screens::livetv::CustomGrid::Studios);
        for m in items {
            // Pictures load as cards come on screen (see `grid_load_images`).
            let (c, k) = if studios { self.studio_card(&m, false) } else { self.card_with(&m, wide, false) };
            self.grid.model.push(c);
            self.grid.keys.push(k);
            self.grid.items.push(m);
        }
        self.grid.total = total;
        if self.grid.focus >= self.grid.items.len() as i32 {
            self.grid.focus = self.grid.items.len() as i32 - 1;
        }
        self.sync_grid(false);
        if let Some(i) = self.grid.jump_to
            && !self.grid.loading
        {
            self.jump_to_card(i);
        }
        self.grid_load_images();
    }

    /// Starts loading the pictures of the cards on screen and a few lines either side,
    /// nearest first, so a long grid doesn't queue hundreds of downloads ahead of them.
    pub(crate) fn grid_load_images(&mut self) {
        let cols = self.grid_columns();
        let n = self.grid.items.len() as i32;
        let (first, last) = self.grid.visible;
        // Before the first report (or right after a jump) go by the focused card.
        let (first, last) = if last <= 0 { (self.grid.focus.max(0), self.grid.focus.max(0) + cols * 4) } else { (first, last) };
        let from = (first - cols * 2).max(0);
        let to = (last + cols * 3).min(n - 1);
        let mut order: Vec<i32> = (first.max(0)..=last.min(n - 1)).collect();
        order.extend((last + 1..=to).chain((from..first).rev()));
        for i in order {
            let i = i as usize;
            let Some(key) = self.grid.keys.get(i).cloned().flatten() else { continue };
            if self.grid.model.row_data(i).is_some_and(|c| c.has_image) {
                continue;
            }
            if let Some(img) = self.image(&key) {
                App::patch_cards(&self.grid.model, &self.grid.keys, &key, &img);
            }
        }
    }

    /// Search results mix posters and episodes; episodes look better wide, but one grid
    /// can only have one card shape, so search uses posters.
    fn grid_wide(&self) -> bool {
        matches!(
            self.grid.custom,
            Some(
                crate::screens::livetv::CustomGrid::Channels
                    | crate::screens::livetv::CustomGrid::Studios
                    | crate::screens::livetv::CustomGrid::Themes
            )
        )
    }

    pub(crate) fn sync_grid(&self, full: bool) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<GridState>();
        if full {
            g.set_cards(ModelRc::from(self.grid.model.clone()));
            g.set_title(self.grid.title.clone().into());
            g.set_show_search(self.grid.search);
            g.set_wide(self.grid_wide());
        }
        let mut subtitle = if self.grid.total > 0 || !self.grid.loading {
            match self.grid.total {
                1 => "1 item".to_string(),
                n => format!("{n} items"),
            }
        } else {
            String::new()
        };
        let summary = self.grid.view.summary();
        if !self.grid.search && !summary.is_empty() {
            subtitle = format!("{subtitle}  ·  {summary}");
        }
        if self.grid.search {
            subtitle.clear();
        }
        g.set_subtitle(subtitle.into());
        g.set_focus_index(self.grid.focus);
        g.set_loading(self.grid.loading);
        let empty = if self.grid.search {
            if self.grid.searched_for.is_empty() { "" } else { "Nothing found" }
        } else if self.grid.view.active_filters() > 0 {
            "Nothing matches these filters"
        } else if let Some(t) = &self.grid.empty_text {
            t.as_str()
        } else {
            "Nothing here yet"
        };
        g.set_empty_text(empty.into());
        g.set_alpha_rail(self.alpha_rail());
        let tools = self.grid_tools();
        g.set_tool_focus(self.grid.tool_focus.min(tools.len() as i32 - 1));
        sync_list(g.get_tools(), App::buttons(&tools.iter().map(|(id, l, i)| (*id, l.as_str(), *i)).collect::<Vec<_>>()), |m| {
            g.set_tools(m)
        });
        self.sync_tabs();
    }

    /// Toolbar buttons: (id, label, icon).
    fn grid_tools(&self) -> Vec<(&'static str, String, &'static str)> {
        if self.grid.search {
            // Kinds of result, the chosen one marked.
            let t = self.grid.search_type.as_str();
            let mark = |k: &str| if t == k || (k == "all" && t.is_empty()) { "✓" } else { "" };
            return vec![
                ("type:all", "All".into(), mark("all")),
                ("type:Movie", "Films".into(), mark("Movie")),
                ("type:Series", "Shows".into(), mark("Series")),
                ("type:Episode", "Episodes".into(), mark("Episode")),
                ("type:Person", "People".into(), mark("Person")),
            ];
        }
        match self.grid.custom {
            Some(crate::screens::livetv::CustomGrid::Channels) => {
                return vec![("guide", "Guide".into(), "≡"), ("recordings", "Recordings".into(), "●")];
            }
            Some(crate::screens::livetv::CustomGrid::Recordings | crate::screens::livetv::CustomGrid::Studios) => return Vec::new(),
            Some(crate::screens::livetv::CustomGrid::Themes) => {
                let (play, shuffle) = if self.settings.theme_shuffle {
                    ("Shuffle play", "Shuffle: On")
                } else {
                    ("Play all", "Shuffle: Off")
                };
                return vec![
                    ("playall", play.into(), "▶"),
                    ("shuffle", shuffle.into(), "⤮"),
                    ("themes", "Other themes".into(), "★"),
                ];
            }
            None => {}
        }
        if self.grid.keep_order {
            return vec![("playall", "Play all".into(), "▶")];
        }
        let v = &self.grid.view;
        let arrow = if v.descending { "↓" } else { "↑" };
        let mut tools = vec![("sort", format!("{} {arrow}", v.sort_label()), "⇅")];
        tools.push(match v.active_filters() {
            0 => ("filter", "Filters".to_string(), "≡"),
            n => ("filter", format!("Filters ({n})"), "≡"),
        });
        if v.active_filters() > 0 {
            tools.push(("clear", "Clear".to_string(), "✕"));
        }
        if self.grid.play_all {
            tools.insert(0, ("playall", "Play all".into(), "▶"));
        }
        // A film or show library: its studios or networks.
        if self.grid.view_key.is_some() {
            match self.grid.kind {
                LibKind::Movies => tools.push(("studios", "Studios".into(), "▦")),
                LibKind::Shows => {
                    tools.push(("studios", "Networks".into(), "▦"));
                    tools.push(("themes", "Themes".into(), "★"));
                }
                LibKind::Other => {}
            }
        }
        tools
    }

    /// Scrolls to the focused card, or to the top when focus is above the grid.
    fn reveal_grid(&self) {
        if let Some(ui) = self.ui() {
            let g = ui.global::<GridState>();
            g.set_reveal(g.get_reveal() + 1);
        }
    }

    // ------------------------------------------------------------ filter panel

    fn panel_rows(&self) -> Vec<filters::Row> {
        let g = &self.grid;
        match g.panel {
            None => Vec::new(),
            Some(Page::Top) => filters::top_rows(&g.view, g.kind, &g.values).into_iter().map(|(_, r)| r).collect(),
            Some(p) => filters::page_rows(p, &g.view, g.kind, &g.values),
        }
    }

    fn sync_filter_panel(&self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<GridState>();
        let Some(page) = self.grid.panel else {
            g.set_panel_open(false);
            return;
        };
        g.set_panel_title(filters::page_title(page).into());
        let hint = match page {
            Page::Top => "Changes apply right away",
            p if filters::is_multi(p) => "Pick as many as you like",
            _ => "",
        };
        g.set_panel_hint(hint.into());
        let rows: Vec<ChoiceVm> = self
            .panel_rows()
            .into_iter()
            .map(|r| ChoiceVm {
                label: r.label.into(),
                detail: r.detail.into(),
                value: r.value.into(),
                selected: r.selected,
                more: r.more,
            })
            .collect();
        sync_list(g.get_panel_items(), rows, |m| g.set_panel_items(m));
        g.set_panel_focus(self.grid.panel_focus);
        g.set_panel_open(true);
    }

    fn reveal_filter_panel(&self) {
        if let Some(ui) = self.ui() {
            let g = ui.global::<GridState>();
            g.set_panel_reveal(g.get_panel_reveal() + 1);
        }
    }

    pub fn open_filter_panel(&mut self, page: Page) {
        if self.grid.search {
            return;
        }
        self.grid.panel = Some(page);
        self.grid.panel_top_focus = 0;
        self.grid.panel_focus = match page {
            Page::Top => 0,
            p => self.first_selected(p),
        };
        self.sync_filter_panel();
        self.reveal_filter_panel();
    }

    fn first_selected(&self, page: Page) -> i32 {
        filters::page_rows(page, &self.grid.view, self.grid.kind, &self.grid.values)
            .iter()
            .position(|r| r.selected)
            .unwrap_or(0) as i32
    }

    pub fn close_filter_panel(&mut self) {
        self.grid.panel = None;
        self.sync_filter_panel();
    }

    /// Back on the panel: a sub-page goes to the top page, the top page closes.
    fn filter_panel_back(&mut self) {
        match self.grid.panel {
            Some(Page::Top) | None => self.close_filter_panel(),
            Some(_) => {
                self.grid.panel = Some(Page::Top);
                self.grid.panel_focus = self.grid.panel_top_focus;
                self.sync_filter_panel();
                self.reveal_filter_panel();
            }
        }
    }

    pub fn filter_panel_activate(&mut self, i: i32) {
        let Some(page) = self.grid.panel else { return };
        self.grid.panel_focus = i;
        if page == Page::Top {
            let rows = filters::top_rows(&self.grid.view, self.grid.kind, &self.grid.values);
            let Some((action, _)) = rows.get(i as usize) else { return };
            match *action {
                TopRow::Open(p) => {
                    self.grid.panel_top_focus = i;
                    self.grid.panel = Some(p);
                    self.grid.panel_focus = self.first_selected(p);
                    self.sync_filter_panel();
                    self.reveal_filter_panel();
                    return;
                }
                TopRow::Order => self.grid.view.descending = !self.grid.view.descending,
                TopRow::Favourites => self.grid.view.favourites = !self.grid.view.favourites,
                TopRow::Reset => {
                    self.grid.view.clear_filters();
                    self.grid.panel_focus = 0;
                }
            }
            self.view_changed();
            return;
        }
        let g = &mut self.grid;
        if filters::pick(page, i as usize, &mut g.view, g.kind, &g.values) {
            self.view_changed();
        }
        if !filters::is_multi(page) {
            self.filter_panel_back();
        }
    }

    /// Sort or filters changed: save them and list again.
    fn view_changed(&mut self) {
        if let Some(key) = self.grid.view_key.clone() {
            if self.grid.view == LibraryView::default() {
                self.settings.library_views.remove(&key);
            } else {
                self.settings.library_views.insert(key, self.grid.view.clone());
            }
            self.save_settings();
        }
        self.grid.items.clear();
        self.grid.keys.clear();
        self.grid.model.set_vec(Vec::new());
        self.grid.total = 0;
        if self.grid.focus >= 0 {
            self.grid.focus = 0;
        }
        self.reload_grid();
        self.sync_filter_panel();
        self.reveal_grid();
    }

    fn filter_panel_nav(&mut self, nav: Nav) {
        let n = self.panel_rows().len() as i32;
        match nav {
            Nav::Up => self.grid.panel_focus = (self.grid.panel_focus - 1).max(0),
            Nav::Down => self.grid.panel_focus = (self.grid.panel_focus + 1).min(n - 1),
            Nav::Select => return self.filter_panel_activate(self.grid.panel_focus),
            Nav::Right if self.grid.panel == Some(Page::Top) => {
                let rows = filters::top_rows(&self.grid.view, self.grid.kind, &self.grid.values);
                if matches!(rows.get(self.grid.panel_focus as usize), Some((TopRow::Open(_), _))) {
                    return self.filter_panel_activate(self.grid.panel_focus);
                }
                return;
            }
            Nav::Back | Nav::Left => return self.filter_panel_back(),
            Nav::Menu => return self.close_filter_panel(),
            _ => return,
        }
        self.sync_filter_panel();
        self.reveal_filter_panel();
    }

    pub fn filter_panel_hovered(&mut self, i: i32) {
        if self.grid.panel.is_some() && self.grid.panel_focus != i {
            self.grid.panel_focus = i;
            self.sync_filter_panel();
        }
    }

    // ------------------------------------------------------------ toolbar

    fn activate_tool(&mut self, i: i32) {
        let tools = self.grid_tools();
        let Some((id, ..)) = tools.get(i as usize) else { return };
        self.grid.tool_focus = i;
        match *id {
            "sort" => self.open_filter_panel(Page::Sort),
            "filter" => self.open_filter_panel(Page::Top),
            "clear" => {
                self.grid.view.clear_filters();
                self.grid.tool_focus = 1;
                self.view_changed();
            }
            "playall" if self.grid.custom == Some(crate::screens::livetv::CustomGrid::Themes) => self.play_theme_list(),
            "shuffle" => {
                self.settings.theme_shuffle = !self.settings.theme_shuffle;
                self.save_settings();
                self.sync_grid(false);
            }
            "playall" => {
                let items = self.grid.items.clone();
                self.play_all(items);
            }
            "guide" => {
                if let Some(c) = self.focused_channel() {
                    self.open_guide(c);
                }
            }
            "recordings" => self.open_recordings(),
            "studios" => self.open_studios(),
            "themes" => self.open_theme_picker(),
            t if t.starts_with("type:") => {
                self.grid.search_type = t.trim_start_matches("type:").replace("all", "");
                self.grid.searched_for = "\u{0}".into(); // search again
                self.grid.search_edited_at = Some(Instant::now() - SEARCH_DELAY);
                self.sync_grid(false);
            }
            _ => {}
        }
    }

    pub fn grid_tool_hovered(&mut self, i: i32) {
        if self.grid.focus != TOOLBAR || self.grid.tool_focus != i {
            self.grid.focus = TOOLBAR;
            self.grid.tool_focus = i;
            self.sync_grid(false);
        }
    }

    pub fn grid_tool_clicked(&mut self, i: i32) {
        self.activate_tool(i);
    }

    /// The UI reports which cards are on screen after scrolling.
    pub fn grid_scrolled(&mut self, first: i32, last: i32) {
        self.grid.visible = (first, last);
        self.grid_load_images();
        let n = self.grid.items.len() as i32;
        let cols = self.grid_columns();
        if !self.grid.search && (self.grid.items.len() as u32) < self.grid.total && last + cols * 3 >= n {
            self.load_grid_page(false);
        }
    }

    pub fn grid_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        App::patch_cards(&self.grid.model, &self.grid.keys, key, img);
    }

    fn grid_columns(&self) -> i32 {
        self.ui().map(|ui| ui.global::<GridState>().get_columns()).unwrap_or(6).max(1)
    }

    pub fn grid_nav(&mut self, nav: Nav) {
        if self.grid.panel.is_some() {
            return self.filter_panel_nav(nav);
        }
        let n = self.grid.items.len() as i32;
        let cols = self.grid_columns();
        if nav == Nav::Menu && !self.grid.search {
            return self.open_filter_panel(Page::Top);
        }
        if self.grid.focus == TOOLBAR {
            let count = self.grid_tools().len() as i32;
            match nav {
                Nav::Left => self.grid.tool_focus = (self.grid.tool_focus - 1).max(0),
                Nav::Right => self.grid.tool_focus = (self.grid.tool_focus + 1).min(count - 1),
                Nav::Up | Nav::Back => {
                    self.grid.focus = -1;
                    self.tab_focus = self.active_tab;
                }
                Nav::Down if n > 0 => {
                    self.grid.focus = self.first_visible_card();
                    self.reveal_grid();
                }
                Nav::Select => return self.activate_tool(self.grid.tool_focus),
                _ => {}
            }
            return self.sync_grid(false);
        }
        if self.grid.focus < 0 {
            match nav {
                Nav::Down => {
                    self.grid.focus = TOOLBAR;
                    self.grid.tool_focus = 0;
                    // Out of the search box.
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
        // After the wheel moved the grid, keys start from what's on screen.
        let (first, last) = self.grid.visible;
        if last > first && (self.grid.focus < first || self.grid.focus > last) && nav != Nav::Back {
            // Same column, on the first line on screen.
            self.grid.focus = (self.first_visible_card() + self.grid.focus % cols).min(n - 1);
            self.reveal_grid();
            return self.sync_grid(false);
        }
        let f = self.grid.focus;
        match nav {
            Nav::Up => {
                if f < cols {
                    self.grid.focus = TOOLBAR;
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
            Nav::Select => return self.grid_card_clicked(f as usize),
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
        self.reveal_grid();
        // Load the next page before the user reaches the end.
        if !self.grid.search && (self.grid.items.len() as u32) < self.grid.total && self.grid.focus + cols * 3 >= n {
            self.load_grid_page(false);
        }
        self.sync_grid(false);
    }

    /// First card fully on screen (0 before the UI has reported).
    fn first_visible_card(&self) -> i32 {
        let n = self.grid.items.len() as i32;
        self.grid.visible.0.clamp(0, (n - 1).max(0))
    }

    pub fn grid_card_hovered(&mut self, i: usize) {
        if i < self.grid.items.len() && self.grid.focus != i as i32 {
            self.grid.focus = i as i32;
            self.sync_grid(false);
        }
    }

    pub fn grid_card_clicked(&mut self, i: usize) {
        if self.grid.custom == Some(crate::screens::livetv::CustomGrid::Studios) {
            return self.studio_card_clicked(i);
        }
        if let Some(m) = self.grid.items.get(i).cloned() {
            self.open_item(&m);
        }
    }

    /// The play button on a card: plays it (resuming) without opening its page.
    pub fn grid_card_play(&mut self, i: usize) {
        if let Some(m) = self.grid.items.get(i).cloned()
            && m.is_playable()
        {
            self.play_media(&m, true, Vec::new());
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
        let kind = self.grid.search_type.clone();
        self.spawn_for_screen(
            async move {
                let r = match kind.as_str() {
                    "Person" => client.search_people(&term, 60).await,
                    "" => client.search(&term, 60).await,
                    k => client.search_types(&term, &[k], 60).await,
                };
                (term.clone(), r)
            },
            |app, (term, r)| {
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
            },
        );
    }
}
