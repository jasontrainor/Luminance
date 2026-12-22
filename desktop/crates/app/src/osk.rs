//! On-screen keyboard: typing with a controller or the remote's D-pad.

use crate::app::App;
use crate::nav::Nav;
use crate::{GridState, KeyRowVm, KeyVm, LoginState, OskState};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

/// Which text field the keyboard types into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OskTarget {
    Search,
    Address,
    Username,
    Password,
    /// A Quick Connect code to approve (Settings → Account).
    QuickCode,
    /// A new playlist's name.
    PlaylistName,
    /// Settings → Account: a new name, and the steps of a password change.
    AccountName,
    CurrentPassword,
    NewPassword,
    ConfirmPassword,
    /// Settings › Video › Ambient light: HyperHDR's address.
    AmbientAddress,
    /// Episodes by theme: words to look for in episode stories.
    ThemeWords,
}

impl OskTarget {
    /// Typed hidden (dots on the TV, a password field on the phone).
    pub fn secret(self) -> bool {
        matches!(self, OskTarget::Password | OskTarget::CurrentPassword | OskTarget::NewPassword | OskTarget::ConfirmPassword)
    }
}

#[derive(Default)]
pub struct OskData {
    pub target: Option<OskTarget>,
    pub row: usize,
    pub col: usize,
    pub shift: bool,
}

const SPECIAL: [&str; 4] = ["⇧", "Space", "⌫", "Done"];

fn osk_title(target: OskTarget) -> &'static str {
    match target {
        OskTarget::Search => "Search",
        OskTarget::Address => "Server address",
        OskTarget::Username => "Username",
        OskTarget::Password => "Password",
        OskTarget::QuickCode => "Quick Connect code",
        OskTarget::PlaylistName => "New playlist's name",
        OskTarget::AccountName => "Your new name",
        OskTarget::AmbientAddress => "HyperHDR address (host:port)",
        OskTarget::ThemeWords => "Find episodes about…",
        OskTarget::CurrentPassword => "Current password (leave empty if there's none)",
        OskTarget::NewPassword => "New password",
        OskTarget::ConfirmPassword => "New password again",
    }
}

fn layout(shift: bool) -> Vec<Vec<(String, i32)>> {
    let letters = ["1234567890", "qwertyuiop", "asdfghjkl.", "zxcvbnm:/-"];
    let mut rows: Vec<Vec<(String, i32)>> = letters
        .iter()
        .map(|r| {
            r.chars()
                .map(|c| (if shift { c.to_uppercase().to_string() } else { c.to_string() }, 1))
                .collect()
        })
        .collect();
    rows.push(vec![(SPECIAL[0].into(), 2), (SPECIAL[1].into(), 4), (SPECIAL[2].into(), 2), (SPECIAL[3].into(), 2)]);
    rows
}

/// What a physical key does to the on-screen keyboard's text.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Text(String),
    Backspace,
    Done,
}

/// A key's text as typing, or None for keys that navigate (arrows, Escape, F-keys).
pub fn typed_key(text: &str) -> Option<Typed> {
    match text {
        "\u{8}" | "\u{7f}" => Some(Typed::Backspace),
        // On Android TV the remote's OK arrives as Enter: it must press the highlighted key
        // (handled as "select"), not finish the text as a real keyboard's Enter does.
        "\n" | "\r" if cfg!(target_os = "android") => None,
        "\n" | "\r" => Some(Typed::Done),
        t if !t.is_empty()
            && t.chars().all(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c)) =>
        {
            Some(Typed::Text(t.to_string()))
        }
        _ => None,
    }
}

impl App {
    /// A physical key while the on-screen keyboard is open.
    pub fn osk_typed(&mut self, t: Typed) {
        if self.osk.target.is_none() {
            return;
        }
        match t {
            Typed::Text(s) => {
                let mut text = self.osk_text();
                text.push_str(&s);
                self.osk_set_text(text);
            }
            Typed::Backspace => {
                let mut text = self.osk_text();
                text.pop();
                self.osk_set_text(text);
            }
            Typed::Done => self.osk_done(),
        }
    }

    pub fn osk_open(&mut self, target: OskTarget) {
        self.osk = OskData { target: Some(target), row: 1, col: 0, shift: false };
        self.sync_osk();
        // The phone can type into it.
        self.push_remote_state();
    }

    pub fn osk_close(&mut self) {
        self.osk.target = None;
        self.sync_osk();
        if let Some(ui) = self.ui() {
            ui.invoke_focus_root();
        }
        self.push_remote_state();
    }

    /// The field the keyboard types into: (what it's for, its text, typed hidden).
    pub(crate) fn osk_field(&self) -> Option<(&'static str, String, bool)> {
        let target = self.osk.target?;
        Some((osk_title(target), self.osk_text(), target.secret()))
    }

    /// Physical typing changed the text: update the preview.
    pub fn osk_refresh(&self) {
        if self.osk.target.is_some() {
            self.sync_osk();
        }
    }

    fn osk_text(&self) -> String {
        let Some(ui) = self.ui() else { return String::new() };
        match self.osk.target {
            Some(OskTarget::Search) => ui.global::<GridState>().get_search_text().into(),
            Some(OskTarget::Address) => ui.global::<LoginState>().get_address().into(),
            Some(OskTarget::Username) => ui.global::<LoginState>().get_username().into(),
            Some(OskTarget::Password) => ui.global::<LoginState>().get_password().into(),
            Some(OskTarget::QuickCode) => self.quick_code.clone(),
            Some(OskTarget::PlaylistName) => self.new_playlist_name.clone(),
            Some(OskTarget::AccountName) => self.profile.name.clone(),
            Some(OskTarget::CurrentPassword) => self.profile.current_password.clone(),
            Some(OskTarget::NewPassword) => self.profile.new_password.clone(),
            Some(OskTarget::ConfirmPassword) => self.profile.confirm_password.clone(),
            Some(OskTarget::AmbientAddress) => self.ambient_address.clone(),
            Some(OskTarget::ThemeWords) => self.theme_words.clone(),
            None => String::new(),
        }
    }

    pub(crate) fn osk_set_text(&mut self, text: String) {
        let Some(ui) = self.ui() else { return };
        match self.osk.target {
            Some(OskTarget::Search) => self.search_text(text),
            Some(OskTarget::Address) => ui.global::<LoginState>().set_address(text.into()),
            Some(OskTarget::Username) => ui.global::<LoginState>().set_username(text.into()),
            Some(OskTarget::Password) => ui.global::<LoginState>().set_password(text.into()),
            Some(OskTarget::QuickCode) => self.quick_code = text,
            Some(OskTarget::PlaylistName) => self.new_playlist_name = text,
            Some(OskTarget::AccountName) => self.profile.name = text,
            Some(OskTarget::CurrentPassword) => self.profile.current_password = text,
            Some(OskTarget::NewPassword) => self.profile.new_password = text,
            Some(OskTarget::ConfirmPassword) => self.profile.confirm_password = text,
            Some(OskTarget::AmbientAddress) => self.ambient_address = text,
            Some(OskTarget::ThemeWords) => self.theme_words = text,
            None => {}
        }
        self.sync_osk();
        self.push_remote_state();
    }

    fn sync_osk(&self) {
        let Some(ui) = self.ui() else { return };
        let o = ui.global::<OskState>();
        o.set_visible(self.osk.target.is_some());
        if self.osk.target.is_none() {
            return;
        }
        let keys: Vec<Vec<KeyVm>> = layout(self.osk.shift)
            .into_iter()
            .map(|r| r.into_iter().map(|(label, span)| KeyVm { label: label.into(), span }).collect())
            .collect();
        // Update the keys in place (see `sync_list`), so a hovered key stays clickable.
        let current = o.get_rows();
        if current.row_count() == keys.len() {
            for (i, row) in keys.into_iter().enumerate() {
                let Some(vm) = current.row_data(i) else { continue };
                crate::app::sync_list(vm.keys, row, |m| current.set_row_data(i, KeyRowVm { keys: m }));
            }
        } else {
            let rows: Vec<KeyRowVm> =
                keys.into_iter().map(|r| KeyRowVm { keys: ModelRc::new(VecModel::from(r)) }).collect();
            o.set_rows(ModelRc::new(VecModel::from(rows)));
        }
        o.set_focus_row(self.osk.row as i32);
        o.set_focus_col(self.osk.col as i32);
        let text = self.osk_text();
        let Some(target) = self.osk.target else { return };
        let preview = if target.secret() { "•".repeat(text.chars().count()) } else { text };
        let phone = if self.remote.as_ref().is_some_and(|r| !r.paired_devices().is_empty()) { " · or type on your phone" } else { "" };
        o.set_title(format!("{}{phone}", osk_title(target)).into());
        o.set_preview(preview.into());
    }

    /// Navigation while the keyboard is open. Returns false if it isn't open.
    pub fn osk_nav(&mut self, nav: Nav) -> bool {
        if self.osk.target.is_none() {
            return false;
        }
        let rows = layout(self.osk.shift);
        let (r, c) = (self.osk.row, self.osk.col);
        match nav {
            Nav::Up | Nav::Down => {
                let nr = if nav == Nav::Up { r.saturating_sub(1) } else { (r + 1).min(rows.len() - 1) };
                // Keep roughly the same horizontal position across rows of different widths.
                let pos = |row: &Vec<(String, i32)>, col: usize| row.iter().take(col).map(|k| k.1).sum::<i32>() + row[col].1 / 2;
                let x = pos(&rows[r], c);
                let mut best = 0;
                for (i, _) in rows[nr].iter().enumerate() {
                    if (pos(&rows[nr], i) - x).abs() < (pos(&rows[nr], best) - x).abs() {
                        best = i;
                    }
                }
                self.osk.row = nr;
                self.osk.col = best;
            }
            Nav::Left => self.osk.col = c.saturating_sub(1),
            Nav::Right => self.osk.col = (c + 1).min(rows[r].len() - 1),
            Nav::Select => return self.osk_press(r, c),
            Nav::PlayPause => {
                // X / Space as a quick backspace.
                let mut t = self.osk_text();
                t.pop();
                self.osk_set_text(t);
                return true;
            }
            Nav::Back | Nav::Menu => self.osk_done(),
            _ => return true,
        }
        self.sync_osk();
        true
    }

    fn osk_press(&mut self, r: usize, c: usize) -> bool {
        let rows = layout(self.osk.shift);
        let Some((label, _)) = rows.get(r).and_then(|row| row.get(c)).cloned() else { return true };
        let mut t = self.osk_text();
        match label.as_str() {
            "⇧" => {
                self.osk.shift = !self.osk.shift;
                self.sync_osk();
                return true;
            }
            "Space" => t.push(' '),
            "⌫" => {
                t.pop();
            }
            "Done" => {
                self.osk_done();
                return true;
            }
            s => {
                t.push_str(s);
                if self.osk.shift {
                    self.osk.shift = false;
                }
            }
        }
        self.osk_set_text(t);
        true
    }

    /// Closes the keyboard and moves on, like pressing Enter in the field.
    pub(crate) fn osk_done(&mut self) {
        let target = self.osk.target;
        self.osk_close();
        match target {
            Some(OskTarget::Address) => self.login_field_accepted(0),
            Some(OskTarget::Username) => {
                self.login_field_accepted(1);
                self.osk_open(OskTarget::Password);
            }
            Some(OskTarget::Password) => self.login_field_accepted(2),
            Some(OskTarget::Search) if !self.grid.items.is_empty() => self.grid_nav(Nav::Down),
            Some(OskTarget::QuickCode) => self.approve_quick_connect(),
            Some(OskTarget::PlaylistName) => self.create_playlist_from_osk(),
            Some(
                t @ (OskTarget::AccountName | OskTarget::CurrentPassword | OskTarget::NewPassword | OskTarget::ConfirmPassword),
            ) => self.profile_osk_done(t),
            Some(OskTarget::AmbientAddress) => self.ambient_address_typed(),
            Some(OskTarget::ThemeWords) => self.theme_words_typed(),
            Some(OskTarget::Search) | None => {}
        }
    }

    pub fn osk_hovered(&mut self, r: usize, c: usize) {
        self.osk.row = r;
        self.osk.col = c;
        self.sync_osk();
    }

    pub fn osk_clicked(&mut self, r: usize, c: usize) {
        self.osk.row = r;
        self.osk.col = c;
        self.osk_press(r, c);
    }
}

#[cfg(test)]
mod tests {
    use super::layout;

    #[test]
    fn physical_keys() {
        use super::{Typed, typed_key};
        assert_eq!(typed_key("a"), Some(Typed::Text("a".into())));
        assert_eq!(typed_key(" "), Some(Typed::Text(" ".into())));
        assert_eq!(typed_key("\u{8}"), Some(Typed::Backspace));
        assert_eq!(typed_key("\n"), Some(Typed::Done));
        assert_eq!(typed_key("\u{1b}"), None);
        assert_eq!(typed_key("\u{f700}"), None);
        assert_eq!(typed_key(""), None);
    }

    #[test]
    fn layout_has_url_characters_and_shift() {
        let flat: String = layout(false).iter().flatten().map(|k| k.0.clone()).collect();
        for c in [':', '/', '.', '-'] {
            assert!(flat.contains(c), "{c}");
        }
        assert_eq!(layout(true)[1][0].0, "Q");
    }
}
