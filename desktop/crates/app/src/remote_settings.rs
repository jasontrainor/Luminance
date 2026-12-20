//! The desktop's settings on the phone: every Settings page, row for row, and while something
//! plays, a `player` page with the player's own options (speed, timing, aspect, zoom,
//! chapters, version, quality, the Custom sound values).
//!
//! Rows go out with string ids. A change names the page and the id; the row is found again on
//! the page as it is now and changed through the same code the TV's Settings screen uses, so
//! the phone can only change what the TV itself offers.

use crate::app::App;
use crate::screens::player_more::MoreRow;
use crate::screens::playback::Panel;
use crate::screens::settings::{Id, Kind, Page, Row};
use remote_server::{ErrorCode, SettingChange, SettingKind, SettingOption, SettingRow, SettingsPage};

type Answer = Result<SettingsPage, (ErrorCode, String)>;

/// Settings pages the phone can open, by key. Account (signing out, switching user) stays on
/// the TV.
const PAGES: [(&str, Page); 11] = [
    ("top", Page::Top),
    ("display", Page::Display),
    ("video", Page::Video),
    ("audio", Page::Audio),
    ("speaker-test", Page::SpeakerTest),
    ("subtitles", Page::Subtitles),
    ("playback", Page::Playback),
    ("home", Page::Home),
    ("remote", Page::Remote),
    ("about", Page::About),
    ("startup", Page::Startup),
];

/// The player page's key.
const PLAYER: &str = "player";

fn page_key(page: Page) -> Option<&'static str> {
    PAGES.iter().find(|(_, p)| *p == page).map(|(k, _)| *k)
}

fn page_of(key: &str) -> Option<Page> {
    PAGES.iter().find(|(k, _)| *k == key).map(|(_, p)| *p)
}

/// The wire id of a Settings row.
fn row_id(id: &Id) -> String {
    match id {
        Id::Open(p) => format!("open:{}", page_key(*p).unwrap_or("account")),
        Id::StartMode => "start-mode".into(),
        Id::TimeFormat => "time-format".into(),
        Id::DefaultSound => "default-sound".into(),
        Id::RememberSound => "remember-sound".into(),
        Id::RememberVolume => "remember-volume".into(),
        Id::Remote => "remote".into(),
        Id::Device(d) => format!("device:{d}"),
        Id::SignOut => "sign-out".into(),
        Id::Key(k) => (*k).into(),
        Id::KeyArg(k, a) => format!("{k}:{a}"),
    }
}

/// Rows the phone doesn't get: ones that would cut it off (turning the phone remote off),
/// or lead to the Account page.
fn offered(row: &Row) -> bool {
    !matches!(row.id, Id::Remote | Id::SignOut | Id::Open(Page::Account))
}

fn wire_row(row: &Row) -> SettingRow {
    let mut out = SettingRow {
        id: row_id(&row.id),
        kind: SettingKind::Action,
        label: row.label.clone(),
        hint: row.hint.clone(),
        section: row.section.to_string(),
        value: row.value.clone(),
        on: None,
        options: Vec::new(),
        current: None,
        page: None,
    };
    match &row.kind {
        Kind::Link => {
            out.kind = SettingKind::Link;
            if let Id::Open(p) = row.id {
                out.page = page_key(p).map(str::to_string);
            }
        }
        Kind::Toggle(on) => {
            out.kind = SettingKind::Toggle;
            out.on = Some(*on);
        }
        Kind::Choice(opts, cur) => {
            out.kind = SettingKind::Choice;
            out.value = opts.iter().find(|(k, _)| k == cur).map(|(_, l)| l.clone()).unwrap_or_default();
            out.options = opts.iter().map(|(key, label)| SettingOption { key: key.clone(), label: label.clone() }).collect();
            out.current = Some(cur.clone());
        }
        Kind::Action => {}
    }
    out
}

fn stepper(id: &str, label: &str, value: String, hint: &str) -> SettingRow {
    SettingRow {
        id: id.into(),
        kind: SettingKind::Stepper,
        label: label.into(),
        hint: hint.into(),
        section: String::new(),
        value,
        on: None,
        options: Vec::new(),
        current: None,
        page: None,
    }
}

/// The value inside the TV panel's "‹ value ›".
fn bare(value: &str) -> String {
    value.trim().trim_start_matches('‹').trim_end_matches('›').trim().to_string()
}

/// The More panel's stepped rows, by wire id.
const STEPPED: [(&str, MoreRow); 5] = [
    ("speed", MoreRow::Speed),
    ("audio-sync", MoreRow::AudioSync),
    ("sub-sync", MoreRow::SubSync),
    ("aspect", MoreRow::Aspect),
    ("zoom", MoreRow::Zoom),
];

/// The More panel's lists, by wire id.
const LISTS: [(&str, MoreRow, Panel); 3] = [
    ("chapter", MoreRow::Chapters, Panel::Chapters),
    ("version", MoreRow::Version, Panel::Versions),
    ("quality", MoreRow::Quality, Panel::Quality),
];

impl App {
    /// Answers `settings` / `settings_change`.
    pub(crate) fn remote_settings(&mut self, page: Option<String>, change: Option<SettingChange>) -> Answer {
        let key = page.unwrap_or_else(|| "top".into());
        if key == PLAYER {
            if self.playback.is_none() {
                return Err((ErrorCode::NotFound, "Nothing is playing".into()));
            }
            if let Some(c) = change {
                self.change_player_setting(&c)?;
            }
            return Ok(self.player_page());
        }
        let Some(page) = page_of(&key) else { return Err((ErrorCode::NotFound, format!("No settings page {key}"))) };
        if let Some(c) = change {
            self.change_setting(page, &c)?;
        }
        Ok(self.settings_page(page))
    }

    fn settings_page(&self, page: Page) -> SettingsPage {
        let mut rows: Vec<SettingRow> = self.page_rows(page).iter().filter(|r| offered(r)).map(wire_row).collect();
        if page == Page::Top && self.playback.is_some() {
            rows.insert(
                0,
                SettingRow {
                    id: format!("open:{PLAYER}"),
                    kind: SettingKind::Link,
                    label: "Player".into(),
                    hint: "Speed, timing, aspect, zoom, chapters, quality, custom sound".into(),
                    section: String::new(),
                    value: String::new(),
                    on: None,
                    options: Vec::new(),
                    current: None,
                    page: Some(PLAYER.into()),
                },
            );
        }
        SettingsPage {
            id: page_key(page).unwrap_or("top").into(),
            title: page.title().into(),
            parent: page.parent().and_then(page_key).map(str::to_string),
            rows,
        }
    }

    fn change_setting(&mut self, page: Page, c: &SettingChange) -> Result<(), (ErrorCode, String)> {
        let row = self
            .page_rows(page)
            .into_iter()
            .filter(offered)
            .find(|r| row_id(&r.id) == c.id)
            .ok_or_else(|| (ErrorCode::NotFound, format!("No setting {}", c.id)))?;
        match &row.kind {
            // The phone opens pages itself.
            Kind::Link => return Ok(()),
            Kind::Toggle(on) => {
                let want = c.value.as_deref().map(|v| v == "true").unwrap_or(!on);
                self.set_toggle(&row.id, want);
            }
            Kind::Choice(opts, _) => {
                let key = c.value.clone().unwrap_or_default();
                if !opts.iter().any(|(k, _)| *k == key) {
                    return Err((ErrorCode::BadRequest, format!("{key} isn't an option of {}", c.id)));
                }
                self.set_choice(&row.id, &key);
            }
            Kind::Action => self.settings_action(&row.id),
        }
        self.save_settings();
        self.apply_player_settings();
        if self.screen == crate::Screen::Settings {
            self.refresh_settings();
        }
        Ok(())
    }

    fn player_page(&self) -> SettingsPage {
        let mut rows = Vec::new();
        let kinds = self.more_rows();
        let values = self.more_choices(Panel::More);
        for (row, vm) in kinds.iter().zip(values.iter()) {
            if let Some((id, _)) = STEPPED.iter().find(|(_, r)| r == row) {
                rows.push(stepper(id, &vm.label, bare(&vm.value), &vm.detail));
            } else if let Some((id, _, panel)) = LISTS.iter().find(|(_, r, _)| r == row) {
                let items = self.more_choices(*panel);
                let options: Vec<SettingOption> = items
                    .iter()
                    .enumerate()
                    .map(|(i, it)| {
                        let label = if it.value.is_empty() { it.label.to_string() } else { format!("{} · {}", it.label, it.value) };
                        SettingOption { key: i.to_string(), label }
                    })
                    .collect();
                let current = items.iter().position(|it| it.selected);
                rows.push(SettingRow {
                    id: (*id).into(),
                    kind: SettingKind::Choice,
                    label: vm.label.to_string(),
                    hint: vm.detail.to_string(),
                    section: String::new(),
                    value: current.and_then(|i| items.get(i)).map(|it| it.label.to_string()).unwrap_or_else(|| bare(&vm.value)),
                    on: None,
                    options,
                    current: current.map(|i| i.to_string()),
                    page: None,
                });
            }
        }
        if let Some(first) = rows.first_mut() {
            first.section = "Playback".into();
        }
        rows.push(SettingRow {
            id: "info-on-tv".into(),
            kind: SettingKind::Toggle,
            label: "Playback info on the TV".into(),
            hint: "Codecs, bitrates and dropped frames in a corner of the picture".into(),
            section: String::new(),
            value: String::new(),
            on: Some(self.info_overlay),
            options: Vec::new(),
            current: None,
            page: None,
        });

        let comparing = self.playback.as_ref().is_some_and(|pb| pb.compare.is_some());
        rows.push(SettingRow {
            id: "compare".into(),
            kind: SettingKind::Action,
            label: if comparing { "Stop comparing" } else { "Compare presets on this scene" }.into(),
            hint: format!("Hear each for {} seconds, then pick the clearest voices", crate::screens::compare::COMPARE_SECS),
            section: "Sound".into(),
            value: String::new(),
            on: None,
            options: Vec::new(),
            current: None,
            page: None,
        });
        rows.push(SettingRow {
            id: "level-shows".into(),
            kind: SettingKind::Toggle,
            label: "Level each show".into(),
            hint: "Turns loud shows down from their next episode".into(),
            section: String::new(),
            value: String::new(),
            on: Some(self.settings.audio.level_shows),
            options: Vec::new(),
            current: None,
            page: None,
        });

        // Custom sound: the compressor values (the last row of the TV panel is "Done").
        let custom = self.panel_choices(Panel::Custom);
        for (i, vm) in custom.iter().take(custom.len().saturating_sub(1)).enumerate() {
            let mut r = stepper(&format!("custom:{i}"), &vm.label, bare(&vm.value), &vm.detail);
            if i == 0 {
                r.section = "Custom sound (changing one picks Custom)".into();
            }
            rows.push(r);
        }

        SettingsPage { id: PLAYER.into(), title: "Player".into(), parent: Some("top".into()), rows }
    }

    fn change_player_setting(&mut self, c: &SettingChange) -> Result<(), (ErrorCode, String)> {
        let dir = match c.value.as_deref() {
            Some("-1") => -1,
            _ => 1,
        };
        let missing = || (ErrorCode::NotFound, format!("No player setting {}", c.id));
        if let Some((_, row)) = STEPPED.iter().find(|(id, _)| *id == c.id) {
            let i = self.more_rows().iter().position(|r| r == row).ok_or_else(missing)?;
            self.more_adjust(i as i32, dir);
        } else if let Some((_, _, panel)) = LISTS.iter().find(|(id, ..)| *id == c.id) {
            let i: i32 = c.value.as_deref().and_then(|v| v.parse().ok()).ok_or((ErrorCode::BadRequest, "Pick an option".into()))?;
            if i < 0 || i as usize >= self.more_choices(*panel).len() {
                return Err((ErrorCode::BadRequest, "No such option".into()));
            }
            self.more_choose(*panel, i);
        } else if let Some(i) = c.id.strip_prefix("custom:").and_then(|i| i.parse::<usize>().ok()) {
            if i + 1 >= self.panel_choices(Panel::Custom).len() {
                return Err(missing());
            }
            self.adjust_custom(i, dir as f32);
        } else if c.id == "compare" {
            if self.playback.as_ref().is_some_and(|pb| pb.compare.is_some()) {
                self.cancel_compare();
            } else {
                self.start_compare();
            }
        } else if c.id == "info-on-tv" {
            let on = c.value.as_deref().map(|v| v == "true").unwrap_or(!self.info_overlay);
            if on != self.info_overlay {
                self.toggle_playback_info();
            }
        } else if c.id == "level-shows" {
            let on = c.value.as_deref().map(|v| v == "true").unwrap_or(!self.settings.audio.level_shows);
            self.set_toggle(&Id::Key("level-shows"), on);
            self.save_settings();
        } else {
            return Err(missing());
        }
        self.sync_panel();
        self.push_remote_state();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_pages() {
        assert_eq!(row_id(&Id::Open(Page::Audio)), "open:audio");
        assert_eq!(row_id(&Id::KeyArg("passthrough", "ac3".into())), "passthrough:ac3");
        assert_eq!(page_of("speaker-test"), Some(Page::SpeakerTest));
        assert_eq!(page_of("account"), None);
        assert_eq!(bare("‹ 1.25× ›"), "1.25×");
        let choice = Row::choice(Id::StartMode, "Start in", &[("window", "Window"), ("fullscreen", "Full screen")], "window", "");
        let w = wire_row(&choice);
        assert_eq!((w.kind, w.value.as_str(), w.current.as_deref()), (SettingKind::Choice, "Window", Some("window")));
        assert!(!offered(&Row::link(Page::Account, "")));
    }
}
