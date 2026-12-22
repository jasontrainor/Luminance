//! Ambient light: the playing picture goes to HyperHDR, which drives LEDs behind the TV.
//!
//! The renderer hands over a small copy of each video frame (`deliver`, called right after
//! mpv draws and before the interface, so menus and subtitles never reach the LEDs). A thread
//! sends it to HyperHDR's FlatBuffers server: register once with a priority, then RGB images.
//! Closing the connection makes HyperHDR drop this input, so stopping playback hands the LEDs
//! back to whatever HyperHDR shows otherwise.
//!
//! On Android TV the video is on the TV's own layer, which can't be read: there the frames come
//! from a tiny copy of the film that Jellyfin sends alongside it (`ambient_feed`).
//!
//! Protocol: `sources/flatbufserver/hyperhdr_request.fbs` in HyperHDR (v20); each message is a
//! 4-byte big-endian length, then a `Request` FlatBuffer. Replies come back the same way.

use crate::app::App;
use flatbuffers::{FlatBufferBuilder, TableFinishedWIPOffset, WIPOffset};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Who we are to HyperHDR (its Remote control page lists it with our address).
const ORIGIN: &str = "Luminance";
/// Width of the picture sent; the height follows the video's shape. Plenty for LED zones.
pub const SEND_WIDTH: u32 = 160;

// FlatBuffers field slots are 4 + 2 × field id; a union takes two ids (its type, then the table).
mod slot {
    pub const REQUEST_COMMAND_TYPE: u16 = 4;
    pub const REQUEST_COMMAND: u16 = 6;
    pub const REGISTER_ORIGIN: u16 = 4;
    pub const REGISTER_PRIORITY: u16 = 6;
    pub const RAW_DATA: u16 = 4;
    pub const RAW_WIDTH: u16 = 6;
    pub const RAW_HEIGHT: u16 = 8;
    pub const IMAGE_DATA_TYPE: u16 = 4;
    pub const IMAGE_DATA: u16 = 6;
    pub const IMAGE_DURATION: u16 = 8;
    pub const REPLY_ERROR: u16 = 4;
    pub const REPLY_REGISTERED: u16 = 8;
}
/// `union Command {Color, Image, Clear, Register}`: 1-based.
const COMMAND_IMAGE: u8 = 2;
const COMMAND_REGISTER: u8 = 4;
/// `union ImageType {RawImage}`.
const IMAGE_RAW: u8 = 1;

/// A finished request, length-prefixed for the wire.
fn request(fbb: &mut FlatBufferBuilder, kind: u8, command: WIPOffset<TableFinishedWIPOffset>) -> Vec<u8> {
    let t = fbb.start_table();
    fbb.push_slot_always(slot::REQUEST_COMMAND, command);
    fbb.push_slot::<u8>(slot::REQUEST_COMMAND_TYPE, kind, 0);
    let root = fbb.end_table(t);
    fbb.finish(root, None);
    let data = fbb.finished_data();
    let mut out = Vec::with_capacity(data.len() + 4);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// `Register { origin, priority }`.
pub fn register_message(priority: i32) -> Vec<u8> {
    let mut fbb = FlatBufferBuilder::new();
    let origin = fbb.create_string(ORIGIN);
    let t = fbb.start_table();
    fbb.push_slot_always(slot::REGISTER_ORIGIN, origin);
    fbb.push_slot::<i32>(slot::REGISTER_PRIORITY, priority, 0);
    let reg = fbb.end_table(t);
    request(&mut fbb, COMMAND_REGISTER, reg)
}

/// `Image { RawImage { rgb, width, height }, duration: -1 }`: shown until the next one, or
/// until the connection closes.
pub fn image_message(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut fbb = FlatBufferBuilder::with_capacity(rgb.len() + 128);
    let data = fbb.create_vector(rgb);
    let t = fbb.start_table();
    fbb.push_slot_always(slot::RAW_DATA, data);
    fbb.push_slot::<i32>(slot::RAW_WIDTH, width as i32, -1);
    fbb.push_slot::<i32>(slot::RAW_HEIGHT, height as i32, -1);
    let raw = fbb.end_table(t);
    let t = fbb.start_table();
    fbb.push_slot_always(slot::IMAGE_DATA, raw);
    fbb.push_slot::<u8>(slot::IMAGE_DATA_TYPE, IMAGE_RAW, 0);
    fbb.push_slot::<i32>(slot::IMAGE_DURATION, -1, -1);
    let image = fbb.end_table(t);
    request(&mut fbb, COMMAND_IMAGE, image)
}

/// A reply: Err(text) when HyperHDR reports an error.
fn parse_reply(buf: &[u8]) -> Result<Option<i32>, String> {
    // Read through flatbuffers' verifier-free Table: check the offsets are inside the buffer.
    if buf.len() < 8 {
        return Err("short reply".into());
    }
    let root = u32::from_le_bytes(buf[0..4].try_into().unwrap_or_default()) as usize;
    if root + 4 > buf.len() {
        return Err("bad reply".into());
    }
    let vt = root as i64 - i32::from_le_bytes(buf[root..root + 4].try_into().unwrap_or_default()) as i64;
    if vt < 0 || vt as usize + 4 > buf.len() {
        return Err("bad reply".into());
    }
    let vt = vt as usize;
    let vt_len = u16::from_le_bytes([buf[vt], buf[vt + 1]]) as usize;
    let field = |slot: u16| -> Option<usize> {
        let at = vt + slot as usize;
        if slot as usize + 2 > vt_len || at + 2 > buf.len() {
            return None;
        }
        let o = u16::from_le_bytes([buf[at], buf[at + 1]]) as usize;
        (o != 0 && root + o + 4 <= buf.len()).then_some(root + o)
    };
    if let Some(at) = field(slot::REPLY_ERROR) {
        let s = at + u32::from_le_bytes(buf[at..at + 4].try_into().unwrap_or_default()) as usize;
        if s + 4 <= buf.len() {
            let n = u32::from_le_bytes(buf[s..s + 4].try_into().unwrap_or_default()) as usize;
            if let Some(text) = buf.get(s + 4..s + 4 + n) {
                return Err(String::from_utf8_lossy(text).into_owned());
            }
        }
        return Err("error".into());
    }
    Ok(field(slot::REPLY_REGISTERED).map(|at| i32::from_le_bytes(buf[at..at + 4].try_into().unwrap_or_default())))
}

/// Reads one length-prefixed reply.
fn read_reply(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    if n > 1 << 16 {
        return Err(std::io::Error::other("reply too long"));
    }
    let mut buf = vec![0u8; n];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

/// How the link to HyperHDR is doing, for Settings.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Status {
    #[default]
    Idle,
    Connecting,
    Sending,
    Failed(String),
}

/// One small video frame, RGB, top row first.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// A running connection. Dropping it closes the connection (HyperHDR then drops our input).
pub struct Link {
    pub address: String,
    pub priority: i32,
    tx: SyncSender<Frame>,
    pub status: Arc<Mutex<Status>>,
}

impl Link {
    pub fn start(address: String, priority: i32) -> Link {
        let (tx, rx) = sync_channel::<Frame>(1);
        let status = Arc::new(Mutex::new(Status::Connecting));
        let st = status.clone();
        let addr = address.clone();
        let _ = std::thread::Builder::new().name("hyperhdr".into()).spawn(move || run(addr, priority, rx, st));
        Link { address, priority, tx, status }
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Hands over a frame; dropped if the previous one hasn't gone yet (the link is behind).
    /// Where another thread can send frames (the ambient feed).
    pub fn sender(&self) -> SyncSender<Frame> {
        self.tx.clone()
    }

    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn send(&self, frame: Frame) {
        match self.tx.try_send(frame) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

fn set(status: &Mutex<Status>, s: Status) {
    if let Ok(mut g) = status.lock() {
        *g = s;
    }
}

/// Connects and registers; Err(reason) to show in Settings.
fn connect(address: &str, priority: i32) -> Result<TcpStream, String> {
    let addr = address
        .to_socket_addrs()
        .map_err(|e| format!("{address}: {e}"))?
        .next()
        .ok_or_else(|| format!("{address}: no address"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    stream.write_all(&register_message(priority)).map_err(|e| e.to_string())?;
    let reply = read_reply(&mut stream).map_err(|e| format!("no answer ({e}); is it HyperHDR's Flatbuffers port?"))?;
    parse_reply(&reply).map_err(|e| format!("HyperHDR said: {e}"))?;
    Ok(stream)
}

/// Checks the address without sending a picture (Settings › Test).
pub fn test(address: &str, priority: i32) -> Result<(), String> {
    connect(address, priority).map(drop)
}

fn run(address: String, priority: i32, rx: Receiver<Frame>, status: Arc<Mutex<Status>>) {
    loop {
        set(&status, Status::Connecting);
        let mut stream = match connect(&address, priority) {
            Ok(s) => s,
            Err(e) => {
                set(&status, Status::Failed(e));
                // Try again in a while; frames meanwhile are dropped. Ends when the link does.
                let until = Instant::now() + Duration::from_secs(5);
                while Instant::now() < until {
                    match rx.recv_timeout(Duration::from_millis(500)) {
                        Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                continue;
            }
        };
        set(&status, Status::Sending);
        // Replies to images are discarded, but must be read so the socket doesn't fill up.
        if let Ok(mut reader) = stream.try_clone() {
            let st = status.clone();
            let _ = reader.set_read_timeout(None);
            let _ = std::thread::Builder::new().name("hyperhdr-replies".into()).spawn(move || {
                while let Ok(reply) = read_reply(&mut reader) {
                    if let Err(e) = parse_reply(&reply) {
                        set(&st, Status::Failed(format!("HyperHDR said: {e}")));
                    }
                }
            });
        }
        loop {
            match rx.recv() {
                Ok(frame) => {
                    if let Err(e) = stream.write_all(&image_message(frame.width, frame.height, &frame.rgb)) {
                        set(&status, Status::Failed(format!("connection lost: {e}")));
                        break;
                    }
                }
                Err(_) => {
                    // The link was dropped: close, and HyperHDR lets go of the LEDs.
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    set(&status, Status::Idle);
                    return;
                }
            }
        }
    }
}

/// The frame tap the renderer feeds; set from `App::ambient_tick` (both on the UI thread).
#[derive(Default)]
pub struct Tap {
    pub link: Option<Link>,
    /// Frames come from the ambient feed instead of the renderer.
    pub feed: bool,
    pub every: Duration,
    pub last: Option<Instant>,
}

thread_local! {
    pub static TAP: RefCell<Tap> = RefCell::new(Tap::default());
}

/// Whether the renderer should grab a frame now.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn wants_frame() -> bool {
    TAP.with_borrow(|t| t.link.is_some() && !t.feed && t.last.is_none_or(|l| l.elapsed() >= t.every))
}

/// A frame from the renderer.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn deliver(frame: Frame) {
    TAP.with_borrow_mut(|t| {
        t.last = Some(Instant::now());
        if let Some(link) = &t.link {
            link.send(frame);
        }
    });
}

impl App {
    /// Keeps the link in step with the settings and playback: connected while something
    /// plays with Ambient light on, closed otherwise.
    pub(crate) fn ambient_tick(&mut self) {
        let s = &self.settings.ambient;
        let want = s.enabled && self.playback.is_some();
        let (address, priority, fps) = (s.address.clone(), s.priority, s.fps.clamp(1, 60));
        let feed = uses_feed();
        let changed = TAP.with_borrow_mut(|t| {
            t.feed = feed;
            t.every = Duration::from_secs_f64(1.0 / f64::from(fps));
            let current = t.link.as_ref().map(|l| (l.address.clone(), l.priority));
            let target = want.then(|| (address.clone(), priority));
            if current == target {
                return false;
            }
            t.link = target.map(|(a, p)| Link::start(a, p));
            t.last = None;
            true
        });
        if feed {
            self.ambient_feed_tick(fps);
        }
        let status = self.ambient_status();
        if (changed || status != self.ambient_shown) && self.screen == crate::Screen::Settings {
            self.ambient_shown = status;
            self.refresh_settings();
        }
    }

    /// Starts, keeps in step, or stops the tiny copy the lights come from (Android TV).
    fn ambient_feed_tick(&mut self, fps: u32) {
        let sender = TAP.with_borrow(|t| t.link.as_ref().map(|l| l.sender()));
        // What should be followed: the playing item, once the main player has started it.
        let target = self.playback.as_ref().filter(|pb| pb.loaded).and_then(|pb| {
            let info = pb.info.as_ref()?;
            // Live TV has no fixed timeline to follow.
            if info.media_source.live_stream_id.is_some() {
                return None;
            }
            Some((info.item_id.clone(), info.media_source.id.clone()))
        });
        let target = target.filter(|_| sender.is_some());
        if let Some(f) = &self.ambient_feed
            && target.as_ref().is_none_or(|(id, _)| *id != f.item_id)
        {
            let f = self.ambient_feed.take().unwrap_or_else(|| unreachable!());
            if let Some(c) = self.client.clone() {
                let device = c.ambient_device_id();
                self.spawn(async move { c.stop_encoding(&device, &f.play_session).await }, |_, _| {});
            }
        }
        let (Some((item, source)), Some(out)) = (target, sender) else { return };
        let pos = self.player.get_f64("time-pos").unwrap_or(0.0) + f64::from(self.settings.ambient.offset_ms) / 1000.0;
        let paused = self.player.state().paused;
        if let Some(f) = &self.ambient_feed {
            f.sync(pos, paused);
            return;
        }
        let session = uuid::Uuid::new_v4().simple().to_string();
        // LUMINANCE_AMBIENT_FEED=<file or URL> plays that instead (testing without a server).
        let url = match std::env::var("LUMINANCE_AMBIENT_FEED") {
            Ok(u) if u != "1" => Some(u),
            _ => self
                .client
                .as_ref()
                .and_then(|c| c.ambient_stream_url(&item, source.as_deref(), &session, SEND_WIDTH, fps.min(30)).ok()),
        };
        if let Some(url) = url {
            self.ambient_feed = Some(crate::ambient_feed::Feed::start(url, pos, SEND_WIDTH, fps, out, session, item));
        }
    }

    pub(crate) fn ambient_status(&self) -> Status {
        TAP.with_borrow(|t| t.link.as_ref().map(|l| l.status()).unwrap_or_default())
    }
}

use crate::screens::settings::{Id, Row};

/// Frames come from a tiny copy of the film rather than the screen: always on Android TV
/// (the video layer can't be read); on the desktop only for testing (LUMINANCE_AMBIENT_FEED).
fn uses_feed() -> bool {
    cfg!(target_os = "android") || std::env::var_os("LUMINANCE_AMBIENT_FEED").is_some()
}

impl App {
    /// One line for the Video page's link.
    pub(crate) fn ambient_summary(&self) -> String {
        let s = &self.settings.ambient;
        if !s.enabled {
            return "Light behind the TV with HyperHDR: off".into();
        }
        match self.ambient_status() {
            Status::Sending => format!("Sending to HyperHDR at {}", s.address),
            Status::Failed(_) => format!("Can't reach HyperHDR at {}", s.address),
            _ => format!("On · HyperHDR at {}", s.address),
        }
    }

    pub(crate) fn ambient_rows(&self) -> Vec<Row> {
        let s = &self.settings.ambient;
        let status = match (s.enabled, self.ambient_status(), &self.ambient_test) {
            (_, Status::Sending, _) => format!("Sending {} pictures a second", s.fps),
            (_, Status::Failed(e), _) => format!("Can't reach HyperHDR: {e}"),
            (_, Status::Connecting, _) => "Connecting…".into(),
            (_, Status::Idle, Some(Ok(()))) => "HyperHDR answered. The lights follow the video while something plays.".into(),
            (_, Status::Idle, Some(Err(e))) => format!("Can't reach HyperHDR: {e}"),
            (true, Status::Idle, None) => "Connects when something plays".into(),
            (false, Status::Idle, None) => "Checks that HyperHDR answers, without changing the lights".into(),
        };
        let fps: Vec<(String, String)> =
            [10, 15, 25, 30, 50].iter().map(|n| (n.to_string(), format!("{n} a second"))).collect();
        vec![
            Row::toggle(
                Id::Key("ambient"),
                "Send the picture to HyperHDR",
                s.enabled,
                if uses_feed() {
                    "LEDs behind the TV follow what's playing. The TV can't share its picture, so Jellyfin sends a tiny copy of the film alongside it (the server converts it while you watch; hardware transcoding makes that light)."
                } else {
                    "LEDs behind the TV follow what's playing. Only the video goes: not the menus or subtitles."
                },
            ),
            Row::action(
                Id::Key("ambient-address"),
                "HyperHDR address",
                s.address.clone(),
                if cfg!(target_os = "android") && (s.address.starts_with("localhost") || s.address.starts_with("127.")) {
                    "Use the address of the computer running HyperHDR, e.g. 192.168.1.20:19400 (its Flatbuffers server)"
                } else {
                    "Its Flatbuffers server (HyperHDR › Network services; port 19400 unless changed)"
                },
            ),
            Row::choice(
                Id::Key("ambient-priority"),
                "Priority",
                &[("50", "Highest (50)"), ("100", "High (100)"), ("150", "Normal (150)"), ("200", "Low (200)")],
                &s.priority.to_string(),
                "Lower wins over HyperHDR's other sources. Its own screen and USB capture use 240 and up.",
            ),
            Row::choice_owned(
                Id::Key("ambient-fps"),
                "Updates",
                fps,
                &s.fps.to_string(),
                "More follows fast scenes closer; HyperHDR smooths the lights between them",
            ),
        ]
        .into_iter()
        .chain(uses_feed().then(|| {
            let steps: Vec<(String, String)> = [-500, -300, -200, -100, 0, 100, 200, 300, 500]
                .iter()
                .map(|ms: &i32| {
                    let label = match ms {
                        0 => "In step".to_string(),
                        m if *m > 0 => format!("{:.1} s earlier", f64::from(*m) / 1000.0),
                        m => format!("{:.1} s later", f64::from(-*m) / 1000.0),
                    };
                    (ms.to_string(), label)
                })
                .collect();
            Row::choice_owned(
                Id::Key("ambient-offset"),
                "Lights timing",
                steps,
                &s.offset_ms.to_string(),
                "If the lights change before or after the picture does, move them to match",
            )
        }))
        .chain(std::iter::once(Row::action(Id::Key("ambient-test"), "Status", "Test", status)))
        .collect()
    }

    pub(crate) fn ambient_edit_address(&mut self) {
        self.ambient_address = self.settings.ambient.address.clone();
        self.osk_open(crate::osk::OskTarget::AmbientAddress);
    }

    /// The address was typed: "host" gets HyperHDR's usual port.
    pub(crate) fn ambient_address_typed(&mut self) {
        let typed = self.ambient_address.trim().to_string();
        if typed.is_empty() {
            return;
        }
        let has_port = typed.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok());
        self.settings.ambient.address = if has_port { typed } else { format!("{typed}:19400") };
        self.ambient_test = None;
        self.save_settings();
        self.refresh_settings();
    }

    /// Connects and registers without sending a picture, and shows the answer.
    pub(crate) fn ambient_run_test(&mut self) {
        let (address, priority) = (self.settings.ambient.address.clone(), self.settings.ambient.priority);
        self.ambient_test = None;
        self.spawn(
            async move { tokio::task::spawn_blocking(move || test(&address, priority)).await.unwrap_or_else(|e| Err(e.to_string())) },
            |app, r| {
                app.ambient_test = Some(r);
                app.refresh_settings();
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a table field's absolute position from a finished buffer (test helper).
    fn field(buf: &[u8], table: usize, slot: u16) -> Option<usize> {
        let vt = (table as i64 - i32::from_le_bytes(buf[table..table + 4].try_into().unwrap()) as i64) as usize;
        let len = u16::from_le_bytes([buf[vt], buf[vt + 1]]);
        if slot + 2 > len {
            return None;
        }
        let o = u16::from_le_bytes([buf[vt + slot as usize], buf[vt + slot as usize + 1]]) as usize;
        (o != 0).then_some(table + o)
    }
    fn follow(buf: &[u8], at: usize) -> usize {
        at + u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize
    }
    fn i32_at(buf: &[u8], at: usize) -> i32 {
        i32::from_le_bytes(buf[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn register_message_layout() {
        let msg = register_message(100);
        let len = u32::from_be_bytes(msg[0..4].try_into().unwrap()) as usize;
        assert_eq!(len, msg.len() - 4);
        let buf = &msg[4..];
        let root = follow(buf, 0);
        assert_eq!(buf[field(buf, root, slot::REQUEST_COMMAND_TYPE).unwrap()], COMMAND_REGISTER);
        let reg = follow(buf, field(buf, root, slot::REQUEST_COMMAND).unwrap());
        assert_eq!(i32_at(buf, field(buf, reg, slot::REGISTER_PRIORITY).unwrap()), 100);
        let s = follow(buf, field(buf, reg, slot::REGISTER_ORIGIN).unwrap());
        let n = u32::from_le_bytes(buf[s..s + 4].try_into().unwrap()) as usize;
        assert_eq!(&buf[s + 4..s + 4 + n], ORIGIN.as_bytes());
    }

    #[test]
    fn image_message_layout() {
        let rgb: Vec<u8> = (0..2 * 3 * 3).map(|i| i as u8).collect();
        let msg = image_message(3, 2, &rgb);
        let buf = &msg[4..];
        let root = follow(buf, 0);
        assert_eq!(buf[field(buf, root, slot::REQUEST_COMMAND_TYPE).unwrap()], COMMAND_IMAGE);
        let image = follow(buf, field(buf, root, slot::REQUEST_COMMAND).unwrap());
        assert_eq!(buf[field(buf, image, slot::IMAGE_DATA_TYPE).unwrap()], IMAGE_RAW);
        // Duration -1 is the default, so it isn't written; readers get -1.
        assert!(field(buf, image, slot::IMAGE_DURATION).is_none());
        let raw = follow(buf, field(buf, image, slot::IMAGE_DATA).unwrap());
        assert_eq!(i32_at(buf, field(buf, raw, slot::RAW_WIDTH).unwrap()), 3);
        assert_eq!(i32_at(buf, field(buf, raw, slot::RAW_HEIGHT).unwrap()), 2);
        let v = follow(buf, field(buf, raw, slot::RAW_DATA).unwrap());
        let n = u32::from_le_bytes(buf[v..v + 4].try_into().unwrap()) as usize;
        assert_eq!(&buf[v + 4..v + 4 + n], &rgb[..]);
    }

    #[test]
    fn replies() {
        // Reply { registered: 100 } and Reply { error: "nope" }, built the same way HyperHDR does.
        let mut fbb = FlatBufferBuilder::new();
        let t = fbb.start_table();
        fbb.push_slot::<i32>(slot::REPLY_REGISTERED, 100, -1);
        let r = fbb.end_table(t);
        fbb.finish(r, None);
        assert_eq!(parse_reply(fbb.finished_data()), Ok(Some(100)));

        let mut fbb = FlatBufferBuilder::new();
        let e = fbb.create_string("nope");
        let t = fbb.start_table();
        fbb.push_slot_always(slot::REPLY_ERROR, e);
        let r = fbb.end_table(t);
        fbb.finish(r, None);
        assert_eq!(parse_reply(fbb.finished_data()), Err("nope".into()));

        let mut fbb = FlatBufferBuilder::new();
        let t = fbb.start_table();
        let r = fbb.end_table(t);
        fbb.finish(r, None);
        assert_eq!(parse_reply(fbb.finished_data()), Ok(None));
    }

    /// A fake HyperHDR: accepts, answers the registration, and collects image sizes.
    #[test]
    fn talks_to_a_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            while let Ok(msg) = read_reply(&mut s) {
                let root = follow(&msg, 0);
                let kind = msg[field(&msg, root, slot::REQUEST_COMMAND_TYPE).unwrap()];
                let mut fbb = FlatBufferBuilder::new();
                let t = fbb.start_table();
                if kind == COMMAND_REGISTER {
                    fbb.push_slot::<i32>(slot::REPLY_REGISTERED, 100, -1);
                }
                let r = fbb.end_table(t);
                fbb.finish(r, None);
                let d = fbb.finished_data();
                s.write_all(&(d.len() as u32).to_be_bytes()).unwrap();
                s.write_all(d).unwrap();
                seen.push(kind);
            }
            seen
        });
        let link = Link::start(address, 100);
        for _ in 0..50 {
            if link.status() == Status::Sending {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(link.status(), Status::Sending);
        link.send(Frame { width: 2, height: 1, rgb: vec![255, 0, 0, 0, 0, 255] });
        std::thread::sleep(Duration::from_millis(200));
        drop(link);
        let seen = server.join().unwrap();
        assert_eq!(seen, vec![COMMAND_REGISTER, COMMAND_IMAGE]);
    }
}
