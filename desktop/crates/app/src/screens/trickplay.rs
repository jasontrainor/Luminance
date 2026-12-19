//! Preview frames over the seek bar (Jellyfin "trickplay" sheets).

use crate::app::App;
use crate::PlayerState;
use jellyfin_client::{Source, TrickplayInfo};
use slint::{ComponentHandle, Image};
use std::collections::{HashMap, HashSet};

/// The thumbnail set chosen for the item playing.
#[derive(Clone, Debug)]
pub struct Trick {
    pub item_id: String,
    pub media_source_id: String,
    pub width: i32,
    pub info: TrickplayInfo,
}

#[derive(Default)]
pub struct TrickState {
    pub trick: Option<Trick>,
    pub tiles: HashMap<i32, Image>,
    pub loading: HashSet<i32>,
    /// Sheet and crop wanted now (shown when its sheet arrives).
    pub wanted: Option<(i32, (i32, i32, i32, i32))>,
}

/// Which sheet holds the frame for `seconds`, and where in it: (sheet, (x, y, w, h)).
pub fn locate(info: &TrickplayInfo, seconds: f64) -> Option<(i32, (i32, i32, i32, i32))> {
    if info.interval <= 0 || info.thumbnail_count <= 0 || info.tile_width <= 0 || info.tile_height <= 0 {
        return None;
    }
    let idx = ((seconds * 1000.0 / f64::from(info.interval)) as i32).clamp(0, info.thumbnail_count - 1);
    let per = info.tile_width * info.tile_height;
    let (sheet, within) = (idx / per, idx % per);
    let (col, row) = (within % info.tile_width, within / info.tile_width);
    Some((sheet, (col * info.width, row * info.height, info.width, info.height)))
}

impl App {
    /// After playback info arrives: find the item's thumbnails, if it has any.
    pub(crate) fn load_trickplay(&mut self, item_id: String, media_source_id: String) {
        self.trick = TrickState::default();
        self.sync_preview(false);
        let Some(client) = self.client.clone() else { return };
        self.spawn_for_screen(
            async move {
                match client.item(&item_id, Source::Cache).await {
                    Ok(i) if !i.trickplay.is_empty() => Ok(i),
                    _ => client.item(&item_id, Source::Network).await,
                }
            },
            move |app, r| {
                let Ok(item) = r else { return };
                let sets = item.trickplay.get(&media_source_id).or_else(|| item.trickplay.values().next());
                // The size nearest 320 px wide.
                let Some((w, info)) = sets.and_then(|s| {
                    s.iter()
                        .filter_map(|(w, i)| w.parse::<i32>().ok().map(|w| (w, i.clone())))
                        .min_by_key(|(w, _)| (w - 320).abs())
                }) else {
                    return;
                };
                app.trick.trick = Some(Trick { item_id: item.id.clone(), media_source_id, width: w, info });
            },
        );
    }

    /// The pointer is over the seek bar at `frac` (0..1), or keys moved there.
    pub fn preview_at(&mut self, frac: f32) {
        let Some(t) = self.trick.trick.clone() else { return };
        let duration = self.player.state().duration;
        let Some((sheet, crop)) = locate(&t.info, f64::from(frac.clamp(0.0, 1.0)) * duration) else { return };
        self.trick.wanted = Some((sheet, crop));
        if self.trick.tiles.contains_key(&sheet) {
            return self.sync_preview(true);
        }
        self.sync_preview(false);
        if !self.trick.loading.insert(sheet) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn_for_screen(
            async move {
                let bytes = client.trickplay_tile(&t.item_id, &t.media_source_id, t.width, sheet).await.ok()?;
                tokio::task::spawn_blocking(move || crate::images::decode(&bytes)).await.ok()?
            },
            move |app, pixels| {
                app.trick.loading.remove(&sheet);
                if let Some(px) = pixels {
                    app.trick.tiles.insert(sheet, Image::from_rgba8(px));
                    if app.trick.wanted.is_some_and(|(s, _)| s == sheet) {
                        app.sync_preview(true);
                    }
                }
            },
        );
    }

    fn sync_preview(&self, show: bool) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PlayerState>();
        let Some((sheet, (x, y, w, h))) = self.trick.wanted.filter(|_| show) else {
            p.set_preview_ready(false);
            return;
        };
        let Some(img) = self.trick.tiles.get(&sheet) else { return };
        p.set_preview_image(img.clone());
        p.set_preview_clip(crate::ClipVm { x, y, w, h });
        p.set_preview_ready(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_frame() {
        let info = TrickplayInfo {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 250,
            interval: 10_000,
            bandwidth: 0,
        };
        assert_eq!(locate(&info, 0.0), Some((0, (0, 0, 320, 180))));
        // Frame 12: sheet 0, column 2, row 1.
        assert_eq!(locate(&info, 125.0), Some((0, (640, 180, 320, 180))));
        // Frame 105: sheet 1, column 5, row 0.
        assert_eq!(locate(&info, 1050.0), Some((1, (1600, 0, 320, 180))));
        // Past the end: the last frame.
        assert_eq!(locate(&info, 99_999.0).map(|l| l.0), Some(2));
    }
}
