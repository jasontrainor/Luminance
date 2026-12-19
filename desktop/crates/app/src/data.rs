//! The app's view of a Jellyfin item: plain fields and display strings, made from
//! `jellyfin_client::Item` in one place so the UI code never touches the wire model.

use crate::app::{format_runtime, key};
use crate::images::ImageKey;
use jellyfin_client::{ImageType, Item};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub series_name: String,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub season_name: String,
    pub index: Option<i32>,
    pub parent_index: Option<i32>,
    pub episode_label: Option<String>,
    pub year: Option<i32>,
    pub overview: String,
    pub tagline: String,
    pub runtime: Option<f64>,
    pub rating: Option<f32>,
    pub official_rating: String,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub directors: Vec<String>,
    pub played: bool,
    pub favorite: bool,
    pub progress: f32,
    pub resume: f64,
    pub unplayed: Option<i32>,
    pub is_folder: bool,
    pub collection_type: String,
    pub status: String,
    /// For extras: "BehindTheScenes", "DeletedScene", …
    pub extra_type: String,
    /// Live TV: channel number, and what's on now ("News · until 21:30" is built later).
    pub channel_number: String,
    pub now_title: String,
    pub now_end: Option<i64>,
    pub primary: Option<(String, String)>,
    pub backdrop: Option<(String, String)>,
    pub logo: Option<(String, String)>,
    pub thumb: Option<(String, String, ImageType)>,
    pub child_count: Option<i32>,
}

impl From<&Item> for Media {
    fn from(i: &Item) -> Self {
        let ud = i.user_data.as_ref();
        let cast: Vec<String> = i
            .people
            .iter()
            .filter(|p| matches!(p.kind.as_deref(), Some("Actor") | Some("GuestStar")))
            .filter_map(|p| p.name.clone())
            .take(6)
            .collect();
        let directors = i
            .people
            .iter()
            .filter(|p| p.kind.as_deref() == Some("Director"))
            .filter_map(|p| p.name.clone())
            .take(2)
            .collect();
        Media {
            id: i.id.clone(),
            name: i.name.clone().unwrap_or_default(),
            kind: i.item_type.clone().unwrap_or_default(),
            series_name: i.series_name.clone().unwrap_or_default(),
            series_id: i.series_id.clone(),
            season_id: i.season_id.clone(),
            season_name: i.season_name.clone().unwrap_or_default(),
            index: i.index_number,
            parent_index: i.parent_index_number,
            episode_label: i.episode_label(),
            year: i.production_year,
            overview: i.overview.clone().unwrap_or_default(),
            tagline: i.taglines.first().cloned().unwrap_or_default(),
            runtime: i.runtime_seconds(),
            rating: i.community_rating,
            official_rating: i.official_rating.clone().unwrap_or_default(),
            genres: i.genres.clone(),
            cast,
            directors,
            played: i.is_played(),
            favorite: i.is_favorite(),
            // Partly watched only: a finished item shows a check mark, not a full bar.
            progress: if i.resume_seconds() > 0.0 { i.progress() } else { 0.0 },
            resume: i.resume_seconds(),
            unplayed: ud.and_then(|u| u.unplayed_item_count),
            is_folder: i.is_folder.unwrap_or(false),
            collection_type: i.collection_type.clone().unwrap_or_default(),
            status: i.status.clone().unwrap_or_default(),
            extra_type: i.extra_type.clone().unwrap_or_default(),
            channel_number: i.channel_number.clone().unwrap_or_default(),
            now_title: i.current_program.as_ref().and_then(|p| p.name.clone()).unwrap_or_default(),
            now_end: i.current_program.as_ref().and_then(|p| p.end_date.as_deref()).and_then(jellyfin_client::parse_iso_ms),
            primary: i.primary(),
            backdrop: i.backdrop(),
            logo: i.logo(),
            thumb: i.thumb(),
            child_count: i.child_count,
        }
    }
}

impl Media {
    pub fn is_episode(&self) -> bool {
        self.kind == "Episode"
    }

    pub fn is_series(&self) -> bool {
        self.kind == "Series"
    }

    pub fn is_playable(&self) -> bool {
        matches!(self.kind.as_str(), "Movie" | "Episode" | "Video" | "MusicVideo" | "Trailer" | "TvChannel" | "Recording")
    }

    /// Folders, libraries, collections, seasons: things you open rather than play.
    pub fn is_container(&self) -> bool {
        !self.is_playable() && !self.is_series()
    }

    pub fn poster_key(&self, width: u32) -> Option<ImageKey> {
        self.primary.as_ref().map(|(id, tag)| key(id, ImageType::Primary, Some(tag), width))
    }

    /// Landscape art for wide cards: an episode's own still first, then thumb/backdrop art.
    pub fn thumb_key(&self, width: u32) -> Option<ImageKey> {
        if self.is_episode()
            && let Some((id, tag)) = &self.primary
            && id == &self.id
        {
            return Some(key(id, ImageType::Primary, Some(tag), width));
        }
        self.thumb.as_ref().map(|(id, tag, kind)| key(id, *kind, Some(tag), width))
    }

    pub fn backdrop_key(&self, width: u32) -> Option<ImageKey> {
        self.backdrop.as_ref().map(|(id, tag)| key(id, ImageType::Backdrop, Some(tag), width))
    }

    pub fn logo_key(&self, width: u32) -> Option<ImageKey> {
        self.logo.as_ref().map(|(id, tag)| key(id, ImageType::Logo, Some(tag), width))
    }

    /// Title for wide cards: the show for episodes.
    pub fn wide_title(&self) -> String {
        if self.kind == "TvChannel" && !self.channel_number.is_empty() {
            return format!("{} · {}", self.channel_number, self.name);
        }
        if self.is_episode() && !self.series_name.is_empty() { self.series_name.clone() } else { self.name.clone() }
    }

    /// "S1E1 · Born to Be Beavers" for episodes, the year otherwise.
    pub fn wide_subtitle(&self) -> String {
        if self.kind == "TvChannel" {
            return if self.now_title.is_empty() { String::new() } else { format!("Now: {}", self.now_title) };
        }
        if self.is_episode() {
            match &self.episode_label {
                Some(l) => format!("{l} · {}", self.name),
                None => self.name.clone(),
            }
        } else {
            self.year.map(|y| y.to_string()).unwrap_or_default()
        }
    }

    pub fn poster_subtitle(&self) -> String {
        if self.is_episode() {
            return self.episode_label.clone().unwrap_or_default();
        }
        if self.is_series() {
            return match (self.year, self.status.as_str()) {
                (Some(y), "Continuing") => format!("{y} – present"),
                (Some(y), _) => y.to_string(),
                _ => String::new(),
            };
        }
        self.year.map(|y| y.to_string()).unwrap_or_default()
    }

    /// Big title over the backdrop: the show's name for episodes.
    pub fn hero_title(&self) -> String {
        self.wide_title()
    }

    /// "S1E1 · Born to Be Beavers · 1997 · TV-Y7 · 22 min · ★ 7.4"
    pub fn meta_line(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.is_episode() {
            if let Some(l) = &self.episode_label {
                parts.push(l.clone());
            }
            parts.push(self.name.clone());
        }
        if let Some(y) = self.year {
            parts.push(y.to_string());
        }
        if !self.official_rating.is_empty() {
            parts.push(self.official_rating.clone());
        }
        if let Some(r) = self.runtime
            && !self.is_series()
        {
            parts.push(format_runtime(r));
        }
        if self.is_series()
            && let Some(n) = self.child_count
        {
            parts.push(if n == 1 { "1 season".into() } else { format!("{n} seasons") });
        }
        if let Some(r) = self.rating {
            parts.push(format!("★ {r:.1}"));
        }
        if self.progress > 0.0
            && let Some(rt) = self.runtime
        {
            let left = (rt - self.resume).max(0.0);
            parts.push(format!("{} left", format_runtime(left)));
        } else if self.played && !self.is_folder {
            parts.push("Watched".into());
        }
        parts.retain(|p| !p.is_empty());
        parts.join("  ·  ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode() -> Media {
        Media {
            id: "e1".into(),
            name: "Born to Be Beavers".into(),
            kind: "Episode".into(),
            series_name: "The Angry Beavers".into(),
            episode_label: Some("S1E1".into()),
            year: Some(1997),
            runtime: Some(1320.0),
            ..Default::default()
        }
    }

    #[test]
    fn episode_strings() {
        let e = episode();
        assert_eq!(e.wide_title(), "The Angry Beavers");
        assert_eq!(e.wide_subtitle(), "S1E1 · Born to Be Beavers");
        assert_eq!(e.meta_line(), "S1E1  ·  Born to Be Beavers  ·  1997  ·  22 min");
        assert!(e.is_playable());
    }

    #[test]
    fn watched_items_show_watched() {
        let e = Media { played: true, ..episode() };
        assert!(e.meta_line().ends_with("Watched"));
    }

    #[test]
    fn progress_shows_time_left() {
        let e = Media { progress: 0.5, resume: 660.0, ..episode() };
        assert!(e.meta_line().ends_with("11 min left"));
    }
}
