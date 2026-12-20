//! Screensaver (off unless chosen in Settings → Display): after some minutes with no input
//! outside the player, the library's backdrops fade one into the next with the title and the
//! time. Any key, click, mouse movement or phone press ends it, and does nothing else.

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::{Screen, ScreensaverState};
use jellyfin_client::{ItemsQuery, SortOrder, Source};
use slint::{ComponentHandle, Image};
use std::time::{Duration, Instant};

/// How long each picture stays.
const SLIDE: Duration = Duration::from_secs(12);

pub struct Screensaver {
    items: Vec<Media>,
    index: usize,
    /// When the next picture is due (None until the list arrives).
    next_at: Option<Instant>,
    /// The picture waiting to load, shown on the other layer when it arrives.
    pending: Option<(ImageKey, usize)>,
    /// Which of the two layers is on top (they cross-fade).
    top_b: bool,
}

impl App {
    /// Starts the screensaver when it's on and nothing has happened for long enough.
    pub(crate) fn screensaver_tick(&mut self) {
        let minutes = self.settings.screensaver_minutes;
        if let Some(s) = self.screensaver.as_ref() {
            if s.next_at.is_some_and(|t| Instant::now() >= t) {
                self.screensaver_next();
            }
            if let Some(ui) = self.ui() {
                let now = jellyfin_client::now_ms();
                ui.global::<ScreensaverState>()
                    .set_clock(crate::screens::playback::local_clock(now, &self.settings.time_format).into());
            }
            return;
        }
        if minutes == 0
            || self.client.is_none()
            || matches!(self.screen, Screen::Player | Screen::Login)
            || self.osk.target.is_some()
            || self.last_activity.elapsed() < Duration::from_secs(u64::from(minutes) * 60)
        {
            return;
        }
        self.start_screensaver();
    }

    fn start_screensaver(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.screensaver = Some(Screensaver { items: Vec::new(), index: 0, next_at: None, pending: None, top_b: false });
        if let Some(ui) = self.ui() {
            let s = ui.global::<ScreensaverState>();
            s.set_has_a(false);
            s.set_has_b(false);
            s.set_title("".into());
            s.set_detail("".into());
            s.set_active(true);
        }
        let query = ItemsQuery {
            recursive: true,
            include_item_types: vec!["Movie".into(), "Series".into()],
            sort_by: vec!["Random".into()],
            sort_order: Some(SortOrder::Ascending),
            limit: Some(60),
            ..Default::default()
        };
        self.spawn(async move { client.items(&query, Source::Network).await }, |app, r| {
            let Some(s) = app.screensaver.as_mut() else { return };
            s.items = r.map(|p| p.items.iter().map(Media::from).filter(|m| m.backdrop.is_some()).collect()).unwrap_or_default();
            if s.items.is_empty() {
                // Nothing to show: a plain dark screen with the clock.
                return;
            }
            s.index = usize::MAX;
            app.screensaver_next();
        });
    }

    /// Moves on to the next picture (it shows once loaded).
    fn screensaver_next(&mut self) {
        let Some(s) = self.screensaver.as_mut() else { return };
        if s.items.is_empty() {
            return;
        }
        s.index = s.index.wrapping_add(1) % s.items.len();
        s.next_at = Some(Instant::now() + SLIDE);
        let i = s.index;
        let Some(key) = s.items[i].backdrop_key(1920) else { return };
        s.pending = Some((key.clone(), i));
        if let Some(img) = self.image(&key) {
            self.screensaver_show(img, i);
        }
    }

    fn screensaver_show(&mut self, img: Image, i: usize) {
        let ui = self.ui();
        let Some(s) = self.screensaver.as_mut() else { return };
        s.pending = None;
        s.top_b = !s.top_b;
        let Some(m) = s.items.get(i) else { return };
        let detail = [m.year.map(|y| y.to_string()).unwrap_or_default(), m.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", ")]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let Some(ui) = ui else { return };
        let st = ui.global::<ScreensaverState>();
        if s.top_b {
            st.set_image_b(img);
            st.set_has_b(true);
        } else {
            st.set_image_a(img);
            st.set_has_a(true);
        }
        st.set_top_b(s.top_b);
        st.set_title(m.wide_title().into());
        st.set_detail(detail.into());
    }

    pub(crate) fn screensaver_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        let Some((want, i)) = self.screensaver.as_ref().and_then(|s| s.pending.clone()) else { return };
        if &want == key {
            self.screensaver_show(img.clone(), i);
        }
    }

    /// Ends the screensaver. True if it was showing (the input that ended it is used up).
    pub fn screensaver_dismiss(&mut self) -> bool {
        if self.screensaver.take().is_none() {
            return false;
        }
        self.last_activity = Instant::now();
        if let Some(ui) = self.ui() {
            let st = ui.global::<ScreensaverState>();
            st.set_active(false);
            st.set_image_a(Image::default());
            st.set_image_b(Image::default());
        }
        true
    }
}
