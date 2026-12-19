//! Shared helpers for the integration tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use remote_server::protocol::{ClientMessage, ServerMessage};
use remote_server::{Config, Event, ImageFuture, ImageSource, RemoteHandle, RemoteServer};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn protocol_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../protocol")
}

/// The compiled schema.json.
pub fn validator() -> &'static jsonschema::Validator {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    V.get_or_init(|| {
        let text = std::fs::read_to_string(protocol_dir().join("schema.json")).unwrap();
        let schema: Value = serde_json::from_str(&text).unwrap();
        jsonschema::validator_for(&schema).expect("schema.json compiles")
    })
}

/// Panics unless `v` validates against schema.json.
pub fn assert_valid(v: &Value) {
    let errors: Vec<String> = validator().iter_errors(v).map(|e| e.to_string()).collect();
    assert!(
        errors.is_empty(),
        "{v} does not match schema.json: {errors:?}"
    );
}

/// Records the widths it was asked for; serves a fixed body for item "img1".
#[derive(Default)]
pub struct TestImages {
    pub requests: Mutex<Vec<(String, String, u32)>>,
}

impl ImageSource for TestImages {
    fn fetch(&self, item_id: String, image_type: String, width: u32) -> ImageFuture {
        self.requests
            .lock()
            .unwrap()
            .push((item_id.clone(), image_type, width));
        Box::pin(async move {
            (item_id == "img1").then(|| (b"\x89PNGfake".to_vec(), "image/png".to_owned()))
        })
    }
}

pub fn test_config(pairing_file: &Path) -> Config {
    let mut c = Config::new("test-instance", pairing_file);
    c.port = 0;
    c.advertise_mdns = false;
    c.display_name = "Test desktop".into();
    c
}

pub struct Server {
    pub handle: RemoteHandle,
    pub events: UnboundedReceiver<Event>,
    pub images: Arc<TestImages>,
}

pub async fn start_with(config: Config) -> Server {
    let images = Arc::new(TestImages::default());
    let (handle, events) = RemoteServer::start(config, images.clone()).await.unwrap();
    Server {
        handle,
        events,
        images,
    }
}

pub async fn start(pairing_file: &Path) -> Server {
    start_with(test_config(pairing_file)).await
}

pub async fn connect(port: u16) -> Ws {
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws"))
        .await
        .unwrap();
    ws
}

/// Sends a typed message after checking it against the schema.
pub async fn send(ws: &mut Ws, msg: &ClientMessage) {
    let v = serde_json::to_value(msg).unwrap();
    assert_valid(&v);
    ws.send(Message::text(v.to_string())).await.unwrap();
}

/// Sends raw text (for malformed / invalid messages).
pub async fn send_raw(ws: &mut Ws, text: &str) {
    ws.send(Message::text(text.to_owned())).await.unwrap();
}

/// Next server message (within 5 s); checks it against the schema.
pub async fn recv(ws: &mut Ws) -> ServerMessage {
    recv_within(ws, Duration::from_secs(5))
        .await
        .expect("expected a message")
}

/// Next server message within `d`, or `None` on timeout. Panics if the socket closes.
pub async fn recv_within(ws: &mut Ws, d: Duration) -> Option<ServerMessage> {
    let deadline = tokio::time::Instant::now() + d;
    loop {
        let msg = match tokio::time::timeout_at(deadline, ws.next()).await {
            Err(_) => return None,
            Ok(m) => m,
        };
        match msg {
            Some(Ok(Message::Text(t))) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                assert_valid(&v);
                return Some(serde_json::from_value(v).unwrap());
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            other => panic!("expected a text message, got {other:?}"),
        }
    }
}

/// Waits until the server closes the socket (within 5 s).
pub async fn expect_closed(ws: &mut Ws) {
    let res = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(Message::Text(t))) => panic!("unexpected message before close: {t}"),
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(res.is_ok(), "socket was not closed");
}

/// Next event matching `pred` within 5 s; other events are discarded.
pub async fn wait_event(
    events: &mut UnboundedReceiver<Event>,
    pred: impl Fn(&Event) -> bool,
) -> Event {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let ev = events.recv().await.expect("event channel closed");
            if pred(&ev) {
                return ev;
            }
        }
    })
    .await
    .expect("timed out waiting for event")
}

/// Next event within `d`, if any.
pub async fn next_event_within(
    events: &mut UnboundedReceiver<Event>,
    d: Duration,
) -> Option<Event> {
    tokio::time::timeout(d, events.recv()).await.ok().flatten()
}

pub fn hello(device_id: &str, token: Option<&str>) -> ClientMessage {
    ClientMessage::Hello {
        device_id: device_id.into(),
        device_name: format!("Phone {device_id}"),
        token: token.map(str::to_owned),
    }
}

pub async fn wait_pin(events: &mut UnboundedReceiver<Event>) -> String {
    match wait_event(events, |e| matches!(e, Event::ShowPairingPin(Some(_)))).await {
        Event::ShowPairingPin(Some(pin)) => pin,
        _ => unreachable!(),
    }
}

/// Connects, pairs `device_id` and consumes the initial state. Returns the socket and token.
pub async fn pair(server: &mut Server, device_id: &str) -> (Ws, String) {
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello(device_id, None)).await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: false, .. }
    ));
    send(&mut ws, &ClientMessage::PairRequest).await;
    assert_eq!(recv(&mut ws).await, ServerMessage::PairPrompt);
    let pin = wait_pin(&mut server.events).await;
    send(&mut ws, &ClientMessage::PairConfirm { pin }).await;
    let token = match recv(&mut ws).await {
        ServerMessage::Paired { token } => token,
        other => panic!("expected paired, got {other:?}"),
    };
    assert!(matches!(recv(&mut ws).await, ServerMessage::State(_)));
    wait_event(&mut server.events, |e| {
        matches!(e, Event::DeviceConnected { .. })
    })
    .await;
    (ws, token)
}

/// Minimal HTTP/1.1 GET. Returns (status, lowercase headers, body).
pub async fn http_get(port: u16, path: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(buf[..split].to_vec()).unwrap();
    let body = buf[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    (status, headers, body)
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}
