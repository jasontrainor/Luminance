//! A fake desktop for testing the Android remote end to end.
//!
//! ```text
//! cargo run -p remote-server --example mock_desktop [-- --port 47800 --no-mdns --pairing-file PATH]
//! ```
//!
//! Serves the remote protocol on port 47800 (mDNS on), prints the pairing PIN when a remote asks
//! for one, answers browse requests from a small fake library, serves generated placeholder
//! PNGs for `/image/...`, and simulates a playing episode whose position advances and which
//! follows playback / audio / track commands. One line is printed per received command.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use remote_server::{
    AudioPresetName, BrowseItem, BrowsePath, BrowseRequest, BrowseResult, BrowseRow, Config,
    Details, DetailsLink, DetailsPerson, ErrorCode, Event, ImageFuture, ImageSource, NavAction, NowPlaying, PlaybackAction,
    RemoteCommand, RemoteServer, Screen, State, Track,
};

// ---- fake library --------------------------------------------------------------------------

#[derive(Clone)]
struct Node {
    item: BrowseItem,
    parent: Option<String>,
}

struct Library {
    nodes: Vec<Node>,
    by_id: HashMap<String, usize>,
}

impl Library {
    fn build() -> Self {
        let mut nodes = Vec::new();
        let mut add = |item: BrowseItem, parent: Option<&str>| {
            nodes.push(Node {
                item,
                parent: parent.map(str::to_owned),
            });
        };
        add(
            BrowseItem::new("lib-movies", "Movies", "CollectionFolder", true),
            None,
        );
        add(
            BrowseItem::new("lib-shows", "Shows", "CollectionFolder", true),
            None,
        );
        add(
            BrowseItem::new("lib-kids", "Kids", "CollectionFolder", true),
            None,
        );

        let movies = [
            ("Big Trouble in Little China", 1986, 99),
            ("The Iron Giant", 1999, 86),
            ("Spirited Away", 2001, 125),
            ("Galaxy Quest", 1999, 102),
            ("Hot Fuzz", 2007, 121),
            ("Paddington 2", 2017, 103),
            ("Arrival", 2016, 116),
            ("The Princess Bride", 1987, 98),
            ("Back to the Future", 1985, 116),
            ("Mad Max: Fury Road", 2015, 120),
            ("Ratatouille", 2007, 111),
            ("The Grand Budapest Hotel", 2014, 99),
            ("Alien", 1979, 117),
            ("Akira", 1988, 124),
            ("Jurassic Park", 1993, 127),
            ("Toy Story", 1995, 81),
            ("Heat", 1995, 170),
            ("Blade Runner", 1982, 117),
            ("The Thing", 1982, 109),
            ("Groundhog Day", 1993, 101),
            ("Coco", 2017, 105),
            ("Moon", 2009, 97),
            ("Dune", 2021, 155),
            ("Up", 2009, 96),
            ("Inception", 2010, 148),
            ("Wall-E", 2008, 98),
            ("Fargo", 1996, 98),
            ("Brazil", 1985, 132),
            ("Totoro", 1988, 86),
            ("Amélie", 2001, 122),
        ];
        for (i, (name, year, minutes)) in movies.iter().enumerate() {
            let mut it = BrowseItem::new(format!("movie-{i}"), *name, "Movie", false);
            it.year = Some(*year);
            it.runtime_seconds = Some(f64::from(*minutes) * 60.0);
            it.played = Some(i % 4 == 1);
            if i % 7 == 3 {
                it.progress = Some(0.4);
            }
            let lib = if matches!(
                *name,
                "Toy Story" | "Up" | "Coco" | "Totoro" | "Wall-E" | "Paddington 2"
            ) {
                "lib-kids"
            } else {
                "lib-movies"
            };
            add(it, Some(lib));
        }

        let shows: [(&str, i32, &str, &[&[&str]]); 3] = [
            (
                "The Angry Beavers",
                1997,
                "lib-kids",
                &[
                    &[
                        "Born to Be Beavers",
                        "Up All Night",
                        "Box Of Fun",
                        "Food Of The Bods",
                        "Stump Of The Terror",
                        "Born To Be Wild",
                    ],
                    &[
                        "Bummer Of A Summer",
                        "Muscular Beavers",
                        "Gift Of The Magi",
                        "Alley Oops",
                    ],
                ],
            ),
            (
                "Rocko's Modern Life",
                1993,
                "lib-kids",
                &[&[
                    "No Pain, No Gain",
                    "Who Gives a Buck?",
                    "Leap Frogs",
                    "Bedfellows",
                ]],
            ),
            (
                "Space Patrol Omega",
                2019,
                "lib-shows",
                &[
                    &["Pilot", "Drift", "Cold Storage"],
                    &["Return", "Signal", "The Long Dark", "Orbit"],
                    &["Finale, Part 1", "Finale, Part 2"],
                ],
            ),
        ];
        for (si, (series, year, lib, seasons)) in shows.iter().enumerate() {
            let sid = format!("series-{si}");
            let mut s = BrowseItem::new(&sid, *series, "Series", true);
            s.year = Some(*year);
            s.subtitle = Some(format!("{} seasons", seasons.len()));
            add(s, Some(lib));
            for (n, eps) in seasons.iter().enumerate() {
                let season_no = n + 1;
                let season_id = format!("season-{si}-{season_no}");
                let mut season =
                    BrowseItem::new(&season_id, format!("Season {season_no}"), "Season", true);
                season.subtitle = Some(format!("{} episodes", eps.len()));
                add(season, Some(&sid));
                for (e, title) in eps.iter().enumerate() {
                    let ep_no = e + 1;
                    let mut ep = BrowseItem::new(
                        format!("ep-{si}-{season_no}-{ep_no}"),
                        *title,
                        "Episode",
                        false,
                    );
                    ep.subtitle = Some(format!("{series} · S{season_no}E{ep_no}"));
                    ep.year = Some(year + n as i32);
                    ep.runtime_seconds = Some(661.0 + (e as f64) * 7.0);
                    ep.played = Some(si == 0 && season_no == 1 && ep_no < 1);
                    if si == 0 && season_no == 1 && ep_no == 1 {
                        ep.progress = Some(0.25);
                    }
                    add(ep, Some(&season_id));
                }
            }
        }
        let by_id = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.item.id.clone(), i))
            .collect();
        Library { nodes, by_id }
    }

    fn get(&self, id: &str) -> Option<&Node> {
        self.by_id.get(id).map(|&i| &self.nodes[i])
    }

    fn children(&self, id: &str) -> Vec<BrowseItem> {
        self.nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(id))
            .map(|n| n.item.clone())
            .collect()
    }

    fn by_type(&self, ty: &str) -> Vec<BrowseItem> {
        self.nodes
            .iter()
            .filter(|n| n.item.item_type == ty)
            .map(|n| n.item.clone())
            .collect()
    }

    /// Made-up cast and links for any item.
    fn details(&self, item_id: &str) -> Result<Details, (ErrorCode, String)> {
        let node = self
            .by_id
            .get(item_id)
            .map(|&i| &self.nodes[i])
            .ok_or((ErrorCode::NotFound, format!("no item {item_id}")))?;
        let person = |id: &str, name: &str, role: Option<&str>, kind: &str| DetailsPerson {
            id: id.into(),
            name: name.into(),
            role: role.map(Into::into),
            kind: kind.into(),
            has_image: false,
            show_cast: false,
        };
        Ok(Details {
            id: node.item.id.clone(),
            name: node.item.name.clone(),
            item_type: node.item.item_type.clone(),
            overview: Some("Things happen, and then more things happen.".into()),
            year: node.item.year,
            premiere_date: None,
            official_rating: Some("TV-Y7".into()),
            community_rating: Some(7.6),
            genres: vec!["Animation".into(), "Comedy".into()],
            people: vec![
                person("p1", "Richard Steven Horvitz", Some("Daggett"), "Actor"),
                person("p2", "Nick Bakay", Some("Norbert"), "Actor"),
                person("p3", "Mitch Schauer", None, "Director"),
            ],
            links: vec![DetailsLink { name: "IMDb".into(), url: "https://www.imdb.com/title/tt0115108/".into() }],
            runtime_seconds: node.item.runtime_seconds,
            played: node.item.played,
            progress: node.item.progress,
            resume_seconds: node.item.progress.zip(node.item.runtime_seconds).map(|(p, r)| p * r),
            ..Default::default()
        })
    }

    fn browse(&self, req: &BrowseRequest) -> Result<BrowseResult, (ErrorCode, String)> {
        match req.path {
            BrowsePath::Home => {
                let resume: Vec<_> = self
                    .nodes
                    .iter()
                    .filter(|n| n.item.progress.is_some())
                    .map(|n| n.item.clone())
                    .collect();
                let next_up: Vec<_> = self
                    .by_type("Episode")
                    .into_iter()
                    .filter(|e| e.id.ends_with("-1-2") || e.id.ends_with("-2-1"))
                    .collect();
                let mut rows = vec![
                    BrowseRow {
                        title: "Continue Watching".into(),
                        items: resume,
                    },
                    BrowseRow {
                        title: "Next Up".into(),
                        items: next_up,
                    },
                ];
                for lib in ["lib-movies", "lib-shows", "lib-kids"] {
                    let name = &self.get(lib).unwrap().item.name;
                    let mut items = self.children(lib);
                    items.reverse();
                    items.truncate(12);
                    rows.push(BrowseRow {
                        title: format!("Latest {name}"),
                        items,
                    });
                }
                Ok(BrowseResult {
                    rows: Some(rows),
                    items: None,
                    total: None,
                    letters: None,
                })
            }
            BrowsePath::Views => {
                let items: Vec<_> = self
                    .nodes
                    .iter()
                    .filter(|n| n.parent.is_none())
                    .map(|n| n.item.clone())
                    .collect();
                let total = items.len() as u64;
                Ok(BrowseResult {
                    rows: None,
                    items: Some(items),
                    total: Some(total),
                    letters: None,
                })
            }
            BrowsePath::Items => {
                let mut all = match (&req.parent_id, &req.search) {
                    (Some(parent), _) => {
                        if self.get(parent).is_none() {
                            return Err((ErrorCode::NotFound, format!("No item {parent}")));
                        }
                        self.children(parent)
                    }
                    (None, Some(_)) => self
                        .nodes
                        .iter()
                        .filter(|n| {
                            n.item.item_type != "CollectionFolder" && n.item.item_type != "Season"
                        })
                        .map(|n| n.item.clone())
                        .collect(),
                    (None, None) => {
                        return Err((
                            ErrorCode::BadRequest,
                            "items needs parent_id or search".into(),
                        ));
                    }
                };
                if let Some(q) = req.search.as_deref().filter(|q| !q.is_empty()) {
                    let q = q.to_lowercase();
                    all.retain(|i| i.name.to_lowercase().contains(&q));
                }
                let library = req
                    .parent_id
                    .as_deref()
                    .and_then(|p| self.get(p))
                    .is_some_and(|n| n.item.item_type == "CollectionFolder");
                if library {
                    // Like the desktop: sorted by name without a leading "The", A to Z.
                    let key = |i: &BrowseItem| {
                        let n = i.name.to_lowercase();
                        n.strip_prefix("the ").map(str::to_owned).unwrap_or(n)
                    };
                    match req.sort.as_deref().unwrap_or("name") {
                        "year" => all.sort_by_key(|i| std::cmp::Reverse(i.year)),
                        _ => all.sort_by_key(key),
                    }
                    if req.descending == Some(true) {
                        all.reverse();
                    }
                    match req.filter.as_deref() {
                        Some("unwatched") => all.retain(|i| i.played != Some(true)),
                        Some("watched") => all.retain(|i| i.played == Some(true)),
                        Some("resumable") => all.retain(|i| i.progress.is_some()),
                        _ => {}
                    }
                }
                let letters = (library && req.letters == Some(true)).then(|| {
                    let mut out = std::collections::BTreeMap::new();
                    for (n, i) in all.iter().enumerate() {
                        let name = i.name.to_uppercase();
                        let name = name.strip_prefix("THE ").unwrap_or(&name);
                        let c = name.chars().next().filter(char::is_ascii_uppercase);
                        let l = c.map_or("#".to_string(), |c| c.to_string());
                        out.entry(l).or_insert(n as u64);
                    }
                    out
                });
                let total = all.len() as u64;
                let start = req.start.unwrap_or(0) as usize;
                let limit = req.limit.unwrap_or(50) as usize;
                let items = all.into_iter().skip(start).take(limit).collect();
                Ok(BrowseResult {
                    rows: None,
                    items: Some(items),
                    total: Some(total),
                    letters,
                })
            }
        }
    }

    /// The playable item after `id` in its parent, if any.
    fn sibling(&self, id: &str, delta: isize) -> Option<BrowseItem> {
        let parent = self.get(id)?.parent.clone()?;
        let sibs = self.children(&parent);
        let pos = sibs.iter().position(|s| s.id == id)? as isize + delta;
        sibs.get(usize::try_from(pos).ok()?).cloned()
    }
}

// ---- placeholder images --------------------------------------------------------------------

struct Placeholder;

impl ImageSource for Placeholder {
    fn fetch(&self, item_id: String, image_type: String, width: u32) -> ImageFuture {
        Box::pin(async move {
            let w = width.min(320);
            let h = match image_type.as_str() {
                "Primary" => w * 3 / 2,
                "Logo" => w / 3,
                _ => w * 9 / 16,
            }
            .max(1);
            let hash = item_id.bytes().fold(2166136261u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(16777619)
            });
            Some((placeholder_png(w, h, hash), "image/png".to_owned()))
        })
    }
}

/// A diagonal gradient PNG whose colours derive from `seed` (stored deflate, no deps).
fn placeholder_png(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let c1 = [(seed >> 16) as u8, (seed >> 8) as u8, seed as u8];
    let c2 = [c1[2] / 3, c1[0] / 3, c1[1] / 2 + 60];
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for y in 0..h {
        raw.push(0); // filter: none
        for x in 0..w {
            let t = (x + y) as f32 / (w + h) as f32;
            for k in 0..3 {
                raw.push((f32::from(c1[k]) * (1.0 - t) + f32::from(c2[k]) * t) as u8);
            }
        }
    }
    // zlib stream with stored blocks.
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(chunk) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        let len = chunk.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = out[start..].iter().fold(0xFFFF_FFFFu32, |mut c, &byte| {
        c ^= u32::from(byte);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        c
    }) ^ 0xFFFF_FFFF;
    out.extend_from_slice(&crc.to_be_bytes());
}

// ---- simulated player ----------------------------------------------------------------------

fn now_playing_for(item: &BrowseItem, resume: bool, prev: Option<&NowPlaying>) -> NowPlaying {
    let duration = item.runtime_seconds.unwrap_or(600.0);
    NowPlaying {
        item_id: item.id.clone(),
        title: item.name.clone(),
        subtitle: item.subtitle.clone(),
        position: if resume {
            item.progress.unwrap_or(0.0) * duration
        } else {
            0.0
        },
        duration,
        paused: false,
        volume: prev.map_or(100, |p| p.volume),
        muted: prev.is_some_and(|p| p.muted),
        audio_preset: prev.map_or(AudioPresetName::Normalize, |p| p.audio_preset),
        audio_tracks: vec![
            Track {
                index: 1,
                label: "English · Stereo".into(),
                selected: true,
            },
            Track {
                index: 2,
                label: "Español · Stereo".into(),
                selected: false,
            },
        ],
        subtitle_tracks: vec![
            Track {
                index: 3,
                label: "English".into(),
                selected: false,
            },
            Track {
                index: 4,
                label: "English (SDH)".into(),
                selected: false,
            },
        ],
    }
}

fn apply(cmd: &RemoteCommand, state: &mut State, lib: &Library) {
    // Select on the library screen opens a search box (to try typing from the phone); text
    // fills it, and submit or Back closes it.
    if let RemoteCommand::Text { text, submit } = cmd {
        state.text_field = if *submit {
            None
        } else {
            Some(remote_server::TextField { label: "Search".into(), text: text.clone(), secret: false })
        };
        return;
    }
    if let RemoteCommand::Nav(action) = cmd {
        if *action == NavAction::Select && state.screen == Screen::Library {
            state.text_field = Some(remote_server::TextField { label: "Search".into(), text: String::new(), secret: false });
            return;
        }
        if *action == NavAction::Back && state.text_field.take().is_some() {
            return;
        }
        state.screen = match action {
            NavAction::Home => Screen::Home,
            NavAction::Back if state.screen == Screen::Player => Screen::Item,
            NavAction::Back => Screen::Home,
            NavAction::Menu => Screen::Settings,
            NavAction::Left | NavAction::Right if state.screen == Screen::Home => Screen::Library,
            _ => state.screen,
        };
        return;
    }
    if let RemoteCommand::PlayItem { item_id, resume } = cmd {
        match lib.get(item_id) {
            Some(n) if !n.item.has_children => {
                let np = now_playing_for(&n.item, *resume, state.now_playing.as_ref());
                state.now_playing = Some(np);
                state.screen = Screen::Player;
            }
            Some(_) => println!("  (ignored: {item_id} is a folder)"),
            None => println!("  (ignored: no item {item_id})"),
        }
        return;
    }
    let Some(np) = state.now_playing.as_mut() else {
        println!("  (nothing is playing)");
        return;
    };
    match cmd {
        RemoteCommand::Playback { action, value } => match action {
            PlaybackAction::PlayPause => np.paused = !np.paused,
            PlaybackAction::Play => np.paused = false,
            PlaybackAction::Pause => np.paused = true,
            PlaybackAction::Stop => {
                state.now_playing = None;
                state.screen = Screen::Item;
            }
            PlaybackAction::SeekRelative => {
                np.position = (np.position + value.unwrap_or(0.0)).clamp(0.0, np.duration)
            }
            PlaybackAction::SeekAbsolute => {
                np.position = value.unwrap_or(0.0).clamp(0.0, np.duration)
            }
            PlaybackAction::Next | PlaybackAction::Previous => {
                let delta = if *action == PlaybackAction::Next {
                    1
                } else {
                    -1
                };
                match lib.sibling(&np.item_id, delta) {
                    Some(item) => *np = now_playing_for(&item, false, Some(np)),
                    None => np.position = 0.0,
                }
            }
        },
        RemoteCommand::SetVolume(v) => np.volume = *v,
        RemoteCommand::SetMute(m) => np.muted = *m,
        RemoteCommand::SetAudioPreset(p) => np.audio_preset = *p,
        RemoteCommand::SetAudioTrack(i) => {
            for t in &mut np.audio_tracks {
                t.selected = t.index == *i;
            }
        }
        RemoteCommand::SetSubtitleTrack(i) => {
            for t in &mut np.subtitle_tracks {
                t.selected = Some(t.index) == *i;
            }
        }
        RemoteCommand::Text { .. } | RemoteCommand::Nav(_) | RemoteCommand::PlayItem { .. } => {}
    }
}

// ---- main ----------------------------------------------------------------------------------

#[tokio::main]
async fn main() {
    let mut port = remote_server::DEFAULT_PORT;
    let mut mdns = true;
    let mut pairing_file: PathBuf = std::env::temp_dir().join("luminance-mock-desktop-pairings.json");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => port = args.next().and_then(|p| p.parse().ok()).expect("--port N"),
            "--no-mdns" => mdns = false,
            "--pairing-file" => pairing_file = args.next().expect("--pairing-file PATH").into(),
            other => {
                eprintln!(
                    "unknown argument {other}; usage: mock_desktop [--port N] [--no-mdns] [--pairing-file PATH]"
                );
                std::process::exit(2);
            }
        }
    }

    let mut config = Config::new("mock-desktop-0001", &pairing_file);
    config.port = port;
    config.advertise_mdns = mdns;
    config.display_name = format!("Mock desktop ({})", remote_server::default_display_name());
    let (handle, mut events) =
        match RemoteServer::start(config.clone(), Arc::new(Placeholder)).await {
            Ok(v) => v,
            Err(e) => {
                eprintln!("mock_desktop: {e}");
                std::process::exit(1);
            }
        };
    println!(
        "mock_desktop: \"{}\" listening on 0.0.0.0:{} (mDNS {}), pairings in {}",
        config.display_name,
        handle.port(),
        if mdns { "on" } else { "off" },
        pairing_file.display()
    );

    let lib = Library::build();
    let first = lib.get("ep-0-1-1").unwrap().item.clone();
    let mut sound = mock_sound();
    let mut profiles = vec!["My sound".to_string()];
    let mut active = profiles[0].clone();
    let mut bound: Option<String> = None;
    let mut sound_bypass = false;
    let mut state = State {
        screen: Screen::Player,
        now_playing: Some(now_playing_for(&first, true, None)),
        text_field: None,
    };
    handle.set_state(state.clone());

    let mut tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tick.tick() => {
                if let Some(np) = state.now_playing.as_mut().filter(|np| !np.paused) {
                    np.position += 0.25;
                    if np.position >= np.duration {
                        match lib.sibling(&np.item_id, 1) {
                            Some(next) => *np = now_playing_for(&next, false, Some(np)),
                            None => {
                                state.now_playing = None;
                                state.screen = Screen::Home;
                            }
                        }
                    }
                    handle.set_state(state.clone());
                }
            }
            ev = events.recv() => {
                let Some(ev) = ev else { break };
                match ev {
                    Event::ShowPairingPin(Some(pin)) => println!("PAIRING PIN: {pin}"),
                    Event::ShowPairingPin(None) => println!("pairing PIN hidden"),
                    Event::DeviceConnected { device_id, device_name } => {
                        println!("connected: {device_name} ({device_id})")
                    }
                    Event::DeviceDisconnected { device_id } => println!("disconnected: {device_id}"),
                    Event::Browse { request, reply } => {
                        let result = lib.browse(&request);
                        match &result {
                            Ok(r) => println!(
                                "browse {:?} parent={:?} search={:?} start={:?} limit={:?} -> {} rows, {} items",
                                request.path, request.parent_id, request.search, request.start, request.limit,
                                r.rows.as_ref().map_or(0, Vec::len),
                                r.items.as_ref().map_or(0, Vec::len),
                            ),
                            Err((code, msg)) => println!("browse {:?} -> error {code:?}: {msg}", request.path),
                        }
                        let _ = reply.send(result);
                    }
                    Event::Settings { page, change, reply } => {
                        println!("settings {page:?} {change:?}");
                        let _ = reply.send(Ok(remote_server::SettingsPage {
                            id: page.unwrap_or_else(|| "top".into()),
                            title: "Settings".into(),
                            parent: None,
                            rows: Vec::new(),
                        }));
                    }
                    Event::Details { item_id, played, favorite, reply } => {
                        println!("details {item_id} played={played:?} favorite={favorite:?}");
                        let _ = reply.send(lib.details(&item_id));
                    }
                    Event::PlaybackInfo { reply } => {
                        use remote_server::{InfoRow, InfoSection, PlaybackInfoPage};
                        let row = |l: &str, v: String| InfoRow { label: l.into(), value: v };
                        let page = match &state.now_playing {
                            Some(np) => PlaybackInfoPage {
                                playing: true,
                                title: np.title.clone(),
                                sections: vec![
                                    InfoSection {
                                        title: "Playback".into(),
                                        rows: vec![
                                            row("Method", "Direct play: the original file".into()),
                                            row("Position", format!("{:.0} s of {:.0} s", np.position, np.duration)),
                                        ],
                                    },
                                    InfoSection {
                                        title: "Video".into(),
                                        rows: vec![row("Source codec", "H.264 (AVC) · High".into()), row("Decoder", "Hardware (mock)".into())],
                                    },
                                ],
                            },
                            None => PlaybackInfoPage::default(),
                        };
                        let _ = reply.send(Ok(page));
                    }
                    Event::Sound { change, reply } => {
                        let remote_server::SoundChange { values, reset, profile, action, name, bypass } = change;
                        if let Some(b) = bypass {
                            sound_bypass = b;
                        }
                        match (action.as_deref(), name) {
                            (Some("new"), n) => {
                                let n = n.unwrap_or_else(|| format!("Profile {}", profiles.len() + 1));
                                profiles.push(n.clone());
                                active = n;
                            }
                            (Some("rename"), Some(n)) => {
                                if let Some(p) = profiles.iter_mut().find(|p| **p == active) {
                                    *p = n.clone();
                                }
                                active = n;
                            }
                            (Some("delete"), _) if profiles.len() > 1 => {
                                profiles.retain(|p| *p != active);
                                active = profiles[0].clone();
                            }
                            (Some("bind"), _) => bound = Some(active.clone()),
                            (Some("unbind"), _) => bound = None,
                            _ => {}
                        }
                        if let Some(p) = profile.filter(|p| profiles.contains(p)) {
                            active = p;
                        }
                        println!("sound {values:?} reset={reset:?}");
                        if reset.is_some() {
                            sound = mock_sound();
                        }
                        for c in &mut sound {
                            if let Some(v) = values.get(&c.id) {
                                c.value = v.clamp(c.min, c.max);
                                c.display = format!("{} {}", c.value, c.unit);
                            }
                        }
                        if !values.is_empty() || reset.is_some() {
                            if let Some(np) = state.now_playing.as_mut() {
                                np.audio_preset = AudioPresetName::Custom;
                            }
                            handle.set_state(state.clone());
                        }
                        let playing = state.now_playing.is_some();
                        let _ = reply.send(Ok(remote_server::SoundPage {
                            preset: state.now_playing.as_ref().map_or(AudioPresetName::Off, |np| np.audio_preset),
                            playing,
                            controls: sound.clone(),
                            profile: active.clone(),
                            profiles: profiles.clone(),
                            output: Some("TV · HDMI".into()),
                            bound: bound.as_ref() == Some(&active),
                            bypass: sound_bypass,
                            meter: playing.then(|| remote_server::SoundMeter {
                                in_momentary: -23.0,
                                out_momentary: -21.5,
                                in_short: -24.0,
                                out_short: -22.0,
                                range_in: Some(9.0),
                                range_out: Some(4.0),
                                level_db: 0.0,
                                match_db: -3.0,
                                note: "Learning how loud this show is, for next time".into(),
                            }),
                        }));
                    }
                    Event::SetProfileImage { bytes, content_type, reply } => {
                        println!("profile image: {} bytes of {content_type}", bytes.len());
                        let _ = reply.send(Ok("Profile picture changed (mock)".into()));
                    }
                    Event::Command(cmd) => {
                        println!("command: {cmd:?}");
                        apply(&cmd, &mut state, &lib);
                        handle.set_state(state.clone());
                    }
                }
            }
        }
    }
    println!("mock_desktop: shutting down");
    handle.shutdown().await;
}

/// A few Custom sound controls, enough for the phone's Sound screen.
fn mock_sound() -> Vec<remote_server::SoundControl> {
    use remote_server::{SoundControl, SoundControlKind};
    let slider = |id: &str, section: &str, label: &str, (min, max, step): (f64, f64, f64), unit: &str, value: f64| SoundControl {
        id: id.into(),
        section: section.into(),
        label: label.into(),
        hint: String::new(),
        kind: SoundControlKind::Slider,
        min,
        max,
        step,
        unit: unit.into(),
        log: false,
        value,
        display: format!("{value} {unit}"),
        options: Vec::new(),
        active: true,
    };
    let mut v = vec![
        SoundControl {
            kind: SoundControlKind::Choice,
            options: vec!["Off".into(), "Gentle".into(), "Medium".into(), "Strong".into()],
            display: "Off".into(),
            ..slider("leveller", "Leveller", "Leveller", (0.0, 3.0, 1.0), "", 0.0)
        },
        SoundControl { kind: SoundControlKind::Toggle, display: "On".into(), ..slider("compressor", "Compressor", "Compressor", (0.0, 1.0, 1.0), "", 1.0) },
        slider("threshold-db", "Compressor", "Threshold", (-60.0, 0.0, 1.0), "dB", -24.0),
        slider("ratio", "Compressor", "Ratio", (1.0, 20.0, 0.1), ":1", 6.0),
        slider("knee-db", "Compressor", "Knee", (0.0, 18.0, 0.5), "dB", 9.0),
        SoundControl { log: true, ..slider("attack-ms", "Compressor", "Attack", (0.5, 200.0, 0.1), "ms", 5.0) },
        SoundControl { kind: SoundControlKind::Toggle, display: "Off".into(), ..slider("eq", "Equalizer", "Equalizer", (0.0, 1.0, 1.0), "", 0.0) },
    ];
    for f in ["31 Hz", "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz"] {
        let id = format!("eq-{}", f.replace(" Hz", "").replace(" kHz", "k"));
        v.push(slider(&id, "Equalizer", f, (-12.0, 12.0, 0.5), "dB", 0.0));
    }
    v.push(SoundControl { kind: SoundControlKind::Toggle, display: "On".into(), ..slider("keep-loudness", "Output", "Keep loudness", (0.0, 1.0, 1.0), "", 1.0) });
    v
}
