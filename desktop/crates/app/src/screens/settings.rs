//! Settings: window start mode, sound defaults, phone remote, account.

use crate::app::App;
use crate::nav::Nav;
use crate::settings::StartMode;
use crate::{SettingVm, SettingsState};
use player::AudioPreset;
use slint::ComponentHandle;

#[derive(Clone, Debug, PartialEq)]
enum Row {
    StartMode,
    DefaultSound,
    RememberSound,
    RememberVolume,
    Remote,
    Device(String),
    Account,
    SignOut,
}

impl App {
    fn settings_rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::StartMode, Row::DefaultSound, Row::RememberSound, Row::RememberVolume, Row::Remote];
        if let Some(r) = &self.remote {
            rows.extend(r.paired_devices().into_iter().map(|d| Row::Device(d.device_id)));
        }
        rows.push(Row::Account);
        rows.push(Row::SignOut);
        rows
    }

    pub fn refresh_settings(&self) {
        let Some(ui) = self.ui() else { return };
        let devices = self.remote.as_ref().map(|r| r.paired_devices()).unwrap_or_default();
        let mut first_device = true;
        let items: Vec<SettingVm> = self
            .settings_rows()
            .into_iter()
            .map(|row| {
                let (label, value, hint, section): (String, String, String, &str) = match &row {
                    Row::StartMode => (
                        "Start in".into(),
                        match self.settings.start_mode {
                            StartMode::Windowed => "Window".into(),
                            StartMode::Fullscreen => "Full screen".into(),
                        },
                        "How the app opens. F11 or double-click switches for now only.".into(),
                        "Display",
                    ),
                    Row::DefaultSound => {
                        let p = AudioPreset::from_key(&self.settings.default_audio_preset).unwrap_or_default();
                        (
                            "Default sound".into(),
                            p.label().into(),
                            crate::screens::playback::preset_description(p).into(),
                            "Sound",
                        )
                    }
                    Row::RememberSound => (
                        "Remember sound per show".into(),
                        if self.settings.remember_audio_preset { "On".into() } else { "Off".into() },
                        format!("{} shows and movies remembered", self.settings.audio_presets.len()),
                        "",
                    ),
                    Row::RememberVolume => (
                        "Remember volume per show".into(),
                        if self.settings.remember_volume { "On".into() } else { "Off".into() },
                        format!(
                            "{} shows and movies remembered · mouse wheel over the video changes it",
                            self.settings.volumes.len()
                        ),
                        "",
                    ),
                    Row::Remote => (
                        "Phone remote".into(),
                        if self.settings.remote_enabled { "On".into() } else { "Off".into() },
                        self.remote_status.clone(),
                        "Remote",
                    ),
                    Row::Device(id) => {
                        let name = devices.iter().find(|d| &d.device_id == id).map(|d| d.device_name.clone()).unwrap_or_default();
                        let hint = if first_device { "Paired phone. Select to forget it." } else { "" };
                        first_device = false;
                        (format!("📱 {name}"), "Forget".into(), hint.into(), "")
                    }
                    Row::Account => {
                        let s = self.client.as_ref().and_then(|c| c.session());
                        (
                            s.as_ref().map(|s| s.user_name.clone()).unwrap_or_default(),
                            s.as_ref().and_then(|s| s.server_name.clone()).unwrap_or_default(),
                            s.map(|s| s.server_url).unwrap_or_default(),
                            "Account",
                        )
                    }
                    Row::SignOut => ("Sign out".into(), String::new(), String::new(), ""),
                };
                SettingVm { label: label.into(), value: value.into(), hint: hint.into(), section: section.into() }
            })
            .collect();
        let s = ui.global::<SettingsState>();
        crate::app::sync_list(s.get_items(), items, |m| s.set_items(m));
        s.set_focus_index(self.settings_focus);
        let pad = self.gamepad.clone().map(|n| format!("Controller: {n}")).unwrap_or_else(|| "No controller connected".into());
        s.set_footer(format!("Luminance {}  ·  {pad}", env!("CARGO_PKG_VERSION")).into());
        self.sync_tabs();
    }

    pub fn settings_nav(&mut self, nav: Nav) {
        let n = self.settings_rows().len() as i32;
        if self.settings_focus < 0 {
            if nav == Nav::Down {
                self.settings_focus = 0;
            } else if !self.tab_nav(nav) && nav == Nav::Back {
                return self.open_tab(0);
            }
            self.refresh_settings();
            if let Some(ui) = self.ui() {
                let s = ui.global::<SettingsState>();
                s.set_reveal(s.get_reveal() + 1);
            }
            return;
        }
        match nav {
            Nav::Up => {
                self.settings_focus -= 1;
                if self.settings_focus < 0 {
                    self.tab_focus = self.active_tab;
                }
            }
            Nav::Down => self.settings_focus = (self.settings_focus + 1).min(n - 1),
            Nav::Select | Nav::Right => return self.settings_activate(self.settings_focus, true),
            Nav::Left => return self.settings_activate(self.settings_focus, false),
            Nav::Back => return self.open_tab(0),
            _ => return,
        }
        self.refresh_settings();
        if let Some(ui) = self.ui() {
            let s = ui.global::<SettingsState>();
            s.set_reveal(s.get_reveal() + 1);
        }
    }

    pub fn settings_hovered(&mut self, i: i32) {
        if self.settings_focus != i {
            self.settings_focus = i;
            self.refresh_settings();
        }
    }

    /// Changes the setting in row `i`; `forward` picks the direction for multi-value rows.
    pub fn settings_activate(&mut self, i: i32, forward: bool) {
        self.settings_focus = i;
        let Some(row) = self.settings_rows().get(i as usize).cloned() else { return };
        match row {
            Row::StartMode => {
                self.settings.start_mode = match self.settings.start_mode {
                    StartMode::Windowed => StartMode::Fullscreen,
                    StartMode::Fullscreen => StartMode::Windowed,
                };
                self.save_settings();
            }
            Row::DefaultSound => {
                let all = AudioPreset::BUILT_IN;
                let cur = all.iter().position(|p| p.key() == self.settings.default_audio_preset).unwrap_or(0);
                let next = if forward { (cur + 1) % all.len() } else { (cur + all.len() - 1) % all.len() };
                self.settings.default_audio_preset = all[next].key().into();
                self.save_settings();
            }
            Row::RememberSound => {
                self.settings.remember_audio_preset = !self.settings.remember_audio_preset;
                self.save_settings();
            }
            Row::RememberVolume => {
                self.settings.remember_volume = !self.settings.remember_volume;
                self.save_settings();
            }
            Row::Remote => {
                self.settings.remote_enabled = !self.settings.remote_enabled;
                self.save_settings();
                if self.settings.remote_enabled { self.start_remote() } else { self.stop_remote() }
            }
            Row::Device(id) => {
                if let Some(r) = &self.remote {
                    r.forget_device(&id);
                }
                self.settings_focus = self.settings_focus.min(self.settings_rows().len() as i32 - 1);
            }
            Row::Account => {}
            Row::SignOut => return self.sign_out(),
        }
        self.refresh_settings();
    }
}
