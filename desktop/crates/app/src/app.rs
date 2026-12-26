//! The controller: owns all app state on the UI thread, turns navigation into focus changes,
//! starts async work on the tokio runtime and applies the results back on the UI thread.

use crate::data::Media;
use crate::images::{ImageCache, ImageKey};
use crate::nav::Nav;
use crate::settings::Settings;
use crate::{ButtonVm, CardVm, MainWindow, Screen, Tabs};
use jellyfin_client::{DeviceInfo, ImageType, JellyfinClient};
use player::Player;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub use crate::screens::grid::GridData;
pub use crate::screens::home::HomeData;
pub use crate::screens::item::ItemData;
pub use crate::screens::login::LoginData;
pub use crate::screens::playback::PlaybackData;

/// When the process started, for the LUMINANCE_DEBUG timing log.
pub static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// With LUMINANCE_DEBUG set, prints `what` with the time since start.
pub fn timing(what: &str) {
    if std::env::var_os("LUMINANCE_DEBUG").is_some() {
        let t = STARTED.get().map(|s| s.elapsed().as_millis()).unwrap_or(0);
        eprintln!("[{t:>5} ms] {what}");
    }
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Runs `f` with the app, on the UI thread. If the app is already borrowed (a callback fired
/// while the app was updating the UI), `f` runs right after instead of panicking.
pub fn with_app(f: impl FnOnce(&mut App) + 'static) {
    let app = APP.with(|a| a.borrow().clone());
    let Some(app) = app else { return };
    match app.try_borrow_mut() {
        Ok(mut a) => f(&mut a),
        Err(_) => slint::Timer::single_shot(Duration::ZERO, move || with_app(f)),
    }
}

/// One entry of the tab bar.
#[derive(Clone, Debug, PartialEq)]
pub enum Tab {
    Home,
    Library { id: String, name: String, collection_type: String },
    Collections,
    Favourites,
    Playlists,
    LiveTv,
    Search,
    Settings,
}

impl Tab {
    pub fn label(&self) -> String {
        match self {
            Tab::Home => "Home".into(),
            Tab::Library { name, .. } => name.clone(),
            Tab::Collections => "Collections".into(),
            Tab::Favourites => "Favourites".into(),
            Tab::Playlists => "Playlists".into(),
            Tab::LiveTv => "Live TV".into(),
            Tab::Search => "Search".into(),
            Tab::Settings => "Settings".into(),
        }
    }
}

pub struct App {
    pub ui: Weak<MainWindow>,
    pub rt: tokio::runtime::Handle,
    pub player: Rc<Player>,
    /// Audio outputs, read when the Audio settings page opens.
    pub audio_devices: Vec<player::AudioDevice>,
    /// What the connected outputs report they can play, read with `audio_devices`.
    pub audio_caps: Vec<crate::audio_caps::OutputCaps>,
    /// Ambient light: the link status last shown in Settings, the last Test result, and the
    /// address being typed.
    pub ambient_shown: crate::ambient::Status,
    pub ambient_test: Option<Result<(), String>>,
    pub ambient_address: String,
    /// Ambient light from a tiny copy of the film (Android TV; see `ambient_feed`).
    pub ambient_feed: Option<crate::ambient_feed::Feed>,
    /// The output the sound goes to now (for lip sync per output).
    pub audio_output: Option<crate::screens::lipsync::AudioOutput>,
    /// While the phone holds "hear the original": the sound to go back to.
    pub sound_bypass: Option<player::AudioPreset>,
    /// When the output in use was last looked up while playing (headphones plugged in).
    pub output_checked: std::time::Instant,
    /// The speaker test's own audio player, while its page is open.
    pub speaker_test: Option<player::SpeakerTest>,
    pub speaker_last_playing: Option<&'static str>,
    /// The display mode changed for the video playing (refresh-rate matching), to undo.
    pub refresh_switched: Option<crate::display::Switched>,
    /// Episodes played one after another with no button pressed (for "still watching?").
    pub autoplay_streak: u32,
    /// Set while the next item of a queue starts: the series of the one before it, if any.
    pub queued_after: Option<Option<String>>,
    /// Item pages to go back to (an episode opened from its show's page).
    pub item_stack: Vec<crate::screens::item::ItemReturn>,
    pub sub_search: crate::screens::player_more::SubSearch,
    /// The user's libraries, as last fetched.
    pub libraries: Vec<Media>,
    /// The signed-in user, as the server last described them (Settings → Account).
    pub me: Option<jellyfin_client::UserInfo>,
    /// Name and passwords being typed on the Account page.
    pub profile: crate::screens::profile::ProfileEdit,
    /// Quick Connect code being typed for approval.
    pub quick_code: String,
    /// Theme music on item pages.
    pub theme_player: Option<player::ThemePlayer>,
    /// The shared picker panel, when open.
    pub picker: Option<crate::picker::Picker>,
    /// Items waiting for a new playlist's name.
    pub pending_playlist_items: Vec<String>,
    pub new_playlist_name: String,
    /// The server has collections (for the Collections tab).
    pub has_collections: bool,
    /// The server has Live TV (for the tab).
    pub has_live_tv: bool,
    /// SyncPlay group, while in one.
    pub syncplay: Option<crate::syncplay::SyncState>,
    /// Focus before the pointer moved onto the tabs: (screen focus, tab focus).
    pub tab_hover_restore: Option<(i32, usize)>,
    /// Subtitles are lifted above the player controls.
    pub subs_raised: bool,
    /// Playback info shows over the video, and when it was last refreshed.
    pub info_overlay: bool,
    pub info_updated: Option<Instant>,
    /// The screensaver, while it shows.
    pub screensaver: Option<crate::screens::screensaver::Screensaver>,
    /// Seek preview thumbnails for the item playing.
    pub trick: crate::screens::trickplay::TrickState,
    pub video_ready: Rc<Cell<bool>>,
    pub settings: Settings,
    /// Time saved by skipping, startup timings.
    pub stats: crate::stats::Stats,
    /// Looking for, installing or having installed a new version.
    pub update: crate::update::UpdateState,
    pub device: DeviceInfo,
    pub client: Option<JellyfinClient>,
    pub images: ImageCache,

    pub screen: Screen,
    /// Screens to return to with Back.
    pub history: Vec<Screen>,
    /// Grids under the one showing (a library under its Studios page under one studio's
    /// films), one for each `Screen::Grid` in `history` below the live grid's.
    pub grid_stack: Vec<GridData>,
    /// Set while a tab opens: its grid starts the history over rather than stacking.
    pub opening_tab: bool,
    /// Jellyfin's studio logo list, once fetched.
    pub studio_art: Option<std::sync::Arc<jellyfin_client::StudioArt>>,
    /// Each library's episodes for theme matching, fetched once per session (by library id).
    pub episode_index: std::collections::HashMap<String, std::sync::Arc<Vec<crate::screens::themes::Episode>>>,
    /// "Search episode stories": the words being typed, and for which library.
    pub theme_words: String,
    pub pending_theme_library: Option<Option<String>>,
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub tab_focus: usize,

    pub home: HomeData,
    pub grid: GridData,
    pub item: ItemData,
    pub login: LoginData,
    pub playback: Option<PlaybackData>,
    pub settings_ui: crate::screens::settings::SettingsData,
    pub osk: crate::osk::OskData,
    pub mpris: Option<tokio::sync::mpsc::UnboundedSender<crate::mpris::MprisUpdate>>,
    /// Last (playing, whole seconds) sent to MPRIS, to send only changes.
    pub mpris_last: Option<(bool, i64)>,
    /// The Jellyfin session socket task (cast target for other apps).
    pub session_task: Option<tokio::task::AbortHandle>,

    pub remote: Option<remote_server::RemoteHandle>,
    pub remote_shared: crate::remote::SharedClient,
    pub remote_status: String,
    pub gamepad: Option<String>,
    pub last_activity: Instant,
    /// Whether the mouse pointer is hidden (while video plays without the controls).
    cursor_hidden: bool,
    notice_until: Option<Instant>,
    /// `start_grid` stacked the grid on screen: `show` keeps it in the history.
    pub grid_stacked: bool,
    /// Bumped on every screen change so late async results for an old screen are dropped.
    pub generation: u64,
}

impl App {
    pub fn install(app: App) -> Rc<RefCell<App>> {
        let rc = Rc::new(RefCell::new(app));
        APP.with(|a| *a.borrow_mut() = Some(rc.clone()));
        rc
    }

    pub fn new(
        ui: &MainWindow,
        rt: tokio::runtime::Handle,
        player: Rc<Player>,
        video_ready: Rc<Cell<bool>>,
        settings: Settings,
    ) -> App {
        let device = DeviceInfo {
            client: "Luminance".into(),
            device: hostname_or("Desktop"),
            device_id: settings.device_id.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
        };
        App {
            ui: ui.as_weak(),
            rt,
            player,
            audio_devices: Vec::new(),
            audio_caps: Vec::new(),
            ambient_shown: Default::default(),
            ambient_test: None,
            ambient_address: String::new(),
            ambient_feed: None,
            audio_output: None,
            sound_bypass: None,
            output_checked: std::time::Instant::now(),
            speaker_test: None,
            speaker_last_playing: None,
            refresh_switched: None,
            autoplay_streak: 0,
            queued_after: None,
            item_stack: Vec::new(),
            sub_search: Default::default(),
            libraries: Vec::new(),
            quick_code: String::new(),
            me: None,
            profile: Default::default(),
            theme_player: None,
            picker: None,
            pending_playlist_items: Vec::new(),
            new_playlist_name: String::new(),
            has_collections: false,
            has_live_tv: false,
            syncplay: None,
            tab_hover_restore: None,
            subs_raised: false,
            trick: Default::default(),
            info_overlay: false,
            screensaver: None,
            info_updated: None,
            video_ready,
            settings,
            stats: crate::stats::Stats::load(),
            update: Default::default(),
            device,
            client: None,
            images: ImageCache::new(160),
            screen: Screen::Login,
            history: Vec::new(),
            grid_stack: Vec::new(),
            opening_tab: false,
            studio_art: None,
            episode_index: Default::default(),
            theme_words: String::new(),
            pending_theme_library: None,
            tabs: vec![Tab::Home, Tab::Search, Tab::Settings],
            active_tab: 0,
            tab_focus: 0,
            home: HomeData::default(),
            grid: GridData::default(),
            item: ItemData::default(),
            login: LoginData::default(),
            playback: None,
            settings_ui: Default::default(),
            osk: Default::default(),
            mpris: None,
            mpris_last: None,
            session_task: None,
            remote: None,
            remote_shared: Default::default(),
            remote_status: "Off".into(),
            gamepad: None,
            last_activity: Instant::now(),
            cursor_hidden: false,
            notice_until: None,
            generation: 0,
            grid_stacked: false,
        }
    }

    pub fn ui(&self) -> Option<MainWindow> {
        self.ui.upgrade()
    }

    // ---------------------------------------------------------------- async plumbing

    /// Runs `fut` on the runtime, then `then` with its output on the UI thread.
    pub fn spawn<T: Send + 'static>(
        &self,
        fut: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.rt.spawn(async move {
            let v = fut.await;
            let _ = slint::invoke_from_event_loop(move || with_app(move |app| then(app, v)));
        });
    }

    /// Like [`App::spawn`], but drops the result if the screen changed in the meantime.
    pub fn spawn_for_screen<T: Send + 'static>(
        &self,
        fut: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let generation = self.generation;
        self.spawn(fut, move |app, v| {
            if app.generation == generation {
                then(app, v);
            }
        });
    }

    // ---------------------------------------------------------------- images

    /// The image for `key` if decoded, otherwise starts loading it and returns None.
    /// When it arrives, every model showing it is patched (see `image_arrived`).
    pub fn image(&mut self, key: &ImageKey) -> Option<Image> {
        if let Some(img) = self.images.get(key) {
            return Some(img);
        }
        if self.images.should_load(key)
            && let Some(client) = self.client.clone()
        {
            let k = key.clone();
            self.rt.spawn(async move {
                let bytes = match k.item_id.strip_prefix(crate::screens::studios::WEB_IMAGE) {
                    Some(url) => client.web_image_bytes(url).await.ok(),
                    None => client.image_bytes(&k.item_id, k.kind, k.tag.as_deref(), k.width).await.ok(),
                };
                let buffer = match bytes {
                    Some(b) => tokio::task::spawn_blocking(move || crate::images::decode(&b)).await.ok().flatten(),
                    None => None,
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(move |app| {
                        if let Some(img) = app.images.insert(k.clone(), buffer) {
                            app.image_arrived(&k, img);
                        }
                    })
                });
            });
        }
        None
    }

    fn image_arrived(&mut self, key: &ImageKey, img: Image) {
        crate::startup::step("first-image");
        self.home_image_arrived(key, &img);
        self.grid_image_arrived(key, &img);
        self.item_image_arrived(key, &img);
        self.screensaver_image_arrived(key, &img);
    }

    /// Card for an item. Wide cards use a landscape thumb; posters use the primary image.
    pub fn card(&mut self, m: &Media, wide: bool) -> (CardVm, Option<ImageKey>) {
        self.card_with(m, wide, true)
    }

    /// Like [`App::card`]; with `load` false the picture is used only if it's already
    /// decoded, and nothing is downloaded (cards off screen).
    pub fn card_with(&mut self, m: &Media, wide: bool, load: bool) -> (CardVm, Option<ImageKey>) {
        let key = if wide { m.thumb_key(560) } else { m.poster_key(360) };
        let image = key.as_ref().and_then(|k| if load { self.image(k) } else { self.images.get(k) });
        let subtitle = if wide { m.wide_subtitle() } else { m.poster_subtitle() };
        (
            CardVm {
                id: m.id.clone().into(),
                title: if wide { m.wide_title() } else { m.name.clone() }.into(),
                subtitle: subtitle.into(),
                has_image: image.is_some(),
                image: image.unwrap_or_default(),
                progress: m.progress,
                played: m.played && !m.is_folder,
                badge: m.unplayed.filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default().into(),
                playable: m.is_playable(),
            },
            key,
        )
    }

    /// Sets the image on matching cards of a model.
    pub fn patch_cards(model: &VecModel<CardVm>, keys: &[Option<ImageKey>], key: &ImageKey, img: &Image) {
        for (i, k) in keys.iter().enumerate() {
            if k.as_ref() == Some(key)
                && let Some(mut c) = model.row_data(i)
            {
                c.image = img.clone();
                c.has_image = true;
                model.set_row_data(i, c);
            }
        }
    }

    // ---------------------------------------------------------------- screens

    pub fn show(&mut self, screen: Screen, remember: bool) {
        if self.osk.target.is_some() {
            self.osk_close();
        }
        if self.screen == Screen::Settings && screen != Screen::Settings {
            self.settings_left();
        }
        if screen != Screen::Item {
            self.stop_theme_music();
            self.close_item_info();
        }
        // A grid opened from a grid stacks on it (see `start_grid`).
        let grid_on_grid = std::mem::take(&mut self.grid_stacked) && screen == Screen::Grid && self.screen == Screen::Grid;
        if remember && (self.screen != screen || grid_on_grid) && self.screen != Screen::Login {
            self.history.push(self.screen);
            if self.history.len() > 30 {
                self.history.remove(0);
            }
        }
        self.screensaver_dismiss();
        self.screen = screen;
        self.generation += 1;
        if let Some(ui) = self.ui() {
            ui.set_screen(screen);
            ui.invoke_focus_root();
        }
        self.push_remote_state();
    }

    /// "Close Luminance?" with Close first.
    fn confirm_close(&mut self) {
        let choice = |label: &str| crate::ChoiceVm { label: label.into(), ..Default::default() };
        self.open_picker(
            crate::picker::Purpose::CloseApp,
            "Close Luminance?",
            "",
            vec![choice("Close Luminance"), choice("Stay")],
        );
    }

    pub fn back(&mut self) {
        if self.screen == Screen::Item && self.item_back() {
            return;
        }
        // Leaving a grid: the one under it comes back.
        if self.screen == Screen::Grid
            && !self.history.is_empty()
            && let Some(prev) = self.grid_stack.pop()
        {
            self.restore_grid(prev);
        }
        match self.history.pop() {
            Some(prev) => {
                self.screen = prev;
                self.generation += 1;
                if let Some(ui) = self.ui() {
                    ui.set_screen(prev);
                    ui.invoke_focus_root();
                }
                // Refresh what may have changed (watched state, resume points).
                match prev {
                    Screen::Home => self.load_home(),
                    Screen::Item => self.reload_item(),
                    _ => {}
                }
                self.push_remote_state();
            }
            None if self.screen != Screen::Home && self.client.is_some() => self.open_tab(0),
            // Android TV: Back with nowhere left to go asks before closing, as TV apps do.
            None if cfg!(target_os = "android") => self.confirm_close(),
            None => {}
        }
    }

    pub fn set_tabs(&mut self, libraries: Vec<Media>) {
        self.libraries = libraries.clone();
        let mut tabs = vec![Tab::Home];
        for l in libraries {
            // Video libraries only; music belongs to the sister music app.
            if crate::screens::home::is_video_library(&l.collection_type) && !self.settings.home.hidden_libraries.contains(&l.id) {
                tabs.push(Tab::Library { id: l.id.clone(), name: l.name.clone(), collection_type: l.collection_type.clone() });
            }
        }
        let has_collection_library = self.libraries.iter().any(|l| l.collection_type == "boxsets");
        if self.has_collections && !has_collection_library {
            tabs.push(Tab::Collections);
        }
        tabs.push(Tab::Favourites);
        tabs.push(Tab::Playlists);
        if self.has_live_tv {
            tabs.push(Tab::LiveTv);
        }
        tabs.push(Tab::Search);
        tabs.push(Tab::Settings);
        self.tabs = tabs;
        self.sync_tabs();
    }

    pub fn sync_tabs(&self) {
        if let Some(ui) = self.ui() {
            let t = ui.global::<Tabs>();
            let labels: Vec<SharedString> = self.tabs.iter().map(|t| t.label().into()).collect();
            sync_list(t.get_tabs(), labels, |m| t.set_tabs(m));
            t.set_active(self.active_tab as i32);
            t.set_focus(self.tab_focus as i32);
        }
    }

    pub fn open_tab(&mut self, i: usize) {
        let Some(tab) = self.tabs.get(i).cloned() else { return };
        self.active_tab = i;
        self.tab_focus = i;
        self.history.clear();
        self.grid_stack.clear();
        self.opening_tab = true;
        self.sync_tabs();
        match tab {
            Tab::Home => {
                self.show(Screen::Home, false);
                self.home.focus_row = self.home.focus_row.max(0);
                self.load_home();
            }
            Tab::Library { id, name, collection_type } => self.open_library(&id, &name, &collection_type),
            Tab::Search => self.open_search(),
            Tab::Collections => self.open_collections(),
            Tab::Favourites => self.open_favourites(),
            Tab::Playlists => self.open_playlists(),
            Tab::LiveTv => self.open_live_tv(),
            Tab::Settings => {
                self.show(Screen::Settings, false);
                self.settings_ui = Default::default();
                self.refresh_settings();
            }
        }
        self.opening_tab = false;
    }

    /// Tab bar navigation shared by the screens that show it. Returns true if handled.
    pub fn tab_nav(&mut self, nav: Nav) -> bool {
        match nav {
            Nav::Left => {
                self.tab_focus = self.tab_focus.saturating_sub(1);
                self.sync_tabs();
            }
            Nav::Right => {
                self.tab_focus = (self.tab_focus + 1).min(self.tabs.len().saturating_sub(1));
                self.sync_tabs();
            }
            Nav::Select => self.open_tab(self.tab_focus),
            _ => return false,
        }
        true
    }

    // ---------------------------------------------------------------- input

    pub fn nav(&mut self, nav: Nav) {
        // The press that ends the screensaver does nothing else.
        if self.screensaver_dismiss() {
            return;
        }
        self.last_activity = Instant::now();
        self.autoplay_streak = 0;
        // Keys took over: keep focus where it is when the pointer leaves the tabs.
        self.tab_hover_restore = None;
        match nav {
            Nav::Fullscreen => return self.toggle_fullscreen(),
            Nav::Info => {
                if self.screen == Screen::Player && self.playback.is_some() {
                    self.toggle_playback_info();
                }
                return;
            }
            Nav::Home if self.client.is_some() && self.screen != Screen::Player => return self.open_tab(0),
            Nav::Search if self.client.is_some() && self.screen != Screen::Player => {
                if let Some(i) = self.tabs.iter().position(|t| *t == Tab::Search) {
                    self.open_tab(i);
                }
                return;
            }
            Nav::Settings if self.client.is_some() => {
                if let Some(i) = self.tabs.iter().position(|t| *t == Tab::Settings) {
                    self.open_tab(i);
                }
                return;
            }
            Nav::PrevTab | Nav::NextTab if !matches!(self.screen, Screen::Player | Screen::Login) => {
                let n = self.tabs.len();
                let i = if nav == Nav::PrevTab { (self.active_tab + n - 1) % n } else { (self.active_tab + 1) % n };
                return self.open_tab(i);
            }
            _ => {}
        }
        if self.osk.target.is_none() && self.picker_nav(nav) {
            return;
        }
        if self.osk_nav(nav) {
            return;
        }
        match self.screen {
            Screen::Login => self.login_nav(nav),
            Screen::Home => self.home_nav(nav),
            Screen::Grid => self.grid_nav(nav),
            Screen::Item => self.item_nav(nav),
            Screen::Player => self.player_nav(nav),
            Screen::Settings => self.settings_nav(nav),
        }
    }

    /// Text typed on the phone remote goes into whichever text field is in use; `submit`
    /// accepts it, like Enter or the keyboard's Done.
    pub fn remote_text(&mut self, text: &str, submit: bool) {
        if self.osk.target.is_some() {
            self.osk_set_text(text.to_string());
            if submit {
                self.osk_done();
            }
            return;
        }
        match self.screen {
            Screen::Grid if self.grid.search => {
                self.search_text(text.to_string());
                if submit && !self.grid.items.is_empty() {
                    self.grid_nav(Nav::Down);
                }
            }
            Screen::Login => {
                self.login_text(text);
                if submit && self.login.stage == 0 {
                    self.login_field_accepted(0);
                }
            }
            _ => {}
        }
        self.push_remote_state();
    }

    /// The text field in use, for the phone to offer its keyboard.
    pub fn remote_text_field(&self) -> Option<remote_server::TextField> {
        if let Some((label, text, secret)) = self.osk_field() {
            return Some(remote_server::TextField { label: label.into(), text, secret });
        }
        match self.screen {
            Screen::Grid if self.grid.search => {
                Some(remote_server::TextField { label: "Search".into(), text: self.grid.search_text.clone(), secret: false })
            }
            Screen::Login if self.login.stage == 0 => {
                let text = self.ui().map(|ui| ui.global::<crate::LoginState>().get_address().to_string()).unwrap_or_default();
                Some(remote_server::TextField { label: "Server address".into(), text, secret: false })
            }
            _ => None,
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        if let Some(ui) = self.ui() {
            let full = !ui.window().is_fullscreen();
            ui.window().set_fullscreen(full);
            ui.set_is_fullscreen(full);
        }
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.notify_for(text, 4);
    }

    /// A notice that stays up for `seconds`.
    pub fn notify_for(&mut self, text: impl Into<String>, seconds: u64) {
        let text: String = text.into();
        if let Some(ui) = self.ui() {
            ui.set_notice(text.into());
        }
        self.notice_until = Some(Instant::now() + Duration::from_secs(seconds));
    }

    /// Called every 250 ms on the UI thread.
    pub fn tick(&mut self) {
        if let Some(t) = self.notice_until
            && Instant::now() >= t
        {
            self.notice_until = None;
            if let Some(ui) = self.ui() {
                ui.set_notice(SharedString::new());
            }
        }
        if let Some(run) = crate::startup::finished_run() {
            self.stats.add_startup(run);
            self.stats.save();
        }
        // Not while starting up: that time belongs to showing Home.
        if STARTED.get().is_some_and(|s| s.elapsed() > Duration::from_secs(20)) {
            self.update_tick();
        }
        self.player_tick();
        self.screensaver_tick();
        self.ambient_tick();
        self.speaker_test_tick();
        self.syncplay_tick();
        self.search_tick();
        self.login_tick();
        self.sync_cursor();
    }

    /// Hides the mouse pointer while video plays with the controls hidden. Slint's own
    /// `mouse-cursor` only takes effect when the mouse moves, so a still pointer would stay.
    pub(crate) fn sync_cursor(&mut self) {
        let hide = self.screen == Screen::Player && self.playback.as_ref().is_some_and(|pb| !pb.overlay);
        if hide == self.cursor_hidden {
            return;
        }
        // No pointer on a TV.
        #[cfg(not(target_os = "android"))]
        {
            let Some(ui) = self.ui() else { return };
            use slint::winit_030::WinitWindowAccessor;
            ui.window().with_winit_window(|w| w.set_cursor_visible(!hide));
        }
        self.cursor_hidden = hide;
    }

    /// Whether Luminance's window has the keyboard focus (gamepad input is ignored otherwise).
    /// Unknown (no window yet) counts as focused.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn window_focused(&self) -> bool {
        use slint::winit_030::WinitWindowAccessor;
        let Some(ui) = self.ui() else { return true };
        ui.window().with_winit_window(|w| w.has_focus()).unwrap_or(true)
    }

    pub fn save_settings(&self) {
        if let Ok(mut p) = crate::screens::home::HOME_PREFS.lock() {
            *p = Some(self.settings.home.clone());
        }
        if let Err(e) = self.settings.save() {
            eprintln!("settings: {e:#}");
        }
    }

    pub fn buttons(list: &[(&str, &str, &str)]) -> Vec<ButtonVm> {
        list.iter()
            .map(|(id, label, icon)| ButtonVm { id: (*id).into(), label: (*label).into(), icon: (*icon).into() })
            .collect()
    }
}

/// Puts `new` into a list property, changing only the rows that differ.
///
/// Setting a fresh model makes Slint rebuild every element of the list, and a rebuilt button
/// under the pointer loses its hover and press: a click that moved focus on the way in would
/// never arrive. Hover handlers re-sync their lists, so every list goes through here.
pub fn sync_list<T: Clone + PartialEq + 'static>(current: ModelRc<T>, new: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    let Some(vm) = current.as_any().downcast_ref::<VecModel<T>>() else {
        set(ModelRc::new(VecModel::from(new)));
        return;
    };
    let len = new.len();
    for (i, row) in new.into_iter().enumerate() {
        if i < vm.row_count() {
            if vm.row_data(i).as_ref() != Some(&row) {
                vm.set_row_data(i, row);
            }
        } else {
            vm.push(row);
        }
    }
    while vm.row_count() > len {
        vm.remove(vm.row_count() - 1);
    }
}

pub fn hostname_or(fallback: &str) -> String {
    #[cfg(target_os = "android")]
    if let Some(name) = crate::android::device_name() {
        return name;
    }
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// "1:02:03" or "2:03".
pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// "1 h 42 min" / "22 min".
pub fn format_runtime(seconds: f64) -> String {
    let min = (seconds / 60.0).round() as u64;
    if min >= 60 { format!("{} h {} min", min / 60, min % 60) } else { format!("{min} min") }
}

/// Image key helper used by `Media`.
pub fn key(item_id: &str, kind: ImageType, tag: Option<&str>, width: u32) -> ImageKey {
    ImageKey { item_id: item_id.to_string(), kind, tag: tag.map(str::to_string), width }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_times() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(661.0), "11:01");
        assert_eq!(format_time(3723.0), "1:02:03");
        assert_eq!(format_runtime(1320.0), "22 min");
        assert_eq!(format_runtime(6120.0), "1 h 42 min");
    }
}
