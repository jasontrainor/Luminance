//! MPRIS (D-Bus media player interface): media keys, the KDE/GNOME media controls and
//! KDE Connect can see and control playback.
//!
//! mpris-server's `Player` is single-threaded, so it lives on its own thread with a local
//! tokio runtime. Commands go to the UI thread; updates come back over a channel.

use crate::app::with_app;
use crate::nav::Nav;
use mpris_server::{Metadata, PlaybackStatus, Player, Time};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

#[derive(Debug, Clone, PartialEq)]
pub enum MprisUpdate {
    /// Something started playing: (item id, title, subtitle, duration in seconds, art URL).
    Track { id: String, title: String, subtitle: String, duration: f64, art: Option<String> },
    Status { playing: bool, position: f64 },
    Seeked(f64),
    Stopped,
}

fn on_ui(f: impl FnOnce(&mut crate::app::App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_app(f));
}

/// Starts the MPRIS service; returns where to send updates (None if D-Bus isn't available).
pub fn start() -> Option<UnboundedSender<MprisUpdate>> {
    let (tx, mut rx) = unbounded_channel::<MprisUpdate>();
    std::thread::Builder::new()
        .name("mpris".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => return eprintln!("mpris: {e}"),
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, async move {
                let player = match Player::builder("luminance")
                    .identity("Luminance")
                    .desktop_entry("luminance")
                    .can_play(true)
                    .can_pause(true)
                    .can_seek(true)
                    .can_go_next(true)
                    .can_go_previous(true)
                    .can_control(true)
                    .can_raise(false)
                    .can_quit(false)
                    .build()
                    .await
                {
                    Ok(p) => p,
                    Err(e) => return eprintln!("mpris: {e}"),
                };
                player.connect_play_pause(|_| on_ui(|a| a.nav(Nav::PlayPause)));
                player.connect_play(|_| on_ui(|a| a.mpris_set_paused(false)));
                player.connect_pause(|_| on_ui(|a| a.mpris_set_paused(true)));
                player.connect_stop(|_| on_ui(|a| a.mpris_stop()));
                player.connect_next(|_| on_ui(|a| a.mpris_next()));
                player.connect_previous(|_| on_ui(|a| a.mpris_seek_to(0.0)));
                player.connect_seek(|_, offset| {
                    let s = offset.as_micros() as f64 / 1e6;
                    on_ui(move |a| a.mpris_seek_by(s));
                });
                player.connect_set_position(|_, _, t| {
                    let s = t.as_micros() as f64 / 1e6;
                    on_ui(move |a| a.mpris_seek_to(s));
                });
                tokio::task::spawn_local(player.run());

                while let Some(u) = rx.recv().await {
                    let r = match u {
                        MprisUpdate::Track { id, title, subtitle, duration, art } => {
                            let mut m = Metadata::builder()
                                .trackid(mpris_server::TrackId::try_from(format!("/luminance/item/{}", sanitize(&id))).unwrap_or_default())
                                .title(title)
                                .artist([subtitle])
                                .length(Time::from_micros((duration * 1e6) as i64));
                            if let Some(a) = art {
                                m = m.art_url(a);
                            }
                            player.set_metadata(m.build()).await
                        }
                        MprisUpdate::Status { playing, position } => {
                            player.set_position(Time::from_micros((position * 1e6) as i64));
                            player
                                .set_playback_status(if playing { PlaybackStatus::Playing } else { PlaybackStatus::Paused })
                                .await
                        }
                        MprisUpdate::Seeked(p) => {
                            player.set_position(Time::from_micros((p * 1e6) as i64));
                            player.seeked(Time::from_micros((p * 1e6) as i64)).await
                        }
                        MprisUpdate::Stopped => {
                            player.set_position(Time::ZERO);
                            let _ = player.set_metadata(Metadata::new()).await;
                            player.set_playback_status(PlaybackStatus::Stopped).await
                        }
                    };
                    if let Err(e) = r {
                        eprintln!("mpris: {e}");
                    }
                }
            });
        })
        .ok()?;
    Some(tx)
}

/// D-Bus object paths allow only [A-Za-z0-9_].
fn sanitize(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn track_ids_are_valid_paths() {
        assert_eq!(sanitize("a1-b2.c3"), "a1_b2_c3");
    }
}
