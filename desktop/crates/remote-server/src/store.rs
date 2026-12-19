//! Paired-device storage, tokens and PINs.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rand::RngExt;
use rand::distr::Alphanumeric;
use serde::{Deserialize, Serialize};

/// A remote that has paired with this desktop. Stored in [`crate::Config::pairing_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    pub device_id: String,
    pub device_name: String,
    /// The pair token the remote sends in `hello` and in image URLs.
    pub token: String,
}

/// Length of generated pair tokens.
pub(crate) const TOKEN_LEN: usize = 40;

/// A fresh pair token from the thread-local CSPRNG.
pub(crate) fn new_token() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(TOKEN_LEN)
        .map(char::from)
        .collect()
}

/// A fresh 4-digit PIN.
pub(crate) fn new_pin() -> String {
    format!("{:04}", rand::rng().random_range(0..10_000u32))
}

/// A random id suitable for [`crate::Config::instance_id`].
pub fn generate_instance_id() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(16)
        .map(|c| char::from(c).to_ascii_lowercase())
        .collect()
}

/// Constant-time string comparison (the length is not treated as secret).
pub(crate) fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The paired devices, mirrored to a JSON file with atomic writes.
pub(crate) struct Store {
    path: PathBuf,
    devices: Mutex<Vec<PairedDevice>>,
}

impl Store {
    /// Loads `path`. A missing file means no paired devices; a corrupt one is reported and
    /// treated as empty (it is replaced on the next change).
    pub(crate) fn load(path: PathBuf) -> Self {
        let devices = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Vec<PairedDevice>>(&bytes) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("remote-server: ignoring unreadable {}: {e}", path.display());
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                eprintln!("remote-server: cannot read {}: {e}", path.display());
                Vec::new()
            }
        };
        Store {
            path,
            devices: Mutex::new(devices),
        }
    }

    pub(crate) fn list(&self) -> Vec<PairedDevice> {
        self.devices.lock().unwrap().clone()
    }

    /// Whether `token` is the token of `device_id`.
    pub(crate) fn check(&self, device_id: &str, token: &str) -> bool {
        self.devices
            .lock()
            .unwrap()
            .iter()
            .any(|d| d.device_id == device_id && ct_eq(&d.token, token))
    }

    /// Whether `token` belongs to any paired device.
    pub(crate) fn check_any(&self, token: &str) -> bool {
        // Check every entry so timing does not depend on which one matches.
        self.devices
            .lock()
            .unwrap()
            .iter()
            .fold(false, |found, d| ct_eq(&d.token, token) | found)
    }

    /// Adds or replaces `device_id` with a new token and returns the token.
    pub(crate) fn pair(&self, device_id: &str, device_name: &str) -> String {
        let token = new_token();
        let mut devices = self.devices.lock().unwrap();
        devices.retain(|d| d.device_id != device_id);
        devices.push(PairedDevice {
            device_id: device_id.to_owned(),
            device_name: device_name.to_owned(),
            token: token.clone(),
        });
        self.save(&devices);
        token
    }

    /// Updates the stored name of a paired device if it changed.
    pub(crate) fn rename(&self, device_id: &str, device_name: &str) {
        let mut devices = self.devices.lock().unwrap();
        let mut changed = false;
        for d in devices.iter_mut() {
            if d.device_id == device_id && d.device_name != device_name {
                d.device_name = device_name.to_owned();
                changed = true;
            }
        }
        if changed {
            self.save(&devices);
        }
    }

    /// Removes a device. Returns whether it was paired.
    pub(crate) fn forget(&self, device_id: &str) -> bool {
        let mut devices = self.devices.lock().unwrap();
        let before = devices.len();
        devices.retain(|d| d.device_id != device_id);
        let removed = devices.len() != before;
        if removed {
            self.save(&devices);
        }
        removed
    }

    fn save(&self, devices: &[PairedDevice]) {
        if let Err(e) = write_atomic(&self.path, devices) {
            eprintln!("remote-server: cannot save {}: {e}", self.path.display());
        }
    }
}

fn write_atomic(path: &Path, devices: &[PairedDevice]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let json = serde_json::to_vec_pretty(devices).map_err(std::io::Error::other)?;
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_pins() {
        let t = new_token();
        assert_eq!(t.len(), TOKEN_LEN);
        assert!(t.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(t, new_token());
        for _ in 0..100 {
            let p = new_pin();
            assert_eq!(p.len(), 4);
            assert!(p.chars().all(|c| c.is_ascii_digit()));
        }
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
        assert!(!ct_eq("abc", "abcd"));
    }

    #[test]
    fn store_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/pairs.json");
        let s = Store::load(path.clone());
        assert!(s.list().is_empty());
        let tok = s.pair("d1", "Phone");
        assert!(s.check("d1", &tok));
        assert!(!s.check("d2", &tok));
        assert!(s.check_any(&tok));
        s.rename("d1", "Phone 2");
        let s2 = Store::load(path.clone());
        assert_eq!(s2.list()[0].device_name, "Phone 2");
        assert!(s2.forget("d1"));
        assert!(!s2.forget("d1"));
        assert!(Store::load(path).list().is_empty());
    }
}
