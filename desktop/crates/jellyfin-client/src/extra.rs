//! Calls beyond browsing and playback: subtitle search, similar items, extras and trailers,
//! people, theme music, playlists, upcoming episodes, Quick Connect approval, other sessions
//! (send to device), Live TV and SyncPlay.

use crate::client::{JellyfinClient, LIST_FIELDS, Query, Source, urlencode_path};
use crate::error::{Error, Result};
use crate::models::*;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

fn list_query(user_id: String) -> Query {
    let mut q: Query = vec![("userId", user_id), ("fields", LIST_FIELDS.into()), ("enableUserData", "true".into())];
    JellyfinClient::image_query(&mut q);
    q
}

impl JellyfinClient {
    // ---------------------------------------------------------------- subtitles

    /// `GET /Items/{id}/RemoteSearch/Subtitles/{language}`: subtitles the server's providers
    /// have for this item.
    pub async fn search_subtitles(&self, item_id: &str, language: &str) -> Result<Vec<RemoteSubtitle>> {
        self.require_session()?;
        let path = format!("/Items/{}/RemoteSearch/Subtitles/{}", urlencode_path(item_id), urlencode_path(language));
        self.send_json(self.request(Method::GET, &path)).await
    }

    /// `POST /Items/{id}/RemoteSearch/Subtitles/{subtitleId}`: the server downloads it next to
    /// the video. Needs the "subtitle management" permission.
    pub async fn download_subtitle(&self, item_id: &str, subtitle_id: &str) -> Result<()> {
        self.require_session()?;
        let path = format!("/Items/{}/RemoteSearch/Subtitles/{}", urlencode_path(item_id), urlencode_path(subtitle_id));
        self.send(self.request(Method::POST, &path)).await.map(|_| ())
    }

    // ---------------------------------------------------------------- related items

    /// `GET /Items/{id}/Similar`: "More like this".
    pub async fn similar(&self, item_id: &str, limit: u32, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q = list_query(s.user_id);
        q.push(("limit", limit.to_string()));
        let path = format!("/Items/{}/Similar", urlencode_path(item_id));
        self.get_cached(&path, q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Items/{id}/SpecialFeatures`: extras (behind the scenes, deleted scenes, …).
    pub async fn special_features(&self, item_id: &str) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let path = format!("/Items/{}/SpecialFeatures", urlencode_path(item_id));
        self.get_cached(&path, list_query(s.user_id), Source::Network, |r: Vec<Item>| r).await
    }

    /// `GET /Items/{id}/LocalTrailers`: trailer files.
    pub async fn local_trailers(&self, item_id: &str) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let path = format!("/Items/{}/LocalTrailers", urlencode_path(item_id));
        self.get_cached(&path, list_query(s.user_id), Source::Network, |r: Vec<Item>| r).await
    }

    /// `GET /Items/{id}/ThemeSongs`: theme music for a show or film.
    pub async fn theme_songs(&self, item_id: &str) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![("userId", s.user_id), ("inheritFromParent", "true".into())];
        q.push(("fields", "MediaSources".into()));
        let path = format!("/Items/{}/ThemeSongs", urlencode_path(item_id));
        self.get_cached(&path, q, Source::Network, |r: QueryResult<Item>| r.items).await
    }

    /// A direct audio stream URL (theme songs).
    pub fn audio_stream_url(&self, item_id: &str) -> Result<String> {
        let token = self.token().ok_or(Error::NotLoggedIn)?;
        Ok(self.absolute_with_key(&format!("/Audio/{}/stream?static=true", urlencode_path(item_id)), &token))
    }

    /// Films and shows a person is in, newest first.
    pub async fn person_items(&self, person_id: &str, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q = list_query(s.user_id);
        q.extend([
            ("personIds", person_id.to_string()),
            ("recursive", "true".into()),
            ("includeItemTypes", "Movie,Series".into()),
            ("sortBy", "PremiereDate,ProductionYear,SortName".into()),
            ("sortOrder", "Descending".into()),
            ("limit", "200".into()),
        ]);
        self.get_cached("/Items", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Persons?searchTerm=`: people matching a search.
    pub async fn search_people(&self, term: &str, limit: u32) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q = list_query(s.user_id);
        q.extend([("searchTerm", term.to_string()), ("limit", limit.to_string())]);
        self.get_cached("/Persons", q, Source::Network, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Shows/Upcoming`: episodes airing soon for shows in the library.
    pub async fn upcoming(&self, limit: u32, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q = list_query(s.user_id);
        q.push(("limit", limit.to_string()));
        self.get_cached("/Shows/Upcoming", q, source, |r: QueryResult<Item>| r.items).await
    }

    // ---------------------------------------------------------------- playlists

    /// `GET /Playlists/{id}/Items`: a playlist's entries, in order.
    pub async fn playlist_items(&self, playlist_id: &str, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let path = format!("/Playlists/{}/Items", urlencode_path(playlist_id));
        self.get_cached(&path, list_query(s.user_id), source, |r: QueryResult<Item>| r.items).await
    }

    /// `POST /Playlists`: a new video playlist holding `ids`. Returns its id.
    pub async fn create_playlist(&self, name: &str, ids: &[String]) -> Result<String> {
        let s = self.require_session()?;
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Created {
            id: String,
        }
        let body = json!({ "Name": name, "Ids": ids, "UserId": s.user_id, "MediaType": "Video" });
        let r: Created = self.send_json(self.request(Method::POST, "/Playlists").json(&body)).await?;
        Ok(r.id)
    }

    /// `POST /Playlists/{id}/Items`: adds items to the end.
    pub async fn add_to_playlist(&self, playlist_id: &str, ids: &[String]) -> Result<()> {
        let s = self.require_session()?;
        let path = format!("/Playlists/{}/Items", urlencode_path(playlist_id));
        let q = [("ids", ids.join(",")), ("userId", s.user_id)];
        self.send(self.request(Method::POST, &path).query(&q)).await.map(|_| ())
    }

    /// `DELETE /Playlists/{id}/Items`: removes entries (by playlist entry id).
    pub async fn remove_from_playlist(&self, playlist_id: &str, entry_ids: &[String]) -> Result<()> {
        self.require_session()?;
        let path = format!("/Playlists/{}/Items", urlencode_path(playlist_id));
        let q = [("entryIds", entry_ids.join(","))];
        self.send(self.request(Method::DELETE, &path).query(&q)).await.map(|_| ())
    }

    // ---------------------------------------------------------------- quick connect

    /// `POST /QuickConnect/Authorize`: approves a code shown by another device, signing it in
    /// as this user.
    pub async fn authorize_quick_connect(&self, code: &str) -> Result<bool> {
        let s = self.require_session()?;
        let q = [("code", code.to_string()), ("userId", s.user_id)];
        let r: Value = self.send_json(self.request(Method::POST, "/QuickConnect/Authorize").query(&q)).await?;
        Ok(r.as_bool().unwrap_or(true))
    }

    // ---------------------------------------------------------------- other sessions

    /// `GET /Sessions`: other apps of this user that accept remote control.
    pub async fn controllable_sessions(&self) -> Result<Vec<SessionInfo>> {
        let s = self.require_session()?;
        let q = [("controllableByUserId", s.user_id), ("activeWithinSeconds", "960".to_string())];
        let list: Vec<SessionInfo> = self.send_json(self.request(Method::GET, "/Sessions").query(&q)).await?;
        Ok(list.into_iter().filter(|x| x.supports_remote_control).collect())
    }

    /// `POST /Sessions/{id}/Playing`: starts `item_ids` on another device.
    pub async fn play_on_session(&self, session_id: &str, item_ids: &[String], start_seconds: f64) -> Result<()> {
        self.require_session()?;
        let path = format!("/Sessions/{}/Playing", urlencode_path(session_id));
        let q = [
            ("playCommand", "PlayNow".to_string()),
            ("itemIds", item_ids.join(",")),
            ("startPositionTicks", seconds_to_ticks(start_seconds).to_string()),
        ];
        self.send(self.request(Method::POST, &path).query(&q)).await.map(|_| ())
    }

    // ---------------------------------------------------------------- live tv

    /// `GET /LiveTv/Channels` with what's on now.
    pub async fn live_channels(&self, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q = list_query(s.user_id);
        q.extend([("addCurrentProgram", "true".into()), ("enableImageTypes", "Primary,Thumb".into()), ("limit", "500".into())]);
        self.get_cached("/LiveTv/Channels", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /LiveTv/Programs` for one channel from now on (the guide).
    pub async fn channel_programs(&self, channel_id: &str, limit: u32) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let now = iso_now();
        let mut q = list_query(s.user_id);
        q.extend([
            ("channelIds", channel_id.to_string()),
            ("minEndDate", now),
            ("sortBy", "StartDate".into()),
            ("limit", limit.to_string()),
        ]);
        self.get_cached("/LiveTv/Programs", q, Source::Network, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /LiveTv/Recordings`.
    pub async fn recordings(&self, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        self.get_cached("/LiveTv/Recordings", list_query(s.user_id), source, |r: QueryResult<Item>| r.items).await
    }

    /// Whether the server has Live TV set up (`GET /LiveTv/Info`).
    pub async fn live_tv_enabled(&self) -> Result<bool> {
        self.require_session()?;
        let v: Value = self.send_json(self.request(Method::GET, "/LiveTv/Info")).await?;
        Ok(v.get("IsEnabled").and_then(Value::as_bool).unwrap_or(false)
            && v.get("Services").and_then(Value::as_array).is_some_and(|a| !a.is_empty()))
    }

    // ---------------------------------------------------------------- syncplay

    /// `GET /SyncPlay/List`: groups this user can join.
    pub async fn syncplay_groups(&self) -> Result<Vec<SyncPlayGroup>> {
        self.require_session()?;
        self.send_json(self.request(Method::GET, "/SyncPlay/List")).await
    }

    /// POSTs a SyncPlay request (`New`, `Join`, `Leave`, `Pause`, `Unpause`, `Seek`, `Ready`,
    /// `Buffering`, `SetNewQueue`, `Ping`, …) with a JSON body.
    pub async fn syncplay(&self, action: &str, body: Value) -> Result<()> {
        self.require_session()?;
        let path = format!("/SyncPlay/{action}");
        self.send(self.request(Method::POST, &path).json(&body)).await.map(|_| ())
    }

    /// `GET /GetUtcTime`: (request received, response sent) on the server clock, as
    /// milliseconds since the epoch, for working out the clock offset.
    pub async fn server_time(&self) -> Result<(i64, i64)> {
        let v: Value = self.send_json(self.request(Method::GET, "/GetUtcTime")).await?;
        let t = |k: &str| v.get(k).and_then(Value::as_str).and_then(parse_iso_ms).ok_or_else(|| Error::Decode(format!("{k} missing")));
        Ok((t("RequestReceptionTime")?, t("ResponseTransmissionTime")?))
    }
}

/// Now as ISO 8601 UTC ("2026-12-20T09:30:00.000Z").
pub fn iso_now() -> String {
    iso_from_ms(now_ms())
}

/// Milliseconds since the epoch, now.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// ISO 8601 UTC from epoch milliseconds.
pub fn iso_from_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60,
        ms.rem_euclid(1000)
    )
}

/// Epoch milliseconds from an ISO 8601 UTC time (fractions up to 7 digits, "Z" or "+00:00").
pub fn parse_iso_ms(s: &str) -> Option<i64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let time = time.trim_end_matches('Z');
    let time = time.split(['+']).next()?;
    let mut t = time.split(':');
    let (h, mi): (i64, i64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let sec_str = t.next().unwrap_or("0");
    let (sec, frac) = sec_str.split_once('.').unwrap_or((sec_str, "0"));
    let sec: i64 = sec.parse().ok()?;
    let frac_ms: i64 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()?;
    let days = days_from_civil(y, m, day);
    Some(((days * 86_400 + h * 3600 + mi * 60 + sec) * 1000) + frac_ms)
}

// Howard Hinnant's civil date algorithms.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_round_trip() {
        let ms = parse_iso_ms("2026-12-20T09:30:15.1234567Z").unwrap();
        assert_eq!(iso_from_ms(ms), "2026-12-20T09:30:15.123Z");
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_ms("2000-03-01T00:00:00.5+00:00"), Some(951_868_800_500));
    }
}
