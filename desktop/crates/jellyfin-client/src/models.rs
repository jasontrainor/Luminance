//! Trimmed data types for the parts of the Jellyfin API the TV UI uses.
//!
//! Every field is optional or defaulted and unknown fields are ignored, so server upgrades that
//! add or drop fields don't break parsing. Field names follow the server's PascalCase JSON.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Jellyfin time unit: 100 ns. `TICKS_PER_SECOND` ticks make one second.
pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// Convert server ticks to seconds.
pub fn ticks_to_seconds(ticks: i64) -> f64 {
    ticks as f64 / TICKS_PER_SECOND as f64
}

/// Convert seconds to server ticks.
pub fn seconds_to_ticks(seconds: f64) -> i64 {
    (seconds * TICKS_PER_SECOND as f64).round() as i64
}

/// `GET /System/Info/Public`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct PublicSystemInfo {
    /// Server's display name.
    pub server_name: Option<String>,
    /// Server version, e.g. "10.11.0".
    pub version: Option<String>,
    /// Server id (stable).
    pub id: Option<String>,
    /// Product name, normally "Jellyfin Server".
    pub product_name: Option<String>,
    /// Address the server thinks it is reachable at on the LAN.
    pub local_address: Option<String>,
    /// False on a brand-new server that still needs setup.
    pub startup_wizard_completed: Option<bool>,
}

/// One entry of `GET /Users/Public` (users shown on the login screen).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct PublicUser {
    /// User name.
    pub name: String,
    /// User id.
    pub id: String,
    /// Avatar tag, if the user has one (`ImageType::Primary` on the user id via `/Users/{id}/Images`).
    pub primary_image_tag: Option<String>,
    /// Whether a password is set.
    pub has_password: Option<bool>,
}

/// State of a Quick Connect request.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct QuickConnectState {
    /// Code to show to the user; they enter it in another signed-in Jellyfin app.
    pub code: String,
    /// Secret this client keeps and polls with.
    pub secret: String,
    /// True once the user approved the code.
    pub authenticated: bool,
}

/// Image kinds served by `/Items/{id}/Images/{kind}`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageType {
    /// Poster / cover / episode still.
    Primary,
    /// Wide background art.
    Backdrop,
    /// Landscape thumbnail (16:9 art with title).
    Thumb,
    /// Transparent title logo.
    Logo,
    /// Banner.
    Banner,
    /// Clear art.
    Art,
    /// Disc art.
    Disc,
    /// Chapter image.
    Chapter,
}

impl ImageType {
    /// Name as used in URLs and `ImageTags` keys.
    pub fn as_str(self) -> &'static str {
        match self {
            ImageType::Primary => "Primary",
            ImageType::Backdrop => "Backdrop",
            ImageType::Thumb => "Thumb",
            ImageType::Logo => "Logo",
            ImageType::Banner => "Banner",
            ImageType::Art => "Art",
            ImageType::Disc => "Disc",
            ImageType::Chapter => "Chapter",
        }
    }
}

/// Per-user state of an item.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    /// Watched.
    pub played: bool,
    /// Resume position in ticks (0 = start).
    pub playback_position_ticks: i64,
    /// 0..100, when the server computed it.
    pub played_percentage: Option<f64>,
    /// Favourite.
    pub is_favorite: bool,
    /// For series/seasons/folders: number of unwatched children.
    pub unplayed_item_count: Option<i32>,
    /// Number of times played.
    pub play_count: Option<i32>,
    /// When last played (ISO 8601).
    pub last_played_date: Option<String>,
}

/// A link the server offers for an item.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct ExternalUrl {
    /// Site name, e.g. "IMDb".
    pub name: Option<String>,
    /// Full address.
    pub url: Option<String>,
}

/// A cast or crew member.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Person {
    /// Name.
    pub name: Option<String>,
    /// Person item id (for their image).
    pub id: Option<String>,
    /// Character name for actors.
    pub role: Option<String>,
    /// "Actor", "Director", "Writer", "GuestStar", ...
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    /// Primary image tag.
    pub primary_image_tag: Option<String>,
}

/// One audio/video/subtitle stream of a media source.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaStream {
    /// Stream index as used by `AudioStreamIndex` / `SubtitleStreamIndex`.
    pub index: i32,
    /// "Audio", "Video", "Subtitle", "EmbeddedImage", ...
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    /// Codec, e.g. "h264", "eac3", "subrip".
    pub codec: Option<String>,
    /// ISO 639 language code.
    pub language: Option<String>,
    /// Human-readable label the server builds, e.g. "English - Dolby Digital+ - 5.1 - Default".
    pub display_title: Option<String>,
    /// Title tag from the file.
    pub title: Option<String>,
    /// Audio channel count.
    pub channels: Option<i32>,
    /// e.g. "5.1".
    pub channel_layout: Option<String>,
    /// Default flag.
    pub is_default: bool,
    /// Forced subtitles.
    pub is_forced: bool,
    /// SDH subtitles.
    pub is_hearing_impaired: bool,
    /// Sidecar file next to the video (not inside the container).
    pub is_external: bool,
    /// Text (vs bitmap) subtitles.
    pub is_text_subtitle_stream: bool,
    /// How the server will deliver this subtitle ("Embed", "External", "Encode", "Hls", "Drop").
    pub delivery_method: Option<String>,
    /// URL (server-relative) for an externally delivered subtitle.
    pub delivery_url: Option<String>,
    /// File path on the server (external subtitles); used only for the file extension.
    pub path: Option<String>,
    /// Video height.
    pub height: Option<i32>,
    /// Video width.
    pub width: Option<i32>,
    /// Bit rate.
    pub bit_rate: Option<i64>,
    /// "SDR", "HDR10", "DOVI", ...
    pub video_range_type: Option<String>,
    /// Codec profile, e.g. "Main 10", "High".
    pub profile: Option<String>,
    /// Bits per sample, e.g. 10.
    pub bit_depth: Option<i32>,
    /// Frames per second.
    pub real_frame_rate: Option<f32>,
    /// Audio sample rate in Hz.
    pub sample_rate: Option<i32>,
}

impl MediaStream {
    /// Best label for menus.
    pub fn label(&self) -> String {
        self.display_title
            .clone()
            .or_else(|| self.title.clone())
            .or_else(|| self.language.clone())
            .unwrap_or_else(|| format!("{} {}", self.kind.as_deref().unwrap_or("Track"), self.index))
    }

    /// True for `Type == "Audio"`.
    pub fn is_audio(&self) -> bool {
        self.kind.as_deref() == Some("Audio")
    }

    /// True for `Type == "Subtitle"`.
    pub fn is_subtitle(&self) -> bool {
        self.kind.as_deref() == Some("Subtitle")
    }

    /// True for `Type == "Video"`.
    pub fn is_video(&self) -> bool {
        self.kind.as_deref() == Some("Video")
    }
}

/// A playable version (file) of an item.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaSource {
    /// Media source id (pass as `mediaSourceId`).
    pub id: Option<String>,
    /// Version name.
    pub name: Option<String>,
    /// Container, e.g. "mkv" or "mov,mp4,m4a".
    pub container: Option<String>,
    /// Where the file is on the server.
    pub path: Option<String>,
    /// File size in bytes.
    pub size: Option<i64>,
    /// Total bitrate.
    pub bitrate: Option<i64>,
    /// Duration in ticks.
    pub run_time_ticks: Option<i64>,
    /// File ETag (cache buster for stream URLs).
    #[serde(rename = "ETag")]
    pub etag: Option<String>,
    /// Server allows playing the file as-is.
    pub supports_direct_play: bool,
    /// Server allows streaming the file as-is (remux not needed).
    pub supports_direct_stream: bool,
    /// Server can transcode it.
    pub supports_transcoding: bool,
    /// Server-relative URL to use when transcoding was chosen.
    pub transcoding_url: Option<String>,
    /// All streams of the file.
    pub media_streams: Vec<MediaStream>,
    /// Audio stream the server picked by user preference.
    pub default_audio_stream_index: Option<i32>,
    /// Subtitle stream the server picked by user preference (-1 = none).
    pub default_subtitle_stream_index: Option<i32>,
    /// True if intro/outro segments exist.
    pub has_segments: bool,
    /// Live TV: the stream the server opened for this source.
    pub live_stream_id: Option<String>,
    /// Live TV: a stream without an end.
    pub is_infinite_stream: bool,
}

/// A chapter marker.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Chapter {
    /// Start in ticks.
    pub start_position_ticks: i64,
    /// Chapter name.
    pub name: Option<String>,
    /// Image tag (`ImageType::Chapter` with `imageIndex`).
    pub image_tag: Option<String>,
}

impl Chapter {
    /// Start in seconds.
    pub fn start_seconds(&self) -> f64 {
        ticks_to_seconds(self.start_position_ticks)
    }
}

/// Trickplay (seek preview) tile set description for one width.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct TrickplayInfo {
    /// Thumbnail width.
    pub width: i32,
    /// Thumbnail height.
    pub height: i32,
    /// Thumbnails per tile row.
    pub tile_width: i32,
    /// Thumbnail rows per tile.
    pub tile_height: i32,
    /// Total number of thumbnails.
    pub thumbnail_count: i32,
    /// Milliseconds between thumbnails.
    pub interval: i32,
    /// Bandwidth.
    pub bandwidth: i32,
}

/// An item (movie, series, season, episode, library view, folder, ...), trimmed to what the UI needs.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    /// Item id.
    pub id: String,
    /// Display name.
    pub name: Option<String>,
    /// Kind: "Movie", "Series", "Season", "Episode", "CollectionFolder", "BoxSet", ...
    #[serde(rename = "Type")]
    pub item_type: Option<String>,
    /// "Video", "Audio", "Unknown", ...
    pub media_type: Option<String>,
    /// For episodes/seasons.
    pub series_name: Option<String>,
    /// For episodes/seasons.
    pub series_id: Option<String>,
    /// For episodes.
    pub season_id: Option<String>,
    /// For episodes.
    pub season_name: Option<String>,
    /// Episode number (or season number for seasons).
    pub index_number: Option<i32>,
    /// Last episode number for multi-episode files.
    pub index_number_end: Option<i32>,
    /// Season number for episodes.
    pub parent_index_number: Option<i32>,
    /// Year.
    pub production_year: Option<i32>,
    /// ISO date.
    pub premiere_date: Option<String>,
    /// Plot.
    pub overview: Option<String>,
    /// Duration in ticks.
    pub run_time_ticks: Option<i64>,
    /// e.g. 7.8.
    pub community_rating: Option<f32>,
    /// e.g. "TV-Y7".
    pub official_rating: Option<String>,
    /// Genres.
    pub genres: Vec<String>,
    /// Taglines.
    pub taglines: Vec<String>,
    /// Cast and crew (the detail call keeps directors/writers and the first 12 cast members).
    pub people: Vec<Person>,
    /// Pages about the item elsewhere (IMDb, TheMovieDb, ...), as the server builds them.
    pub external_urls: Vec<ExternalUrl>,
    /// Ids at metadata providers: "Imdb" → "tt0115108", "Tmdb", "Tvdb", ...
    pub provider_ids: HashMap<String, String>,
    /// Image kind name → tag, for this item's own images.
    pub image_tags: HashMap<String, String>,
    /// Backdrop tags (index 0 is the main one).
    pub backdrop_image_tags: Vec<String>,
    /// Item whose backdrop to use when this item has none.
    pub parent_backdrop_item_id: Option<String>,
    /// Tags for `parent_backdrop_item_id`.
    pub parent_backdrop_image_tags: Vec<String>,
    /// Item whose logo to use.
    pub parent_logo_item_id: Option<String>,
    /// Tag for `parent_logo_item_id`.
    pub parent_logo_image_tag: Option<String>,
    /// Item whose thumb to use.
    pub parent_thumb_item_id: Option<String>,
    /// Tag for `parent_thumb_item_id`.
    pub parent_thumb_image_tag: Option<String>,
    /// Item whose primary image to use.
    pub parent_primary_image_item_id: Option<String>,
    /// Tag for `parent_primary_image_item_id`.
    pub parent_primary_image_tag: Option<String>,
    /// Series poster tag (on episodes/seasons; the image is on `series_id`).
    pub series_primary_image_tag: Option<String>,
    /// Series thumb tag (on episodes/seasons).
    pub series_thumb_image_tag: Option<String>,
    /// Width / height of the primary image.
    pub primary_image_aspect_ratio: Option<f64>,
    /// Image kind name → (tag → BlurHash), for instant placeholders.
    pub image_blur_hashes: HashMap<String, HashMap<String, String>>,
    /// Per-user state.
    pub user_data: Option<UserData>,
    /// Folder (series, season, library, box set).
    pub is_folder: Option<bool>,
    /// For library views: "movies", "tvshows", "music", ...
    pub collection_type: Option<String>,
    /// Number of children.
    pub child_count: Option<i32>,
    /// Versions / files (detail only).
    pub media_sources: Vec<MediaSource>,
    /// Streams of the default version (detail only).
    pub media_streams: Vec<MediaStream>,
    /// Chapters (detail only).
    pub chapters: Vec<Chapter>,
    /// Media source id → width → trickplay tile info (detail only).
    pub trickplay: HashMap<String, HashMap<String, TrickplayInfo>>,
    /// Server-computed loudness normalization gain in dB (track/album gain), if scanned.
    pub normalization_gain: Option<f32>,
    /// When the item was added.
    pub date_created: Option<String>,
    /// "Continuing" / "Ended" for series.
    pub status: Option<String>,
    /// Trailers on the web (YouTube and the like).
    pub remote_trailers: Vec<MediaUrl>,
    /// Number of trailer files next to the item.
    pub local_trailer_count: Option<i32>,
    /// Number of extras (behind the scenes, deleted scenes, …).
    pub special_feature_count: Option<i32>,
    /// Live TV channel number.
    pub channel_number: Option<String>,
    /// Live TV: what's on the channel now.
    pub current_program: Option<Box<Item>>,
    /// Live TV programme times (ISO 8601).
    pub start_date: Option<String>,
    /// End of a programme.
    pub end_date: Option<String>,
    /// Entry id inside a playlist (for removing it).
    pub playlist_item_id: Option<String>,
    /// For extras: "BehindTheScenes", "DeletedScene", "Featurette", …
    pub extra_type: Option<String>,
    /// Studios (films) or networks (shows) (detail only).
    pub studios: Vec<NameId>,
}

/// A name with an id (studios).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct NameId {
    /// Display name.
    pub name: Option<String>,
    /// Item id.
    pub id: Option<String>,
}

/// A link with a name (remote trailers).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaUrl {
    /// Address.
    pub url: Option<String>,
    /// Title.
    pub name: Option<String>,
}

/// A subtitle file the server can download from a provider (OpenSubtitles, …).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct RemoteSubtitle {
    /// Provider's id, passed back to download it.
    pub id: String,
    /// File name.
    pub name: Option<String>,
    /// "Open Subtitles", …
    pub provider_name: Option<String>,
    /// "srt", "ass", …
    pub format: Option<String>,
    /// Rating out of 10.
    pub community_rating: Option<f32>,
    /// Times downloaded.
    pub download_count: Option<i64>,
    /// Matches this exact file.
    pub is_hash_match: Option<bool>,
    /// Language (ISO 639-2).
    #[serde(rename = "ThreeLetterISOLanguageName")]
    pub language: Option<String>,
}

/// Another Jellyfin client session that can be controlled (send to device).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct SessionInfo {
    /// Session id.
    pub id: String,
    /// "Living room TV".
    pub device_name: Option<String>,
    /// App name ("Jellyfin Android TV").
    pub client: Option<String>,
    /// Device id (to leave out this app).
    pub device_id: Option<String>,
    /// Accepts remote control.
    pub supports_remote_control: bool,
    /// What it's playing.
    pub now_playing_item: Option<Box<Item>>,
}

/// A SyncPlay group.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct SyncPlayGroup {
    /// Group id.
    pub group_id: String,
    /// Name.
    pub group_name: Option<String>,
    /// "Idle", "Waiting", "Paused", "Playing".
    pub state: Option<String>,
    /// User names in the group.
    pub participants: Vec<String>,
}

/// One page of `GET /Items`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ItemsPage {
    /// Items in this page.
    pub items: Vec<Item>,
    /// Total matching items on the server.
    pub total: u32,
    /// Index of the first item of this page.
    pub start: u32,
}

/// Server wire format for paged results.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct QueryResult<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
    #[serde(default)]
    pub total_record_count: u32,
    #[serde(default)]
    pub start_index: u32,
}

impl Item {
    fn kind_is(&self, k: &str) -> bool {
        self.item_type.as_deref() == Some(k)
    }

    /// Duration in seconds.
    pub fn runtime_seconds(&self) -> Option<f64> {
        self.run_time_ticks.filter(|t| *t > 0).map(ticks_to_seconds)
    }

    /// Resume position in seconds (0 when not started).
    pub fn resume_seconds(&self) -> f64 {
        self.user_data
            .as_ref()
            .map(|u| ticks_to_seconds(u.playback_position_ticks))
            .unwrap_or(0.0)
    }

    /// Watched fraction 0..1 for progress bars (0 when not started; 1 when played and not resuming).
    pub fn progress(&self) -> f32 {
        let Some(ud) = &self.user_data else { return 0.0 };
        if ud.playback_position_ticks > 0 {
            if let Some(rt) = self.run_time_ticks.filter(|t| *t > 0) {
                return (ud.playback_position_ticks as f64 / rt as f64).clamp(0.0, 1.0) as f32;
            }
            if let Some(p) = ud.played_percentage {
                return (p / 100.0).clamp(0.0, 1.0) as f32;
            }
        }
        if ud.played { 1.0 } else { 0.0 }
    }

    /// True if the user has watched it.
    pub fn is_played(&self) -> bool {
        self.user_data.as_ref().is_some_and(|u| u.played)
    }

    /// True if the user marked it a favourite.
    pub fn is_favorite(&self) -> bool {
        self.user_data.as_ref().is_some_and(|u| u.is_favorite)
    }

    /// "S1E1" (or "S1E1-E2", or "E5" without season) for episodes; None otherwise.
    pub fn episode_label(&self) -> Option<String> {
        if !self.kind_is("Episode") {
            return None;
        }
        let ep = self.index_number?;
        let mut s = match self.parent_index_number {
            Some(season) => format!("S{season}E{ep}"),
            None => format!("E{ep}"),
        };
        if let Some(end) = self.index_number_end.filter(|e| *e > ep) {
            s.push_str(&format!("-E{end}"));
        }
        Some(s)
    }

    fn own_image(&self, kind: ImageType) -> Option<(String, String)> {
        self.image_tags
            .get(kind.as_str())
            .map(|t| (self.id.clone(), t.clone()))
    }

    /// Backdrop as (item id, tag): own, else the parent's/series'.
    pub fn backdrop(&self) -> Option<(String, String)> {
        if let Some(t) = self.backdrop_image_tags.first() {
            return Some((self.id.clone(), t.clone()));
        }
        match (&self.parent_backdrop_item_id, self.parent_backdrop_image_tags.first()) {
            (Some(id), Some(t)) => Some((id.clone(), t.clone())),
            _ => None,
        }
    }

    /// Logo as (item id, tag): own, else the parent's/series'.
    pub fn logo(&self) -> Option<(String, String)> {
        self.own_image(ImageType::Logo).or_else(|| {
            match (&self.parent_logo_item_id, &self.parent_logo_image_tag) {
                (Some(id), Some(t)) => Some((id.clone(), t.clone())),
                _ => None,
            }
        })
    }

    /// Landscape art as (item id, tag, kind): own thumb, parent thumb, series thumb, else a backdrop.
    pub fn thumb(&self) -> Option<(String, String, ImageType)> {
        if let Some((id, t)) = self.own_image(ImageType::Thumb) {
            return Some((id, t, ImageType::Thumb));
        }
        if let (Some(id), Some(t)) = (&self.parent_thumb_item_id, &self.parent_thumb_image_tag) {
            return Some((id.clone(), t.clone(), ImageType::Thumb));
        }
        if let (Some(id), Some(t)) = (&self.series_id, &self.series_thumb_image_tag) {
            return Some((id.clone(), t.clone(), ImageType::Thumb));
        }
        self.backdrop().map(|(id, t)| (id, t, ImageType::Backdrop))
    }

    /// Primary image (poster / still) as (item id, tag): own, else parent's, else the series poster.
    pub fn primary(&self) -> Option<(String, String)> {
        if let Some(x) = self.own_image(ImageType::Primary) {
            return Some(x);
        }
        if let (Some(id), Some(t)) = (&self.parent_primary_image_item_id, &self.parent_primary_image_tag) {
            return Some((id.clone(), t.clone()));
        }
        match (&self.series_id, &self.series_primary_image_tag) {
            (Some(id), Some(t)) => Some((id.clone(), t.clone())),
            _ => None,
        }
    }

    /// BlurHash for an image tag, for drawing a placeholder before the image loads.
    pub fn blur_hash(&self, kind: ImageType, tag: &str) -> Option<&str> {
        self.image_blur_hashes
            .get(kind.as_str())
            .and_then(|m| m.get(tag))
            .map(String::as_str)
    }

    /// True if this item can be handed to the player (not a folder/series/season).
    pub fn is_playable(&self) -> bool {
        if self.is_folder == Some(true) {
            return false;
        }
        match self.media_type.as_deref() {
            Some("Video") | Some("Audio") => true,
            Some("Unknown") | None => matches!(
                self.item_type.as_deref(),
                Some("Movie" | "Episode" | "Video" | "MusicVideo" | "Trailer" | "Audio" | "AudioBook" | "Recording")
            ),
            _ => false,
        }
    }

    /// Audio streams of the item (detail only).
    pub fn audio_streams(&self) -> impl Iterator<Item = &MediaStream> {
        self.media_streams.iter().filter(|s| s.is_audio())
    }

    /// Subtitle streams of the item (detail only).
    pub fn subtitle_streams(&self) -> impl Iterator<Item = &MediaStream> {
        self.media_streams.iter().filter(|s| s.is_subtitle())
    }
}

/// Kind of a media segment.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentType {
    /// Opening titles.
    Intro,
    /// End credits.
    Outro,
    /// "Previously on".
    Recap,
    /// Preview of the next episode.
    Preview,
    /// Advert break.
    Commercial,
    /// Anything else.
    #[serde(other)]
    Unknown,
}

/// A skippable segment of an item, in seconds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MediaSegment {
    /// Segment kind.
    pub kind: SegmentType,
    /// Start in seconds.
    pub start: f64,
    /// End in seconds.
    pub end: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MediaSegmentDto {
    #[serde(rename = "Type")]
    pub kind: SegmentType,
    #[serde(default)]
    pub start_ticks: i64,
    #[serde(default)]
    pub end_ticks: i64,
}

/// How the stream reaches the player.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayMethod {
    /// The file as-is.
    #[default]
    DirectPlay,
    /// Remuxed by the server.
    DirectStream,
    /// Transcoded by the server.
    Transcode,
}

/// Options for [`crate::JellyfinClient::playback_info`].
#[derive(Clone, Debug, Default)]
pub struct PlaybackOptions {
    /// Version to play (None = server default).
    pub media_source_id: Option<String>,
    /// Start position in ticks (used for transcodes; direct play seeks in mpv).
    pub start_ticks: Option<i64>,
    /// Audio track.
    pub audio_stream_index: Option<i32>,
    /// Subtitle track (-1 = off).
    pub subtitle_stream_index: Option<i32>,
    /// Bitrate cap in bits/s (None = unlimited, which allows direct play of anything).
    pub max_streaming_bitrate: Option<i64>,
    /// Force the server to transcode (disables direct play/stream).
    pub force_transcode: bool,
}

/// Result of [`crate::JellyfinClient::playback_info`]: everything needed to start mpv and report progress.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackInfo {
    /// Item being played.
    pub item_id: String,
    /// Session id to send with every playback report.
    pub play_session_id: Option<String>,
    /// The chosen version.
    pub media_source: MediaSource,
    /// Absolute URL with auth (`ApiKey=`) that mpv can open directly.
    pub url: String,
    /// How the server will deliver it.
    pub play_method: PlayMethod,
    /// Every version of the item: (media source id, name).
    pub versions: Vec<(String, String)>,
}

/// A playback report (start / progress / stopped). Build one per tick from the player state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackReport {
    /// Item playing.
    pub item_id: String,
    /// Version playing.
    pub media_source_id: Option<String>,
    /// From [`PlaybackInfo::play_session_id`].
    pub play_session_id: Option<String>,
    /// Current position in ticks (see [`seconds_to_ticks`]).
    pub position_ticks: i64,
    /// Paused.
    pub is_paused: bool,
    /// Muted.
    pub is_muted: bool,
    /// Volume 0..100.
    pub volume_level: Option<i32>,
    /// Current audio track.
    pub audio_stream_index: Option<i32>,
    /// Current subtitle track (-1 = off).
    pub subtitle_stream_index: Option<i32>,
    /// From [`PlaybackInfo::play_method`].
    pub play_method: PlayMethod,
    /// Only used by `report_stopped`: playback ended because of an error.
    pub failed: bool,
}

/// Sort direction for [`ItemsQuery`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    /// A→Z, oldest first.
    #[default]
    Ascending,
    /// Z→A, newest first.
    Descending,
}

/// Parameters for [`crate::JellyfinClient::items`]. Values are server names
/// (e.g. `include_item_types: vec!["Movie".into()]`, `sort_by: vec!["SortName".into()]`,
/// `filters: vec!["IsUnplayed".into()]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemsQuery {
    /// Library / folder to list.
    pub parent_id: Option<String>,
    /// `BaseItemKind` names to include.
    pub include_item_types: Vec<String>,
    /// Search the whole subtree instead of direct children.
    pub recursive: bool,
    /// `ItemSortBy` names.
    pub sort_by: Vec<String>,
    /// Sort direction (None = server default).
    pub sort_order: Option<SortOrder>,
    /// First index.
    pub start: u32,
    /// Page size (None = all).
    pub limit: Option<u32>,
    /// Name search.
    pub search_term: Option<String>,
    /// `ItemFilter` names: IsPlayed, IsUnplayed, IsFavorite, IsResumable, ...
    pub filters: Vec<String>,
    /// Genre names.
    pub genres: Vec<String>,
    /// Tag names.
    pub tags: Vec<String>,
    /// Production years.
    pub years: Vec<i32>,
    /// Parental ratings (`OfficialRating` values such as "PG-13").
    pub official_ratings: Vec<String>,
    /// `VideoType` names: VideoFile, Iso, Dvd, BluRay.
    pub video_types: Vec<String>,
    /// `SeriesStatus` names: Continuing, Ended, Unreleased.
    pub series_status: Vec<String>,
    /// HD (true) or SD (false); None for either.
    pub is_hd: Option<bool>,
    /// 4K or not.
    pub is_4k: Option<bool>,
    /// 3D or not.
    pub is_3d: Option<bool>,
    /// Has subtitles or not.
    pub has_subtitles: Option<bool>,
    /// Has a trailer or not.
    pub has_trailer: Option<bool>,
    /// Has special features (extras) or not.
    pub has_special_feature: Option<bool>,
    /// Has a theme song or not.
    pub has_theme_song: Option<bool>,
    /// Has a theme video or not.
    pub has_theme_video: Option<bool>,
    /// Names starting with this (sort name).
    pub name_starts_with: Option<String>,
    /// Names sorting before this (sort name); `Some("A")` lists names starting with digits/symbols.
    pub name_less_than: Option<String>,
    /// Only items with this person in them.
    pub person_ids: Vec<String>,
    /// Only items from this studio or network.
    pub studio_ids: Vec<String>,
    /// Names sorting at or after this (sort name).
    pub name_starts_with_or_greater: Option<String>,
    /// Only these items.
    pub ids: Vec<String>,
    /// Extra fields instead of the usual list fields (None keeps the usual ones).
    pub fields: Option<String>,
    /// Leave images out (for lookups whose results aren't shown).
    pub no_images: bool,
}

/// The values a library's items use, for building filter choices.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemFilterValues {
    /// Genre names.
    #[serde(default)]
    pub genres: Vec<String>,
    /// Tag names.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Parental ratings.
    #[serde(default)]
    pub official_ratings: Vec<String>,
    /// Production years.
    #[serde(default)]
    pub years: Vec<i32>,
}
