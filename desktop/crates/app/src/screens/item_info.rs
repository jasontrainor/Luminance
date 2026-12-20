//! The information panel on an item page: what's known about the episode or film, and its
//! file: container, size, video, every audio track and subtitle.

use crate::app::App;
use crate::nav::Nav;
use crate::{InfoRowVm, ItemState};
use jellyfin_client::{Item, MediaSource, MediaStream, Source};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Rows of the panel, built from the item as the server sent it.
fn info_rows(item: &Item) -> Vec<InfoRowVm> {
    let mut rows = Vec::new();
    let heading = |rows: &mut Vec<InfoRowVm>, text: &str| {
        rows.push(InfoRowVm { heading: true, label: text.to_uppercase().into(), value: Default::default() })
    };
    let row = |rows: &mut Vec<InfoRowVm>, label: &str, value: String| {
        if !value.trim().is_empty() {
            rows.push(InfoRowVm { heading: false, label: label.into(), value: value.into() });
        }
    };

    let episode = item.item_type.as_deref() == Some("Episode");
    heading(&mut rows, if episode { "Episode" } else { "About" });
    if episode {
        row(&mut rows, "Show", item.series_name.clone().unwrap_or_default());
        let number = match (item.parent_index_number, item.index_number) {
            (Some(s), Some(e)) => format!("Season {s}, episode {e}"),
            (None, Some(e)) => format!("Episode {e}"),
            _ => String::new(),
        };
        row(&mut rows, "Number", number);
    }
    let date = item.premiere_date.as_deref().map(long_date).unwrap_or_default();
    row(&mut rows, if episode { "First aired" } else { "Released" }, date);
    if let Some(t) = item.run_time_ticks {
        row(&mut rows, "Length", crate::app::format_runtime(t as f64 / 10_000_000.0));
    }
    row(&mut rows, "Age rating", item.official_rating.clone().unwrap_or_default());
    if let Some(r) = item.community_rating {
        row(&mut rows, "Score", format!("{r:.1} / 10"));
    }
    row(&mut rows, "Genres", item.genres.join(", "));
    row(&mut rows, "Added", item.date_created.as_deref().map(long_date).unwrap_or_default());
    if let Some(ud) = &item.user_data {
        let times = ud.play_count.unwrap_or(0);
        let last = ud.last_played_date.as_deref().map(long_date);
        let watched = match (times, last) {
            (0, _) if !ud.played => "Not yet".to_string(),
            (0, _) => "Marked watched".to_string(),
            (1, Some(l)) => format!("Once · {l}"),
            (n, Some(l)) => format!("{n} times · last {l}"),
            (1, None) => "Once".to_string(),
            (n, None) => format!("{n} times"),
        };
        row(&mut rows, "Watched", watched);
    }
    let mut ids: Vec<String> = ["Imdb", "Tmdb", "Tvdb"]
        .iter()
        .filter_map(|k| item.provider_ids.get(*k).map(|v| format!("{} {v}", provider_name(k))))
        .collect();
    ids.dedup();
    row(&mut rows, "Listed on", ids.join(" · "));

    let several = item.media_sources.len() > 1;
    for (i, src) in item.media_sources.iter().enumerate() {
        let name = src.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Version {}", i + 1));
        heading(&mut rows, &if several { format!("File · {name}") } else { "File".into() });
        file_rows(&mut rows, src, row);
        let streams = &src.media_streams;
        for (n, v) in streams.iter().filter(|s| s.is_video()).enumerate() {
            heading(&mut rows, if n == 0 { "Video" } else { "Video (more)" });
            video_rows(&mut rows, v, row);
        }
        let audio: Vec<&MediaStream> = streams.iter().filter(|s| s.is_audio()).collect();
        if !audio.is_empty() {
            heading(&mut rows, &format!("Audio · {}", count(audio.len(), "track")));
            for (n, a) in audio.iter().enumerate() {
                row(&mut rows, &track_name(a, n), audio_text(a));
            }
        }
        let subs: Vec<&MediaStream> = streams.iter().filter(|s| s.is_subtitle()).collect();
        if !subs.is_empty() {
            heading(&mut rows, &format!("Subtitles · {}", count(subs.len(), "track")));
            for (n, s) in subs.iter().enumerate() {
                row(&mut rows, &track_name(s, n), subtitle_text(s));
            }
        }
    }
    rows
}

fn file_rows(rows: &mut Vec<InfoRowVm>, src: &MediaSource, row: impl Fn(&mut Vec<InfoRowVm>, &str, String)) {
    if let Some(path) = src.path.as_deref() {
        let (folder, file) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
        row(rows, "Name", file.to_string());
        row(rows, "Folder", folder.to_string());
    }
    row(rows, "Container", src.container.as_deref().unwrap_or_default().to_uppercase());
    if let Some(size) = src.size {
        row(rows, "Size", bytes_text(size));
    }
    if let Some(b) = src.bitrate {
        row(rows, "Bitrate", bitrate_text(b));
    }
}

fn video_rows(rows: &mut Vec<InfoRowVm>, v: &MediaStream, row: impl Fn(&mut Vec<InfoRowVm>, &str, String)) {
    let codec = [codec_name(v.codec.as_deref().unwrap_or("")), v.profile.clone().unwrap_or_default()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    row(rows, "Codec", codec);
    if let (Some(w), Some(h)) = (v.width, v.height) {
        row(rows, "Resolution", format!("{w} × {h} ({})", resolution_name(w, h)));
    }
    row(rows, "Dynamic range", v.video_range_type.as_deref().map(range_name).unwrap_or_default());
    if let Some(f) = v.real_frame_rate {
        row(rows, "Frame rate", format!("{} fps", trim_number(f, 3)));
    }
    if let Some(d) = v.bit_depth {
        row(rows, "Colour depth", format!("{d}-bit"));
    }
    if let Some(b) = v.bit_rate {
        row(rows, "Bitrate", bitrate_text(b));
    }
}

fn audio_text(a: &MediaStream) -> String {
    let mut parts = vec![codec_name(a.codec.as_deref().unwrap_or(""))];
    if let Some(l) = a.channel_layout.clone().or_else(|| a.channels.map(|c| format!("{c} channels"))) {
        parts.push(l);
    }
    if let Some(r) = a.sample_rate {
        parts.push(format!("{} kHz", trim_number(r as f32 / 1000.0, 1)));
    }
    if let Some(b) = a.bit_rate {
        parts.push(format!("{} kb/s", b / 1000));
    }
    if let Some(t) = a.title.as_deref().filter(|t| !t.is_empty()) {
        parts.push(t.to_string());
    }
    if a.is_default {
        parts.push("default".into());
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

fn subtitle_text(s: &MediaStream) -> String {
    let mut parts = vec![codec_name(s.codec.as_deref().unwrap_or(""))];
    parts.push(if s.is_external { "separate file".into() } else { "in the file".into() });
    if s.is_forced {
        parts.push("forced".into());
    }
    if s.is_hearing_impaired {
        parts.push("SDH".into());
    }
    if let Some(t) = s.title.as_deref().filter(|t| !t.is_empty()) {
        parts.push(t.to_string());
    }
    if s.is_default {
        parts.push("default".into());
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

/// "English", or "Track 2" when the language isn't known.
fn track_name(s: &MediaStream, n: usize) -> String {
    match s.language.as_deref().filter(|l| !l.is_empty() && *l != "und") {
        Some(code) => player::language_name(code).to_string(),
        None => format!("Track {}", n + 1),
    }
}

fn codec_name(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "h264" => "H.264".into(),
        "hevc" | "h265" => "HEVC".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "mpeg2video" => "MPEG-2".into(),
        "ac3" => "Dolby Digital".into(),
        "eac3" => "Dolby Digital Plus".into(),
        "truehd" => "Dolby TrueHD".into(),
        "dts" => "DTS".into(),
        "aac" => "AAC".into(),
        "flac" => "FLAC".into(),
        "opus" => "Opus".into(),
        "mp3" => "MP3".into(),
        "subrip" | "srt" => "SRT".into(),
        "ass" | "ssa" => "ASS".into(),
        "pgssub" | "pgs" => "PGS (picture)".into(),
        "dvdsub" | "dvd_subtitle" => "VobSub (picture)".into(),
        "mov_text" => "MP4 text".into(),
        "webvtt" | "vtt" => "WebVTT".into(),
        "" => String::new(),
        other => other.to_uppercase(),
    }
}

fn provider_name(key: &str) -> &str {
    match key {
        "Imdb" => "IMDb",
        "Tmdb" => "TMDB",
        "Tvdb" => "TheTVDB",
        k => k,
    }
}

fn range_name(range: &str) -> String {
    match range {
        "DOVI" => "Dolby Vision".into(),
        "DOVIWithHDR10" => "Dolby Vision + HDR10".into(),
        "HDR10Plus" => "HDR10+".into(),
        "HLG" => "HLG".into(),
        r => r.to_string(),
    }
}

/// Common name for a frame size: 4K, 1080p, 720p, SD. Wide films are shorter than 16:9.
fn resolution_name(w: i32, h: i32) -> &'static str {
    match (w, h) {
        (w, h) if w >= 3200 || h >= 1800 => "4K",
        (w, h) if w >= 1800 || h >= 1000 => "1080p",
        (w, h) if w >= 1200 || h >= 700 => "720p",
        _ => "SD",
    }
}

fn bytes_text(b: i64) -> String {
    let gb = b as f64 / 1e9;
    if gb >= 1.0 { format!("{gb:.2} GB") } else { format!("{:.0} MB", b as f64 / 1e6) }
}

fn bitrate_text(b: i64) -> String {
    if b >= 1_000_000 { format!("{:.1} Mb/s", b as f64 / 1e6) } else { format!("{} kb/s", b / 1000) }
}

/// 23.976 → "23.976", 25.0 → "25".
fn trim_number(v: f32, places: usize) -> String {
    let s = format!("{v:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// "2026-03-04T00:00:00Z" → "4 March 2026".
fn long_date(iso: &str) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut parts = iso.get(..10).unwrap_or(iso).split('-').map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(y), Some(m @ 1..=12), Some(d)) => format!("{d} {} {y}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

impl App {
    /// The Info button: shows the panel, filled from the server's answer (fetched again if
    /// the one at hand has no file details).
    pub(crate) fn open_item_info(&mut self) {
        let Some(m) = self.item.media.clone() else { return };
        self.item.info_open = true;
        let title = match &m.episode_label {
            Some(label) if m.kind == "Episode" => format!("{} · {label} · {}", m.series_name, m.name),
            _ => m.name.clone(),
        };
        if let Some(ui) = self.ui() {
            let s = ui.global::<ItemState>();
            s.set_info_title(title.into());
            s.set_info_open(true);
        }
        match self.item.full.clone().filter(|f| f.id == m.id && !f.media_sources.is_empty()) {
            Some(item) => self.show_item_info(&item),
            None => {
                self.show_item_info(&Item { name: Some(m.name.clone()), ..Default::default() });
                let Some(client) = self.client.clone() else { return };
                let id = m.id.clone();
                self.spawn_for_screen(async move { client.item(&id, Source::Network).await }, move |app, r| {
                    if let Ok(item) = r
                        && app.item.info_open
                        && app.item.media.as_ref().is_some_and(|m| m.id == item.id)
                    {
                        app.show_item_info(&item);
                        app.item.full = Some(Box::new(item));
                    }
                });
            }
        }
    }

    fn show_item_info(&self, item: &Item) {
        if let Some(ui) = self.ui() {
            ui.global::<ItemState>().set_info_rows(ModelRc::new(VecModel::from(info_rows(item))));
        }
    }

    pub(crate) fn close_item_info(&mut self) {
        if !self.item.info_open {
            return;
        }
        self.item.info_open = false;
        if let Some(ui) = self.ui() {
            ui.global::<ItemState>().set_info_open(false);
        }
    }

    /// Keys while the panel is open: up and down scroll it, anything else closes it.
    pub(crate) fn item_info_nav(&mut self, nav: Nav) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<ItemState>();
        match nav {
            Nav::Up => s.set_info_scroll_up(s.get_info_scroll_up() + 1),
            Nav::Down => s.set_info_scroll_down(s.get_info_scroll_down() + 1),
            Nav::Left | Nav::Right => {}
            _ => self.close_item_info(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_helpers() {
        assert_eq!(long_date("1997-04-19T00:00:00.0000000Z"), "19 April 1997");
        assert_eq!(trim_number(23.976, 3), "23.976");
        assert_eq!(trim_number(25.0, 3), "25");
        assert_eq!(resolution_name(1920, 800), "1080p");
        assert_eq!(resolution_name(3840, 1600), "4K");
        assert_eq!(bytes_text(1_234_000_000), "1.23 GB");
        assert_eq!(bitrate_text(8_400_000), "8.4 Mb/s");
    }

    #[test]
    fn rows_cover_file_and_tracks() {
        let item: Item = serde_json::from_value(serde_json::json!({
            "Id": "e1", "Name": "Wall of Shame", "Type": "Episode", "SeriesName": "8 Simple Rules",
            "ParentIndexNumber": 1, "IndexNumber": 4, "PremiereDate": "2002-10-22T00:00:00Z",
            "ProviderIds": {"Imdb": "tt0627523"},
            "MediaSources": [{"Path": "/media/tv/8 Simple Rules/S01E04.mkv", "Container": "mkv", "Size": 734003200,
                "MediaStreams": [
                    {"Type": "Video", "Codec": "h264", "Profile": "High", "Width": 1920, "Height": 1080, "RealFrameRate": 23.976},
                    {"Type": "Audio", "Codec": "ac3", "Language": "eng", "ChannelLayout": "5.1", "SampleRate": 48000, "IsDefault": true},
                    {"Type": "Subtitle", "Codec": "subrip", "Language": "eng", "IsExternal": true}
                ]}]
        }))
        .unwrap();
        let rows = info_rows(&item);
        let find = |label: &str| rows.iter().find(|r| r.label == label).map(|r| r.value.to_string());
        assert_eq!(find("Number").as_deref(), Some("Season 1, episode 4"));
        assert_eq!(find("Name").as_deref(), Some("S01E04.mkv"));
        assert_eq!(find("Folder").as_deref(), Some("/media/tv/8 Simple Rules"));
        assert_eq!(find("Resolution").as_deref(), Some("1920 × 1080 (1080p)"));
        assert_eq!(find("Codec").as_deref(), Some("H.264 High"));
        assert!(rows.iter().any(|r| r.heading && r.label == "AUDIO · 1 TRACK"));
        let english: Vec<String> = rows.iter().filter(|r| r.label == "English").map(|r| r.value.to_string()).collect();
        assert_eq!(english, ["Dolby Digital · 5.1 · 48 kHz · default", "SRT · separate file"]);
        assert_eq!(find("Listed on").as_deref(), Some("IMDb tt0627523"));
    }
}
