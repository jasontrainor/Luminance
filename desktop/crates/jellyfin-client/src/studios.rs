//! Studios (films) and networks (shows), and logos for them.
//!
//! The server's own studio pictures come first. Where it has none, the logo comes from
//! Jellyfin's public artwork collection (the same one the server's "Studio Images" provider
//! uses), matched by name.

use crate::client::{JellyfinClient, LIST_FIELDS, Query, Source};
use crate::error::Result;
use crate::models::{Item, QueryResult};
use std::collections::HashMap;

/// Where the artwork collection lives: `<base>/thumbs.txt` lists the names, and
/// `<base>/images/<name>/thumb.jpg` is a 16:9 logo card.
const ART_BASE: &str = "https://raw.githubusercontent.com/jellyfin/emby-artwork/master/studios";

/// Logo card for a name from the artwork collection's list.
pub fn studio_art_url(listed_name: &str) -> String {
    let enc: String = url::form_urlencoded::byte_serialize(listed_name.as_bytes()).collect::<String>().replace('+', "%20");
    format!("{ART_BASE}/images/{enc}/thumb.jpg")
}

/// "HBO", "hbo", "H.B.O." all compare the same; "&" and "and" too.
fn comparable(name: &str) -> String {
    let lower = name.to_lowercase().replace('&', " and ");
    lower.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The artwork collection's list of names, for looking studios up.
#[derive(Clone, Debug, Default)]
pub struct StudioArt {
    by_name: HashMap<String, String>,
}

impl StudioArt {
    /// Reads `thumbs.txt`: one name per line.
    pub fn from_list(text: &str) -> Self {
        let by_name = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| (comparable(l), l.to_string()))
            .collect();
        StudioArt { by_name }
    }

    /// Number of names listed.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// True before the list has loaded.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// The logo card URL for a studio, if the collection has one.
    pub fn url_for(&self, studio: &str) -> Option<String> {
        let key = comparable(studio);
        let listed = self.by_name.get(&key).or_else(|| {
            // "Netflix, Inc." / "HBO Max (US)": try without what follows a comma or bracket.
            let short = studio.split([',', '(']).next().unwrap_or(studio);
            self.by_name.get(&comparable(short))
        })?;
        Some(studio_art_url(listed))
    }
}

impl JellyfinClient {
    /// `GET /Studios`: the studios (or networks) of a library's items, by name.
    pub async fn studios(&self, parent_id: Option<&str>, include_item_types: &[&str], source: Source) -> Result<Vec<Item>> {
        let s = self.require_session()?;
        let mut q: Query = vec![
            ("userId", s.user_id),
            ("fields", LIST_FIELDS.into()),
            ("enableImageTypes", "Thumb,Primary,Logo".into()),
            ("imageTypeLimit", "1".into()),
            ("enableTotalRecordCount", "false".into()),
            ("sortBy", "SortName".into()),
        ];
        if let Some(p) = parent_id {
            q.push(("parentId", p.to_string()));
        }
        if !include_item_types.is_empty() {
            q.push(("includeItemTypes", include_item_types.join(",")));
        }
        self.get_cached("/Studios", q, source, |r: QueryResult<Item>| r.items).await
    }

    /// The artwork collection's list of studio names (cached on disk once fetched).
    pub async fn studio_art(&self) -> Result<StudioArt> {
        let bytes = self.fetch_cached_bytes(&format!("{ART_BASE}/thumbs.txt"), false).await?;
        Ok(StudioArt::from_list(&String::from_utf8_lossy(&bytes)))
    }

    /// Bytes of a picture on the web (a studio logo), cached like the server's images. Sent
    /// without the Jellyfin token.
    pub async fn web_image_bytes(&self, url: &str) -> Result<std::sync::Arc<Vec<u8>>> {
        self.fetch_cached_bytes(url, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names_loosely() {
        let art = StudioArt::from_list("AMC\nHBO\nBBC One\nWarner Bros. Pictures\nNetflix\n");
        assert_eq!(art.len(), 5);
        assert_eq!(art.url_for("HBO").unwrap(), format!("{ART_BASE}/images/HBO/thumb.jpg"));
        assert_eq!(art.url_for("bbc one").unwrap(), format!("{ART_BASE}/images/BBC%20One/thumb.jpg"));
        assert!(art.url_for("Warner Bros Pictures").is_some());
        assert!(art.url_for("Netflix, Inc.").is_some());
        assert!(art.url_for("Nobody Studios").is_none());
    }
}
