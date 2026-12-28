//! The serde types against protocol/examples and protocol/schema.json.

mod common;

use common::{assert_valid, protocol_dir};
use remote_server::protocol::*;
use serde_json::Value;

/// JSON equality where numbers compare by value (so `-10` equals `-10.0`).
fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| json_eq(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}

fn client_variant(m: &ClientMessage) -> &'static str {
    match m {
        ClientMessage::Hello { .. } => "hello",
        ClientMessage::PairRequest => "pair_request",
        ClientMessage::PairConfirm { .. } => "pair_confirm",
        ClientMessage::Ping => "ping",
        ClientMessage::Nav { .. } => "nav",
        ClientMessage::Text { .. } => "text",
        ClientMessage::Playback { .. } => "playback",
        ClientMessage::SetVolume { .. } => "set_volume",
        ClientMessage::SetMute { .. } => "set_mute",
        ClientMessage::SetAudioPreset { .. } => "set_audio_preset",
        ClientMessage::SetAudioTrack { .. } => "set_audio_track",
        ClientMessage::SetSubtitleTrack { .. } => "set_subtitle_track",
        ClientMessage::Browse(_) => "browse",
        ClientMessage::Details { .. } => "details",
        ClientMessage::Settings { .. } => "settings",
        ClientMessage::SettingsChange { .. } => "settings_change",
        ClientMessage::PlaybackInfo { .. } => "playback_info",
        ClientMessage::Sound { .. } => "sound",
        ClientMessage::SetSound { .. } => "set_sound",
        ClientMessage::SetProfileImage { .. } => "set_profile_image",
        ClientMessage::PlayItem { .. } => "play_item",
        ClientMessage::GetState => "get_state",
    }
}

fn server_variant(m: &ServerMessage) -> &'static str {
    match m {
        ServerMessage::Welcome { .. } => "welcome",
        ServerMessage::PairPrompt => "pair_prompt",
        ServerMessage::Paired { .. } => "paired",
        ServerMessage::State(_) => "state",
        ServerMessage::BrowseResult { .. } => "browse_result",
        ServerMessage::DetailsResult { .. } => "details_result",
        ServerMessage::SettingsResult { .. } => "settings_result",
        ServerMessage::PlaybackInfoResult { .. } => "playback_info_result",
        ServerMessage::ProfileImageResult { .. } => "profile_image_result",
        ServerMessage::SoundResult { .. } => "sound_result",
        ServerMessage::Error { .. } => "error",
        ServerMessage::Pong => "pong",
    }
}

#[test]
fn every_example_round_trips() {
    let dir = protocol_dir().join("examples");
    let mut seen = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let original: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_valid(&original);
        assert_eq!(original["type"], name.as_str(), "{name}: type field");
        let is_client = CLIENT_MESSAGE_TYPES.contains(&name.as_str());
        let reserialized = if is_client {
            let m: ClientMessage =
                serde_json::from_value(original.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(client_variant(&m), name);
            serde_json::to_value(&m).unwrap()
        } else {
            let m: ServerMessage =
                serde_json::from_value(original.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(server_variant(&m), name);
            serde_json::to_value(&m).unwrap()
        };
        assert!(
            json_eq(&original, &reserialized),
            "{name}: re-serialized differs\n{original}\n{reserialized}"
        );
        assert_valid(&reserialized);
        seen.push(name);
    }
    assert_eq!(seen.len(), 34, "expected 34 example files, got {seen:?}");
}

#[test]
fn unknown_fields_are_ignored_and_optionals_may_be_missing() {
    let m: ClientMessage = serde_json::from_str(r#"{"type":"pair_request","extra":1}"#).unwrap();
    assert_eq!(m, ClientMessage::PairRequest);
    let m: ClientMessage =
        serde_json::from_str(r#"{"type":"hello","device_id":"d","device_name":"n","x":[1]}"#)
            .unwrap();
    assert_eq!(
        m,
        ClientMessage::Hello {
            device_id: "d".into(),
            device_name: "n".into(),
            token: None
        }
    );
    let m: ClientMessage =
        serde_json::from_str(r#"{"type":"browse","request_id":"1","path":"home"}"#).unwrap();
    assert!(matches!(
        m,
        ClientMessage::Browse(BrowseRequest {
            path: BrowsePath::Home,
            limit: None,
            ..
        })
    ));
    let m: ClientMessage = serde_json::from_str(r#"{"type":"set_subtitle_track"}"#).unwrap();
    assert_eq!(m, ClientMessage::SetSubtitleTrack { index: None });
    let m: ServerMessage =
        serde_json::from_str(r#"{"type":"browse_result","request_id":"r"}"#).unwrap();
    assert_eq!(
        m,
        ServerMessage::BrowseResult {
            request_id: "r".into(),
            result: BrowseResult::default()
        }
    );
}

fn sample_item(id: &str) -> BrowseItem {
    BrowseItem {
        id: id.into(),
        name: "Born to Be Beavers".into(),
        item_type: "Episode".into(),
        subtitle: Some("The Angry Beavers · S1E1".into()),
        year: Some(1997),
        runtime_seconds: Some(661.0),
        played: Some(false),
        progress: Some(0.25),
        has_children: false,
        unplayed: None,
        index: Some(1),
        overview: Some("Norb and Dag move out.".into()),
    }
}

fn sample_now_playing() -> NowPlaying {
    NowPlaying {
        item_id: "a1".into(),
        title: "Born to Be Beavers".into(),
        subtitle: None,
        position: 1.5,
        duration: 661.0,
        paused: true,
        volume: 0,
        muted: true,
        audio_preset: AudioPresetName::DialogBoost,
        audio_tracks: vec![Track {
            index: 1,
            label: "English".into(),
            selected: true,
        }],
        subtitle_tracks: vec![],
    }
}

#[test]
fn constructed_messages_match_the_schema() {
    let mut client = vec![
        ClientMessage::Hello {
            device_id: "d".into(),
            device_name: "n".into(),
            token: Some("t".repeat(40)),
        },
        ClientMessage::Hello {
            device_id: "d".into(),
            device_name: "n".into(),
            token: None,
        },
        ClientMessage::PairRequest,
        ClientMessage::PairConfirm { pin: "0042".into() },
        ClientMessage::Ping,
        ClientMessage::Text {
            text: "beavers".into(),
            submit: false,
        },
        ClientMessage::SetVolume { level: 100 },
        ClientMessage::SetMute { muted: false },
        ClientMessage::SetAudioTrack { index: 2 },
        ClientMessage::SetSubtitleTrack { index: Some(3) },
        ClientMessage::SetSubtitleTrack { index: None },
        ClientMessage::PlayItem {
            item_id: "x".into(),
            resume: false,
        },
        ClientMessage::GetState,
    ];
    for action in [
        NavAction::Up,
        NavAction::Down,
        NavAction::Left,
        NavAction::Right,
        NavAction::Select,
        NavAction::Back,
        NavAction::Home,
        NavAction::Menu,
    ] {
        client.push(ClientMessage::Nav { action });
    }
    for action in [
        PlaybackAction::PlayPause,
        PlaybackAction::Play,
        PlaybackAction::Pause,
        PlaybackAction::Stop,
        PlaybackAction::Next,
        PlaybackAction::Previous,
    ] {
        client.push(ClientMessage::Playback {
            action,
            value: None,
        });
    }
    client.push(ClientMessage::Playback {
        action: PlaybackAction::SeekAbsolute,
        value: Some(30.5),
    });
    client.push(ClientMessage::Playback {
        action: PlaybackAction::SeekRelative,
        value: Some(-10.0),
    });
    for preset in [
        AudioPresetName::Off,
        AudioPresetName::Normalize,
        AudioPresetName::Night,
        AudioPresetName::DialogBoost,
    ] {
        client.push(ClientMessage::SetAudioPreset { preset });
    }
    for path in [BrowsePath::Home, BrowsePath::Views, BrowsePath::Items] {
        client.push(ClientMessage::Browse(BrowseRequest {
            request_id: "r1".into(),
            path,
            parent_id: None,
            start: None,
            limit: None,
            search: None,
            sort: None,
            descending: None,
            filter: None,
            letters: None,
        }));
    }
    client.push(ClientMessage::Browse(BrowseRequest {
        request_id: "r2".into(),
        path: BrowsePath::Items,
        parent_id: Some("p".into()),
        start: Some(100),
        limit: Some(200),
        search: Some("q".into()),
        sort: Some("added".into()),
        descending: Some(true),
        filter: Some("unwatched".into()),
        letters: Some(true),
    }));
    client.push(ClientMessage::Details {
        request_id: "r3".into(),
        item_id: "i".into(),
        played: Some(true),
        favorite: None,
    });
    for m in &client {
        let v = serde_json::to_value(m).unwrap();
        assert_valid(&v);
        assert_eq!(&serde_json::from_value::<ClientMessage>(v).unwrap(), m);
    }

    let mut server = vec![
        ServerMessage::Welcome {
            proto: PROTO_VERSION,
            name: "Living room".into(),
            paired: true,
        },
        ServerMessage::PairPrompt,
        ServerMessage::Paired {
            token: "x".repeat(40),
        },
        ServerMessage::State(State::default()),
        ServerMessage::State(State {
            screen: Screen::Player,
            now_playing: Some(sample_now_playing()),
            text_field: Some(remote_server::TextField { label: "Search".into(), text: "beav".into(), secret: false }),
        }),
        ServerMessage::BrowseResult {
            request_id: "r".into(),
            result: BrowseResult::default(),
        },
        ServerMessage::BrowseResult {
            request_id: "r".into(),
            result: BrowseResult {
                rows: Some(vec![BrowseRow {
                    title: "Next Up".into(),
                    items: vec![
                        sample_item("a"),
                        BrowseItem::new("s", "Show", "Series", true),
                    ],
                }]),
                items: Some(vec![sample_item("b")]),
                total: Some(2),
                letters: Some([("#".to_string(), 0), ("A".to_string(), 1)].into()),
            },
        },
        ServerMessage::Pong,
    ];
    for screen in [
        Screen::Home,
        Screen::Library,
        Screen::Item,
        Screen::Player,
        Screen::Settings,
        Screen::Login,
    ] {
        server.push(ServerMessage::State(State {
            screen,
            now_playing: None,
            text_field: None,
        }));
    }
    for code in [
        ErrorCode::NotPaired,
        ErrorCode::BadPin,
        ErrorCode::PairingLocked,
        ErrorCode::UnknownType,
        ErrorCode::BadRequest,
        ErrorCode::NotFound,
        ErrorCode::Unavailable,
        ErrorCode::Internal,
    ] {
        server.push(ServerMessage::error(code, "m", None));
        server.push(ServerMessage::error(code, "m", Some("r".into())));
    }
    for m in &server {
        let v = serde_json::to_value(m).unwrap();
        assert_valid(&v);
        assert_eq!(&serde_json::from_value::<ServerMessage>(v).unwrap(), m);
    }
}
