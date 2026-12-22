//! Live TV: channels with what's on now, a guide per channel, recordings, playing live.

use crate::app::App;
use crate::data::Media;
use crate::picker::Purpose;
use crate::screens::playback::local_clock;
use crate::ChoiceVm;
use jellyfin_client::{ItemsQuery, Source, now_ms, parse_iso_ms};

/// What a grid shows when it isn't an `/Items` query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomGrid {
    Channels,
    Recordings,
    /// A library's studios or networks (see `studios.rs`).
    Studios,
    /// Episodes by theme, from every show (see `themes.rs`).
    Themes,
}

impl App {
    /// Checks once after sign-in whether the server has Live TV, for the tab.
    pub(crate) fn check_live_tv(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.live_tv_enabled().await.unwrap_or(false) }, |app, on| {
            if on != app.has_live_tv {
                app.has_live_tv = on;
                let libs = app.libraries.clone();
                app.set_tabs(libs);
            }
        });
    }

    pub fn open_live_tv(&mut self) {
        self.open_custom_grid("Live TV", CustomGrid::Channels, false);
    }

    pub fn open_recordings(&mut self) {
        self.open_custom_grid("Recordings", CustomGrid::Recordings, true);
    }

    fn open_custom_grid(&mut self, title: &str, kind: CustomGrid, remember: bool) {
        self.start_grid(title.into(), ItemsQuery::default(), false);
        self.grid.custom = Some(kind);
        self.grid.keep_order = true;
        // Channels use wide cards: tell the grid now it knows.
        self.sync_grid(true);
        self.grid.empty_text = Some(match kind {
            CustomGrid::Channels => "No channels".into(),
            CustomGrid::Recordings | CustomGrid::Studios | CustomGrid::Themes => "No recordings".into(),
        });
        self.show(crate::Screen::Grid, remember);
        self.load_custom_grid();
    }

    /// Loads a channel or recording list (all at once; there's no paging).
    pub(crate) fn load_custom_grid(&mut self) {
        if self.grid.custom == Some(CustomGrid::Studios) {
            return self.load_studios();
        }
        if self.grid.custom == Some(CustomGrid::Themes) {
            return self.load_themes();
        }
        let (Some(client), Some(kind)) = (self.client.clone(), self.grid.custom) else { return };
        self.grid.loading = true;
        self.grid.query_gen += 1;
        let gen_ = self.grid.query_gen;
        self.spawn_for_screen(
            async move {
                match kind {
                    CustomGrid::Channels => client.live_channels(Source::Network).await,
                    CustomGrid::Recordings | CustomGrid::Studios | CustomGrid::Themes => {
                        client.recordings(Source::Network).await
                    }
                }
            },
            move |app, r| {
                if app.grid.query_gen != gen_ {
                    return;
                }
                app.grid.loading = false;
                match r {
                    Ok(items) => {
                        app.grid.items.clear();
                        app.grid.keys.clear();
                        app.grid.model.set_vec(Vec::new());
                        let n = items.len() as u32;
                        app.append_grid(items.iter().map(Media::from).collect(), n);
                    }
                    Err(e) => app.notify(format!("Couldn't load: {e}")),
                }
                app.sync_grid(false);
            },
        );
    }

    /// Guide for a channel: what's on from now.
    pub fn open_guide(&mut self, channel: Media) {
        let Some(client) = self.client.clone() else { return };
        let id = channel.id.clone();
        let fmt = self.settings.time_format.clone();
        self.spawn(async move { client.channel_programs(&id, 40).await }, move |app, r| {
            let programs = r.unwrap_or_default();
            if programs.is_empty() {
                return app.notify("No guide for this channel");
            }
            let now = now_ms();
            let on_now: Vec<bool> = programs
                .iter()
                .map(|p| {
                    let s = p.start_date.as_deref().and_then(parse_iso_ms);
                    let e = p.end_date.as_deref().and_then(parse_iso_ms);
                    s.is_some_and(|s| s <= now) && e.is_some_and(|e| e > now)
                })
                .collect();
            let choices = programs
                .iter()
                .map(|p| {
                    let start = p.start_date.as_deref().and_then(parse_iso_ms);
                    let end = p.end_date.as_deref().and_then(parse_iso_ms);
                    let on_now = start.is_some_and(|s| s <= now) && end.is_some_and(|e| e > now);
                    let when = match (start, end) {
                        (Some(s), Some(e)) => format!("{} – {}", local_clock(s, &fmt), local_clock(e, &fmt)),
                        _ => String::new(),
                    };
                    ChoiceVm {
                        label: p.name.clone().unwrap_or_default().into(),
                        value: when.into(),
                        detail: if on_now { "On now · select to watch".into() } else { p.overview.clone().unwrap_or_default().into() },
                        selected: on_now,
                        ..Default::default()
                    }
                })
                .collect();
            let title = channel.wide_title();
            app.open_picker(Purpose::Guide { channel: Box::new(channel), on_now }, &title, "What's on", choices);
        });
    }

    /// The focused channel, or the first one.
    pub(crate) fn focused_channel(&self) -> Option<Media> {
        let i = usize::try_from(self.grid.focus).unwrap_or(0);
        self.grid.items.get(i).or_else(|| self.grid.items.first()).cloned()
    }
}
