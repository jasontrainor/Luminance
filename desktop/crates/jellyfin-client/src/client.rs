//! The HTTP client: auth, browsing with a disk cache, playback, images.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::{DiskCache, ImageLru, write_atomic};
use crate::error::{Error, Result};
use crate::models::*;

/// Fields requested for list rows (home rows, library grids, episode lists).
pub(crate) const LIST_FIELDS: &str = "PrimaryImageAspectRatio,Overview,Genres,ChildCount,DateCreated";
/// Image kinds requested on every browse call.
const IMAGE_TYPES: &str = "Primary,Backdrop,Thumb,Logo";
/// Cast entries kept on the detail page.
const MAX_CAST: usize = 12;
/// In-memory image cache cap.
const IMAGE_LRU_BYTES: usize = 64 * 1024 * 1024;
/// Longest error-body snippet kept in `Error::Http`.
const BODY_SNIPPET: usize = 300;

/// Identifies this app/device to the server (shown in the Jellyfin dashboard).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// App name, e.g. "luminance".
    pub client: String,
    /// Device name, e.g. "Living Room PC".
    pub device: String,
    /// Stable unique id for this install.
    pub device_id: String,
    /// App version.
    pub version: String,
}

impl DeviceInfo {
    /// Build device info, reading the device id from `id_file` or creating (and saving) a new
    /// random one there. Blocking file I/O: call once at startup.
    pub fn with_persistent_id(client: &str, device: &str, version: &str, id_file: &Path) -> Result<Self> {
        let existing = std::fs::read_to_string(id_file).ok().map(|s| s.trim().to_string());
        let device_id = match existing.filter(|s| !s.is_empty()) {
            Some(id) => id,
            None => {
                let id = uuid::Uuid::new_v4().simple().to_string();
                if let Some(dir) = id_file.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(id_file, &id)?;
                id
            }
        };
        Ok(Self { client: client.into(), device: device.into(), device_id, version: version.into() })
    }
}

/// A logged-in session. Persist it (it's serde) to skip login on the next launch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// Normalized server URL.
    pub server_url: String,
    /// Server id.
    pub server_id: String,
    /// Server display name.
    pub server_name: Option<String>,
    /// User id.
    pub user_id: String,
    /// User name.
    pub user_name: String,
    /// Access token (secret: don't log it).
    pub access_token: String,
}

/// Where browse calls get their data from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Disk cache only, no network. `Err(Error::NotCached)` if absent.
    Cache,
    /// Fetch from the server and update the disk cache.
    Network,
}

struct Inner {
    http: reqwest::Client,
    base: String,
    device: DeviceInfo,
    session: RwLock<Option<Session>>,
    disk: Option<DiskCache>,
    images: Mutex<ImageLru>,
}

/// Jellyfin API client. Cheap to clone (one `Arc`), `Send + Sync`; share it between tasks.
#[derive(Clone)]
pub struct JellyfinClient {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for JellyfinClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JellyfinClient")
            .field("base", &self.inner.base)
            .field("logged_in", &self.inner.session.read().map(|s| s.is_some()).unwrap_or(false))
            .finish()
    }
}

/// Normalize a user-typed server address: trim, add `http://` if no scheme, strip trailing `/`.
pub fn normalize_server_url(input: &str) -> Result<String> {
    let t = input.trim();
    if t.is_empty() {
        return Err(Error::InvalidUrl("empty".into()));
    }
    let with_scheme = if t.contains("://") { t.to_string() } else { format!("http://{t}") };
    let parsed = url::Url::parse(&with_scheme).map_err(|e| Error::InvalidUrl(format!("{t}: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(Error::InvalidUrl(t.to_string()));
    }
    Ok(with_scheme.trim_end_matches('/').to_string())
}

/// Default cache directory: `$XDG_CACHE_HOME/luminance` (usually `~/.cache/luminance`).
pub fn default_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("luminance"))
}

/// Escape a value for the `MediaBrowser` auth header: percent-encode anything that would break
/// the `key="value", ...` syntax (quotes, commas, `=`, `%`, `+`, control and non-ASCII chars).
/// The server URL-decodes the values.
fn header_value(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_' | b'.' | b'~' | b'(' | b')' | b'/' | b':' | b';' | b'!');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Build the `Authorization: MediaBrowser ...` header value.
pub fn auth_header(device: &DeviceInfo, token: Option<&str>) -> String {
    let mut s = format!(
        "MediaBrowser Client=\"{}\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
        header_value(&device.client),
        header_value(&device.device),
        header_value(&device.device_id),
        header_value(&device.version)
    );
    if let Some(t) = token {
        s.push_str(&format!(", Token=\"{}\"", header_value(t)));
    }
    s
}

pub(crate) fn bool_str(b: bool) -> String {
    if b { "true".into() } else { "false".into() }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthResultDto {
    #[serde(default)]
    user: Option<UserDto>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    server_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserDto {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    server_id: Option<String>,
    #[serde(default)]
    server_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlaybackInfoResponse {
    #[serde(default)]
    media_sources: Vec<MediaSource>,
    #[serde(default)]
    play_session_id: Option<String>,
    #[serde(default)]
    error_code: Option<String>,
}

pub(crate) type Query = Vec<(&'static str, String)>;

/// An HTTP client builder that can check HTTPS certificates on every platform the app runs on.
///
/// On Android, reqwest's platform verifier needs Java set-up the app doesn't ship, so the
/// system's own trusted roots are read from `/system/etc/security/cacerts` instead.
pub fn http_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = {
        let certs: Vec<reqwest::Certificate> = std::fs::read_dir("/system/etc/security/cacerts")
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| std::fs::read(e.path()).ok())
                    .filter_map(|pem| reqwest::Certificate::from_pem(&pem).ok())
                    .collect()
            })
            .unwrap_or_default();
        builder.tls_certs_only(certs)
    };
    builder
}

impl JellyfinClient {
    fn build(base: String, device: DeviceInfo, session: Option<Session>, cache_dir: Option<PathBuf>) -> Result<Self> {
        let http = http_builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(3))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self {
            inner: Arc::new(Inner {
                http,
                base,
                device,
                session: RwLock::new(session),
                disk: cache_dir.map(DiskCache::new),
                images: Mutex::new(ImageLru::new(IMAGE_LRU_BYTES)),
            }),
        })
    }

    /// New client for a server, not logged in. `cache_dir: None` disables the disk cache.
    pub fn new(server_url: &str, device: DeviceInfo, cache_dir: Option<PathBuf>) -> Result<Self> {
        Self::build(normalize_server_url(server_url)?, device, None, cache_dir)
    }

    /// Client restored from a saved session (no network call; the first request will tell whether
    /// the token still works via `Error::Unauthorized`).
    pub fn with_session(mut session: Session, device: DeviceInfo, cache_dir: Option<PathBuf>) -> Result<Self> {
        let base = normalize_server_url(&session.server_url)?;
        session.server_url = base.clone();
        Self::build(base, device, Some(session), cache_dir)
    }

    /// Normalized server URL.
    pub fn server_url(&self) -> &str {
        &self.inner.base
    }

    /// Device info this client sends.
    pub fn device(&self) -> &DeviceInfo {
        &self.inner.device
    }

    /// Current session, if logged in.
    pub fn session(&self) -> Option<Session> {
        self.inner.session.read().ok().and_then(|s| s.clone())
    }

    fn set_session(&self, s: Option<Session>) {
        if let Ok(mut g) = self.inner.session.write() {
            *g = s;
        }
    }

    /// After a rename: the session keeps the new name.
    pub(crate) fn set_user_name(&self, name: &str) {
        if let Ok(mut g) = self.inner.session.write()
            && let Some(s) = g.as_mut()
        {
            s.user_name = name.to_string();
        }
    }

    pub(crate) fn token(&self) -> Option<String> {
        self.inner.session.read().ok().and_then(|s| s.as_ref().map(|s| s.access_token.clone()))
    }

    pub(crate) fn require_session(&self) -> Result<Session> {
        self.session().ok_or(Error::NotLoggedIn)
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let url = format!("{}{}", self.inner.base, path);
        self.inner
            .http
            .request(method, url)
            .header(reqwest::header::AUTHORIZATION, auth_header(&self.inner.device, self.token().as_deref()))
    }

    pub(crate) async fn send(&self, rb: RequestBuilder) -> Result<Response> {
        let resp = rb.send().await.map_err(Error::from_reqwest)?;
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(Error::Unauthorized);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let snippet: String = body.chars().take(BODY_SNIPPET).collect();
            return Err(Error::Http(status.as_u16(), snippet));
        }
        Ok(resp)
    }

    pub(crate) async fn send_json<T: DeserializeOwned>(&self, rb: RequestBuilder) -> Result<T> {
        let resp = self.send(rb).await?;
        let bytes = resp.bytes().await.map_err(Error::from_reqwest)?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Decode(e.to_string()))
    }

    /// GET JSON for a browse call, through the per-user disk cache.
    /// `R` is the wire type, `T` the (trimmed) type that gets cached and returned.
    pub(crate) async fn get_cached<R, T>(&self, path: &str, query: Query, source: Source, convert: impl FnOnce(R) -> T) -> Result<T>
    where
        R: DeserializeOwned,
        T: Serialize + DeserializeOwned,
    {
        let session = self.require_session()?;
        let key = {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in &query {
                ser.append_pair(k, v);
            }
            format!("{path}?{}", ser.finish())
        };
        let cache_path = self.inner.disk.as_ref().map(|d| d.json_path(&session.user_id, &key));
        match source {
            Source::Cache => {
                let p = cache_path.ok_or(Error::NotCached)?;
                let bytes = match tokio::fs::read(&p).await {
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NotCached),
                    Err(e) => return Err(Error::Io(e)),
                };
                // A corrupt or outdated cache file counts as a miss.
                serde_json::from_slice(&bytes).map_err(|_| Error::NotCached)
            }
            Source::Network => {
                let raw: R = self.send_json(self.request(Method::GET, path).query(&query)).await?;
                let value = convert(raw);
                if let Some(p) = cache_path
                    && let Ok(bytes) = serde_json::to_vec(&value)
                {
                    // Cache failures never fail the call.
                    let _ = write_atomic(&p, &bytes).await;
                }
                Ok(value)
            }
        }
    }

    pub(crate) fn image_query(q: &mut Query) {
        q.push(("enableImageTypes", IMAGE_TYPES.into()));
        q.push(("imageTypeLimit", "1".into()));
    }

    // ---------------------------------------------------------------- server / auth

    /// `GET /System/Info/Public` (no auth needed). Use to validate an address.
    pub async fn public_info(&self) -> Result<PublicSystemInfo> {
        self.send_json(self.request(Method::GET, "/System/Info/Public")).await
    }

    /// `GET /Users/Public`: users the server shows on login screens (may be empty).
    pub async fn public_users(&self) -> Result<Vec<PublicUser>> {
        self.send_json(self.request(Method::GET, "/Users/Public")).await
    }

    async fn finish_auth(&self, res: AuthResultDto) -> Result<Session> {
        let user = res.user.ok_or_else(|| Error::Decode("no User in auth result".into()))?;
        let token = res.access_token.ok_or_else(|| Error::Decode("no AccessToken in auth result".into()))?;
        let session = Session {
            server_url: self.inner.base.clone(),
            server_id: res.server_id.or(user.server_id).unwrap_or_default(),
            server_name: user.server_name,
            user_id: user.id,
            user_name: user.name.unwrap_or_default(),
            access_token: token,
        };
        self.set_session(Some(session.clone()));
        Ok(session)
    }

    /// `POST /Users/AuthenticateByName`. Stores the session in the client and returns it.
    pub async fn authenticate_by_name(&self, username: &str, password: &str) -> Result<Session> {
        let body = json!({ "Username": username, "Pw": password });
        let res: AuthResultDto = self
            .send_json(self.request(Method::POST, "/Users/AuthenticateByName").json(&body))
            .await?;
        self.finish_auth(res).await
    }

    /// Log in with an API key (dev/admin use): looks the user up by name via `GET /Users` and
    /// stores a session that uses the key as its token.
    pub async fn login_with_api_key(&self, api_key: &str, username: &str) -> Result<Session> {
        let device = &self.inner.device;
        let users: Vec<UserDto> = self
            .send_json(
                self.inner
                    .http
                    .get(format!("{}/Users", self.inner.base))
                    .header(reqwest::header::AUTHORIZATION, auth_header(device, Some(api_key))),
            )
            .await?;
        let user = users
            .into_iter()
            .find(|u| u.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(username)))
            .ok_or_else(|| Error::NotFound(format!("user {username}")))?;
        let info = self.public_info().await?;
        let session = Session {
            server_url: self.inner.base.clone(),
            server_id: info.id.or(user.server_id).unwrap_or_default(),
            server_name: info.server_name.or(user.server_name),
            user_id: user.id,
            user_name: user.name.unwrap_or_default(),
            access_token: api_key.to_string(),
        };
        self.set_session(Some(session.clone()));
        Ok(session)
    }

    /// `GET /QuickConnect/Enabled`.
    pub async fn quick_connect_enabled(&self) -> Result<bool> {
        self.send_json(self.request(Method::GET, "/QuickConnect/Enabled")).await
    }

    /// `POST /QuickConnect/Initiate`: returns the code to show and the secret to poll with.
    pub async fn quick_connect_initiate(&self) -> Result<QuickConnectState> {
        self.send_json(self.request(Method::POST, "/QuickConnect/Initiate")).await
    }

    /// `GET /QuickConnect/Connect?secret=`: true once the user approved the code. Poll every ~2 s.
    pub async fn quick_connect_check(&self, secret: &str) -> Result<bool> {
        let st: QuickConnectState = self
            .send_json(self.request(Method::GET, "/QuickConnect/Connect").query(&[("secret", secret)]))
            .await?;
        Ok(st.authenticated)
    }

    /// `POST /Users/AuthenticateWithQuickConnect` after approval. Stores and returns the session.
    pub async fn quick_connect_authenticate(&self, secret: &str) -> Result<Session> {
        let body = json!({ "Secret": secret });
        let res: AuthResultDto = self
            .send_json(self.request(Method::POST, "/Users/AuthenticateWithQuickConnect").json(&body))
            .await?;
        self.finish_auth(res).await
    }

    /// `POST /Sessions/Logout` and forget the session (forgotten even if the server call fails).
    pub async fn logout(&self) -> Result<()> {
        if self.session().is_none() {
            return Ok(());
        }
        let r = self.send(self.request(Method::POST, "/Sessions/Logout")).await;
        self.set_session(None);
        match r {
            Ok(_) | Err(Error::Unauthorized) => Ok(()),
            Err(e) => Err(e),
        }
    }

    // ---------------------------------------------------------------- browsing

    /// `GET /UserViews`: the user's libraries.
    pub async fn user_views(&self, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let q: Query = vec![("userId", s.user_id)];
        self.get_cached("/UserViews", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /UserItems/Resume`: Continue Watching (video only).
    pub async fn resume(&self, limit: u32, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("limit", limit.to_string()),
            ("mediaTypes", "Video".into()),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("enableTotalRecordCount", "false".into()),
        ];
        Self::image_query(&mut q);
        self.get_cached("/UserItems/Resume", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Shows/NextUp`: next unwatched episode per series (resumable ones are in `resume`).
    pub async fn next_up(&self, limit: u32, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("limit", limit.to_string()),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("enableTotalRecordCount", "false".into()),
            ("enableResumable", "false".into()),
        ];
        Self::image_query(&mut q);
        self.get_cached("/Shows/NextUp", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Items/Latest`: recently added in a library (episodes grouped by series).
    pub async fn latest(&self, parent_id: &str, limit: u32, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("parentId", parent_id.into()),
            ("limit", limit.to_string()),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("groupItems", "true".into()),
        ];
        Self::image_query(&mut q);
        self.get_cached("/Items/Latest", q, source, |r: Vec<Item>| r).await
    }

    /// One page of every episode under `parent` (or the whole server) with only what text
    /// matching needs: name, series, season/episode numbers, air date and overview. No images,
    /// user data or disk cache, and a longer time limit, so tens of thousands of episodes
    /// load quickly even on a TV. Fetch the full items for the ones that match.
    pub async fn episode_texts(&self, parent: Option<&str>, start: u32, limit: u32) -> Result<ItemsPage> {
        let s = self.require_session()?;
        let mut q: Query = vec![("userId", s.user_id)];
        if let Some(p) = parent {
            q.push(("parentId", p.to_string()));
        }
        q.extend([
            ("includeItemTypes", "Episode".to_string()),
            ("recursive", "true".into()),
            ("startIndex", start.to_string()),
            ("limit", limit.to_string()),
            ("fields", "Overview".into()),
            ("enableImages", "false".into()),
            ("enableUserData", "false".into()),
            ("enableTotalRecordCount", "true".into()),
        ]);
        let r: QueryResult<Item> =
            self.send_json(self.request(Method::GET, "/Items").query(&q).timeout(Duration::from_secs(90))).await?;
        Ok(ItemsPage { items: r.items, total: r.total_record_count, start: r.start_index })
    }

    /// `GET /Items`: one page of a library/folder listing or filtered query.
    pub async fn items(&self, query: &ItemsQuery, source: Source) -> Result<ItemsPage> {
        let s = self.require_session()?;
        let mut q: Query = vec![("userId", s.user_id)];
        if let Some(p) = &query.parent_id {
            q.push(("parentId", p.clone()));
        }
        if !query.include_item_types.is_empty() {
            q.push(("includeItemTypes", query.include_item_types.join(",")));
        }
        q.push(("recursive", bool_str(query.recursive)));
        if !query.sort_by.is_empty() {
            q.push(("sortBy", query.sort_by.join(",")));
        }
        if let Some(o) = query.sort_order {
            q.push(("sortOrder", if o == SortOrder::Descending { "Descending" } else { "Ascending" }.into()));
        }
        q.push(("startIndex", query.start.to_string()));
        if let Some(l) = query.limit {
            q.push(("limit", l.to_string()));
        }
        if let Some(t) = query.search_term.as_ref().filter(|t| !t.is_empty()) {
            q.push(("searchTerm", t.clone()));
        }
        if !query.filters.is_empty() {
            q.push(("filters", query.filters.join(",")));
        }
        if !query.genres.is_empty() {
            q.push(("genres", query.genres.join("|")));
        }
        let pipe = |v: &[String]| v.join("|");
        if !query.tags.is_empty() {
            q.push(("tags", pipe(&query.tags)));
        }
        if !query.years.is_empty() {
            q.push(("years", query.years.iter().map(|y| y.to_string()).collect::<Vec<_>>().join(",")));
        }
        if !query.official_ratings.is_empty() {
            q.push(("officialRatings", pipe(&query.official_ratings)));
        }
        if !query.video_types.is_empty() {
            q.push(("videoTypes", query.video_types.join(",")));
        }
        if !query.series_status.is_empty() {
            q.push(("seriesStatus", query.series_status.join(",")));
        }
        for (name, v) in [
            ("isHd", query.is_hd),
            ("is4K", query.is_4k),
            ("is3D", query.is_3d),
            ("hasSubtitles", query.has_subtitles),
            ("hasTrailer", query.has_trailer),
            ("hasSpecialFeature", query.has_special_feature),
            ("hasThemeSong", query.has_theme_song),
            ("hasThemeVideo", query.has_theme_video),
        ] {
            if let Some(v) = v {
                q.push((name, bool_str(v)));
            }
        }
        if let Some(n) = &query.name_starts_with {
            q.push(("nameStartsWith", n.clone()));
        }
        if let Some(n) = &query.name_less_than {
            q.push(("nameLessThan", n.clone()));
        }
        if let Some(n) = &query.name_starts_with_or_greater {
            q.push(("nameStartsWithOrGreater", n.clone()));
        }
        if !query.person_ids.is_empty() {
            q.push(("personIds", query.person_ids.join(",")));
        }
        if !query.studio_ids.is_empty() {
            q.push(("studioIds", query.studio_ids.join("|")));
        }
        if !query.ids.is_empty() {
            q.push(("ids", query.ids.join(",")));
        }
        q.push(("fields", query.fields.clone().unwrap_or_else(|| LIST_FIELDS.into())));
        q.push(("enableUserData", "true".into()));
        q.push(("enableTotalRecordCount", "true".into()));
        if query.no_images {
            q.push(("enableImages", "false".into()));
        } else {
            Self::image_query(&mut q);
        }
        self.get_cached("/Items", q, source, |r: QueryResult<Item>| ItemsPage {
            items: r.items,
            total: r.total_record_count,
            start: r.start_index,
        })
        .await
    }

    /// Genres, tags, parental ratings and years used by a library's items
    /// (`GET /Items/Filters`), for the filter panel.
    pub async fn item_filters(&self, parent_id: &str, include_item_types: &[String], source: Source) -> Result<ItemFilterValues> {
        let s = self.require_session()?;
        let mut q: Query = vec![("userId", s.user_id), ("parentId", parent_id.to_string())];
        if !include_item_types.is_empty() {
            q.push(("includeItemTypes", include_item_types.join(",")));
        }
        self.get_cached("/Items/Filters", q, source, |r: ItemFilterValues| r).await
    }

    /// `GET /Items/{id}`: full detail (overview, genres, people, media sources/streams, chapters,
    /// trickplay). People are trimmed to directors/writers plus the first 12 cast members.
    pub async fn item(&self, id: &str, source: Source) -> Result<Item> {
        let s = self.require_session()?;
        let q: Query = vec![("userId", s.user_id)];
        let path = format!("/Items/{}", urlencode_path(id));
        self.get_cached(&path, q, source, |mut it: Item| {
            let mut cast = 0;
            it.people.retain(|p| match p.kind.as_deref() {
                Some("Actor" | "GuestStar") => {
                    cast += 1;
                    cast <= MAX_CAST
                }
                Some("Director" | "Writer" | "Creator") => true,
                _ => false,
            });
            it
        })
        .await
    }

    /// `GET /Shows/{id}/Seasons`.
    pub async fn seasons(&self, series_id: &str, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
        ];
        Self::image_query(&mut q);
        let path = format!("/Shows/{}/Seasons", urlencode_path(series_id));
        self.get_cached(&path, q, source, |r: QueryResult<Item>| r.items).await
    }

    /// `GET /Shows/{id}/Episodes`, optionally for one season.
    pub async fn episodes(&self, series_id: &str, season_id: Option<&str>, source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![("userId", s.user_id)];
        if let Some(season) = season_id {
            q.push(("seasonId", season.into()));
        }
        q.push(("fields", LIST_FIELDS.into()));
        q.push(("enableUserData", "true".into()));
        Self::image_query(&mut q);
        let path = format!("/Shows/{}/Episodes", urlencode_path(series_id));
        self.get_cached(&path, q, source, |r: QueryResult<Item>| r.items).await
    }

    /// Search movies, series and episodes by name (`GET /Items?searchTerm=`). Network only.
    pub async fn search(&self, term: &str, limit: u32) -> Result<Vec<Item>> {
        self.search_types(term, &[], limit).await
    }

    /// Like [`Self::search`], only for these item types (empty: films, shows and episodes).
    pub async fn search_types(&self, term: &str, types: &[&str], limit: u32) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let types = if types.is_empty() { "Movie,Series,Episode".to_string() } else { types.join(",") };
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("searchTerm", term.into()),
            ("recursive", "true".into()),
            ("includeItemTypes", types),
            ("limit", limit.to_string()),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("enableTotalRecordCount", "false".into()),
        ];
        Self::image_query(&mut q);
        let r: QueryResult<Item> = self.send_json(self.request(Method::GET, "/Items").query(&q)).await?;
        Ok(r.items)
    }

    /// `GET /MediaSegments/{id}`: intro/outro/recap/preview/commercial ranges in seconds.
    pub async fn media_segments(&self, item_id: &str) -> Result<Vec<MediaSegment>> {
        self.require_session()?;
        let path = format!("/MediaSegments/{}", urlencode_path(item_id));
        let r: QueryResult<MediaSegmentDto> = self.send_json(self.request(Method::GET, &path)).await?;
        Ok(r.items
            .into_iter()
            .map(|d| MediaSegment {
                kind: d.kind,
                start: ticks_to_seconds(d.start_ticks),
                end: ticks_to_seconds(d.end_ticks),
            })
            .collect())
    }

    // ---------------------------------------------------------------- playback

    /// `POST /Items/{id}/PlaybackInfo` with a device profile that direct-plays everything (mpv).
    /// Returns the chosen media source, the play session id and a ready-to-open URL with auth.
    pub async fn playback_info(&self, item_id: &str, opts: PlaybackOptions) -> Result<PlaybackInfo> {
        let s = self.require_session()?;
        let direct = !opts.force_transcode;
        let body = json!({
            "UserId": s.user_id,
            "MaxStreamingBitrate": opts.max_streaming_bitrate,
            "StartTimeTicks": opts.start_ticks,
            "AudioStreamIndex": opts.audio_stream_index,
            "SubtitleStreamIndex": opts.subtitle_stream_index,
            "MediaSourceId": opts.media_source_id,
            "DeviceProfile": crate::profile::device_profile(),
            "EnableDirectPlay": direct,
            "EnableDirectStream": direct,
            "EnableTranscoding": true,
            "AllowVideoStreamCopy": true,
            "AllowAudioStreamCopy": true,
            "AutoOpenLiveStream": true,
        });
        let path = format!("/Items/{}/PlaybackInfo", urlencode_path(item_id));
        let resp: PlaybackInfoResponse = self
            .send_json(self.request(Method::POST, &path).query(&[("userId", &s.user_id)]).json(&body))
            .await?;
        if let Some(code) = resp.error_code {
            return Err(Error::Http(200, format!("playback refused: {code}")));
        }
        let mut sources = resp.media_sources;
        let idx = opts
            .media_source_id
            .as_deref()
            .and_then(|want| sources.iter().position(|m| m.id.as_deref() == Some(want)))
            .unwrap_or(0);
        if sources.is_empty() {
            return Err(Error::NotFound("no media source".into()));
        }
        let versions = sources
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let id = m.id.clone()?;
                let name = m.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Version {}", i + 1));
                Some((id, name))
            })
            .collect();
        let ms = sources.swap_remove(idx);
        let (url, play_method) = self.stream_url(item_id, &ms, resp.play_session_id.as_deref(), &s.access_token, direct)?;
        Ok(PlaybackInfo {
            item_id: item_id.to_string(),
            play_session_id: resp.play_session_id,
            media_source: ms,
            url,
            play_method,
            versions,
        })
    }

    fn stream_url(
        &self,
        item_id: &str,
        ms: &MediaSource,
        play_session_id: Option<&str>,
        token: &str,
        direct_allowed: bool,
    ) -> Result<(String, PlayMethod)> {
        if direct_allowed && (ms.supports_direct_play || ms.supports_direct_stream) {
            let is_audio_only = !ms.media_streams.is_empty() && !ms.media_streams.iter().any(|s| s.is_video());
            let kind = if is_audio_only { "Audio" } else { "Videos" };
            let mut u = url::Url::parse(&format!("{}/{kind}/{}/stream", self.inner.base, urlencode_path(item_id)))
                .map_err(|e| Error::InvalidUrl(e.to_string()))?;
            {
                let mut qp = u.query_pairs_mut();
                qp.append_pair("static", "true");
                if let Some(id) = &ms.id {
                    qp.append_pair("mediaSourceId", id);
                }
                if let Some(ps) = play_session_id {
                    qp.append_pair("playSessionId", ps);
                }
                if let Some(ls) = &ms.live_stream_id {
                    qp.append_pair("liveStreamId", ls);
                }
                qp.append_pair("deviceId", &self.inner.device.device_id);
                if let Some(tag) = &ms.etag {
                    qp.append_pair("tag", tag);
                }
                qp.append_pair("ApiKey", token);
            }
            let method = if ms.supports_direct_play { PlayMethod::DirectPlay } else { PlayMethod::DirectStream };
            return Ok((u.to_string(), method));
        }
        let t = ms
            .transcoding_url
            .as_deref()
            .ok_or_else(|| Error::NotFound("server offered neither direct play nor a transcode".into()))?;
        Ok((self.absolute_with_key(t, token), PlayMethod::Transcode))
    }

    /// A tiny, silent-ish copy of an item for ambient light: H.264 at most `width` wide and
    /// `fps` frames a second, over HLS (so it can seek), under its own play session and a
    /// device id of its own (so Jellyfin never mistakes it for the real stream). The server
    /// transcodes it, tone mapping HDR if its settings say so.
    pub fn ambient_stream_url(
        &self,
        item_id: &str,
        media_source_id: Option<&str>,
        play_session_id: &str,
        width: u32,
        fps: u32,
    ) -> Result<String> {
        let s = self.require_session()?;
        let mut u = url::Url::parse(&format!("{}/Videos/{}/master.m3u8", self.inner.base, urlencode_path(item_id)))
            .map_err(|e| Error::InvalidUrl(e.to_string()))?;
        {
            let mut q = u.query_pairs_mut();
            if let Some(id) = media_source_id {
                q.append_pair("MediaSourceId", id);
            }
            q.append_pair("DeviceId", &self.ambient_device_id());
            q.append_pair("PlaySessionId", play_session_id);
            q.append_pair("VideoCodec", "h264");
            q.append_pair("AudioCodec", "aac");
            q.append_pair("AudioBitrate", "32000");
            q.append_pair("TranscodingMaxAudioChannels", "1");
            q.append_pair("MaxWidth", &width.to_string());
            q.append_pair("MaxHeight", &width.to_string());
            q.append_pair("MaxFramerate", &fps.to_string());
            q.append_pair("VideoBitrate", "250000");
            q.append_pair("SegmentContainer", "ts");
            q.append_pair("MinSegments", "1");
            q.append_pair("BreakOnNonKeyFrames", "true");
            q.append_pair("AllowVideoStreamCopy", "false");
            q.append_pair("AllowAudioStreamCopy", "false");
            q.append_pair("EnableAutoStreamCopy", "false");
            q.append_pair("ApiKey", &s.access_token);
        }
        Ok(u.to_string())
    }

    /// The device id the ambient-light copy is requested under.
    pub fn ambient_device_id(&self) -> String {
        format!("{}-ambient", self.inner.device.device_id)
    }

    /// `DELETE /Videos/ActiveEncodings`: stops the server's transcode for that play session
    /// now, rather than when it notices nobody's asking for segments any more.
    pub async fn stop_encoding(&self, device_id: &str, play_session_id: &str) -> Result<()> {
        self.send(
            self.request(Method::DELETE, "/Videos/ActiveEncodings")
                .query(&[("deviceId", device_id), ("playSessionId", play_session_id)]),
        )
        .await
        .map(drop)
    }

    /// Make a server-relative URL absolute and make sure it carries the token.
    pub(crate) fn absolute_with_key(&self, url: &str, token: &str) -> String {
        let mut abs = if url.starts_with("http://") || url.starts_with("https://") {
            url.to_string()
        } else if url.starts_with('/') {
            format!("{}{url}", self.inner.base)
        } else {
            format!("{}/{url}", self.inner.base)
        };
        let lower = abs.to_ascii_lowercase();
        if !lower.contains("apikey=") && !lower.contains("api_key=") {
            let enc: String = url::form_urlencoded::byte_serialize(token.as_bytes()).collect();
            abs.push(if abs.contains('?') { '&' } else { '?' });
            abs.push_str("ApiKey=");
            abs.push_str(&enc);
        }
        abs
    }

    /// URLs (with auth) for subtitle files stored next to the video, to pass to mpv as
    /// `sub-add`. Embedded subtitles aren't listed: mpv reads them from the stream itself.
    /// Returns `(stream index, url, label)`.
    /// (stream index, URL, label, language) of subtitle files mpv has to add itself.
    pub fn external_subtitle_urls(&self, info: &PlaybackInfo) -> Vec<(i32, String, String, String)> {
        let token = self.token().unwrap_or_default();
        let ms_id = info.media_source.id.clone().unwrap_or_else(|| info.item_id.clone());
        info.media_source
            .media_streams
            .iter()
            .filter(|s| {
                // Direct play: only sidecar files (embedded ones are in the stream mpv opens).
                // Transcode: also embedded tracks the server chose to deliver separately.
                s.is_subtitle()
                    && (s.is_external
                        || (info.play_method == PlayMethod::Transcode
                            && s.delivery_method.as_deref() == Some("External")))
            })
            .map(|s| {
                let url = match &s.delivery_url {
                    Some(u) if !u.is_empty() => self.absolute_with_key(u, &token),
                    _ => {
                        let ext = s
                            .path
                            .as_deref()
                            .and_then(|p| Path::new(p).extension())
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .unwrap_or_else(|| subtitle_ext(s.codec.as_deref()));
                        self.absolute_with_key(
                            &format!(
                                "/Videos/{}/{}/Subtitles/{}/Stream.{ext}",
                                urlencode_path(&info.item_id),
                                urlencode_path(&ms_id),
                                s.index
                            ),
                            &token,
                        )
                    }
                };
                (s.index, url, s.label(), s.language.clone().unwrap_or_default())
            })
            .collect()
    }

    fn report_body(r: &PlaybackReport) -> serde_json::Value {
        json!({
            "ItemId": r.item_id,
            "MediaSourceId": r.media_source_id,
            "PlaySessionId": r.play_session_id,
            "PositionTicks": r.position_ticks,
            "IsPaused": r.is_paused,
            "IsMuted": r.is_muted,
            "VolumeLevel": r.volume_level,
            "AudioStreamIndex": r.audio_stream_index,
            "SubtitleStreamIndex": r.subtitle_stream_index,
            "PlayMethod": r.play_method,
            "CanSeek": true,
            "RepeatMode": "RepeatNone",
            "PlaybackOrder": "Default",
        })
    }

    /// `POST /Sessions/Playing`.
    pub async fn report_start(&self, r: &PlaybackReport) -> Result<()> {
        self.require_session()?;
        self.send(self.request(Method::POST, "/Sessions/Playing").json(&Self::report_body(r))).await?;
        Ok(())
    }

    /// `POST /Sessions/Playing/Progress`. Call every ~10 s and on pause/seek/track change.
    pub async fn report_progress(&self, r: &PlaybackReport) -> Result<()> {
        self.require_session()?;
        self.send(self.request(Method::POST, "/Sessions/Playing/Progress").json(&Self::report_body(r)))
            .await?;
        Ok(())
    }

    /// `POST /Sessions/Playing/Stopped`. The server updates the resume position / played state.
    pub async fn report_stopped(&self, r: &PlaybackReport) -> Result<()> {
        self.require_session()?;
        let body = json!({
            "ItemId": r.item_id,
            "MediaSourceId": r.media_source_id,
            "PlaySessionId": r.play_session_id,
            "PositionTicks": r.position_ticks,
            "Failed": r.failed,
        });
        self.send(self.request(Method::POST, "/Sessions/Playing/Stopped").json(&body)).await?;
        Ok(())
    }

    /// `POST /Sessions/Capabilities/Full`: advertise this client as a remote-controllable player.
    pub async fn post_capabilities(&self) -> Result<()> {
        self.require_session()?;
        let body = json!({
            "PlayableMediaTypes": ["Video", "Audio"],
            "SupportedCommands": [
                "MoveUp", "MoveDown", "MoveLeft", "MoveRight", "PageUp", "PageDown", "Select", "Back",
                "GoHome", "GoToSearch", "GoToSettings", "ToggleOsd", "ToggleOsdMenu", "ToggleContextMenu",
                "VolumeUp", "VolumeDown", "Mute", "Unmute", "ToggleMute", "SetVolume",
                "SetAudioStreamIndex", "SetSubtitleStreamIndex", "ToggleFullscreen",
                "DisplayContent", "DisplayMessage", "SendString", "SendKey",
                "Play", "PlayState", "PlayNext", "PlayMediaSource", "SetRepeatMode", "SetShuffleQueue",
                "ToggleStats"
            ],
            "SupportsMediaControl": true,
            "SupportsPersistentIdentifier": true,
        });
        self.send(self.request(Method::POST, "/Sessions/Capabilities/Full").json(&body)).await?;
        Ok(())
    }

    /// Mark played (`POST`) or unplayed (`DELETE`) `/UserPlayedItems/{id}`.
    pub async fn set_played(&self, item_id: &str, played: bool) -> Result<()> {
        let s = self.require_session()?;
        let m = if played { Method::POST } else { Method::DELETE };
        let path = format!("/UserPlayedItems/{}", urlencode_path(item_id));
        self.send(self.request(m, &path).query(&[("userId", &s.user_id)])).await?;
        Ok(())
    }

    /// Add (`POST`) or remove (`DELETE`) `/UserFavoriteItems/{id}`.
    pub async fn set_favorite(&self, item_id: &str, favorite: bool) -> Result<()> {
        let s = self.require_session()?;
        let m = if favorite { Method::POST } else { Method::DELETE };
        let path = format!("/UserFavoriteItems/{}", urlencode_path(item_id));
        self.send(self.request(m, &path).query(&[("userId", &s.user_id)])).await?;
        Ok(())
    }

    // ---------------------------------------------------------------- images

    /// Image URL sized for display (`fillWidth`, `quality=90`). The tag is in the URL so cache
    /// keys change when the art changes. Image endpoints need no auth.
    pub fn image_url(&self, item_id: &str, kind: ImageType, tag: Option<&str>, max_width: u32) -> String {
        let mut s = format!(
            "{}/Items/{}/Images/{}?fillWidth={max_width}&quality=90",
            self.inner.base,
            urlencode_path(item_id),
            kind.as_str()
        );
        if let Some(t) = tag {
            s.push_str("&tag=");
            s.extend(url::form_urlencoded::byte_serialize(t.as_bytes()));
        }
        s
    }

    /// Trickplay tile sheet URL (`/Videos/{id}/Trickplay/{width}/{index}.jpg`) with auth.
    pub fn trickplay_tile_url(&self, item_id: &str, media_source_id: Option<&str>, width: i32, index: i32) -> String {
        let mut p = format!("/Videos/{}/Trickplay/{width}/{index}.jpg", urlencode_path(item_id));
        if let Some(ms) = media_source_id {
            p.push_str("?mediaSourceId=");
            p.extend(url::form_urlencoded::byte_serialize(ms.as_bytes()));
        }
        self.absolute_with_key(&p, &self.token().unwrap_or_default())
    }

    /// Image bytes (encoded JPEG/PNG/WebP), via an in-memory LRU (~64 MB) and the disk cache.
    pub async fn image_bytes(&self, item_id: &str, kind: ImageType, tag: Option<&str>, max_width: u32) -> Result<Arc<Vec<u8>>> {
        let url = self.image_url(item_id, kind, tag, max_width);
        self.fetch_cached_bytes(&url, true).await
    }

    /// One trickplay sheet (`/Videos/{id}/Trickplay/{width}/{index}.jpg`): a grid of preview
    /// frames for seeking, cached like images.
    pub async fn trickplay_tile(&self, item_id: &str, media_source_id: &str, width: i32, index: i32) -> Result<Arc<Vec<u8>>> {
        self.require_session()?;
        let url = format!(
            "{}/Videos/{}/Trickplay/{width}/{index}.jpg?mediaSourceId={}",
            self.inner.base,
            urlencode_path(item_id),
            urlencode_path(media_source_id)
        );
        self.fetch_cached_bytes(&url, true).await
    }

    /// Bytes of `url`, through the memory and disk caches. `auth` sends the Jellyfin token
    /// (only ever to the server itself).
    pub(crate) async fn fetch_cached_bytes(&self, url: &str, auth: bool) -> Result<Arc<Vec<u8>>> {
        if let Some(b) = self.inner.images.lock().ok().and_then(|mut l| l.get(url)) {
            return Ok(b);
        }
        let disk_path = self.inner.disk.as_ref().map(|d| d.image_path(url));
        if let Some(p) = &disk_path
            && let Ok(bytes) = tokio::fs::read(p).await
            && !bytes.is_empty()
        {
            let arc = Arc::new(bytes);
            if let Ok(mut l) = self.inner.images.lock() {
                l.put(url.to_string(), arc.clone());
            }
            return Ok(arc);
        }
        let mut rb = self.inner.http.get(url);
        if auth {
            rb = rb
                .header(reqwest::header::AUTHORIZATION, auth_header(&self.inner.device, self.token().as_deref()))
                .header(reqwest::header::ACCEPT, "image/*");
        }
        let resp = self.send(rb).await?;
        let bytes = resp.bytes().await.map_err(Error::from_reqwest)?.to_vec();
        if let Some(p) = &disk_path {
            let _ = write_atomic(p, &bytes).await;
        }
        let arc = Arc::new(bytes);
        if let Ok(mut l) = self.inner.images.lock() {
            l.put(url.to_string(), arc.clone());
        }
        Ok(arc)
    }
}

/// Percent-encode one path segment (ids are hex GUIDs, but be safe).
pub(crate) fn urlencode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// File extension for a subtitle codec name.
fn subtitle_ext(codec: Option<&str>) -> String {
    match codec.map(|c| c.to_ascii_lowercase()).as_deref() {
        Some("subrip") | Some("srt") | None => "srt".into(),
        Some("webvtt") | Some("vtt") => "vtt".into(),
        Some("pgssub") => "sup".into(),
        Some(other) => other.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls() {
        assert_eq!(normalize_server_url("192.168.1.2:8096/").unwrap(), "http://192.168.1.2:8096");
        assert_eq!(normalize_server_url(" https://jf.example.com/jellyfin// ").unwrap(), "https://jf.example.com/jellyfin");
        assert!(normalize_server_url("").is_err());
        assert!(normalize_server_url("ftp://x").is_err());
    }

    #[test]
    fn header_escapes() {
        let d = DeviceInfo { client: "luminance".into(), device: "Bob's \"TV\", den".into(), device_id: "abc".into(), version: "0.1.0".into() };
        let h = auth_header(&d, None);
        assert_eq!(h, "MediaBrowser Client=\"luminance\", Device=\"Bob%27s %22TV%22%2C den\", DeviceId=\"abc\", Version=\"0.1.0\"");
        assert!(auth_header(&d, Some("tok")).ends_with(", Token=\"tok\""));
    }
}
