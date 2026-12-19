//! The card near the end of an episode: "Up next" with a countdown, and "Are you still
//! watching?" after several episodes in a row with no button pressed.

use crate::app::App;
use crate::data::Media;
use crate::nav::Nav;
use crate::PlayerState;
use jellyfin_client::{SegmentType, Source};
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// How long Up next counts down before playing the next episode.
const COUNTDOWN: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    UpNext,
    StillWatching,
}

#[derive(Clone, Debug)]
pub struct Prompt {
    pub kind: PromptKind,
    /// When Up next plays the next episode by itself.
    pub deadline: Option<Instant>,
    /// 0: the main button, 1: the other one.
    pub focus: i32,
    /// "S1E2 · Episode title", once fetched.
    pub next_title: String,
}

impl App {
    /// Runs every tick while playing: automatic skips, and showing / counting down the card.
    pub(crate) fn upnext_tick(&mut self) {
        self.auto_skip();
        let st = self.player.state();
        let Some(pb) = self.playback.as_ref() else { return };
        if !pb.loaded || st.duration <= 0.0 {
            return;
        }
        // Count down.
        if let Some(p) = &pb.prompt {
            if p.kind == PromptKind::UpNext
                && let Some(d) = p.deadline
                && Instant::now() >= d
            {
                return self.autoplay_next();
            }
            return self.sync_prompt();
        }
        let p = &self.settings.playback;
        if pb.queue.is_empty() || !p.autoplay_next || pb.upnext_cancelled || p.next_prompt == "off" {
            return;
        }
        let left = st.duration - st.position;
        let has_credits = pb.segments.iter().any(|s| s.kind == SegmentType::Outro);
        let in_credits = pb.segments.iter().any(|s| s.kind == SegmentType::Outro && st.position >= s.start && st.position < s.end);
        let show = match p.next_prompt.as_str() {
            "credits" if has_credits => in_credits,
            // No credits marker: fall back to the last stretch.
            "credits" => left <= 20.0,
            _ => left <= 30.0,
        };
        if show && left > 2.0 {
            self.show_prompt(PromptKind::UpNext);
        }
    }

    fn show_prompt(&mut self, kind: PromptKind) {
        let Some(pb) = self.playback.as_mut() else { return };
        let deadline = (kind == PromptKind::UpNext).then(|| Instant::now() + COUNTDOWN);
        pb.prompt = Some(Prompt { kind, deadline, focus: 0, next_title: String::new() });
        // The next episode's name.
        if let (Some(client), Some(next)) = (self.client.clone(), pb.queue.first().cloned()) {
            self.spawn_for_screen(
                async move {
                    match client.item(&next, Source::Cache).await {
                        Ok(i) => Ok(i),
                        Err(_) => client.item(&next, Source::Network).await,
                    }
                },
                |app, r| {
                if let Ok(item) = r
                    && let Some(p) = app.playback.as_mut().and_then(|pb| pb.prompt.as_mut())
                {
                    let m = Media::from(&item);
                    p.next_title = match m.episode_label.clone() {
                        Some(l) => format!("{l} · {}", m.name),
                        None => m.name.clone(),
                    };
                    app.sync_prompt();
                }
            },
            );
        }
        self.sync_prompt();
    }

    fn hide_prompt(&mut self) {
        if let Some(pb) = self.playback.as_mut() {
            pb.prompt = None;
        }
        self.sync_prompt();
    }

    /// The file ended.
    pub(crate) fn playback_finished(&mut self) {
        let Some(pb) = self.playback.as_ref() else { return };
        if pb.queue.is_empty() {
            return self.play_next_in_queue(); // Stops and goes back.
        }
        if self.settings.playback.autoplay_next && !pb.upnext_cancelled {
            self.autoplay_next();
        } else {
            self.stop_playback();
        }
    }

    /// Plays the next episode without anyone asking, unless it's time to check they're there.
    fn autoplay_next(&mut self) {
        self.count_skipped_rest();
        self.autoplay_streak += 1;
        let limit = self.settings.playback.still_watching_after;
        if limit > 0 && self.autoplay_streak >= limit {
            let _ = self.player.set_pause(true);
            return self.show_prompt(PromptKind::StillWatching);
        }
        self.hide_prompt();
        self.play_next_in_queue();
    }

    /// Any button pressed while playing: they're watching.
    pub fn reset_autoplay_streak(&mut self) {
        self.autoplay_streak = 0;
    }

    /// Keys and buttons while the card shows. Returns true if used.
    pub(crate) fn prompt_nav(&mut self, nav: Nav) -> bool {
        // Up next only takes keys while the controls are hidden; still watching always.
        let overlay = self.playback.as_ref().is_some_and(|pb| pb.overlay);
        let Some(p) = self.playback.as_mut().and_then(|pb| pb.prompt.as_mut()) else { return false };
        if p.kind == PromptKind::UpNext && overlay {
            return false;
        }
        match nav {
            Nav::Left => p.focus = 0,
            Nav::Right => p.focus = 1,
            Nav::Select => {
                let f = p.focus;
                self.prompt_clicked(f);
                return true;
            }
            Nav::Back => {
                self.prompt_clicked(1);
                return true;
            }
            _ => return false,
        }
        self.sync_prompt();
        true
    }

    /// 0: Play now / Keep watching; 1: Cancel / Stop.
    pub fn prompt_clicked(&mut self, i: i32) {
        let Some(kind) = self.playback.as_ref().and_then(|pb| pb.prompt.as_ref()).map(|p| p.kind.clone()) else { return };
        self.reset_autoplay_streak();
        match (kind, i) {
            (PromptKind::UpNext, 0) => {
                self.count_skipped_rest();
                self.hide_prompt();
                self.play_next_in_queue();
            }
            (PromptKind::StillWatching, 0) => {
                self.hide_prompt();
                self.play_next_in_queue();
            }
            (PromptKind::UpNext, _) => {
                if let Some(pb) = self.playback.as_mut() {
                    pb.upnext_cancelled = true;
                }
                self.hide_prompt();
            }
            (PromptKind::StillWatching, _) => {
                self.hide_prompt();
                self.stop_playback();
            }
        }
    }

    pub(crate) fn sync_prompt(&self) {
        let Some(ui) = self.ui() else { return };
        let ps = ui.global::<PlayerState>();
        let Some(p) = self.playback.as_ref().and_then(|pb| pb.prompt.as_ref()) else {
            ps.set_prompt_visible(false);
            return;
        };
        ps.set_prompt_visible(true);
        match p.kind {
            PromptKind::UpNext => {
                let secs = p.deadline.map(|d| d.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as i32).unwrap_or(0);
                ps.set_prompt_heading("Up next".into());
                ps.set_prompt_text(if p.next_title.is_empty() { "Next episode".into() } else { p.next_title.clone().into() });
                ps.set_prompt_detail(format!("Playing in {secs} s").into());
                ps.set_prompt_primary("Play now".into());
                ps.set_prompt_secondary("Cancel".into());
                let total = COUNTDOWN.as_secs_f32();
                ps.set_prompt_progress(1.0 - secs as f32 / total);
            }
            PromptKind::StillWatching => {
                ps.set_prompt_heading("Are you still watching?".into());
                ps.set_prompt_text(if p.next_title.is_empty() { "The next episode is ready.".into() } else { p.next_title.clone().into() });
                ps.set_prompt_detail(format!("{} episodes played in a row", self.autoplay_streak).into());
                ps.set_prompt_primary("Keep watching".into());
                ps.set_prompt_secondary("Stop".into());
                ps.set_prompt_progress(0.0);
            }
        }
        ps.set_prompt_focus(p.focus);
    }
}
