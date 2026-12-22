//! A choice panel any screen can open: add to playlist, play on another device, SyncPlay
//! groups. The caller gives the choices and what they're for; the pick comes back through
//! `picker_chosen`.

use crate::app::{App, sync_list};
use crate::nav::Nav;
use crate::{ChoiceVm, PickerState};
use slint::ComponentHandle;

/// What the open picker is choosing.
#[derive(Clone, Debug, PartialEq)]
pub enum Purpose {
    /// Item ids to add; choices are "New playlist" then the playlists.
    AddToPlaylist { item_ids: Vec<String>, playlists: Vec<(String, String)> },
    /// Play items on another Jellyfin app; choices are its sessions.
    SendTo { item_ids: Vec<String>, start: f64, sessions: Vec<String> },
    /// SyncPlay: leave / new group / join one.
    SyncPlay { groups: Vec<String> },
    /// A profile picture from these files; the choice after them removes the picture.
    ProfilePicture { files: Vec<std::path::PathBuf>, has_picture: bool },
    /// A channel's guide; which programmes are on now.
    Guide { channel: Box<crate::data::Media>, on_now: Vec<bool> },
    /// Back on the home screen (Android TV): close the app, or stay.
    CloseApp,
    /// Episodes by theme: the themes, then "Search episode stories…".
    EpisodeThemes { library_id: Option<String> },
}

pub struct Picker {
    pub purpose: Purpose,
    pub title: String,
    pub hint: String,
    pub choices: Vec<ChoiceVm>,
    pub focus: i32,
}

impl App {
    pub fn open_picker(&mut self, purpose: Purpose, title: &str, hint: &str, choices: Vec<ChoiceVm>) {
        self.picker = Some(Picker { purpose, title: title.into(), hint: hint.into(), choices, focus: 0 });
        self.sync_picker();
        if let Some(ui) = self.ui() {
            let p = ui.global::<PickerState>();
            p.set_reveal(p.get_reveal() + 1);
        }
    }

    pub fn close_picker(&mut self) {
        self.picker = None;
        self.sync_picker();
    }

    fn sync_picker(&self) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PickerState>();
        let Some(pk) = &self.picker else {
            p.set_open(false);
            return;
        };
        p.set_title(pk.title.clone().into());
        p.set_hint(pk.hint.clone().into());
        sync_list(p.get_items(), pk.choices.clone(), |m| p.set_items(m));
        p.set_focus(pk.focus);
        p.set_open(true);
    }

    /// Keys while the picker is open. Returns true if it took them.
    pub fn picker_nav(&mut self, nav: Nav) -> bool {
        let Some(pk) = self.picker.as_mut() else { return false };
        let n = pk.choices.len() as i32;
        match nav {
            Nav::Up => pk.focus = (pk.focus - 1).max(0),
            Nav::Down => pk.focus = (pk.focus + 1).min(n - 1),
            Nav::Select => {
                let f = pk.focus;
                self.picker_clicked(f);
                return true;
            }
            Nav::Back | Nav::Left | Nav::Menu => self.picker = None,
            _ => return true,
        }
        self.sync_picker();
        if let Some(ui) = self.ui() {
            let p = ui.global::<PickerState>();
            p.set_reveal(p.get_reveal() + 1);
        }
        true
    }

    pub fn picker_hovered(&mut self, i: i32) {
        if let Some(pk) = self.picker.as_mut()
            && pk.focus != i
        {
            pk.focus = i;
            self.sync_picker();
        }
    }

    pub fn picker_clicked(&mut self, i: i32) {
        let Some(pk) = self.picker.take() else { return };
        self.sync_picker();
        self.picker_chosen(pk.purpose, i as usize);
    }

    fn picker_chosen(&mut self, purpose: Purpose, i: usize) {
        match purpose {
            Purpose::AddToPlaylist { item_ids, playlists } => {
                if i == 0 {
                    self.pending_playlist_items = item_ids;
                    self.new_playlist_name.clear();
                    self.osk_open(crate::osk::OskTarget::PlaylistName);
                } else if let Some((id, name)) = playlists.get(i - 1).cloned() {
                    self.add_to_playlist(id, name, item_ids);
                }
            }
            Purpose::SendTo { item_ids, start, sessions } => {
                if let Some(id) = sessions.get(i).cloned() {
                    self.send_to_session(id, item_ids, start);
                }
            }
            Purpose::SyncPlay { groups } => self.syncplay_chosen(i, groups),
            Purpose::ProfilePicture { files, has_picture } => {
                if i < files.len() || has_picture {
                    self.profile_picture_chosen(files, i);
                }
            }
            Purpose::EpisodeThemes { library_id } => self.theme_chosen(library_id, i),
            Purpose::CloseApp => {
                if i == 0 {
                    #[cfg(target_os = "android")]
                    crate::android::finish();
                }
            }
            Purpose::Guide { channel, on_now } => {
                if on_now.get(i).copied().unwrap_or(false) {
                    self.play_media(&channel, false, Vec::new());
                } else {
                    self.notify("That's not on yet");
                }
            }
        }
    }
}
