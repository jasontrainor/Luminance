//! HTTP / WebSocket server, pairing and per-connection logic.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State as AxState};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::SinkExt;
use futures_util::stream::{SplitSink, StreamExt};
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use crate::protocol::{
    BrowseRequest, CLIENT_MESSAGE_TYPES, ClientMessage, ErrorCode, PROTO_VERSION, PlaybackAction,
    ServerMessage, State,
};
use crate::store::{Store, ct_eq, new_pin};
use crate::{
    Config, Error, Event, ImageSource, MAX_PIN_TRIES, MDNS_SERVICE_TYPE, PIN_LIFETIME,
    RemoteCommand, RemoteHandle,
};

/// Minimum spacing of position-only state updates per remote.
const POSITION_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum accepted WebSocket message size (room for a profile picture in base64).
const MAX_MESSAGE_SIZE: usize = 2 * 1024 * 1024;
/// Largest profile picture accepted, decoded.
const MAX_PROFILE_IMAGE: usize = 1_500_000;

enum Outbound {
    Msg(Box<ServerMessage>),
    Close,
}

struct ConnEntry {
    /// Set while the connection is paired.
    device_id: Option<String>,
    /// Sent `pair_request` and waits for the PIN.
    wants_pin: bool,
    tx: mpsc::UnboundedSender<Outbound>,
}

struct PinSession {
    pin: String,
    wrong: u32,
    generation: u64,
}

pub(crate) struct Inner {
    pub(crate) port: u16,
    name: String,
    pub(crate) store: Store,
    pub(crate) state_tx: watch::Sender<State>,
    events: mpsc::UnboundedSender<Event>,
    images: Arc<dyn ImageSource>,
    browse_timeout: Duration,
    idle_timeout: Duration,
    pin: Mutex<Option<PinSession>>,
    pin_generation: AtomicU64,
    conns: Mutex<HashMap<u64, ConnEntry>>,
    next_conn: AtomicU64,
    shutdown_tx: watch::Sender<bool>,
    server_task: Mutex<Option<JoinHandle<()>>>,
    mdns: Mutex<Option<(mdns_sd::ServiceDaemon, String)>>,
}

pub(crate) async fn start(
    config: Config,
    images: Arc<dyn ImageSource>,
) -> Result<(RemoteHandle, mpsc::UnboundedReceiver<Event>), Error> {
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.port)))
            .await
            .map_err(|source| Error::Bind {
                port: config.port,
                source,
            })?;
    let port = listener.local_addr()?.port();
    let store = Store::load(config.pairing_file.clone());
    let (events, events_rx) = mpsc::unbounded_channel();
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let inner = Arc::new(Inner {
        port,
        name: config.display_name.clone(),
        store,
        state_tx: watch::Sender::new(State::default()),
        events,
        images,
        browse_timeout: config.browse_timeout,
        idle_timeout: config.idle_timeout,
        pin: Mutex::new(None),
        pin_generation: AtomicU64::new(0),
        conns: Mutex::new(HashMap::new()),
        next_conn: AtomicU64::new(1),
        shutdown_tx,
        server_task: Mutex::new(None),
        mdns: Mutex::new(None),
    });

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/health", get(health))
        .route("/image/{item_id}", get(image))
        .with_state(inner.clone());
    let task = tokio::spawn(async move {
        let result = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.wait_for(|v| *v).await;
            })
            .await;
        if let Err(e) = result {
            eprintln!("remote-server: server error: {e}");
        }
    });
    *inner.server_task.lock().unwrap() = Some(task);

    if config.advertise_mdns {
        match advertise(&config, port) {
            Ok(m) => *inner.mdns.lock().unwrap() = Some(m),
            Err(e) => eprintln!("remote-server: mDNS advertising failed: {e}"),
        }
    }

    Ok((RemoteHandle { inner }, events_rx))
}

fn advertise(
    config: &Config,
    port: u16,
) -> Result<(mdns_sd::ServiceDaemon, String), mdns_sd::Error> {
    // The mDNS host name follows the display name when there is one: on Android the
    // system hostname is just "localhost".
    let base = if config.display_name.is_empty() {
        crate::default_display_name()
    } else {
        config.display_name.clone()
    };
    let host: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let instance = if config.display_name.is_empty() {
        host.clone()
    } else {
        config.display_name.clone()
    };
    let props = [
        ("name", config.display_name.as_str()),
        ("id", config.instance_id.as_str()),
        ("proto", "1"),
    ];
    let info = mdns_sd::ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance,
        &format!("{host}.local."),
        "",
        port,
        &props[..],
    )?
    .enable_addr_auto();
    let fullname = info.get_fullname().to_owned();
    let daemon = mdns_sd::ServiceDaemon::new()?;
    // Announce IPv4 only: Android's resolver hands apps a single address, and an IPv6
    // link-local one (fe80::…%wlan0) is awkward or unusable for the remote.
    daemon.disable_interface(mdns_sd::IfKind::IPv6)?;
    daemon.register(info)?;
    Ok((daemon, fullname))
}

impl Inner {
    fn emit(&self, event: Event) {
        // The app may have dropped the receiver; nothing to do then.
        let _ = self.events.send(event);
    }

    // ---- pairing ------------------------------------------------------------------------

    /// Starts a PIN session (or re-shows the active one) for `conn`.
    fn pair_request(self: &Arc<Self>, conn: u64) {
        let mut pin = self.pin.lock().unwrap();
        if let Some(entry) = self.conns.lock().unwrap().get_mut(&conn) {
            entry.wants_pin = true;
        }
        let generation = self.pin_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let code = match pin.as_mut() {
            Some(s) => {
                s.generation = generation;
                s.pin.clone()
            }
            None => {
                let code = new_pin();
                *pin = Some(PinSession {
                    pin: code.clone(),
                    wrong: 0,
                    generation,
                });
                code
            }
        };
        self.emit(Event::ShowPairingPin(Some(code)));
        self.schedule_pin_expiry(generation);
    }

    fn schedule_pin_expiry(self: &Arc<Self>, generation: u64) {
        let weak: Weak<Self> = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(PIN_LIFETIME).await;
            if let Some(inner) = weak.upgrade() {
                inner.clear_pin_if(|s| s.generation == generation);
            }
        });
    }

    /// Ends the PIN session if `pred` holds; hides the PIN.
    fn clear_pin_if(&self, pred: impl FnOnce(&PinSession) -> bool) {
        let mut pin = self.pin.lock().unwrap();
        if pin.as_ref().is_some_and(pred) {
            *pin = None;
            for entry in self.conns.lock().unwrap().values_mut() {
                entry.wants_pin = false;
            }
            self.emit(Event::ShowPairingPin(None));
        }
    }

    /// Checks a PIN. On success stores the device and returns its new token.
    fn pair_confirm(
        self: &Arc<Self>,
        conn: u64,
        device_id: &str,
        device_name: &str,
        attempt: &str,
    ) -> Result<String, (ErrorCode, String)> {
        let mut pin = self.pin.lock().unwrap();
        let wants = self
            .conns
            .lock()
            .unwrap()
            .get(&conn)
            .is_some_and(|e| e.wants_pin);
        let Some(session) = pin.as_mut().filter(|_| wants) else {
            return Err((
                ErrorCode::BadPin,
                "No PIN is shown; send pair_request first".to_owned(),
            ));
        };
        if attempt.len() == 4 && ct_eq(&session.pin, attempt) {
            *pin = None;
            for entry in self.conns.lock().unwrap().values_mut() {
                entry.wants_pin = false;
            }
            self.emit(Event::ShowPairingPin(None));
            drop(pin);
            return Ok(self.store.pair(device_id, device_name));
        }
        session.wrong += 1;
        if session.wrong >= MAX_PIN_TRIES {
            let generation = self.pin_generation.fetch_add(1, Ordering::Relaxed) + 1;
            let code = new_pin();
            *session = PinSession {
                pin: code.clone(),
                wrong: 0,
                generation,
            };
            self.emit(Event::ShowPairingPin(Some(code)));
            self.schedule_pin_expiry(generation);
            return Err((
                ErrorCode::PairingLocked,
                "Too many wrong PINs; a new PIN is shown on the TV".to_owned(),
            ));
        }
        let left = MAX_PIN_TRIES - session.wrong;
        Err((
            ErrorCode::BadPin,
            format!(
                "Wrong PIN, {left} {} left",
                if left == 1 { "try" } else { "tries" }
            ),
        ))
    }

    // ---- connection registry -------------------------------------------------------------

    fn register(&self, tx: mpsc::UnboundedSender<Outbound>) -> u64 {
        let id = self.next_conn.fetch_add(1, Ordering::Relaxed);
        self.conns.lock().unwrap().insert(
            id,
            ConnEntry {
                device_id: None,
                wants_pin: false,
                tx,
            },
        );
        id
    }

    /// Marks `conn` as paired with `device_id`, replacing any older connection of the same
    /// device (which is closed without a disconnect event).
    fn mark_paired(&self, conn: u64, device_id: &str, device_name: &str) {
        let mut conns = self.conns.lock().unwrap();
        let mut was_connected = false;
        for (id, entry) in conns.iter_mut() {
            if *id != conn && entry.device_id.as_deref() == Some(device_id) {
                was_connected = true;
                entry.device_id = None;
                let _ = entry.tx.send(Outbound::Close);
            }
        }
        if let Some(entry) = conns.get_mut(&conn) {
            entry.device_id = Some(device_id.to_owned());
        }
        drop(conns);
        if !was_connected {
            self.emit(Event::DeviceConnected {
                device_id: device_id.to_owned(),
                device_name: device_name.to_owned(),
            });
        }
    }

    /// Marks `conn` as no longer paired; emits a disconnect if it was the device's last one.
    fn mark_unpaired(&self, conn: u64) {
        let mut conns = self.conns.lock().unwrap();
        let Some(device_id) = conns.get_mut(&conn).and_then(|e| e.device_id.take()) else {
            return;
        };
        let still = conns
            .values()
            .any(|e| e.device_id.as_deref() == Some(device_id.as_str()));
        drop(conns);
        if !still {
            self.emit(Event::DeviceDisconnected { device_id });
        }
    }

    fn unregister(&self, conn: u64) {
        self.mark_unpaired(conn);
        let entry = self.conns.lock().unwrap().remove(&conn);
        if entry.is_some_and(|e| e.wants_pin) {
            let others = self.conns.lock().unwrap().values().any(|e| e.wants_pin);
            if !others {
                self.clear_pin_if(|_| true);
            }
        }
    }

    pub(crate) fn forget_device(&self, device_id: &str) {
        self.store.forget(device_id);
        for entry in self.conns.lock().unwrap().values() {
            if entry.device_id.as_deref() == Some(device_id) {
                let _ = entry.tx.send(Outbound::Msg(Box::new(ServerMessage::error(
                    ErrorCode::NotPaired,
                    "This remote was removed on the desktop",
                    None,
                ))));
                let _ = entry.tx.send(Outbound::Close);
            }
        }
    }

    pub(crate) async fn shutdown(&self) {
        self.shutdown_tx.send_replace(true);
        let mdns = self.mdns.lock().unwrap().take();
        if let Some((daemon, fullname)) = mdns {
            if let Ok(rx) = daemon.unregister(&fullname) {
                let _ =
                    tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(1)))
                        .await;
            }
            let _ = daemon.shutdown();
        }
        let task = self.server_task.lock().unwrap().take();
        if let Some(task) = task {
            let _ = task.await;
        }
        // Give the WebSocket tasks a moment to close and report disconnects.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.conns.lock().unwrap().is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

// ---- HTTP handlers -------------------------------------------------------------------------

async fn health(AxState(inner): AxState<Arc<Inner>>) -> impl IntoResponse {
    axum::Json(serde_json::json!({ "ok": true, "proto": PROTO_VERSION, "name": inner.name }))
}

#[derive(Deserialize)]
struct ImageQuery {
    #[serde(rename = "type")]
    image_type: Option<String>,
    w: Option<u32>,
    token: Option<String>,
}

async fn image(
    AxState(inner): AxState<Arc<Inner>>,
    Path(item_id): Path<String>,
    Query(q): Query<ImageQuery>,
) -> Response {
    if !q.token.as_deref().is_some_and(|t| inner.store.check_any(t)) {
        return (StatusCode::UNAUTHORIZED, "invalid or missing token").into_response();
    }
    let image_type = q.image_type.unwrap_or_else(|| "Primary".to_owned());
    let valid = |s: &str| {
        !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if !valid(&image_type) || !valid(&item_id) {
        return (StatusCode::BAD_REQUEST, "bad item id or image type").into_response();
    }
    let width = q.w.unwrap_or(400).clamp(32, 1920);
    match inner.images.fetch(item_id, image_type, width).await {
        Some((bytes, content_type)) => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "private, max-age=86400".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "no such image").into_response(),
    }
}

async fn ws_handler(ws: WebSocketUpgrade, AxState(inner): AxState<Arc<Inner>>) -> Response {
    ws.max_message_size(MAX_MESSAGE_SIZE)
        .on_upgrade(move |socket| Connection::run(inner, socket))
}

// ---- WebSocket connection ------------------------------------------------------------------

enum Phase {
    /// Waiting for `hello`.
    New,
    /// Said hello, not paired.
    Unpaired {
        device_id: String,
        device_name: String,
    },
    /// Paired.
    Paired {
        device_id: String,
        device_name: String,
    },
}

enum Flow {
    Continue,
    Close,
}

struct Connection {
    inner: Arc<Inner>,
    id: u64,
    sink: SplitSink<WebSocket, Message>,
    tx: mpsc::UnboundedSender<Outbound>,
    phase: Phase,
    state_rx: Option<watch::Receiver<State>>,
    last_state: Option<State>,
    last_state_at: Instant,
    state_deadline: Option<Instant>,
}

impl Connection {
    async fn run(inner: Arc<Inner>, socket: WebSocket) {
        let (sink, mut stream) = socket.split();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let id = inner.register(tx.clone());
        let mut shutdown = inner.shutdown_tx.subscribe();
        let idle_timeout = inner.idle_timeout;
        let mut conn = Connection {
            inner,
            id,
            sink,
            tx,
            phase: Phase::New,
            state_rx: None,
            last_state: None,
            last_state_at: Instant::now(),
            state_deadline: None,
        };
        let mut idle = Instant::now() + idle_timeout;
        loop {
            let flow = tokio::select! {
                _ = async { let _ = shutdown.wait_for(|v| *v).await; } => Flow::Close,
                _ = sleep_until(idle) => Flow::Close,
                msg = stream.next() => match msg {
                    Some(Ok(msg)) => {
                        idle = Instant::now() + idle_timeout;
                        match msg {
                            Message::Text(text) => conn.on_text(text.as_str()).await,
                            Message::Binary(_) => {
                                conn.send(ServerMessage::error(
                                    ErrorCode::BadRequest,
                                    "Binary frames are not supported",
                                    None,
                                ))
                                .await
                            }
                            Message::Close(_) => Flow::Close,
                            Message::Ping(_) | Message::Pong(_) => Flow::Continue,
                        }
                    }
                    _ => Flow::Close,
                },
                out = rx.recv() => match out {
                    Some(Outbound::Msg(m)) => conn.send(*m).await,
                    Some(Outbound::Close) | None => Flow::Close,
                },
                changed = async {
                    match conn.state_rx.as_mut() {
                        Some(rx) => rx.changed().await,
                        None => std::future::pending().await,
                    }
                } => match changed {
                    Ok(()) => conn.push_state(false).await,
                    // Sender gone: the server is shutting down.
                    Err(_) => Flow::Close,
                },
                _ = async {
                    match conn.state_deadline {
                        Some(d) => sleep_until(d).await,
                        None => std::future::pending().await,
                    }
                } => conn.push_state(false).await,
            };
            if let Flow::Close = flow {
                break;
            }
        }
        let _ = conn.sink.send(Message::Close(None)).await;
        conn.inner.unregister(conn.id);
    }

    async fn send(&mut self, msg: ServerMessage) -> Flow {
        let text = match serde_json::to_string(&msg) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("remote-server: cannot encode message: {e}");
                return Flow::Continue;
            }
        };
        match self.sink.send(Message::Text(text.into())).await {
            Ok(()) => Flow::Continue,
            Err(_) => Flow::Close,
        }
    }

    /// Sends the current state if it differs from the last one sent, throttling
    /// position-only changes. `force` sends it regardless.
    async fn push_state(&mut self, force: bool) -> Flow {
        let Some(rx) = self.state_rx.as_mut() else {
            return Flow::Continue;
        };
        let current = rx.borrow_and_update().clone();
        let now = Instant::now();
        if !force {
            match &self.last_state {
                Some(last) if *last == current => {
                    self.state_deadline = None;
                    return Flow::Continue;
                }
                Some(last) if only_position_differs(last, &current) => {
                    let due = self.last_state_at + POSITION_INTERVAL;
                    if now < due {
                        self.state_deadline = Some(due);
                        return Flow::Continue;
                    }
                }
                _ => {}
            }
        }
        self.state_deadline = None;
        self.last_state = Some(current.clone());
        self.last_state_at = now;
        self.send(ServerMessage::State(current)).await
    }

    async fn on_text(&mut self, text: &str) -> Flow {
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                return self
                    .send(ServerMessage::error(
                        ErrorCode::BadRequest,
                        format!("Invalid JSON: {e}"),
                        None,
                    ))
                    .await;
            }
        };
        let request_id = value
            .get("request_id")
            .and_then(|r| r.as_str())
            .map(str::to_owned);
        let Some(kind) = value.get("type").and_then(|t| t.as_str()) else {
            return self
                .send(ServerMessage::error(
                    ErrorCode::BadRequest,
                    "Expected a JSON object with a string \"type\"",
                    request_id,
                ))
                .await;
        };
        if !CLIENT_MESSAGE_TYPES.contains(&kind) {
            let message = format!("Unknown message type \"{kind}\"");
            return self
                .send(ServerMessage::error(
                    ErrorCode::UnknownType,
                    message,
                    request_id,
                ))
                .await;
        }
        let msg: ClientMessage = match serde_json::from_value(value) {
            Ok(m) => m,
            Err(e) => {
                return self
                    .send(ServerMessage::error(
                        ErrorCode::BadRequest,
                        format!("Invalid message: {e}"),
                        request_id,
                    ))
                    .await;
            }
        };
        self.on_message(msg).await
    }

    async fn on_message(&mut self, msg: ClientMessage) -> Flow {
        match msg {
            ClientMessage::Ping => return self.send(ServerMessage::Pong).await,
            ClientMessage::Hello {
                device_id,
                device_name,
                token,
            } => return self.on_hello(device_id, device_name, token).await,
            _ => {}
        }
        let (device_id, device_name) = match &self.phase {
            Phase::New => {
                self.send(ServerMessage::error(
                    ErrorCode::NotPaired,
                    "hello must be the first message",
                    None,
                ))
                .await;
                return Flow::Close;
            }
            Phase::Unpaired {
                device_id,
                device_name,
            }
            | Phase::Paired {
                device_id,
                device_name,
            } => (device_id.clone(), device_name.clone()),
        };
        match msg {
            ClientMessage::PairRequest => {
                self.inner.pair_request(self.id);
                return self.send(ServerMessage::PairPrompt).await;
            }
            ClientMessage::PairConfirm { pin } => {
                return match self
                    .inner
                    .pair_confirm(self.id, &device_id, &device_name, &pin)
                {
                    Ok(token) => {
                        if let Flow::Close = self.send(ServerMessage::Paired { token }).await {
                            return Flow::Close;
                        }
                        self.become_paired(device_id, device_name).await
                    }
                    Err((code, message)) => {
                        self.send(ServerMessage::error(code, message, None)).await
                    }
                };
            }
            _ => {}
        }
        if !matches!(self.phase, Phase::Paired { .. }) {
            return self
                .send(ServerMessage::error(
                    ErrorCode::NotPaired,
                    "Pair this remote first",
                    None,
                ))
                .await;
        }
        let command = match msg {
            ClientMessage::GetState => return self.push_state(true).await,
            ClientMessage::Browse(request) => return self.on_browse(request).await,
            ClientMessage::Details { request_id, item_id, played, favorite } => {
                return self.on_details(request_id, item_id, played, favorite).await;
            }
            ClientMessage::Settings { request_id, page } => {
                return self.on_settings(request_id, page, None).await;
            }
            ClientMessage::SettingsChange { request_id, page, id, value } => {
                let change = crate::SettingChange { id, value };
                return self.on_settings(request_id, Some(page), Some(change)).await;
            }
            ClientMessage::PlaybackInfo { request_id } => {
                let (reply, answer) = oneshot::channel();
                return self
                    .forward(Event::PlaybackInfo { reply }, request_id, answer, |request_id, info| {
                        ServerMessage::PlaybackInfoResult { request_id, info }
                    })
                    .await;
            }
            ClientMessage::Sound { request_id } => {
                let (reply, answer) = oneshot::channel();
                let event = Event::Sound { change: Default::default(), reply };
                return self
                    .forward(event, request_id, answer, |request_id, sound| ServerMessage::SoundResult { request_id, sound })
                    .await;
            }
            ClientMessage::SetSound { request_id, values, reset, profile, action, name, bypass } => {
                if values.values().any(|v| !v.is_finite()) {
                    return self
                        .send(ServerMessage::error(ErrorCode::BadRequest, "Values must be numbers", Some(request_id)))
                        .await;
                }
                let (reply, answer) = oneshot::channel();
                let event = Event::Sound { change: crate::SoundChange { values, reset, profile, action, name, bypass }, reply };
                return self
                    .forward(event, request_id, answer, |request_id, sound| ServerMessage::SoundResult { request_id, sound })
                    .await;
            }
            ClientMessage::SetProfileImage { request_id, data, content_type } => {
                return self.on_profile_image(request_id, data, content_type).await;
            }
            ClientMessage::Nav { action } => RemoteCommand::Nav(action),
            ClientMessage::Text { text, submit } => RemoteCommand::Text { text, submit },
            ClientMessage::Playback { action, value } => {
                let is_seek = matches!(
                    action,
                    PlaybackAction::SeekRelative | PlaybackAction::SeekAbsolute
                );
                if is_seek && !value.is_some_and(f64::is_finite) {
                    return self
                        .send(ServerMessage::error(
                            ErrorCode::BadRequest,
                            "Seeks need a numeric value",
                            None,
                        ))
                        .await;
                }
                RemoteCommand::Playback { action, value }
            }
            ClientMessage::SetVolume { level } => {
                if level > 100 {
                    return self
                        .send(ServerMessage::error(
                            ErrorCode::BadRequest,
                            "level must be 0-100",
                            None,
                        ))
                        .await;
                }
                RemoteCommand::SetVolume(level)
            }
            ClientMessage::SetMute { muted } => RemoteCommand::SetMute(muted),
            ClientMessage::SetAudioPreset { preset } => RemoteCommand::SetAudioPreset(preset),
            ClientMessage::SetAudioTrack { index } => RemoteCommand::SetAudioTrack(index),
            ClientMessage::SetSubtitleTrack { index } => RemoteCommand::SetSubtitleTrack(index),
            ClientMessage::PlayItem { item_id, resume } => {
                RemoteCommand::PlayItem { item_id, resume }
            }
            ClientMessage::Hello { .. }
            | ClientMessage::Ping
            | ClientMessage::PairRequest
            | ClientMessage::PairConfirm { .. } => unreachable!("handled above"),
        };
        self.inner.emit(Event::Command(command));
        Flow::Continue
    }

    async fn on_hello(
        &mut self,
        device_id: String,
        device_name: String,
        token: Option<String>,
    ) -> Flow {
        if device_id.is_empty() {
            return self
                .send(ServerMessage::error(
                    ErrorCode::BadRequest,
                    "device_id must not be empty",
                    None,
                ))
                .await;
        }
        // A repeated hello starts over.
        self.inner.mark_unpaired(self.id);
        self.state_rx = None;
        self.state_deadline = None;
        self.last_state = None;
        let paired = token
            .as_deref()
            .is_some_and(|t| self.inner.store.check(&device_id, t));
        if paired {
            self.inner.store.rename(&device_id, &device_name);
        }
        self.phase = Phase::Unpaired {
            device_id: device_id.clone(),
            device_name: device_name.clone(),
        };
        let welcome = ServerMessage::Welcome {
            proto: PROTO_VERSION,
            name: self.inner.name.clone(),
            paired,
        };
        if let Flow::Close = self.send(welcome).await {
            return Flow::Close;
        }
        if paired {
            self.become_paired(device_id, device_name).await
        } else {
            Flow::Continue
        }
    }

    async fn become_paired(&mut self, device_id: String, device_name: String) -> Flow {
        self.inner.mark_paired(self.id, &device_id, &device_name);
        self.phase = Phase::Paired {
            device_id,
            device_name,
        };
        self.state_rx = Some(self.inner.state_tx.subscribe());
        self.push_state(true).await
    }

    async fn on_browse(&mut self, request: BrowseRequest) -> Flow {
        let request_id = request.request_id.clone();
        if request.limit.is_some_and(|l| !(1..=200).contains(&l)) {
            return self
                .send(ServerMessage::error(
                    ErrorCode::BadRequest,
                    "limit must be 1-200",
                    Some(request_id),
                ))
                .await;
        }
        let (reply, answer) = oneshot::channel();
        let event = Event::Browse { request, reply };
        self.forward(event, request_id, answer, |request_id, result| {
            ServerMessage::BrowseResult { request_id, result }
        })
        .await
    }

    async fn on_profile_image(&mut self, request_id: String, data: String, content_type: String) -> Flow {
        use base64::Engine;
        if !matches!(content_type.as_str(), "image/jpeg" | "image/png" | "image/webp") {
            return self
                .send(ServerMessage::error(ErrorCode::BadRequest, "Send a JPEG, PNG or WebP picture", Some(request_id)))
                .await;
        }
        let bytes = match base64::engine::general_purpose::STANDARD.decode(data.trim()) {
            Ok(b) if !b.is_empty() && b.len() <= MAX_PROFILE_IMAGE => b,
            Ok(b) if !b.is_empty() => {
                return self
                    .send(ServerMessage::error(ErrorCode::BadRequest, "That picture is too big (1.5 MB at most)", Some(request_id)))
                    .await;
            }
            _ => {
                return self
                    .send(ServerMessage::error(ErrorCode::BadRequest, "The picture didn't arrive whole", Some(request_id)))
                    .await;
            }
        };
        let (reply, answer) = oneshot::channel();
        let event = Event::SetProfileImage { bytes, content_type, reply };
        self.forward(event, request_id, answer, |request_id, message| ServerMessage::ProfileImageResult { request_id, message })
            .await
    }

    async fn on_details(
        &mut self,
        request_id: String,
        item_id: String,
        played: Option<bool>,
        favorite: Option<bool>,
    ) -> Flow {
        let (reply, answer) = oneshot::channel();
        let event = Event::Details { item_id, played, favorite, reply };
        self.forward(event, request_id, answer, |request_id, item| {
            ServerMessage::DetailsResult { request_id, item: Box::new(item) }
        })
        .await
    }

    async fn on_settings(
        &mut self,
        request_id: String,
        page: Option<String>,
        change: Option<crate::SettingChange>,
    ) -> Flow {
        let (reply, answer) = oneshot::channel();
        let event = Event::Settings { page, change, reply };
        self.forward(event, request_id, answer, |request_id, page| {
            ServerMessage::SettingsResult { request_id, page }
        })
        .await
    }

    /// Hands a request to the app and sends its answer (or an error) when it comes.
    async fn forward<T: Send + 'static>(
        &mut self,
        event: Event,
        request_id: String,
        answer: oneshot::Receiver<Result<T, (ErrorCode, String)>>,
        wrap: fn(String, T) -> ServerMessage,
    ) -> Flow {
        if self.inner.events.send(event).is_err() {
            return self
                .send(ServerMessage::error(
                    ErrorCode::Unavailable,
                    "The desktop app is not listening",
                    Some(request_id),
                ))
                .await;
        }
        let tx = self.tx.clone();
        let wait = self.inner.browse_timeout;
        tokio::spawn(async move {
            let msg = match timeout(wait, answer).await {
                Ok(Ok(Ok(result))) => wrap(request_id, result),
                Ok(Ok(Err((code, message)))) => {
                    ServerMessage::error(code, message, Some(request_id))
                }
                Ok(Err(_)) => ServerMessage::error(
                    ErrorCode::Unavailable,
                    "The desktop dropped the request",
                    Some(request_id),
                ),
                Err(_) => ServerMessage::error(
                    ErrorCode::Unavailable,
                    "The desktop did not answer in time",
                    Some(request_id),
                ),
            };
            let _ = tx.send(Outbound::Msg(Box::new(msg)));
        });
        Flow::Continue
    }
}

/// True if both states are playing the same thing and differ only in `position`.
fn only_position_differs(a: &State, b: &State) -> bool {
    match (&a.now_playing, &b.now_playing) {
        (Some(x), Some(y)) if a.screen == b.screen && x.position != y.position => {
            let mut y = y.clone();
            y.position = x.position;
            *x == y
        }
        _ => false,
    }
}
