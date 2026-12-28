//! Serde types for every message of the desktop <-> remote protocol, version 1.
//!
//! See `protocol/PROTOCOL.md` and `protocol/schema.json` in the repository root; the schema is
//! the source of truth. Every message is one JSON object in a WebSocket text frame with a
//! snake_case `"type"` field. Optional fields serialize as `null` and may be missing on input;
//! unknown fields are ignored.

use serde::{Deserialize, Serialize};

/// Protocol version sent in `welcome` and `/health`.
pub const PROTO_VERSION: u32 = 1;

/// Every `type` a remote may send. Used to tell `unknown_type` apart from `bad_request`.
pub const CLIENT_MESSAGE_TYPES: &[&str] = &[
    "hello",
    "pair_request",
    "pair_confirm",
    "ping",
    "nav",
    "text",
    "playback",
    "set_volume",
    "set_mute",
    "set_audio_preset",
    "set_audio_track",
    "set_subtitle_track",
    "browse",
    "details",
    "settings",
    "settings_change",
    "playback_info",
    "sound",
    "set_sound",
    "set_profile_image",
    "play_item",
    "get_state",
];

/// A message from the remote to the desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// First message of every connection.
    Hello {
        device_id: String,
        device_name: String,
        /// Pair token from an earlier `paired`, if any.
        #[serde(default)]
        token: Option<String>,
    },
    /// Ask the desktop to show a PIN on the TV.
    PairRequest,
    /// The PIN the user typed on the remote.
    PairConfirm { pin: String },
    /// Keep-alive; answered by `pong`.
    Ping,
    /// D-pad / controller press.
    Nav { action: NavAction },
    /// Replace the text of the field in use; `submit` accepts it, like Enter.
    Text {
        text: String,
        #[serde(default)]
        submit: bool,
    },
    /// Transport control.
    Playback {
        action: PlaybackAction,
        /// Seconds, for the seek actions.
        #[serde(default)]
        value: Option<f64>,
    },
    /// Player volume, 0–100.
    SetVolume { level: u8 },
    /// Mute or unmute.
    SetMute { muted: bool },
    /// Compressor preset.
    SetAudioPreset { preset: AudioPresetName },
    /// Select an audio track (Jellyfin stream index).
    SetAudioTrack { index: i64 },
    /// Select a subtitle track (Jellyfin stream index) or `None` for off.
    SetSubtitleTrack {
        #[serde(default)]
        index: Option<i64>,
    },
    /// Browse the library; answered by `browse_result` or `error` with the same `request_id`.
    Browse(BrowseRequest),
    /// An item's details (cast, links); answered by `details_result` or `error`. With `played`
    /// or `favorite`, marks the item that way first.
    Details {
        request_id: String,
        item_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        played: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        favorite: Option<bool>,
    },
    /// A page of the desktop's settings (`page` omitted: the top page); answered by
    /// `settings_result` or `error`.
    Settings {
        request_id: String,
        #[serde(default)]
        page: Option<String>,
    },
    /// Changes one row of a settings page; answered by the page as it is afterwards.
    SettingsChange {
        request_id: String,
        page: String,
        id: String,
        /// Toggle: `true`/`false`. Choice: an option key. Stepper: `+1`/`-1`. Action: none.
        #[serde(default)]
        value: Option<String>,
    },
    /// Technical details of what's playing; answered by `playback_info_result`. The remote
    /// asks about once a second while it shows them.
    PlaybackInfo { request_id: String },
    /// The Custom sound's controls and the loudness meters; answered by `sound_result`. The
    /// remote asks a few times a second while it shows them.
    Sound { request_id: String },
    /// Changes the Custom sound, in this order: a profile `action` (`new`, `rename`, `delete`,
    /// `bind`, `unbind`, with `name` for new and rename), a switch to `profile`, `reset` (a
    /// section or `all` back to defaults), then `values` (control id → value). Anything but
    /// `bind`/`unbind`/`rename` alone makes Custom the sound in use. `bypass` turns A/B (the
    /// original sound) on or off. Answered by `sound_result`.
    SetSound {
        request_id: String,
        #[serde(default)]
        values: std::collections::BTreeMap<String, f64>,
        #[serde(default)]
        reset: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bypass: Option<bool>,
    },
    /// Sets the Jellyfin profile picture of the account signed in on the desktop; answered by
    /// `profile_image_result` or `error`.
    SetProfileImage {
        request_id: String,
        /// The picture, base64-encoded (at most 1.5 MB once decoded).
        data: String,
        /// `image/jpeg`, `image/png` or `image/webp`.
        content_type: String,
    },
    /// Play an item on the desktop.
    PlayItem { item_id: String, resume: bool },
    /// Ask for a `state` message.
    GetState,
}

/// A message from the desktop to the remote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Reply to `hello`.
    Welcome {
        /// Always [`PROTO_VERSION`].
        proto: u32,
        /// Desktop display name.
        name: String,
        /// Whether the hello token was valid.
        paired: bool,
    },
    /// A PIN is now shown on the TV.
    PairPrompt,
    /// Pairing succeeded; the remote stores the token.
    Paired { token: String },
    /// Current desktop state.
    State(State),
    /// Reply to `browse`.
    BrowseResult {
        request_id: String,
        #[serde(flatten)]
        result: BrowseResult,
    },
    /// Reply to `settings` and `settings_change`.
    SettingsResult {
        request_id: String,
        #[serde(flatten)]
        page: SettingsPage,
    },
    /// Reply to `details`.
    DetailsResult {
        request_id: String,
        /// Boxed: much bigger than the other messages.
        item: Box<Details>,
    },
    /// Reply to `playback_info`.
    PlaybackInfoResult {
        request_id: String,
        #[serde(flatten)]
        info: PlaybackInfoPage,
    },
    /// Reply to `sound` and `set_sound`.
    SoundResult {
        request_id: String,
        #[serde(flatten)]
        sound: SoundPage,
    },
    /// Reply to `set_profile_image`: what happened, to show the user.
    ProfileImageResult { request_id: String, message: String },
    /// Something went wrong.
    Error {
        code: ErrorCode,
        message: String,
        /// Set when the error answers a `browse` or `details`.
        #[serde(default)]
        request_id: Option<String>,
    },
    /// Reply to `ping`.
    Pong,
}

impl ServerMessage {
    /// Shorthand for an `error` message.
    pub fn error(code: ErrorCode, message: impl Into<String>, request_id: Option<String>) -> Self {
        ServerMessage::Error {
            code,
            message: message.into(),
            request_id,
        }
    }
}

/// `nav` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavAction {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Home,
    Menu,
}

/// `playback` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackAction {
    PlayPause,
    Play,
    Pause,
    Stop,
    /// Seek by `value` seconds (may be negative).
    SeekRelative,
    /// Seek to `value` seconds.
    SeekAbsolute,
    Next,
    Previous,
}

/// Audio compressor presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioPresetName {
    #[default]
    Off,
    Normalize,
    Night,
    DialogBoost,
    /// The user's own chain (`sound` / `set_sound`).
    Custom,
}

/// Which screen the desktop shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    #[default]
    Home,
    Library,
    Item,
    Player,
    Settings,
    Login,
}

/// Error codes of the `error` message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotPaired,
    BadPin,
    /// Too many wrong PINs; a new PIN is shown.
    PairingLocked,
    UnknownType,
    BadRequest,
    NotFound,
    /// E.g. not logged in to Jellyfin, or the desktop did not answer in time.
    Unavailable,
    Internal,
}

/// Desktop state, sent as the `state` message.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    pub screen: Screen,
    /// `None` when nothing is playing.
    pub now_playing: Option<NowPlaying>,
    /// The text field in use on the desktop, so the phone can offer its keyboard.
    #[serde(default)]
    pub text_field: Option<TextField>,
}

/// A text field in use on the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextField {
    /// What it's for: "Search", "Password", "New playlist's name".
    pub label: String,
    /// Its text now.
    pub text: String,
    /// Type it hidden (passwords).
    pub secret: bool,
}

/// What is playing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NowPlaying {
    pub item_id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    /// Seconds.
    pub position: f64,
    /// Seconds.
    pub duration: f64,
    pub paused: bool,
    /// 0–100.
    pub volume: u8,
    pub muted: bool,
    pub audio_preset: AudioPresetName,
    pub audio_tracks: Vec<Track>,
    pub subtitle_tracks: Vec<Track>,
}

/// An audio or subtitle track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Jellyfin stream index.
    pub index: i64,
    pub label: String,
    pub selected: bool,
}

/// `browse` `path` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowsePath {
    /// Rows: Continue Watching, Next Up, Latest per library. No `items`.
    Home,
    /// The user's libraries as `items`.
    Views,
    /// Children of `parent_id`, or a library-wide search with `search` and no `parent_id`.
    Items,
}

/// A `browse` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseRequest {
    pub request_id: String,
    pub path: BrowsePath,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub start: Option<u32>,
    /// 1–200.
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub search: Option<String>,
    /// How `items` of a library are ordered: `name` (the default), `added`, `year`,
    /// `release`, `rating`, `played`, `runtime` or `random`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    /// Reverses the sort's usual order (A→Z, newest first, highest first).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descending: Option<bool>,
    /// Only some of a library's `items`: `unwatched`, `watched`, `resumable` or `favourites`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// Also answer where each letter starts (`letters`), for an A–Z scroller. Only for the
    /// name sort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letters: Option<bool>,
}

/// The app's answer to a browse request (the wire `browse_result` without its `request_id`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BrowseResult {
    #[serde(default)]
    pub rows: Option<Vec<BrowseRow>>,
    #[serde(default)]
    pub items: Option<Vec<BrowseItem>>,
    /// Total number of children, for paging.
    #[serde(default)]
    pub total: Option<u64>,
    /// When asked for: the index of the first item filed under each letter (`#`, `A`…`Z`),
    /// only for letters that have items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letters: Option<std::collections::BTreeMap<String, u64>>,
}

/// A titled row of items (home screen).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseRow {
    pub title: String,
    pub items: Vec<BrowseItem>,
}

/// One library item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseItem {
    pub id: String,
    pub name: String,
    /// Jellyfin item type: `Movie`, `Series`, `Season`, `Episode`, `CollectionFolder`, ...
    #[serde(rename = "type")]
    pub item_type: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub runtime_seconds: Option<f64>,
    #[serde(default)]
    pub played: Option<bool>,
    /// 0–1 for partly watched items.
    #[serde(default)]
    pub progress: Option<f64>,
    /// Browse into it rather than play it.
    pub has_children: bool,
    /// Unwatched episodes, for a show or season.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unplayed: Option<u32>,
    /// Episode number (in its season), or season number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
    /// The story, for episodes only (so a season's list can show it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
}

impl BrowseItem {
    /// An item with only the required fields set.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        item_type: impl Into<String>,
        has_children: bool,
    ) -> Self {
        BrowseItem {
            id: id.into(),
            name: name.into(),
            item_type: item_type.into(),
            subtitle: None,
            year: None,
            runtime_seconds: None,
            played: None,
            progress: None,
            has_children,
            unplayed: None,
            index: None,
            overview: None,
        }
    }
}

/// An item's details for `details_result`. For an episode, `people` holds the episode's cast
/// and crew, then the show's regular cast (`show_cast`), and `links` the episode's then the show's.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Details {
    pub id: String,
    pub name: String,
    /// Jellyfin item type.
    #[serde(rename = "type")]
    pub item_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// First aired or released, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premiere_date: Option<String>,
    /// Age rating, e.g. `TV-PG`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_rating: Option<String>,
    /// Audience score out of 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community_rating: Option<f64>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub people: Vec<DetailsPerson>,
    #[serde(default)]
    pub links: Vec<DetailsLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tagline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    /// Where playback would resume, for a partly watched film or episode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_seconds: Option<f64>,
    /// 0–1 for partly watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    /// For a show: the episode Play starts (the next one to watch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_up: Option<Box<BrowseItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_id: Option<String>,
    /// Episode number, and its season's (`parent_index`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_index: Option<i32>,
    /// The item whose logo / backdrop picture to show (`/image/<id>?type=Logo|Backdrop`):
    /// its own, or for an episode often its show's. Missing when there's none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_id: Option<String>,
}

/// A cast or crew member. `id` is a Jellyfin item: its photo is `/image/<id>?type=Primary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailsPerson {
    pub id: String,
    pub name: String,
    /// Character, for actors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// `Actor`, `GuestStar`, `Director`, `Writer`, ...
    pub kind: String,
    /// Whether Jellyfin has a photo.
    pub has_image: bool,
    /// On an episode: one of the show's regular cast, not listed for the episode itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_cast: bool,
}

/// A page about the item elsewhere (IMDb, TMDB, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailsLink {
    pub name: String,
    pub url: String,
}

/// The Custom sound's controls, and the meters while something plays.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SoundPage {
    /// The sound in use.
    pub preset: AudioPresetName,
    pub playing: bool,
    pub controls: Vec<SoundControl>,
    /// Loudness before and after processing; `None` when nothing plays.
    #[serde(default)]
    pub meter: Option<SoundMeter>,
    /// The active profile's name, and every profile's.
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub profiles: Vec<String>,
    /// The output in use ("TV · HDMI"), when known.
    #[serde(default)]
    pub output: Option<String>,
    /// Whether the active profile is the one for that output.
    #[serde(default)]
    pub bound: bool,
    /// A/B: the original sound is playing.
    #[serde(default)]
    pub bypass: bool,
}

/// `sound` control kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundControlKind {
    #[default]
    Slider,
    /// Value 0 or 1.
    Toggle,
    /// Value is an index into `options`.
    Choice,
}

/// One Custom sound setting.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SoundControl {
    pub id: String,
    /// The stage it belongs to ("Compressor", "Equalizer"); groups controls.
    pub section: String,
    pub label: String,
    #[serde(default)]
    pub hint: String,
    pub kind: SoundControlKind,
    pub min: f64,
    pub max: f64,
    /// Values snap to multiples of this.
    pub step: f64,
    /// "dB", "ms", ":1", "%" or empty.
    #[serde(default)]
    pub unit: String,
    /// Draw the slider on a log scale (times).
    #[serde(default)]
    pub log: bool,
    pub value: f64,
    /// The value as the TV shows it ("−24 dB", "Auto", "Gentle").
    pub display: String,
    /// Names of a `choice`'s values.
    #[serde(default)]
    pub options: Vec<String>,
    /// False when it has no effect as things stand (its stage is off).
    pub active: bool,
}

/// Loudness readings in LUFS. Momentary is 400 ms, short-term 3 s.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SoundMeter {
    pub in_momentary: f64,
    pub out_momentary: f64,
    pub in_short: f64,
    pub out_short: f64,
    /// Loudness range (LU) of the original and of what's heard, once measured.
    #[serde(default)]
    pub range_in: Option<f64>,
    #[serde(default)]
    pub range_out: Option<f64>,
    /// Gain the show's levelling applies, dB.
    pub level_db: f64,
    /// Gain the loudness match applies after a matched sound, dB.
    pub match_db: f64,
    /// What the levelling is doing, in words.
    #[serde(default)]
    pub note: String,
}

/// Technical details of what's playing, section by section (Playback, Video, Audio, ...).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PlaybackInfoPage {
    /// False when nothing plays (then `sections` is empty).
    pub playing: bool,
    /// What's playing ("The Angry Beavers · S1E1").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub sections: Vec<InfoSection>,
}

/// A titled group of label/value rows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct InfoSection {
    pub title: String,
    pub rows: Vec<InfoRow>,
}

/// "Decoder" / "Hardware (nvdec)".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
}

/// A page of settings, as the desktop's Settings screen shows it (or the player's options).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SettingsPage {
    /// Page key: `top`, `audio`, ..., or `player` while something plays.
    pub id: String,
    pub title: String,
    /// The page Back goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub rows: Vec<SettingRow>,
}

/// One setting. What it holds depends on `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingRow {
    pub id: String,
    pub kind: SettingKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// Heading of the group this row starts.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// What it's set to, as text (all kinds but toggles).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// Toggles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Choices: the options, and the key of the current one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SettingOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// Links: the page they open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// `link` opens `page`; `toggle` flips; `choice` picks one of `options`; `action` does
/// something; `stepper` goes up or down a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Link,
    Toggle,
    Choice,
    Action,
    Stepper,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingOption {
    pub key: String,
    pub label: String,
}
