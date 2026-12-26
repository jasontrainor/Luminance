//! Settings: a list of sections (Display, Video, Audio, …), each a page of rows.
//!
//! Rows are described by `Row` (label, value, hint, kind) and changed through `set_choice` /
//! `set_toggle`, so a new setting is one entry in its page's rows and one arm in each of those.
//! Choices with more than three options open a picker panel; Left/Right step through them.

use crate::app::{App, sync_list};
use crate::nav::Nav;
use crate::settings::StartMode;
use crate::{ChoiceVm, SettingVm, SettingsState};
use player::AudioPreset;
use slint::ComponentHandle;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Top,
    Display,
    Video,
    Ambient,
    Audio,
    SpeakerTest,
    Subtitles,
    Playback,
    Home,
    Remote,
    Account,
    About,
    Startup,
}

impl Page {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Page::Top => "Settings",
            Page::Display => "Display",
            Page::Video => "Video",
            Page::Ambient => "Ambient light",
            Page::Audio => "Audio",
            Page::SpeakerTest => "Speaker test",
            Page::Subtitles => "Languages & subtitles",
            Page::Playback => "Playback",
            Page::Home => "Home screen",
            Page::Remote => "Phone remote",
            Page::Account => "Account",
            Page::About => "About",
            Page::Startup => "Startup report",
        }
    }

    /// The page Back goes to.
    pub(crate) fn parent(self) -> Option<Page> {
        match self {
            Page::Top => None,
            Page::SpeakerTest => Some(Page::Audio),
            Page::Ambient => Some(Page::Video),
            Page::Startup => Some(Page::About),
            _ => Some(Page::Top),
        }
    }
}

/// What a row changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Open(Page),
    StartMode,
    TimeFormat,
    DefaultSound,
    RememberSound,
    RememberVolume,
    Remote,
    Device(String),
    SignOut,
    /// Rows of the other sections, handled by `set_toggle_key` / `set_choice_key` /
    /// `settings_action_key` next to the feature they belong to.
    Key(&'static str),
    KeyArg(&'static str, String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Opens a page.
    Link,
    Toggle(bool),
    /// (key, label) options and the current key.
    Choice(Vec<(String, String)>, String),
    /// Does something when selected.
    Action,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: Id,
    pub label: String,
    pub hint: String,
    pub section: &'static str,
    pub kind: Kind,
    /// Value text for actions (Choice and Toggle show theirs).
    pub value: String,
}

impl Row {
    pub fn link(page: Page, hint: &str) -> Self {
        Row { id: Id::Open(page), label: page.title().into(), hint: hint.into(), section: "", kind: Kind::Link, value: String::new() }
    }
    pub fn toggle(id: Id, label: &str, on: bool, hint: impl Into<String>) -> Self {
        Row { id, label: label.into(), hint: hint.into(), section: "", kind: Kind::Toggle(on), value: String::new() }
    }
    pub fn choice(id: Id, label: &str, options: &[(&str, &str)], current: &str, hint: impl Into<String>) -> Self {
        let opts = options.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect();
        Row { id, label: label.into(), hint: hint.into(), section: "", kind: Kind::Choice(opts, current.into()), value: String::new() }
    }
    pub fn choice_owned(id: Id, label: &str, options: Vec<(String, String)>, current: &str, hint: impl Into<String>) -> Self {
        Row { id, label: label.into(), hint: hint.into(), section: "", kind: Kind::Choice(options, current.into()), value: String::new() }
    }
    pub fn action(id: Id, label: impl Into<String>, value: impl Into<String>, hint: impl Into<String>) -> Self {
        Row { id, label: label.into(), hint: hint.into(), section: "", kind: Kind::Action, value: value.into() }
    }
    pub fn in_section(mut self, section: &'static str) -> Self {
        self.section = section;
        self
    }

    fn value_text(&self) -> String {
        match &self.kind {
            Kind::Link => self.value.clone(),
            Kind::Toggle(on) => if *on { "On" } else { "Off" }.into(),
            Kind::Choice(opts, cur) => opts.iter().find(|(k, _)| k == cur).map(|(_, l)| l.clone()).unwrap_or_else(|| cur.clone()),
            Kind::Action => self.value.clone(),
        }
    }
}

/// Open picker: the row it changes and the focused option.
#[derive(Clone, Debug, Default)]
pub struct Picker {
    pub row: usize,
    pub focus: i32,
}

/// `SettingsData::focus` when no row is highlighted (the pointer left the rows).
pub const NO_FOCUS: i32 = -100;

#[derive(Default)]
pub struct SettingsData {
    pub page: Page,
    /// Focused row; -1 is the tab bar.
    pub focus: i32,
    /// Focus to return to on each page when going back.
    pub return_focus: Vec<(Page, i32)>,
    pub picker: Option<Picker>,
    /// Focus from before the pointer moved onto the rows, put back when it leaves them.
    pub hover_restore: Option<i32>,
    /// Keys, the gamepad or the phone moved focus here: leaving a row with the pointer puts
    /// the highlight back where they left it. Mouse only: nothing stays highlighted.
    pub keys_used: bool,
}

impl App {
    pub fn settings_rows(&self) -> Vec<Row> {
        self.page_rows(self.settings_ui.page)
    }

    pub(crate) fn page_rows(&self, page: Page) -> Vec<Row> {
        match page {
            Page::Top => vec![
                Row::link(Page::Display, "Start mode, clock"),
                Row::link(Page::Video, "Hardware decoding, picture quality, refresh rate"),
                Row::link(Page::Audio, "Output device, speakers, passthrough, speaker test, sound presets"),
                Row::link(Page::Subtitles, "Preferred languages, when subtitles show, how they look"),
                Row::link(Page::Playback, "Skip lengths, next episode, streaming quality"),
                Row::link(Page::Home, "Which rows and libraries show, and in what order"),
                Row::link(
                    Page::Remote,
                    &if self.settings.remote_enabled { self.remote_status.clone() } else { "Off".to_string() },
                ),
                Row::link(Page::Account, &self.account_summary()),
                Row::link(Page::About, &format!("Version {} · startup report", env!("CARGO_PKG_VERSION"))),
            ],
            Page::Display => vec![
                Row::choice(
                    Id::StartMode,
                    "Start in",
                    &[("windowed", "Window"), ("fullscreen", "Full screen")],
                    match self.settings.start_mode {
                        StartMode::Windowed => "windowed",
                        StartMode::Fullscreen => "fullscreen",
                    },
                    "How the app opens. F11 or double-click switches for now only.",
                ),
                Row::toggle(
                    Id::Key("theme-music"),
                    "Theme music",
                    self.settings.theme_music,
                    "Plays a show's or film's theme quietly on its page, when the server has one",
                ),
                Row::choice(
                    Id::Key("screensaver"),
                    "Screensaver",
                    &[("0", "Off"), ("5", "After 5 minutes"), ("10", "After 10 minutes"), ("20", "After 20 minutes"), ("30", "After 30 minutes")],
                    &self.settings.screensaver_minutes.to_string(),
                    "Your films' and shows' pictures with the time, when nothing has been pressed for a while. Never while playing.",
                ),
                Row::choice(
                    Id::TimeFormat,
                    "Clock",
                    &[("system", "System"), ("24h", "24-hour"), ("12h", "12-hour")],
                    &self.settings.time_format,
                    "For \"Ends at\" in the player.",
                ),
            ],
            Page::Audio => {
                let mut rows = self.audio_rows();
                rows.extend([
                    Row::choice_owned(
                        Id::DefaultSound,
                        "Default sound",
                        AudioPreset::BUILT_IN
                            .iter()
                            .map(|p| (p.key().to_string(), p.label().to_string()))
                            .chain([("custom".to_string(), "Custom".to_string())])
                            .collect(),
                        &self.settings.default_audio_preset,
                        crate::screens::playback::preset_description(
                            self.preset_from_key(&self.settings.default_audio_preset).unwrap_or_default(),
                        ),
                    )
                    .in_section("Sound presets"),
                    Row::toggle(
                        Id::RememberSound,
                        "Remember sound per show",
                        self.settings.remember_audio_preset,
                        format!("{} shows and movies remembered", self.settings.audio_presets.len()),
                    ),
                    Row::toggle(
                        Id::Key("level-shows"),
                        "Level each show",
                        self.settings.audio.level_shows,
                        format!(
                            "Learns how loud each show is and turns loud ones down from the next episode · {} learned",
                            self.settings.loudness.len()
                        ),
                    ),
                    Row::toggle(
                        Id::RememberVolume,
                        "Remember volume per show",
                        self.settings.remember_volume,
                        format!(
                            "{} shows and movies remembered · mouse wheel over the video changes it",
                            self.settings.volumes.len()
                        ),
                    ),
                ]);
                rows
            }
            Page::SpeakerTest => self.speaker_test_rows(),
            Page::Video => self.video_rows(),
            Page::Subtitles => self.subtitle_rows(),
            Page::Playback => self.playback_rows(),
            Page::Home => self.home_rows(),
            Page::Remote => {
                let mut rows = vec![Row::toggle(Id::Remote, "Phone remote", self.settings.remote_enabled, self.remote_status.clone())];
                let devices = self.remote.as_ref().map(|r| r.paired_devices()).unwrap_or_default();
                for (i, d) in devices.into_iter().enumerate() {
                    let row = Row::action(
                        Id::Device(d.device_id),
                        format!("📱 {}", d.device_name),
                        "Forget",
                        if i == 0 { "Paired phones. Select one to forget it." } else { "" },
                    );
                    rows.push(if i == 0 { row.in_section("Paired") } else { row });
                }
                rows
            }
            Page::Account => self.account_rows(),
            Page::About => self.about_rows(),
            Page::Startup => self.startup_rows(),
            Page::Ambient => self.ambient_rows(),
        }
    }

    fn account_summary(&self) -> String {
        match self.client.as_ref().and_then(|c| c.session()) {
            Some(s) => format!("{} on {}", s.user_name, s.server_name.unwrap_or(s.server_url)),
            None => "Not signed in".into(),
        }
    }

    pub fn refresh_settings(&self) {
        let Some(ui) = self.ui() else { return };
        let page = self.settings_ui.page;
        let items: Vec<SettingVm> = self
            .settings_rows()
            .into_iter()
            .map(|r| SettingVm {
                label: r.label.clone().into(),
                value: r.value_text().into(),
                hint: r.hint.clone().into(),
                section: r.section.into(),
                more: matches!(r.kind, Kind::Link),
                switch: match r.kind {
                    Kind::Toggle(on) => on as i32,
                    _ => -1,
                },
            })
            .collect();
        let s = ui.global::<SettingsState>();
        sync_list(s.get_items(), items, |m| s.set_items(m));
        s.set_focus_index(self.settings_ui.focus);
        s.set_title(page.title().into());
        s.set_sub_page(page != Page::Top);
        let pad = self.gamepad.clone().map(|n| format!("Controller: {n}")).unwrap_or_else(|| "No controller connected".into());
        s.set_footer(format!("Luminance {}  ·  {pad}", env!("CARGO_PKG_VERSION")).into());
        self.sync_speaker_test();
        self.sync_settings_picker();
        self.sync_tabs();
    }

    fn reveal_settings(&self) {
        if let Some(ui) = self.ui() {
            let s = ui.global::<SettingsState>();
            s.set_reveal(s.get_reveal() + 1);
        }
    }

    pub fn open_settings_page(&mut self, page: Page) {
        let from = self.settings_ui.page;
        let focus = self.settings_ui.focus;
        self.settings_ui.return_focus.retain(|(p, _)| *p != from);
        self.settings_ui.return_focus.push((from, focus));
        self.settings_ui.page = page;
        self.settings_ui.focus = 0;
        self.settings_ui.hover_restore = None;
        self.settings_ui.picker = None;
        self.settings_page_opened(page);
        self.refresh_settings();
        self.reveal_settings();
    }

    /// Back from a sub-page; false on the top page.
    fn settings_page_back(&mut self) -> bool {
        let Some(parent) = self.settings_ui.page.parent() else { return false };
        self.settings_page_closed(self.settings_ui.page);
        self.settings_ui.page = parent;
        self.settings_ui.hover_restore = None;
        self.settings_ui.focus =
            self.settings_ui.return_focus.iter().find(|(p, _)| *p == parent).map(|(_, f)| *f).unwrap_or(0);
        self.settings_ui.picker = None;
        self.refresh_settings();
        self.reveal_settings();
        true
    }

    /// Leaving the settings screen: close any page that holds resources (speaker test).
    pub fn settings_left(&mut self) {
        self.settings_page_closed(self.settings_ui.page);
        self.settings_ui = SettingsData::default();
    }

    pub fn settings_back_clicked(&mut self) {
        self.settings_page_back();
    }

    pub fn settings_nav(&mut self, nav: Nav) {
        if self.settings_ui.picker.is_some() {
            return self.settings_picker_nav(nav);
        }
        self.settings_ui.keys_used = true;
        self.settings_ui.hover_restore = None;
        // Nothing highlighted (the pointer left): the first press brings the highlight back.
        if self.settings_ui.focus == NO_FOCUS && nav != Nav::Back {
            self.settings_ui.focus = 0;
            self.refresh_settings();
            self.reveal_settings();
            return;
        }
        let n = self.settings_rows().len() as i32;
        if self.settings_ui.focus < 0 {
            match nav {
                Nav::Down => self.settings_ui.focus = 0,
                Nav::Back => {
                    if !self.settings_page_back() {
                        self.open_tab(0);
                    }
                    return;
                }
                _ => {
                    self.tab_nav(nav);
                }
            }
            self.refresh_settings();
            self.reveal_settings();
            return;
        }
        match nav {
            Nav::Up => {
                self.settings_ui.focus -= 1;
                if self.settings_ui.focus < 0 {
                    self.tab_focus = self.active_tab;
                }
            }
            Nav::Down => self.settings_ui.focus = (self.settings_ui.focus + 1).min(n - 1),
            Nav::Select => return self.settings_activate(self.settings_ui.focus),
            Nav::Right | Nav::Left => return self.settings_step(self.settings_ui.focus, nav == Nav::Right),
            Nav::Back => {
                if !self.settings_page_back() {
                    self.open_tab(0);
                }
                return;
            }
            _ => return,
        }
        self.refresh_settings();
        self.reveal_settings();
    }

    pub fn settings_hovered(&mut self, i: i32) {
        if self.settings_ui.focus != i && self.settings_ui.picker.is_none() {
            if self.settings_ui.hover_restore.is_none() {
                let before = if self.settings_ui.keys_used { self.settings_ui.focus } else { NO_FOCUS };
                self.settings_ui.hover_restore = Some(before);
            }
            self.settings_ui.focus = i;
            self.refresh_settings();
        }
    }

    /// The pointer left row `i`. Moving onto the next row is a hover there; leaving the rows
    /// altogether puts the highlight back (or clears it).
    pub fn settings_unhovered(&mut self, i: i32) {
        if self.settings_ui.focus != i || self.settings_ui.picker.is_some() {
            return;
        }
        if let Some(before) = self.settings_ui.hover_restore.take() {
            self.settings_ui.focus = before;
            self.refresh_settings();
        }
    }

    /// Select / click: open a page, flip a toggle, pick from a choice, or run an action.
    pub fn settings_activate(&mut self, i: i32) {
        self.settings_ui.focus = i;
        let Some(row) = self.settings_rows().get(i as usize).cloned() else { return };
        match &row.kind {
            Kind::Link => {
                if let Id::Open(p) = row.id {
                    self.open_settings_page(p);
                }
                return;
            }
            Kind::Toggle(on) => self.set_toggle(&row.id, !on),
            Kind::Choice(opts, cur) => {
                if opts.len() > 3 {
                    let focus = opts.iter().position(|(k, _)| k == cur).unwrap_or(0) as i32;
                    self.settings_ui.picker = Some(Picker { row: i as usize, focus });
                    self.refresh_settings();
                    self.reveal_settings_picker();
                    return;
                }
                let at = opts.iter().position(|(k, _)| k == cur).unwrap_or(0);
                let next = opts[(at + 1) % opts.len()].0.clone();
                self.set_choice(&row.id, &next);
            }
            Kind::Action => self.settings_action(&row.id),
        }
        self.settings_changed();
    }

    /// Left / Right: step a choice or flip a toggle.
    fn settings_step(&mut self, i: i32, forward: bool) {
        let Some(row) = self.settings_rows().get(i as usize).cloned() else { return };
        match &row.kind {
            Kind::Toggle(on) => self.set_toggle(&row.id, !on),
            Kind::Choice(opts, cur) => {
                let at = opts.iter().position(|(k, _)| k == cur).unwrap_or(0);
                let n = opts.len();
                let next = if forward { (at + 1) % n } else { (at + n - 1) % n };
                let key = opts[next].0.clone();
                self.set_choice(&row.id, &key);
            }
            Kind::Link if forward => return self.settings_activate(i),
            _ => return,
        }
        self.settings_changed();
    }

    /// After a change: save, apply to the player, redraw.
    fn settings_changed(&mut self) {
        if self.screen != crate::Screen::Settings {
            return;
        }
        self.save_settings();
        self.apply_player_settings();
        self.settings_ui.focus = self.settings_ui.focus.min(self.settings_rows().len() as i32 - 1);
        self.refresh_settings();
    }

    pub(crate) fn set_toggle(&mut self, id: &Id, on: bool) {
        match id {
            Id::RememberSound => self.settings.remember_audio_preset = on,
            Id::RememberVolume => self.settings.remember_volume = on,
            Id::Remote => {
                self.settings.remote_enabled = on;
                if on { self.start_remote() } else { self.stop_remote() }
            }
            Id::Key(k) => self.set_toggle_key(k, None, on),
            Id::KeyArg(k, a) => self.set_toggle_key(k, Some(a), on),
            _ => {}
        }
    }

    pub(crate) fn set_choice(&mut self, id: &Id, key: &str) {
        match id {
            Id::StartMode => {
                self.settings.start_mode = if key == "fullscreen" { StartMode::Fullscreen } else { StartMode::Windowed }
            }
            Id::TimeFormat => self.settings.time_format = key.into(),
            Id::DefaultSound => self.settings.default_audio_preset = key.into(),
            Id::Key(k) => self.set_choice_key(k, None, key),
            Id::KeyArg(k, a) => self.set_choice_key(k, Some(a), key),
            _ => {}
        }
    }

    pub(crate) fn settings_action(&mut self, id: &Id) {
        match id {
            Id::Device(d) => {
                if let Some(r) = &self.remote {
                    r.forget_device(d);
                }
            }
            Id::SignOut => self.sign_out(),
            Id::Key(k) => self.settings_action_key(k, None),
            Id::KeyArg(k, a) => self.settings_action_key(k, Some(a.clone())),
            _ => {}
        }
    }

    // ------------------------------------------------------------ picker

    fn sync_settings_picker(&self) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<SettingsState>();
        let rows = self.settings_rows();
        let Some((picker, row)) = self.settings_ui.picker.as_ref().and_then(|p| rows.get(p.row).map(|r| (p, r))) else {
            s.set_picker_open(false);
            return;
        };
        let Kind::Choice(opts, cur) = &row.kind else { return };
        let items: Vec<ChoiceVm> = opts
            .iter()
            .map(|(k, l)| ChoiceVm { label: l.clone().into(), selected: k == cur, ..Default::default() })
            .collect();
        s.set_picker_title(row.label.clone().into());
        sync_list(s.get_picker_items(), items, |m| s.set_picker_items(m));
        s.set_picker_focus(picker.focus);
        s.set_picker_open(true);
    }

    fn reveal_settings_picker(&self) {
        if let Some(ui) = self.ui() {
            let s = ui.global::<SettingsState>();
            s.set_picker_reveal(s.get_picker_reveal() + 1);
        }
    }

    fn settings_picker_nav(&mut self, nav: Nav) {
        let Some(p) = self.settings_ui.picker.clone() else { return };
        let n = match self.settings_rows().get(p.row).map(|r| r.kind.clone()) {
            Some(Kind::Choice(opts, _)) => opts.len() as i32,
            _ => 0,
        };
        match nav {
            Nav::Up => self.settings_ui.picker.as_mut().unwrap().focus = (p.focus - 1).max(0),
            Nav::Down => self.settings_ui.picker.as_mut().unwrap().focus = (p.focus + 1).min(n - 1),
            Nav::Select => return self.settings_picker_choose(p.focus),
            Nav::Back | Nav::Left | Nav::Menu => self.settings_ui.picker = None,
            _ => return,
        }
        self.refresh_settings();
        self.reveal_settings_picker();
    }

    pub fn settings_picker_choose(&mut self, i: i32) {
        let Some(p) = self.settings_ui.picker.take() else { return };
        let Some(row) = self.settings_rows().get(p.row).cloned() else { return };
        if let Kind::Choice(opts, _) = &row.kind
            && let Some((key, _)) = opts.get(i as usize)
        {
            let key = key.clone();
            self.set_choice(&row.id, &key);
            self.settings_changed();
        } else {
            self.refresh_settings();
        }
    }

    pub fn settings_picker_hovered(&mut self, i: i32) {
        if let Some(p) = self.settings_ui.picker.as_mut()
            && p.focus != i
        {
            p.focus = i;
            self.sync_settings_picker();
        }
    }

    pub fn settings_picker_dismissed(&mut self) {
        self.settings_ui.picker = None;
        self.refresh_settings();
    }
}
