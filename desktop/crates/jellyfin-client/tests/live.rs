//! Read-only test against a real server. Skipped (passes with a message) unless
//! `~/.config/luminance/dev-server.toml` exists with `url` and either `api_key` + `username` or
//! `username` + `password`. Never changes server state apart from a login with a password.

use jellyfin_client::*;

#[derive(serde::Deserialize)]
struct DevServer {
    url: String,
    username: String,
    api_key: Option<String>,
    password: Option<String>,
}

fn config() -> Option<DevServer> {
    let path = dirs::config_dir()?.join("luminance").join("dev-server.toml");
    let text = std::fs::read_to_string(&path).ok()?;
    match toml::from_str(&text) {
        Ok(c) => Some(c),
        Err(e) => panic!("{} is not valid: {e}", path.display()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_read_only() {
    let Some(cfg) = config() else {
        eprintln!("live test skipped: ~/.config/luminance/dev-server.toml not found");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let device = DeviceInfo {
        client: "luminance".into(),
        device: "luminance live test".into(),
        device_id: "luminance-live-test".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let c = JellyfinClient::new(&cfg.url, device, Some(cache.path().to_path_buf())).unwrap();
    let info = c.public_info().await.unwrap();
    eprintln!("server {:?} {:?}", info.server_name, info.version);
    let session = match (&cfg.api_key, &cfg.password) {
        (Some(key), _) => c.login_with_api_key(key, &cfg.username).await.unwrap(),
        (None, Some(pw)) => c.authenticate_by_name(&cfg.username, pw).await.unwrap(),
        (None, None) => panic!("dev-server.toml needs api_key or password"),
    };
    eprintln!("logged in as {}", session.user_name);

    let t = std::time::Instant::now();
    let views = c.user_views(Source::Network).await.unwrap();
    eprintln!("views: {} in {:?}", views.len(), t.elapsed());
    assert!(!views.is_empty());
    let cached = c.user_views(Source::Cache).await.unwrap();
    assert_eq!(cached, views);

    let resume = c.resume(12, Source::Network).await.unwrap();
    let next = c.next_up(12, Source::Network).await.unwrap();
    eprintln!("resume {}, next up {}", resume.len(), next.len());

    for v in views.iter().take(3) {
        let latest = c.latest(&v.id, 16, Source::Network).await.unwrap();
        eprintln!("latest in {:?}: {}", v.name, latest.len());
        let page = c
            .items(
                &ItemsQuery { parent_id: Some(v.id.clone()), start: 0, limit: Some(20), sort_by: vec!["SortName".into()], ..Default::default() },
                Source::Network,
            )
            .await
            .unwrap();
        eprintln!("  items page: {} of {}", page.items.len(), page.total);
    }

    let series = c
        .items(
            &ItemsQuery { include_item_types: vec!["Series".into()], recursive: true, limit: Some(1), ..Default::default() },
            Source::Network,
        )
        .await
        .unwrap();
    if let Some(s) = series.items.first() {
        let seasons = c.seasons(&s.id, Source::Network).await.unwrap();
        let eps = c.episodes(&s.id, seasons.first().map(|x| x.id.as_str()), Source::Network).await.unwrap();
        eprintln!("series {:?}: {} seasons, {} episodes in first", s.name, seasons.len(), eps.len());
        if let Some(ep) = eps.first() {
            let t = std::time::Instant::now();
            let d = c.item(&ep.id, Source::Network).await.unwrap();
            eprintln!(
                "  detail {:?} {:?} in {:?}: {} streams, {} chapters, {} people, trickplay {}",
                d.episode_label(),
                d.name,
                t.elapsed(),
                d.media_streams.len(),
                d.chapters.len(),
                d.people.len(),
                !d.trickplay.is_empty()
            );
            let segs = c.media_segments(&ep.id).await.unwrap();
            eprintln!("  segments: {segs:?}");
            if let Some((id, tag)) = d.primary() {
                let t = std::time::Instant::now();
                let bytes = c.image_bytes(&id, ImageType::Primary, Some(&tag), 300).await.unwrap();
                eprintln!("  image {} bytes in {:?}", bytes.len(), t.elapsed());
                assert!(bytes.len() > 100);
            }
        }
    }
}
