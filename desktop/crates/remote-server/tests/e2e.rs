//! End-to-end tests over real sockets on 127.0.0.1.

mod common;

use std::time::Duration;

use common::*;
use remote_server::protocol::{ClientMessage, ServerMessage};
use remote_server::*;
use tokio::time::Instant;

fn playing_state(position: f64) -> State {
    State {
        text_field: None,
        screen: Screen::Player,
        now_playing: Some(NowPlaying {
            item_id: "ep1".into(),
            title: "Born to Be Beavers".into(),
            subtitle: Some("The Angry Beavers · S1E1".into()),
            position,
            duration: 661.0,
            paused: false,
            volume: 100,
            muted: false,
            audio_preset: AudioPresetName::Night,
            audio_tracks: vec![Track {
                index: 1,
                label: "English · Stereo".into(),
                selected: true,
            }],
            subtitle_tracks: vec![],
        }),
    }
}

fn error_code(m: &ServerMessage) -> Option<ErrorCode> {
    match m {
        ServerMessage::Error { code, .. } => Some(*code),
        _ => None,
    }
}

#[test]
fn schema_validator_is_not_trivial() {
    assert!(!validator().is_valid(&serde_json::json!({"type": "nav", "action": "jump"})));
    assert!(!validator().is_valid(&serde_json::json!({"type": "set_volume", "level": 101})));
    assert!(validator().is_valid(&serde_json::json!({"type": "nav", "action": "up"})));
}

#[tokio::test]
async fn hello_unpaired_gets_welcome_false() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&dir.path().join("pairs.json")).await;
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("d1", None)).await;
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::Welcome {
            proto: 1,
            name: "Test desktop".into(),
            paired: false
        }
    );
    // A made-up token is not accepted either.
    send(
        &mut ws,
        &hello("d1", Some("not-a-real-token-but-long-enough-000000")),
    )
    .await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: false, .. }
    ));
    // No state is pushed to an unpaired remote.
    assert!(
        recv_within(&mut ws, Duration::from_millis(200))
            .await
            .is_none()
    );
    server.handle.shutdown().await;
}

#[tokio::test]
async fn full_pairing_flow() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    server.handle.set_state(playing_state(5.0));
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("phone", None)).await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: false, .. }
    ));
    send(&mut ws, &ClientMessage::PairRequest).await;
    assert_eq!(recv(&mut ws).await, ServerMessage::PairPrompt);
    let pin = wait_pin(&mut server.events).await;
    assert_eq!(pin.len(), 4);
    send(&mut ws, &ClientMessage::PairConfirm { pin }).await;
    let token = match recv(&mut ws).await {
        ServerMessage::Paired { token } => token,
        other => panic!("{other:?}"),
    };
    assert!(token.len() >= 32);
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::State(playing_state(5.0))
    );
    // PIN hidden, then the device shows up as connected.
    assert!(matches!(
        wait_event(&mut server.events, |_| true).await,
        Event::ShowPairingPin(None)
    ));
    match wait_event(&mut server.events, |_| true).await {
        Event::DeviceConnected {
            device_id,
            device_name,
        } => {
            assert_eq!(device_id, "phone");
            assert_eq!(device_name, "Phone phone");
        }
        other => panic!("{other:?}"),
    }
    let paired = server.handle.paired_devices();
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].device_id, "phone");
    assert_eq!(paired[0].token, token);
    // The file on disk has it too.
    let on_disk: Vec<PairedDevice> =
        serde_json::from_slice(&std::fs::read(dir.path().join("pairs.json")).unwrap()).unwrap();
    assert_eq!(on_disk, paired);
    server.handle.shutdown().await;
}

#[tokio::test]
async fn wrong_pin_five_times_locks_and_shows_new_pin() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("d1", None)).await;
    recv(&mut ws).await;
    send(&mut ws, &ClientMessage::PairRequest).await;
    recv(&mut ws).await;
    let pin = wait_pin(&mut server.events).await;
    let wrong = format!("{:04}", (pin.parse::<u32>().unwrap() + 1) % 10_000);
    for i in 1..=4 {
        send(&mut ws, &ClientMessage::PairConfirm { pin: wrong.clone() }).await;
        match recv(&mut ws).await {
            ServerMessage::Error { code, message, .. } => {
                assert_eq!(code, ErrorCode::BadPin);
                assert!(message.contains(&format!("{}", 5 - i)), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }
    send(&mut ws, &ClientMessage::PairConfirm { pin: wrong.clone() }).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::PairingLocked)
    );
    let new_pin = wait_pin(&mut server.events).await;
    // The old PIN is no longer valid (unless the new one happens to be equal).
    if new_pin != pin {
        send(&mut ws, &ClientMessage::PairConfirm { pin: pin.clone() }).await;
        assert_eq!(error_code(&recv(&mut ws).await), Some(ErrorCode::BadPin));
    }
    send(&mut ws, &ClientMessage::PairConfirm { pin: new_pin }).await;
    assert!(matches!(recv(&mut ws).await, ServerMessage::Paired { .. }));
    assert!(matches!(recv(&mut ws).await, ServerMessage::State(_)));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn confirm_without_request_is_bad_pin() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&dir.path().join("pairs.json")).await;
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("d1", None)).await;
    recv(&mut ws).await;
    send(&mut ws, &ClientMessage::PairConfirm { pin: "1234".into() }).await;
    assert_eq!(error_code(&recv(&mut ws).await), Some(ErrorCode::BadPin));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn commands_before_pairing_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;

    // Not saying hello first: not_paired, then the server closes.
    let mut ws = connect(server.handle.port()).await;
    send(
        &mut ws,
        &ClientMessage::Nav {
            action: NavAction::Up,
        },
    )
    .await;
    assert_eq!(error_code(&recv(&mut ws).await), Some(ErrorCode::NotPaired));
    expect_closed(&mut ws).await;

    // After hello, unpaired: not_paired but the connection stays.
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("d1", None)).await;
    recv(&mut ws).await;
    for m in [
        ClientMessage::Nav {
            action: NavAction::Select,
        },
        ClientMessage::GetState,
        ClientMessage::PlayItem {
            item_id: "x".into(),
            resume: true,
        },
        ClientMessage::Browse(BrowseRequest {
            request_id: "r1".into(),
            path: BrowsePath::Home,
            parent_id: None,
            start: None,
            limit: None,
            search: None,
            sort: None,
            descending: None,
            filter: None,
            letters: None,
        }),
    ] {
        send(&mut ws, &m).await;
        assert_eq!(error_code(&recv(&mut ws).await), Some(ErrorCode::NotPaired));
    }
    send(&mut ws, &ClientMessage::Ping).await;
    assert_eq!(recv(&mut ws).await, ServerMessage::Pong);
    assert!(
        next_event_within(&mut server.events, Duration::from_millis(100))
            .await
            .is_none()
    );
    server.handle.shutdown().await;
}

#[tokio::test]
async fn reconnect_with_token() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let (ws, token) = pair(&mut server, "phone").await;
    drop(ws);
    wait_event(&mut server.events, |e| {
        matches!(e, Event::DeviceDisconnected { .. })
    })
    .await;
    server.handle.set_state(playing_state(42.0));

    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("phone", Some(&token))).await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: true, .. }
    ));
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::State(playing_state(42.0))
    );
    wait_event(&mut server.events, |e| {
        matches!(e, Event::DeviceConnected { .. })
    })
    .await;

    // The token belongs to "phone" only.
    let mut other = connect(server.handle.port()).await;
    send(&mut other, &hello("other", Some(&token))).await;
    assert!(matches!(
        recv(&mut other).await,
        ServerMessage::Welcome { paired: false, .. }
    ));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn second_connection_of_same_device_replaces_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let (mut first, token) = pair(&mut server, "phone").await;
    let mut second = connect(server.handle.port()).await;
    send(&mut second, &hello("phone", Some(&token))).await;
    assert!(matches!(
        recv(&mut second).await,
        ServerMessage::Welcome { paired: true, .. }
    ));
    recv(&mut second).await;
    expect_closed(&mut first).await;
    // No disconnect/connect churn for the app.
    assert!(
        next_event_within(&mut server.events, Duration::from_millis(200))
            .await
            .is_none()
    );
    send(&mut second, &ClientMessage::Ping).await;
    assert_eq!(recv(&mut second).await, ServerMessage::Pong);
    server.handle.shutdown().await;
}

#[tokio::test]
async fn commands_arrive_as_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let (mut ws, _) = pair(&mut server, "phone").await;
    let cases = [
        (
            ClientMessage::Nav {
                action: NavAction::Back,
            },
            RemoteCommand::Nav(NavAction::Back),
        ),
        (
            ClientMessage::Text {
                text: "beavers".into(),
                submit: true,
            },
            RemoteCommand::Text {
                text: "beavers".into(),
                submit: true,
            },
        ),
        (
            ClientMessage::Playback {
                action: PlaybackAction::SeekRelative,
                value: Some(-10.0),
            },
            RemoteCommand::Playback {
                action: PlaybackAction::SeekRelative,
                value: Some(-10.0),
            },
        ),
        (
            ClientMessage::Playback {
                action: PlaybackAction::PlayPause,
                value: None,
            },
            RemoteCommand::Playback {
                action: PlaybackAction::PlayPause,
                value: None,
            },
        ),
        (
            ClientMessage::SetVolume { level: 80 },
            RemoteCommand::SetVolume(80),
        ),
        (
            ClientMessage::SetMute { muted: true },
            RemoteCommand::SetMute(true),
        ),
        (
            ClientMessage::SetAudioPreset {
                preset: AudioPresetName::DialogBoost,
            },
            RemoteCommand::SetAudioPreset(AudioPresetName::DialogBoost),
        ),
        (
            ClientMessage::SetAudioTrack { index: 2 },
            RemoteCommand::SetAudioTrack(2),
        ),
        (
            ClientMessage::SetSubtitleTrack { index: None },
            RemoteCommand::SetSubtitleTrack(None),
        ),
        (
            ClientMessage::SetSubtitleTrack { index: Some(4) },
            RemoteCommand::SetSubtitleTrack(Some(4)),
        ),
        (
            ClientMessage::PlayItem {
                item_id: "a1".into(),
                resume: true,
            },
            RemoteCommand::PlayItem {
                item_id: "a1".into(),
                resume: true,
            },
        ),
    ];
    for (msg, expected) in cases {
        send(&mut ws, &msg).await;
        match wait_event(&mut server.events, |_| true).await {
            Event::Command(c) => assert_eq!(c, expected),
            other => panic!("{other:?}"),
        }
    }

    // get_state is answered directly.
    server.handle.set_state(playing_state(1.0));
    assert!(matches!(recv(&mut ws).await, ServerMessage::State(_)));
    send(&mut ws, &ClientMessage::GetState).await;
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::State(playing_state(1.0))
    );

    // Bad input keeps the connection.
    send_raw(&mut ws, "{not json").await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::BadRequest)
    );
    send_raw(&mut ws, r#"{"type":"teleport"}"#).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::UnknownType)
    );
    send_raw(&mut ws, r#"{"no_type":1}"#).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::BadRequest)
    );
    send_raw(&mut ws, r#"{"type":"set_volume","level":150}"#).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::BadRequest)
    );
    send_raw(&mut ws, r#"{"type":"nav","action":"jump"}"#).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::BadRequest)
    );
    send_raw(&mut ws, r#"{"type":"playback","action":"seek_absolute"}"#).await;
    assert_eq!(
        error_code(&recv(&mut ws).await),
        Some(ErrorCode::BadRequest)
    );
    send_raw(
        &mut ws,
        r#"{"type":"browse","request_id":"rx","path":"items","limit":500}"#,
    )
    .await;
    match recv(&mut ws).await {
        ServerMessage::Error {
            code, request_id, ..
        } => {
            assert_eq!(code, ErrorCode::BadRequest);
            assert_eq!(request_id.as_deref(), Some("rx"));
        }
        other => panic!("{other:?}"),
    }
    send(&mut ws, &ClientMessage::Ping).await;
    assert_eq!(recv(&mut ws).await, ServerMessage::Pong);
    assert!(
        next_event_within(&mut server.events, Duration::from_millis(100))
            .await
            .is_none()
    );
    server.handle.shutdown().await;
}

fn browse_msg(id: &str) -> ClientMessage {
    ClientMessage::Browse(BrowseRequest {
        request_id: id.into(),
        path: BrowsePath::Items,
        parent_id: Some("lib".into()),
        start: Some(0),
        limit: Some(50),
        search: None,
        sort: None,
        descending: None,
        filter: None,
        letters: None,
    })
}

#[tokio::test]
async fn browse_round_trip_error_and_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = test_config(&dir.path().join("pairs.json"));
    config.browse_timeout = Duration::from_millis(300);
    let mut server = start_with(config).await;
    let (mut ws, _) = pair(&mut server, "phone").await;

    // Success.
    send(&mut ws, &browse_msg("r1")).await;
    let result = BrowseResult {
        rows: None,
        items: Some(vec![BrowseItem::new(
            "s1",
            "The Angry Beavers",
            "Series",
            true,
        )]),
        total: Some(1),
        letters: None,
    };
    match wait_event(&mut server.events, |_| true).await {
        Event::Browse { request, reply } => {
            assert_eq!(request.request_id, "r1");
            assert_eq!(request.parent_id.as_deref(), Some("lib"));
            reply.send(Ok(result.clone())).unwrap();
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::BrowseResult {
            request_id: "r1".into(),
            result
        }
    );

    // The app answers with an error.
    send(&mut ws, &browse_msg("r2")).await;
    match wait_event(&mut server.events, |_| true).await {
        Event::Browse { reply, .. } => reply
            .send(Err((ErrorCode::NotFound, "no such folder".into())))
            .unwrap(),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        recv(&mut ws).await,
        ServerMessage::error(ErrorCode::NotFound, "no such folder", Some("r2".into()))
    );

    // The app never answers: unavailable after the timeout.
    send(&mut ws, &browse_msg("r3")).await;
    let started = Instant::now();
    let _pending_reply = match wait_event(&mut server.events, |_| true).await {
        Event::Browse { reply, .. } => reply,
        other => panic!("{other:?}"),
    };
    match recv(&mut ws).await {
        ServerMessage::Error {
            code, request_id, ..
        } => {
            assert_eq!(code, ErrorCode::Unavailable);
            assert_eq!(request_id.as_deref(), Some("r3"));
        }
        other => panic!("{other:?}"),
    }
    assert!(started.elapsed() >= Duration::from_millis(250));

    // Other messages are served while a browse is pending.
    send(&mut ws, &browse_msg("r4")).await;
    let _pending = wait_event(&mut server.events, |_| true).await;
    send(&mut ws, &ClientMessage::Ping).await;
    assert_eq!(recv(&mut ws).await, ServerMessage::Pong);
    server.handle.shutdown().await;
}

#[test]
fn default_browse_timeout_is_ten_seconds() {
    let c = Config::new("i", "/tmp/x.json");
    assert_eq!(c.browse_timeout, Duration::from_secs(10));
    assert_eq!(c.idle_timeout, Duration::from_secs(45));
    assert_eq!(c.port, 47800);
    assert!(c.advertise_mdns);
}

#[tokio::test]
async fn position_updates_are_throttled() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    server.handle.set_state(playing_state(0.0));
    let (mut ws, _) = pair(&mut server, "phone").await;
    let paired_at = Instant::now();

    // Ten position-only updates in ~300 ms: nothing at once, then one update with the
    // latest position about a second after the last state.
    for i in 1..=10 {
        server.handle.set_state(playing_state(f64::from(i) * 0.1));
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(
        recv_within(&mut ws, Duration::from_millis(400))
            .await
            .is_none()
    );
    let msg = recv(&mut ws).await;
    let elapsed = paired_at.elapsed();
    assert_eq!(msg, ServerMessage::State(playing_state(1.0)));
    assert!(
        elapsed >= Duration::from_millis(850) && elapsed < Duration::from_millis(1600),
        "{elapsed:?}"
    );
    assert!(
        recv_within(&mut ws, Duration::from_millis(300))
            .await
            .is_none()
    );

    // A non-position change goes out at once, even right after a position update.
    let mut paused = playing_state(1.1);
    paused.now_playing.as_mut().unwrap().paused = true;
    let t = Instant::now();
    server.handle.set_state(paused.clone());
    assert_eq!(recv(&mut ws).await, ServerMessage::State(paused));
    assert!(t.elapsed() < Duration::from_millis(300));

    // Setting the same state again sends nothing.
    server.handle.set_state(server.handle.state());
    assert!(
        recv_within(&mut ws, Duration::from_millis(300))
            .await
            .is_none()
    );

    // A position change more than a second after the last send goes out at once.
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let mut later = server.handle.state();
    later.now_playing.as_mut().unwrap().position = 5.0;
    let t = Instant::now();
    server.handle.set_state(later.clone());
    assert_eq!(recv(&mut ws).await, ServerMessage::State(later));
    assert!(t.elapsed() < Duration::from_millis(300));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn ping_pong_and_idle_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = test_config(&dir.path().join("pairs.json"));
    config.idle_timeout = Duration::from_millis(400);
    let server = start_with(config).await;
    let mut ws = connect(server.handle.port()).await;
    // Ping is fine before hello and keeps the connection alive.
    for _ in 0..4 {
        send(&mut ws, &ClientMessage::Ping).await;
        assert_eq!(recv(&mut ws).await, ServerMessage::Pong);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    send(&mut ws, &hello("d1", None)).await;
    recv(&mut ws).await;
    let t = Instant::now();
    expect_closed(&mut ws).await;
    assert!(t.elapsed() >= Duration::from_millis(300));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn image_endpoint_requires_token() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let port = server.handle.port();
    let (_ws, token) = pair(&mut server, "phone").await;

    let (status, _, _) = http_get(port, "/image/img1?type=Primary&w=300").await;
    assert_eq!(status, 401);
    let (status, _, _) = http_get(port, "/image/img1?type=Primary&w=300&token=nope").await;
    assert_eq!(status, 401);
    assert!(server.images.requests.lock().unwrap().is_empty());

    let (status, headers, body) = http_get(
        port,
        &format!("/image/img1?type=Backdrop&w=300&token={token}"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body, b"\x89PNGfake");
    assert_eq!(header(&headers, "content-type"), Some("image/png"));
    assert!(
        header(&headers, "cache-control")
            .unwrap()
            .contains("max-age=86400")
    );

    http_get(port, &format!("/image/img1?w=5&token={token}")).await;
    http_get(
        port,
        &format!("/image/img1?type=Thumb&w=99999&token={token}"),
    )
    .await;
    let (status, _, _) = http_get(port, &format!("/image/missing?token={token}")).await;
    assert_eq!(status, 404);
    let reqs = server.images.requests.lock().unwrap().clone();
    assert_eq!(
        reqs,
        vec![
            ("img1".into(), "Backdrop".into(), 300),
            ("img1".into(), "Primary".into(), 32),
            ("img1".into(), "Thumb".into(), 1920),
            ("missing".into(), "Primary".into(), 400),
        ]
    );
    server.handle.shutdown().await;
}

#[tokio::test]
async fn health_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&dir.path().join("pairs.json")).await;
    let (status, headers, body) = http_get(server.handle.port(), "/health").await;
    assert_eq!(status, 200);
    assert!(
        header(&headers, "content-type")
            .unwrap()
            .starts_with("application/json")
    );
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"ok": true, "proto": 1, "name": "Test desktop"})
    );
    server.handle.shutdown().await;
}

#[tokio::test]
async fn pairing_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pairs.json");
    let mut server = start(&file).await;
    let (_ws, token) = pair(&mut server, "phone").await;
    server.handle.shutdown().await;
    // Shutting down closes the connection and reports it.
    wait_event(&mut server.events, |e| {
        matches!(e, Event::DeviceDisconnected { .. })
    })
    .await;

    let server = start(&file).await;
    assert_eq!(server.handle.paired_devices().len(), 1);
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("phone", Some(&token))).await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: true, .. }
    ));
    assert!(matches!(recv(&mut ws).await, ServerMessage::State(_)));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn forget_device_disconnects_and_unpairs() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let (mut ws, token) = pair(&mut server, "phone").await;
    server.handle.forget_device("phone");
    assert_eq!(error_code(&recv(&mut ws).await), Some(ErrorCode::NotPaired));
    expect_closed(&mut ws).await;
    match wait_event(&mut server.events, |_| true).await {
        Event::DeviceDisconnected { device_id } => assert_eq!(device_id, "phone"),
        other => panic!("{other:?}"),
    }
    assert!(server.handle.paired_devices().is_empty());

    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("phone", Some(&token))).await;
    assert!(matches!(
        recv(&mut ws).await,
        ServerMessage::Welcome { paired: false, .. }
    ));
    let (status, _, _) =
        http_get(server.handle.port(), &format!("/image/img1?token={token}")).await;
    assert_eq!(status, 401);
    server.handle.shutdown().await;
}

#[tokio::test]
async fn pin_is_hidden_when_the_requesting_remote_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let mut ws = connect(server.handle.port()).await;
    send(&mut ws, &hello("d1", None)).await;
    recv(&mut ws).await;
    send(&mut ws, &ClientMessage::PairRequest).await;
    recv(&mut ws).await;
    wait_pin(&mut server.events).await;
    drop(ws);
    assert!(matches!(
        wait_event(&mut server.events, |_| true).await,
        Event::ShowPairingPin(None)
    ));
    server.handle.shutdown().await;
}

#[tokio::test]
async fn one_pin_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = start(&dir.path().join("pairs.json")).await;
    let port = server.handle.port();
    let mut a = connect(port).await;
    let mut b = connect(port).await;
    for (ws, id) in [(&mut a, "a"), (&mut b, "b")] {
        send(ws, &hello(id, None)).await;
        recv(ws).await;
    }
    send(&mut a, &ClientMessage::PairRequest).await;
    recv(&mut a).await;
    let pin_a = wait_pin(&mut server.events).await;
    send(&mut b, &ClientMessage::PairRequest).await;
    recv(&mut b).await;
    let pin_b = wait_pin(&mut server.events).await;
    assert_eq!(pin_a, pin_b);
    // a leaving does not hide the PIN b is still using.
    drop(a);
    assert!(
        next_event_within(&mut server.events, Duration::from_millis(200))
            .await
            .is_none()
    );
    send(&mut b, &ClientMessage::PairConfirm { pin: pin_b }).await;
    assert!(matches!(recv(&mut b).await, ServerMessage::Paired { .. }));
    server.handle.shutdown().await;
}

#[tokio::test]
#[ignore = "needs multicast on the local network"]
async fn advertises_over_mdns() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = test_config(&dir.path().join("pairs.json"));
    config.advertise_mdns = true;
    config.instance_id = "mdns-test-instance".into();
    config.display_name = "mDNS test desktop".into();
    let server = start_with(config).await;
    let port = server.handle.port();
    let found = tokio::task::spawn_blocking(move || {
        let daemon = mdns_sd::ServiceDaemon::new().unwrap();
        let rx = daemon.browse(MDNS_SERVICE_TYPE).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut found = false;
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                    if info.get_property_val_str("id") == Some("mdns-test-instance") {
                        assert_eq!(info.get_port(), port);
                        assert_eq!(info.get_property_val_str("proto"), Some("1"));
                        assert_eq!(info.get_property_val_str("name"), Some("mDNS test desktop"));
                        found = true;
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.shutdown();
        found
    })
    .await
    .unwrap();
    assert!(found, "service not found over mDNS");
    server.handle.shutdown().await;
}
