//! Disk cache for JSON responses and images, plus an in-memory LRU for image bytes.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};

/// sha256 hex of a string, used as a cache file name.
pub(crate) fn hash_key(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// Write `data` to `path` atomically (temp file in the same dir, then rename).
pub(crate) async fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    tokio::fs::create_dir_all(dir).await?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("cache"),
        uuid::Uuid::new_v4().simple()
    ));
    tokio::fs::write(&tmp, data).await?;
    if let Err(e) = tokio::fs::rename(&tmp, path).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// Locations of the on-disk caches.
#[derive(Debug, Clone)]
pub(crate) struct DiskCache {
    root: PathBuf,
}

impl DiskCache {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// `<root>/json/<user_id>/<sha256(key)>.json`. The user id is sanitized so it can't escape the dir.
    pub(crate) fn json_path(&self, user_id: &str, key: &str) -> PathBuf {
        let user: String = user_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let user = if user.is_empty() { "_".to_string() } else { user };
        self.root
            .join("json")
            .join(user)
            .join(format!("{}.json", hash_key(key)))
    }

    /// `<root>/images/<ab>/<sha256(url)>`.
    pub(crate) fn image_path(&self, url_without_auth: &str) -> PathBuf {
        let h = hash_key(url_without_auth);
        self.root.join("images").join(&h[..2]).join(h)
    }
}

/// Byte-capped LRU of decoded-from-disk/network image bytes.
pub(crate) struct ImageLru {
    cap_bytes: usize,
    used: usize,
    tick: u64,
    entries: HashMap<String, (Arc<Vec<u8>>, u64)>,
    order: BTreeMap<u64, String>,
}

impl ImageLru {
    pub(crate) fn new(cap_bytes: usize) -> Self {
        Self { cap_bytes, used: 0, tick: 0, entries: HashMap::new(), order: BTreeMap::new() }
    }

    pub(crate) fn get(&mut self, key: &str) -> Option<Arc<Vec<u8>>> {
        self.tick += 1;
        let tick = self.tick;
        let (data, t) = self.entries.get_mut(key)?;
        self.order.remove(t);
        *t = tick;
        self.order.insert(tick, key.to_string());
        Some(data.clone())
    }

    pub(crate) fn put(&mut self, key: String, data: Arc<Vec<u8>>) {
        if data.len() > self.cap_bytes {
            return;
        }
        if let Some((old, t)) = self.entries.remove(&key) {
            self.used -= old.len();
            self.order.remove(&t);
        }
        while self.used + data.len() > self.cap_bytes {
            let Some((_, k)) = self.order.pop_first() else { break };
            if let Some((old, _)) = self.entries.remove(&k) {
                self.used -= old.len();
            }
        }
        self.tick += 1;
        self.used += data.len();
        self.order.insert(self.tick, key.clone());
        self.entries.insert(key, (data, self.tick));
    }

    #[cfg(test)]
    pub(crate) fn used(&self) -> usize {
        self.used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_least_recent() {
        let mut l = ImageLru::new(10);
        l.put("a".into(), Arc::new(vec![0; 4]));
        l.put("b".into(), Arc::new(vec![0; 4]));
        assert!(l.get("a").is_some()); // a is now most recent
        l.put("c".into(), Arc::new(vec![0; 4])); // evicts b
        assert!(l.get("b").is_none());
        assert!(l.get("a").is_some());
        assert!(l.get("c").is_some());
        assert_eq!(l.used(), 8);
        l.put("huge".into(), Arc::new(vec![0; 11])); // larger than cap: ignored
        assert_eq!(l.used(), 8);
    }

    #[test]
    fn json_path_is_per_user_and_sanitized() {
        let c = DiskCache::new(PathBuf::from("/c"));
        let a = c.json_path("user1", "/Items?x=1");
        let b = c.json_path("user2", "/Items?x=1");
        assert_ne!(a, b);
        assert!(a.starts_with("/c/json/user1"));
        let evil = c.json_path("../../etc", "k");
        assert!(evil.starts_with("/c/json/etc"));
    }
}
