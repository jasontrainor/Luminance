//! Offline tests against a wiremock server.

use jellyfin_client::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn device() -> DeviceInfo {
    DeviceInfo { client: "luminance".into(), device: "Test PC".into(), device_id: "dev123".into(), version: "0.1.0".into() }
}

fn session(url: &str) -> Session {
    Session {
        server_url: url.into(),
        server_id: "srv".into(),
        server_name: Some("Test".into()),
        user_id: "user1".into(),
        user_name: "alice".into(),
        access_token: "tok123".into(),
    }
}

fn logged_in(server: &MockServer, cache: Option<std::path::PathBuf>) -> JellyfinClient {
    JellyfinClient::with_session(session(&server.uri()), device(), cache).unwrap()
}

const AUTH_TOKEN: &str =
    "MediaBrowser Client=\"luminance\", Device=\"Test PC\", DeviceId=\"dev123\", Version=\"0.1.0\", Token=\"tok123\"";

/// Exact match on the raw Authorization header (wiremock's `header` matcher splits on commas).
fn auth_is(expected: &'static str) -> impl Fn(&Request) -> bool + Send + Sync + 'static {
    move |r: &Request| r.headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(expected)
}

fn auth_result() -> Value {
    json!({
        "User": { "Name": "alice", "Id": "user1", "ServerId": "srv", "ServerName": "Home" },
        "AccessToken": "tok123",
        "ServerId": "srv",
        "SessionInfo": { "Id": "s" }
    })
}

fn qr(items: Value) -> Value {
    json!({ "Items": items, "TotalRecordCount": 2, "StartIndex": 0 })
}

fn episode_json() -> Value {
    json!({
        "Id": "ep1", "Name": "Born to Be Beavers", "Type": "Episode", "MediaType": "Video",
        "SeriesName": "The Angry Beavers", "SeriesId": "ser1", "SeasonId": "sea1",
        "IndexNumber": 1, "ParentIndexNumber": 1, "RunTimeTicks": 6_000_000_000i64,
        "UserData": { "Played": false, "PlaybackPositionTicks": 1_500_000_000i64, "IsFavorite": true, "Key": "k", "PlayCount": 0 },
        "ImageTags": { "Primary": "p1" },
        "BackdropImageTags": [],
        "ParentBackdropItemId": "ser1", "ParentBackdropImageTags": ["bd1"],
        "ParentLogoItemId": "ser1", "ParentLogoImageTag": "lg1",
        "SeriesPrimaryImageTag": "sp1",
        "ImageBlurHashes": { "Primary": { "p1": "LEHV6nWB2yk8" } },
        "SomethingNew": { "ignored": true }
    })
}

#[tokio::test]
async fn auth_header_before_and_after_login() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .and(auth_is(
            "MediaBrowser Client=\"luminance\", Device=\"Test PC\", DeviceId=\"dev123\", Version=\"0.1.0\"",
        ))
        .and(body_partial_json(json!({ "Username": "alice", "Pw": "secret" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth_result()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/UserViews"))
        .and(query_param("userId", "user1"))
        .and(auth_is(AUTH_TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(qr(json!([{ "Id": "lib1", "Name": "Shows", "CollectionType": "tvshows" }]))))
        .expect(1)
        .mount(&server)
        .await;

    let c = JellyfinClient::new(&format!("{}/", server.uri()), device(), None).unwrap();
    assert!(c.session().is_none());
    assert!(matches!(c.user_views(Source::Network).await, Err(Error::NotLoggedIn)));
    let s = c.authenticate_by_name("alice", "secret").await.unwrap();
    assert_eq!(s.user_id, "user1");
    assert_eq!(s.access_token, "tok123");
    assert_eq!(s.server_url, server.uri());
    assert_eq!(c.session(), Some(s));
    let views = c.user_views(Source::Network).await.unwrap();
    assert_eq!(views[0].collection_type.as_deref(), Some("tvshows"));
}

#[tokio::test]
async fn maps_status_codes() {
    let server = MockServer::start().await;
    Mock::given(path("/UserViews")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    Mock::given(path("/Shows/NextUp"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let c = logged_in(&server, None);
    assert!(matches!(c.user_views(Source::Network).await, Err(Error::Unauthorized)));
    match c.next_up(5, Source::Network).await {
        Err(Error::Http(500, body)) => assert_eq!(body, "boom"),
        other => panic!("{other:?}"),
    }
    // Nothing listening: network error.
    let dead = JellyfinClient::with_session(session("http://127.0.0.1:9"), device(), None).unwrap();
    let e = dead.user_views(Source::Network).await.unwrap_err();
    assert!(e.is_offline(), "{e:?}");
}

#[tokio::test]
async fn quick_connect_flow() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_json(true))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Initiate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Authenticated": false, "Secret": "sec", "Code": "123456", "DeviceId": "dev123",
            "DeviceName": "Test PC", "AppName": "luminance", "AppVersion": "0.1.0", "DateAdded": "2026-01-01T00:00:00Z"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Connect"))
        .and(query_param("secret", "sec"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Authenticated": true, "Secret": "sec", "Code": "123456" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateWithQuickConnect"))
        .and(body_partial_json(json!({ "Secret": "sec" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth_result()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Sessions/Logout"))
        .and(auth_is(AUTH_TOKEN))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let c = JellyfinClient::new(&server.uri(), device(), None).unwrap();
    assert!(c.quick_connect_enabled().await.unwrap());
    let st = c.quick_connect_initiate().await.unwrap();
    assert_eq!(st.code, "123456");
    assert!(!st.authenticated);
    assert!(c.quick_connect_check(&st.secret).await.unwrap());
    let s = c.quick_connect_authenticate(&st.secret).await.unwrap();
    assert_eq!(s.user_name, "alice");
    c.logout().await.unwrap();
    assert!(c.session().is_none());
}

#[tokio::test]
async fn browse_paths_and_params() {
    let server = MockServer::start().await;
    let list = qr(json!([episode_json()]));
    let img = "Primary,Backdrop,Thumb,Logo";
    Mock::given(path("/UserItems/Resume"))
        .and(query_param("userId", "user1"))
        .and(query_param("limit", "12"))
        .and(query_param("mediaTypes", "Video"))
        .and(query_param("enableImageTypes", img))
        .and(query_param("imageTypeLimit", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/Shows/NextUp"))
        .and(query_param("userId", "user1"))
        .and(query_param("limit", "8"))
        .and(query_param("enableImageTypes", img))
        .respond_with(ResponseTemplate::new(200).set_body_json(list.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/Items/Latest"))
        .and(query_param("parentId", "lib1"))
        .and(query_param("limit", "16"))
        .and(query_param("userId", "user1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([episode_json()])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .and(query_param("parentId", "lib1"))
        .and(query_param("includeItemTypes", "Movie,Series"))
        .and(query_param("recursive", "true"))
        .and(query_param("sortBy", "SortName"))
        .and(query_param("sortOrder", "Descending"))
        .and(query_param("startIndex", "50"))
        .and(query_param("limit", "25"))
        .and(query_param("filters", "IsUnplayed"))
        .and(query_param("enableImageTypes", img))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Items": [episode_json()], "TotalRecordCount": 120, "StartIndex": 50 })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .and(query_param("searchTerm", "beaver"))
        .and(query_param("includeItemTypes", "Movie,Series,Episode"))
        .and(query_param("limit", "20"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list.clone()))
        .expect(1)
        .mount(&server)
        .await;
    let mut detail = episode_json();
    let people: Vec<Value> = (0..20)
        .map(|i| json!({ "Name": format!("Actor {i}"), "Id": format!("p{i}"), "Type": "Actor", "Role": "Someone" }))
        .chain([json!({ "Name": "Dir", "Id": "d", "Type": "Director" }), json!({ "Name": "Prod", "Id": "x", "Type": "Producer" })])
        .collect();
    detail["People"] = json!(people);
    detail["Overview"] = json!("Two beavers leave home.");
    detail["Chapters"] = json!([{ "StartPositionTicks": 0, "Name": "Start" }, { "StartPositionTicks": 600_000_000i64, "Name": "Act 2" }]);
    detail["Trickplay"] = json!({ "ms1": { "320": { "Width": 320, "Height": 180, "TileWidth": 10, "TileHeight": 10, "ThumbnailCount": 60, "Interval": 10000, "Bandwidth": 1 } } });
    detail["MediaStreams"] = json!([{ "Index": 0, "Type": "Video", "Codec": "h264", "Height": 480, "Width": 640 }, { "Index": 1, "Type": "Audio", "Codec": "aac", "Channels": 2, "Language": "eng", "IsDefault": true }]);
    Mock::given(method("GET"))
        .and(path("/Items/ep1"))
        .and(query_param("userId", "user1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(detail))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/Shows/ser1/Seasons"))
        .and(query_param("userId", "user1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(qr(json!([{ "Id": "sea1", "Type": "Season", "IndexNumber": 1, "IsFolder": true }]))))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/Shows/ser1/Episodes"))
        .and(query_param("userId", "user1"))
        .and(query_param("seasonId", "sea1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/MediaSegments/ep1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Items": [
            { "Id": "a", "ItemId": "ep1", "Type": "Intro", "StartTicks": 0, "EndTicks": 300_000_000i64 },
            { "Id": "b", "ItemId": "ep1", "Type": "SomethingNew", "StartTicks": 10, "EndTicks": 20 }
        ], "TotalRecordCount": 2, "StartIndex": 0 })))
        .mount(&server)
        .await;

    let c = logged_in(&server, None);
    let resume = c.resume(12, Source::Network).await.unwrap();
    let ep = &resume[0];
    assert_eq!(ep.episode_label().as_deref(), Some("S1E1"));
    assert_eq!(ep.runtime_seconds(), Some(600.0));
    assert_eq!(ep.resume_seconds(), 150.0);
    assert!((ep.progress() - 0.25).abs() < 1e-6);
    assert!(ep.is_favorite());
    assert!(ep.is_playable());
    assert_eq!(ep.backdrop(), Some(("ser1".into(), "bd1".into())));
    assert_eq!(ep.logo(), Some(("ser1".into(), "lg1".into())));
    assert_eq!(ep.primary(), Some(("ep1".into(), "p1".into())));
    assert_eq!(ep.thumb(), Some(("ser1".into(), "bd1".into(), ImageType::Backdrop)));
    assert_eq!(ep.blur_hash(ImageType::Primary, "p1"), Some("LEHV6nWB2yk8"));

    assert_eq!(c.next_up(8, Source::Network).await.unwrap().len(), 1);
    assert_eq!(c.latest("lib1", 16, Source::Network).await.unwrap().len(), 1);
    let q = ItemsQuery {
        parent_id: Some("lib1".into()),
        include_item_types: vec!["Movie".into(), "Series".into()],
        recursive: true,
        sort_by: vec!["SortName".into()],
        sort_order: Some(SortOrder::Descending),
        start: 50,
        limit: Some(25),
        filters: vec!["IsUnplayed".into()],
        ..Default::default()
    };
    let page = c.items(&q, Source::Network).await.unwrap();
    assert_eq!((page.total, page.start, page.items.len()), (120, 50, 1));
    assert_eq!(c.search("beaver", 20).await.unwrap().len(), 1);

    let it = c.item("ep1", Source::Network).await.unwrap();
    assert_eq!(it.people.len(), 13, "12 cast + director, producer dropped");
    assert!(it.people.iter().any(|p| p.kind.as_deref() == Some("Director")));
    assert_eq!(it.chapters[1].start_seconds(), 60.0);
    assert_eq!(it.trickplay["ms1"]["320"].thumbnail_count, 60);
    assert_eq!(it.audio_streams().count(), 1);

    let seasons = c.seasons("ser1", Source::Network).await.unwrap();
    assert!(!seasons[0].is_playable());
    assert_eq!(c.episodes("ser1", Some("sea1"), Source::Network).await.unwrap().len(), 1);

    let segs = c.media_segments("ep1").await.unwrap();
    assert_eq!(segs[0], MediaSegment { kind: SegmentType::Intro, start: 0.0, end: 30.0 });
    assert_eq!(segs[1].kind, SegmentType::Unknown);
}

#[tokio::test]
async fn cache_vs_network() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    Mock::given(path("/UserItems/Resume"))
        .respond_with(ResponseTemplate::new(200).set_body_json(qr(json!([episode_json()]))))
        .expect(1)
        .mount(&server)
        .await;
    let c = logged_in(&server, Some(dir.path().to_path_buf()));

    assert!(matches!(c.resume(12, Source::Cache).await, Err(Error::NotCached)));
    let net = c.resume(12, Source::Network).await.unwrap();
    // Stored under json/<user_id>/.
    let user_dir = dir.path().join("json").join("user1");
    assert_eq!(std::fs::read_dir(&user_dir).unwrap().count(), 1);
    drop(server); // server gone: cache must still answer.
    let cached = c.resume(12, Source::Cache).await.unwrap();
    assert_eq!(cached, net);
    // Different params = different key.
    assert!(matches!(c.resume(5, Source::Cache).await, Err(Error::NotCached)));

    // Another user on the same cache dir doesn't see it.
    let mut other = session("http://127.0.0.1:9");
    other.user_id = "user2".into();
    let c2 = JellyfinClient::with_session(other, device(), Some(dir.path().to_path_buf())).unwrap();
    assert!(matches!(c2.resume(12, Source::Cache).await, Err(Error::NotCached)));

    // No cache dir at all: always NotCached.
    let c3 = JellyfinClient::with_session(session("http://127.0.0.1:9"), device(), None).unwrap();
    assert!(matches!(c3.resume(12, Source::Cache).await, Err(Error::NotCached)));
}

#[tokio::test]
async fn image_cache() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/ep1/Images/Primary"))
        .and(query_param("fillWidth", "400"))
        .and(query_param("quality", "90"))
        .and(query_param("tag", "p1"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xFFu8, 0xD8, 1, 2, 3]))
        .expect(1)
        .mount(&server)
        .await;
    let c = logged_in(&server, Some(dir.path().to_path_buf()));
    assert_eq!(
        c.image_url("ep1", ImageType::Primary, Some("p1"), 400),
        format!("{}/Items/ep1/Images/Primary?fillWidth=400&quality=90&tag=p1", server.uri())
    );
    let a = c.image_bytes("ep1", ImageType::Primary, Some("p1"), 400).await.unwrap();
    let b = c.image_bytes("ep1", ImageType::Primary, Some("p1"), 400).await.unwrap();
    assert_eq!(a, b);
    // A fresh client (empty memory LRU) reads it from disk, not the server.
    let c2 = logged_in(&server, Some(dir.path().to_path_buf()));
    let d = c2.image_bytes("ep1", ImageType::Primary, Some("p1"), 400).await.unwrap();
    assert_eq!(*d, vec![0xFFu8, 0xD8, 1, 2, 3]);
    // expect(1) is verified when the server drops.
}

fn media_source(direct: bool) -> Value {
    json!({
        "Id": "ms1", "Container": "mkv", "ETag": "et", "Protocol": "File",
        "SupportsDirectPlay": direct, "SupportsDirectStream": direct, "SupportsTranscoding": true,
        "TranscodingUrl": if direct { Value::Null } else { json!("/videos/ep1/master.m3u8?MediaSourceId=ms1&PlaySessionId=ps1") },
        "MediaStreams": [
            { "Index": 0, "Type": "Video", "Codec": "h264" },
            { "Index": 1, "Type": "Audio", "Codec": "aac" },
            { "Index": 2, "Type": "Subtitle", "Codec": "subrip", "IsExternal": false, "DisplayTitle": "English" },
            { "Index": 3, "Type": "Subtitle", "Codec": "ass", "IsExternal": true, "Path": "/m/ep1.en.ass", "DisplayTitle": "English (ASS)" },
            { "Index": 4, "Type": "Subtitle", "Codec": "subrip", "IsExternal": true, "DeliveryMethod": "External",
              "DeliveryUrl": "/Videos/ep1/ms1/Subtitles/4/0/Stream.srt", "Language": "spa" }
        ]
    })
}

#[tokio::test]
async fn playback_info_direct_and_transcode() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Items/ep1/PlaybackInfo"))
        .and(query_param("userId", "user1"))
        .and(auth_is(AUTH_TOKEN))
        .and(body_partial_json(json!({ "UserId": "user1", "EnableDirectPlay": true, "StartTimeTicks": 100 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "MediaSources": [media_source(true)], "PlaySessionId": "ps1" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Items/ep1/PlaybackInfo"))
        .and(body_partial_json(json!({ "EnableDirectPlay": false })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "MediaSources": [media_source(false)], "PlaySessionId": "ps1" })))
        .mount(&server)
        .await;
    let c = logged_in(&server, None);

    let info = c
        .playback_info("ep1", PlaybackOptions { start_ticks: Some(100), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(info.play_method, PlayMethod::DirectPlay);
    assert_eq!(info.play_session_id.as_deref(), Some("ps1"));
    let u = url::Url::parse(&info.url).unwrap();
    assert_eq!(u.path(), "/Videos/ep1/stream");
    let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
    assert_eq!(q["static"], "true");
    assert_eq!(q["mediaSourceId"], "ms1");
    assert_eq!(q["playSessionId"], "ps1");
    assert_eq!(q["ApiKey"], "tok123");

    let subs = c.external_subtitle_urls(&info);
    assert_eq!(subs.len(), 2, "embedded subrip is not listed: {subs:?}");
    assert_eq!(subs[0].0, 3);
    assert_eq!(subs[0].1, format!("{}/Videos/ep1/ms1/Subtitles/3/Stream.ass?ApiKey=tok123", server.uri()));
    assert_eq!(subs[0].2, "English (ASS)");
    assert_eq!(subs[1].1, format!("{}/Videos/ep1/ms1/Subtitles/4/0/Stream.srt?ApiKey=tok123", server.uri()));
    assert_eq!(subs[1].2, "spa");

    let tr = c
        .playback_info("ep1", PlaybackOptions { force_transcode: true, ..Default::default() })
        .await
        .unwrap();
    assert_eq!(tr.play_method, PlayMethod::Transcode);
    assert_eq!(tr.url, format!("{}/videos/ep1/master.m3u8?MediaSourceId=ms1&PlaySessionId=ps1&ApiKey=tok123", server.uri()));
}

#[tokio::test]
async fn device_profile_allows_direct_play_of_mkv() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Items/ep1/PlaybackInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "MediaSources": [media_source(true)], "PlaySessionId": "ps1" })))
        .mount(&server)
        .await;
    let c = logged_in(&server, None);
    c.playback_info("ep1", PlaybackOptions::default()).await.unwrap();
    let reqs = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    let dp = &body["DeviceProfile"]["DirectPlayProfiles"];
    let video = dp.as_array().unwrap().iter().find(|p| p["Type"] == "Video").unwrap();
    assert!(video["Container"].as_str().unwrap().split(',').any(|c| c == "mkv"));
    assert!(video.get("VideoCodec").is_none(), "no codec restriction");
}

async fn body_of(server: &MockServer, p: &str) -> Value {
    let reqs: Vec<Request> = server.received_requests().await.unwrap();
    let r = reqs.iter().rev().find(|r| r.url.path() == p).unwrap();
    serde_json::from_slice(&r.body).unwrap()
}

#[tokio::test]
async fn playback_reports_and_user_data() {
    let server = MockServer::start().await;
    for p in ["/Sessions/Playing", "/Sessions/Playing/Progress", "/Sessions/Playing/Stopped", "/Sessions/Capabilities/Full"] {
        Mock::given(method("POST"))
            .and(path(p))
            .and(auth_is(AUTH_TOKEN))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
    }
    for m in ["POST", "DELETE"] {
        for p in ["/UserPlayedItems/ep1", "/UserFavoriteItems/ep1"] {
            Mock::given(method(m))
                .and(path(p))
                .and(query_param("userId", "user1"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Key": "k" })))
                .expect(1)
                .mount(&server)
                .await;
        }
    }
    let c = logged_in(&server, None);
    let r = PlaybackReport {
        item_id: "ep1".into(),
        media_source_id: Some("ms1".into()),
        play_session_id: Some("ps1".into()),
        position_ticks: seconds_to_ticks(12.5),
        is_paused: true,
        audio_stream_index: Some(1),
        subtitle_stream_index: Some(-1),
        play_method: PlayMethod::DirectPlay,
        ..Default::default()
    };
    c.report_start(&r).await.unwrap();
    c.report_progress(&r).await.unwrap();
    let b = body_of(&server, "/Sessions/Playing/Progress").await;
    assert_eq!(b["ItemId"], "ep1");
    assert_eq!(b["PositionTicks"], 125_000_000i64);
    assert_eq!(b["IsPaused"], true);
    assert_eq!(b["PlayMethod"], "DirectPlay");
    assert_eq!(b["PlaySessionId"], "ps1");
    assert_eq!(b["MediaSourceId"], "ms1");
    assert_eq!(b["SubtitleStreamIndex"], -1);
    c.report_stopped(&r).await.unwrap();
    let b = body_of(&server, "/Sessions/Playing/Stopped").await;
    assert_eq!(b["PositionTicks"], 125_000_000i64);
    assert_eq!(b["Failed"], false);
    c.post_capabilities().await.unwrap();
    let b = body_of(&server, "/Sessions/Capabilities/Full").await;
    assert_eq!(b["PlayableMediaTypes"], json!(["Video", "Audio"]));
    assert_eq!(b["SupportsMediaControl"], true);
    assert!(b["SupportedCommands"].as_array().unwrap().contains(&json!("DisplayMessage")));

    c.set_played("ep1", true).await.unwrap();
    c.set_played("ep1", false).await.unwrap();
    c.set_favorite("ep1", true).await.unwrap();
    c.set_favorite("ep1", false).await.unwrap();
}

#[tokio::test]
async fn session_roundtrip_and_device_id() {
    let s = session("http://x:8096");
    let txt = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Session>(&txt).unwrap(), s);

    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("sub/device_id");
    let a = DeviceInfo::with_persistent_id("luminance", "PC", "0.1", &f).unwrap();
    let b = DeviceInfo::with_persistent_id("luminance", "PC", "0.1", &f).unwrap();
    assert_eq!(a.device_id, b.device_id);
    assert!(!a.device_id.is_empty());
}

#[tokio::test]
async fn public_endpoints() {
    let server = MockServer::start().await;
    Mock::given(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "LocalAddress": "http://192.168.50.5:8096", "ServerName": "jellyfin", "Version": "12.4.0",
            "ProductName": "Jellyfin Server", "OperatingSystem": "", "Id": "b111", "StartupWizardCompleted": true
        })))
        .mount(&server)
        .await;
    Mock::given(path("/Users/Public"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "Name": "alice", "Id": "user1", "HasPassword": true }])))
        .mount(&server)
        .await;
    let c = JellyfinClient::new(&server.uri(), device(), None).unwrap();
    let info = c.public_info().await.unwrap();
    assert_eq!(info.version.as_deref(), Some("12.4.0"));
    assert_eq!(c.public_users().await.unwrap()[0].name, "alice");
}

#[tokio::test]
async fn api_key_login() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Users"))
        .and(auth_is(
            "MediaBrowser Client=\"luminance\", Device=\"Test PC\", DeviceId=\"dev123\", Version=\"0.1.0\", Token=\"key\"",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "Name": "bob", "Id": "u0" }, { "Name": "Alice", "Id": "user1" }])))
        .mount(&server)
        .await;
    Mock::given(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Id": "srv", "ServerName": "Home" })))
        .mount(&server)
        .await;
    let c = JellyfinClient::new(&server.uri(), device(), None).unwrap();
    let s = c.login_with_api_key("key", "alice").await.unwrap();
    assert_eq!((s.user_id.as_str(), s.server_id.as_str(), s.access_token.as_str()), ("user1", "srv", "key"));
    assert!(matches!(c.login_with_api_key("key", "nobody").await, Err(Error::NotFound(_))));
}
