//! LAN server for the Luminance Android remote.
//!
//! The desktop app starts a [`RemoteServer`]; remotes find it over mDNS
//! (`_luminance._tcp.local.`), pair once with a PIN shown on the TV and then control the
//! desktop over a WebSocket at `/ws`. The protocol is described in `protocol/PROTOCOL.md`
//! and its serde types live in [`protocol`].
//!
//! The app receives [`Event`]s (commands, browse requests that it must answer, PIN display
//! requests, connect/disconnect notices) and pushes its state with [`RemoteHandle::set_state`].

pub mod protocol;
mod server;
mod store;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

pub use protocol::{
    AudioPresetName, BrowseItem, BrowsePath, BrowseRequest, BrowseResult, BrowseRow, Details,
    DetailsLink, DetailsPerson, ErrorCode, InfoRow, InfoSection, PlaybackInfoPage, SettingKind, SoundControl, SoundControlKind, SoundMeter, SoundPage, SettingOption, SettingRow, SettingsPage,
    NavAction, NowPlaying, PlaybackAction, Screen, State, TextField, Track,
};
pub use store::{PairedDevice, generate_instance_id};

/// Default TCP port of the remote server.
pub const DEFAULT_PORT: u16 = 47800;
/// mDNS service type advertised by the desktop.
pub const MDNS_SERVICE_TYPE: &str = "_luminance._tcp.local.";
/// How long a pairing PIN stays valid.
pub const PIN_LIFETIME: Duration = Duration::from_secs(120);
/// Wrong PIN attempts before the PIN is replaced.
pub const MAX_PIN_TRIES: u32 = 5;

/// Server configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// TCP port, [`DEFAULT_PORT`] by default; 0 picks a free port.
    pub port: u16,
    /// Name shown on the remote (default: the hostname).
    pub display_name: String,
    /// Stable id of this desktop (advertised as the mDNS `id` TXT record).
    pub instance_id: String,
    /// JSON file holding the paired devices; written atomically, mode 0600.
    pub pairing_file: PathBuf,
    /// Advertise `_luminance._tcp.local.` with TXT `name`, `id`, `proto=1`.
    pub advertise_mdns: bool,
    /// How long to wait for the app to answer a browse request (10 s by default).
    pub browse_timeout: Duration,
    /// A connection that sends nothing for this long is dropped (45 s by default).
    pub idle_timeout: Duration,
}

impl Config {
    /// Defaults: port 47800, hostname as display name, mDNS on, 10 s browse timeout,
    /// 45 s idle timeout.
    pub fn new(instance_id: impl Into<String>, pairing_file: impl Into<PathBuf>) -> Self {
        Config {
            port: DEFAULT_PORT,
            display_name: default_display_name(),
            instance_id: instance_id.into(),
            pairing_file: pairing_file.into(),
            advertise_mdns: true,
            browse_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(45),
        }
    }
}

/// The machine's hostname, or `"Luminance desktop"` if it cannot be read.
pub fn default_display_name() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "Luminance desktop".to_owned())
}

/// A command from a paired remote, for the app to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteCommand {
    /// D-pad / controller press.
    Nav(NavAction),
    /// Replace the text of the field in use; `submit` accepts it, like Enter.
    Text { text: String, submit: bool },
    /// Transport control. `value` (seconds) is always set for the two seek actions.
    Playback {
        action: PlaybackAction,
        value: Option<f64>,
    },
    /// Volume 0–100.
    SetVolume(u8),
    SetMute(bool),
    SetAudioPreset(AudioPresetName),
    /// Jellyfin stream index.
    SetAudioTrack(i64),
    /// Jellyfin stream index, `None` = subtitles off.
    SetSubtitleTrack(Option<i64>),
    PlayItem {
        item_id: String,
        resume: bool,
    },
}

/// Reply channel for [`Event::Browse`]. On error the remote gets `error {code, message, request_id}`.
pub type BrowseReply = oneshot::Sender<Result<BrowseResult, (ErrorCode, String)>>;

/// Reply channel for [`Event::Details`].
pub type DetailsReply = oneshot::Sender<Result<Details, (ErrorCode, String)>>;

/// Reply channel for [`Event::PlaybackInfo`].
pub type PlaybackInfoReply = oneshot::Sender<Result<PlaybackInfoPage, (ErrorCode, String)>>;

/// A `set_sound` (empty for `sound`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundChange {
    pub values: std::collections::BTreeMap<String, f64>,
    pub reset: Option<String>,
    pub profile: Option<String>,
    pub action: Option<String>,
    pub name: Option<String>,
    pub bypass: Option<bool>,
}

impl SoundChange {
    pub fn is_empty(&self) -> bool {
        *self == SoundChange::default()
    }
}

/// Reply channel for [`Event::Sound`].
pub type SoundReply = oneshot::Sender<Result<SoundPage, (ErrorCode, String)>>;

/// Reply channel for [`Event::SetProfileImage`]: a message for the user.
pub type ProfileImageReply = oneshot::Sender<Result<String, (ErrorCode, String)>>;

/// Reply channel for [`Event::Settings`].
pub type SettingsReply = oneshot::Sender<Result<SettingsPage, (ErrorCode, String)>>;

/// A change asked for in `settings_change`.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingChange {
    pub id: String,
    pub value: Option<String>,
}

/// Something the app has to know about or act on.
#[derive(Debug)]
pub enum Event {
    /// A command from a paired remote. (`get_state` is answered by the server itself.)
    Command(RemoteCommand),
    /// A browse request. Answer through `reply` within the browse timeout, or the remote gets
    /// `error {code: "unavailable"}`.
    Browse {
        request: BrowseRequest,
        reply: BrowseReply,
    },
    /// A details request, answered like [`Event::Browse`].
    Details {
        item_id: String,
        /// Mark it watched / unwatched first.
        played: Option<bool>,
        /// Mark it a favourite or not first.
        favorite: Option<bool>,
        reply: DetailsReply,
    },
    /// A settings page, after `change` if there is one. Answer like [`Event::Browse`].
    Settings {
        page: Option<String>,
        change: Option<SettingChange>,
        reply: SettingsReply,
    },
    /// Technical details of what's playing, answered like [`Event::Browse`].
    PlaybackInfo { reply: PlaybackInfoReply },
    /// The Custom sound, after setting `values` (control id → value) if any, `reset` (a
    /// section or `all`) first. A change makes Custom the sound in use. Answer like
    /// [`Event::Browse`].
    Sound {
        change: SoundChange,
        reply: SoundReply,
    },
    /// A new profile picture for the signed-in Jellyfin account (already decoded from
    /// base64 and checked for size and type). Answer like [`Event::Browse`].
    SetProfileImage {
        bytes: Vec<u8>,
        content_type: String,
        reply: ProfileImageReply,
    },
    /// `Some(pin)`: show the PIN on the TV. `None`: hide it (paired, expired after 2 minutes,
    /// or the remote that asked went away).
    ShowPairingPin(Option<String>),
    /// A paired remote connected.
    DeviceConnected {
        device_id: String,
        device_name: String,
    },
    /// A paired remote disconnected (or was forgotten).
    DeviceDisconnected { device_id: String },
}

/// Boxed future returned by [`ImageSource::fetch`].
pub type ImageFuture = Pin<Box<dyn Future<Output = Option<(Vec<u8>, String)>> + Send>>;

/// Where `/image/{item_id}` gets its bytes (the app fetches them from Jellyfin).
pub trait ImageSource: Send + Sync + 'static {
    /// Returns the image bytes and their content type, or `None` (404).
    /// `image_type` is a Jellyfin image type (`Primary`, `Backdrop`, `Thumb`, `Logo`, ...);
    /// `width` is already clamped to 32..=1920.
    fn fetch(&self, item_id: String, image_type: String, width: u32) -> ImageFuture;
}

/// Errors from [`RemoteServer::start`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The TCP port could not be bound.
    #[error("cannot listen on port {port}: {source}")]
    Bind {
        port: u16,
        #[source]
        source: std::io::Error,
    },
    /// Other I/O failure.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// Entry point; see [`RemoteServer::start`].
pub struct RemoteServer;

impl RemoteServer {
    /// Binds `0.0.0.0:{port}`, loads the paired devices, starts advertising over mDNS (if
    /// enabled; a failure there is reported on stderr but is not fatal) and serves until
    /// [`RemoteHandle::shutdown`].
    pub async fn start(
        config: Config,
        images: Arc<dyn ImageSource>,
    ) -> Result<(RemoteHandle, mpsc::UnboundedReceiver<Event>), Error> {
        server::start(config, images).await
    }
}

/// Handle to a running server. Cheap to clone.
#[derive(Clone)]
pub struct RemoteHandle {
    inner: Arc<server::Inner>,
}

impl RemoteHandle {
    /// The port the server listens on.
    pub fn port(&self) -> u16 {
        self.inner.port
    }

    /// Publishes the desktop state to all paired remotes. Changes other than the playback
    /// position go out immediately; position-only changes at most once per second per remote
    /// (the latest position is always delivered eventually).
    pub fn set_state(&self, state: State) {
        self.inner.state_tx.send_if_modified(|cur| {
            if *cur == state {
                false
            } else {
                *cur = state;
                true
            }
        });
    }

    /// The last state passed to [`set_state`](Self::set_state).
    pub fn state(&self) -> State {
        self.inner.state_tx.borrow().clone()
    }

    /// All paired remotes.
    pub fn paired_devices(&self) -> Vec<PairedDevice> {
        self.inner.store.list()
    }

    /// Unpairs a remote and disconnects it if connected.
    pub fn forget_device(&self, device_id: &str) {
        self.inner.forget_device(device_id);
    }

    /// Stops the server: closes all connections, stops mDNS and frees the port.
    pub async fn shutdown(&self) {
        self.inner.shutdown().await;
    }
}
