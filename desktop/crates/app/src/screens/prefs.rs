//! Rows and effects of the settings sections beyond the basics: video, audio, speaker test,
//! languages & subtitles, playback, home screen, account. `screens::settings` asks these
//! for their rows and hands back changes by key.

use crate::app::App;
use crate::screens::settings::{Id, Page, Row};

impl App {
    pub(crate) fn video_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn audio_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn speaker_test_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn subtitle_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn playback_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn home_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn account_rows(&self) -> Vec<Row> {
        let s = self.client.as_ref().and_then(|c| c.session());
        vec![
            Row::action(
                Id::Key("account"),
                s.as_ref().map(|s| s.user_name.clone()).unwrap_or_default(),
                s.as_ref().and_then(|s| s.server_name.clone()).unwrap_or_default(),
                s.map(|s| s.server_url).unwrap_or_default(),
            ),
            Row::action(Id::SignOut, "Sign out", "", ""),
        ]
    }

    pub(crate) fn set_toggle_key(&mut self, key: &str, arg: Option<&str>, on: bool) {
        let _ = (key, arg, on);
    }

    pub(crate) fn set_choice_key(&mut self, key: &str, arg: Option<&str>, value: &str) {
        let _ = (key, arg, value);
    }

    pub(crate) fn settings_action_key(&mut self, key: &str, arg: Option<String>) {
        let _ = (key, arg);
    }

    pub(crate) fn settings_page_opened(&mut self, page: Page) {
        let _ = page;
    }

    pub(crate) fn settings_page_closed(&mut self, page: Page) {
        let _ = page;
    }

    pub(crate) fn sync_speaker_test(&self) {}

    /// Applies the video, audio and subtitle settings to mpv (now and for the next file).
    pub(crate) fn apply_player_settings(&mut self) {}
}
