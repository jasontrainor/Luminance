//! SyncPlay: watching together with other Jellyfin apps.

use crate::app::App;

impl App {
    pub(crate) fn syncplay_chosen(&mut self, _i: usize, _groups: Vec<String>) {}
}
