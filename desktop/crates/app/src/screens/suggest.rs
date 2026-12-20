//! Home rows made from what's been watched.
//!
//! Mood rows: Short on time (unwatched films under 95 minutes), Highly rated (not yet seen),
//! Shows you haven't started, and Watch again.
//!
//! Suggestions: "Because you watched …" (titles like the latest film or show played) and
//! "Picked for you", from a taste profile of every play: each genre counts for how much of it
//! was watched, with recent plays counting extra.
//!
//! Rows are kept for a few hours, so they don't reshuffle every time Home reloads; the profile
//! is built once and shared by the rows that need it.

use jellyfin_client::{Item, ItemsQuery, JellyfinClient, SortOrder, Source};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a row stays the same.
const KEEP_FOR: Duration = Duration::from_secs(6 * 3600);
/// Films that fit in an evening's short slot.
const SHORT_MINUTES: f64 = 95.0;
/// Items per row.
const ROW_LEN: usize = 24;

/// The suggestion rows: (key, title, shown at first).
pub const ROWS: [(&str, &str, bool); 6] = [
    ("suggest:because", "Because you watched", true),
    ("suggest:picked", "Picked for you", true),
    ("mood:short", "Short on time", true),
    ("mood:rated", "Highly rated, not yet seen", true),
    ("mood:fresh", "Shows you haven't started", true),
    ("mood:again", "Watch again", false),
];

/// What has been watched, boiled down.
#[derive(Default, Debug)]
pub struct Profile {
    /// Genre -> how much it was watched.
    pub genres: HashMap<String, f32>,
    /// Films watched and shows started.
    pub seen: HashSet<String>,
    /// Films and shows by when they were last played, newest first: (id, name).
    pub recent: Vec<(String, String)>,
}

type RowCache = HashMap<String, (Instant, Option<String>, Vec<Item>)>;
static ROW_CACHE: Mutex<Option<RowCache>> = Mutex::new(None);
static PROFILE: tokio::sync::Mutex<Option<(String, Instant, Arc<Profile>)>> = tokio::sync::Mutex::const_new(None);

/// A recently played title counts up to three times as much as one played long ago.
fn recency(last_played: Option<&str>, now_ms: i64) -> f32 {
    let Some(ms) = last_played.and_then(jellyfin_client::parse_iso_ms) else { return 1.0 };
    let days = ((now_ms - ms).max(0) as f32) / 86_400_000.0;
    1.0 + 2.0 * (-days / 45.0).exp()
}

fn last_played(i: &Item) -> Option<&str> {
    i.user_data.as_ref().and_then(|u| u.last_played_date.as_deref())
}

fn played(i: &Item) -> bool {
    i.user_data.as_ref().is_some_and(|u| u.played)
}

/// Partly watched: it's in Continue Watching already.
fn started(i: &Item) -> bool {
    i.user_data.as_ref().is_some_and(|u| u.playback_position_ticks > 0)
}

/// Builds the profile from played films and episodes (and the genres of their shows).
pub fn build_profile(movies: &[Item], episodes: &[Item], series: &[Item], now_ms: i64) -> Profile {
    let mut p = Profile::default();
    let mut dated: Vec<(String, String, String)> = Vec::new(); // (date, id, name)
    for m in movies {
        let w = recency(last_played(m), now_ms);
        for g in &m.genres {
            *p.genres.entry(g.clone()).or_default() += w;
        }
        p.seen.insert(m.id.clone());
        dated.push((last_played(m).unwrap_or("").to_string(), m.id.clone(), m.name.clone().unwrap_or_default()));
    }
    // Episodes come newest first: the first one of each show is its latest.
    let mut per_show: HashMap<&str, (u32, Option<&str>, &str)> = HashMap::new();
    for e in episodes {
        let Some(sid) = e.series_id.as_deref() else { continue };
        let entry = per_show.entry(sid).or_insert((0, last_played(e), e.series_name.as_deref().unwrap_or("")));
        entry.0 += 1;
    }
    for (sid, (count, last, name)) in &per_show {
        p.seen.insert(sid.to_string());
        dated.push((last.unwrap_or("").to_string(), sid.to_string(), name.to_string()));
        let w = (1.0 + *count as f32).ln() * recency(*last, now_ms);
        if let Some(s) = series.iter().find(|s| s.id == *sid) {
            for g in &s.genres {
                *p.genres.entry(g.clone()).or_default() += w;
            }
        }
    }
    dated.sort_by(|a, b| b.0.cmp(&a.0));
    p.recent = dated.into_iter().filter(|(d, ..)| !d.is_empty()).map(|(_, id, name)| (id, name)).take(5).collect();
    p
}

/// How well an item fits the profile: its genres' weights (shared out, so a title with many
/// genres doesn't win by having them), and a little for its rating.
pub fn score(p: &Profile, i: &Item) -> f32 {
    let top = p.genres.values().cloned().fold(0.0f32, f32::max).max(1.0);
    let genre: f32 = i.genres.iter().map(|g| p.genres.get(g).copied().unwrap_or(0.0) / top).sum();
    let n = (i.genres.len().max(1) as f32).sqrt();
    genre / n + i.community_rating.unwrap_or(6.0) * 0.03
}

/// The same order all day for the same items, different the next day.
fn daily_shuffle(items: &mut [Item]) {
    let day = jellyfin_client::now_ms() / 86_400_000;
    let key = |id: &str| {
        let mut h: u64 = 0xcbf29ce484222325 ^ day as u64;
        for b in id.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        h
    };
    items.sort_by_key(|i| key(&i.id));
}

async fn profile(c: &JellyfinClient, source: Source) -> jellyfin_client::Result<Arc<Profile>> {
    let user = c.session().map(|s| s.user_id).unwrap_or_default();
    let mut guard = PROFILE.lock().await;
    if let Some((u, at, p)) = guard.as_ref()
        && *u == user
        && at.elapsed() < KEEP_FOR
    {
        return Ok(p.clone());
    }
    let history = |kind: &str, limit: u32| ItemsQuery {
        recursive: true,
        include_item_types: vec![kind.into()],
        filters: vec!["IsPlayed".into()],
        sort_by: vec!["DatePlayed".into()],
        sort_order: Some(SortOrder::Descending),
        limit: Some(limit),
        fields: Some("Genres".into()),
        no_images: true,
        ..Default::default()
    };
    let (mq, eq) = (history("Movie", 500), history("Episode", 2000));
    let (movies, episodes) = tokio::join!(c.items(&mq, source), c.items(&eq, source));
    let (movies, episodes) = (movies?.items, episodes?.items);
    let mut show_ids: Vec<String> = Vec::new();
    for e in &episodes {
        if let Some(s) = &e.series_id
            && !show_ids.contains(s)
        {
            show_ids.push(s.clone());
        }
    }
    show_ids.truncate(200);
    let series = if show_ids.is_empty() {
        Vec::new()
    } else {
        let q = ItemsQuery {
            recursive: true,
            include_item_types: vec!["Series".into()],
            ids: show_ids,
            fields: Some("Genres".into()),
            no_images: true,
            ..Default::default()
        };
        c.items(&q, source).await?.items
    };
    let p = Arc::new(build_profile(&movies, &episodes, &series, jellyfin_client::now_ms()));
    // Built from the cache it may be old: use it now, but build it again from the server.
    if source == Source::Network {
        *guard = Some((user, Instant::now(), p.clone()));
    }
    Ok(p)
}

fn unplayed_query(types: &[&str], sort: &str, limit: u32) -> ItemsQuery {
    ItemsQuery {
        recursive: true,
        include_item_types: types.iter().map(|t| t.to_string()).collect(),
        filters: vec!["IsUnplayed".into()],
        sort_by: vec![sort.into()],
        sort_order: Some(SortOrder::Descending),
        limit: Some(limit),
        ..Default::default()
    }
}

/// A suggestion or mood row: its title (when it depends on what was watched) and items.
pub async fn row(c: &JellyfinClient, key: &str, source: Source) -> jellyfin_client::Result<(Option<String>, Vec<Item>)> {
    let user = c.session().map(|s| s.user_id).unwrap_or_default();
    let cache_key = format!("{user}:{key}");
    if let Some((_, title, items)) = ROW_CACHE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|m| m.get(&cache_key).filter(|(at, ..)| at.elapsed() < KEEP_FOR).cloned()))
    {
        return Ok((title, items));
    }
    let (title, items) = build_row(c, key, source).await?;
    if source == Source::Network
        && let Ok(mut g) = ROW_CACHE.lock()
    {
        g.get_or_insert_with(HashMap::new).insert(cache_key, (Instant::now(), title.clone(), items.clone()));
    }
    Ok((title, items))
}

async fn build_row(c: &JellyfinClient, key: &str, source: Source) -> jellyfin_client::Result<(Option<String>, Vec<Item>)> {
    let mut title = None;
    let mut items: Vec<Item> = match key {
        "mood:short" => {
            let page = c.items(&unplayed_query(&["Movie"], "Random", 150), source).await?;
            page.items
                .into_iter()
                .filter(|i| i.run_time_ticks.is_some_and(|t| t > 0 && (t as f64 / 600_000_000.0) <= SHORT_MINUTES))
                .collect()
        }
        "mood:rated" => {
            let p = profile(c, source).await.ok();
            let page = c.items(&unplayed_query(&["Movie", "Series"], "CommunityRating", 80), source).await?;
            let mut v: Vec<Item> = page
                .items
                .into_iter()
                .filter(|i| i.community_rating.unwrap_or(0.0) >= 7.0)
                .filter(|i| p.as_ref().is_none_or(|p| !p.seen.contains(&i.id)))
                .collect();
            daily_shuffle(&mut v);
            v
        }
        "mood:fresh" => {
            let p = profile(c, source).await?;
            let page = c.items(&unplayed_query(&["Series"], "Random", 150), source).await?;
            page.items.into_iter().filter(|i| !p.seen.contains(&i.id)).collect()
        }
        "mood:again" => {
            let q = ItemsQuery {
                filters: vec!["IsPlayed".into()],
                ..unplayed_query(&["Movie"], "Random", ROW_LEN as u32)
            };
            c.items(&q, source).await?.items
        }
        "suggest:because" => {
            let p = profile(c, source).await?;
            let Some((id, name)) = p.recent.first().cloned() else { return Ok((None, Vec::new())) };
            title = Some(format!("Because you watched {name}"));
            c.similar(&id, 40, source)
                .await?
                .into_iter()
                .filter(|i| !played(i) && !p.seen.contains(&i.id))
                .collect()
        }
        "suggest:picked" => {
            let p = profile(c, source).await?;
            let mut genres: Vec<(&String, &f32)> = p.genres.iter().collect();
            genres.sort_by(|a, b| b.1.total_cmp(a.1));
            if genres.is_empty() {
                return Ok((None, Vec::new()));
            }
            let q = ItemsQuery {
                genres: genres.iter().take(6).map(|(g, _)| (*g).clone()).collect(),
                ..unplayed_query(&["Movie", "Series"], "Random", 300)
            };
            let mut v: Vec<Item> = c.items(&q, source).await?.items.into_iter().filter(|i| !p.seen.contains(&i.id)).collect();
            v.sort_by(|a, b| score(&p, b).total_cmp(&score(&p, a)));
            v
        }
        _ => Vec::new(),
    };
    items.retain(|i| !started(i));
    items.truncate(ROW_LEN);
    Ok((title, items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jellyfin_client::UserData;

    fn item(id: &str, kind: &str, genres: &[&str], last: Option<&str>, series: Option<&str>) -> Item {
        Item {
            id: id.into(),
            name: Some(id.into()),
            item_type: Some(kind.into()),
            genres: genres.iter().map(|g| g.to_string()).collect(),
            series_id: series.map(Into::into),
            series_name: series.map(|s| format!("Show {s}")),
            user_data: Some(UserData { played: true, last_played_date: last.map(Into::into), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn profile_weighs_genres_and_orders_recent() {
        let now = jellyfin_client::parse_iso_ms("2026-12-20T00:00:00Z").unwrap();
        let movies = vec![
            item("m1", "Movie", &["Drama"], Some("2025-01-01T00:00:00Z"), None),
            item("m2", "Movie", &["Comedy"], Some("2026-12-19T00:00:00Z"), None),
        ];
        let episodes: Vec<Item> =
            (0..6).map(|n| item(&format!("e{n}"), "Episode", &[], Some(&format!("2026-12-1{n}T00:00:00Z")), Some("s1"))).collect();
        let series = vec![item("s1", "Series", &["Animation", "Comedy"], None, None)];
        let p = build_profile(&movies, &episodes, &series, now);
        // A film from yesterday counts more than one from last year.
        assert!(p.genres["Comedy"] > p.genres["Drama"]);
        assert!(p.genres.contains_key("Animation"));
        assert!(p.seen.contains("s1") && p.seen.contains("m1"));
        assert_eq!(p.recent.first().map(|r| r.0.as_str()), Some("m2"));
        let fits = item("x", "Movie", &["Comedy"], None, None);
        let misses = item("y", "Movie", &["Horror"], None, None);
        assert!(score(&p, &fits) > score(&p, &misses));
    }
}
