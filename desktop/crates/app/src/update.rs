//! Self-update from the project's GitHub releases.
//!
//! Desktop: releases tagged `desktop-vX.Y.Z` carry `luminance-X.Y.Z-linux-x86_64.tar.gz` (the
//! program, its launcher entry and icon) and that file's `.sha256`. Luminance looks once a
//! day, says when a newer one is out, and when asked downloads it, checks the checksum, puts
//! the new program in place of the old one and restarts. See tools/release_desktop.py.
//!
//! Android TV: releases tagged `androidtv-vX.Y.Z` carry `luminance-tv-X.Y.Z.apk` and its
//! `.sha256`; the checked APK goes to Android's package installer, which replaces the app.
//! See tools/release_tv.py.

use crate::app::App;
use crate::screens::settings::{Id, Row};
use anyhow::{Context, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/jasontrainor/Luminance/releases?per_page=30";
/// How often to look, at most.
const CHECK_EVERY: Duration = Duration::from_secs(20 * 3600);
/// The program in a release archive.
#[cfg(not(target_os = "android"))]
const PROGRAM: &str = "luminance";
/// This platform's releases: tag prefix, and the end of the download's name.
#[cfg(not(target_os = "android"))]
const PLATFORM: (&str, &str) = ("desktop-v", "-linux-x86_64.tar.gz");
#[cfg(target_os = "android")]
const PLATFORM: (&str, &str) = ("androidtv-v", ".apk");

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub archive_url: String,
    pub sha_url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(Release),
    /// Installed; takes effect on restart.
    Installed(String),
    Failed(String),
}

/// Where this program was started from. Read once at startup: after the file is replaced,
/// /proc/self/exe names the old, deleted one.
pub fn exe_path() -> Option<&'static PathBuf> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).as_ref()
}

/// Built from source with cargo rather than installed from a release.
fn is_dev_build() -> bool {
    std::env::var_os("LUMINANCE_UPDATE_URL").is_none()
        && exe_path().is_some_and(|p| p.components().any(|c| c.as_os_str() == "target"))
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().split('.').map(|n| n.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// The newest release for this platform newer than `current` that has its download and
/// checksum.
pub fn newest(releases: &Value, current: &str) -> Option<Release> {
    newest_for(releases, current, PLATFORM)
}

fn newest_for(releases: &Value, current: &str, (tag, asset): (&str, &str)) -> Option<Release> {
    let current = parse_version(current)?;
    releases
        .as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let version = r["tag_name"].as_str()?.strip_prefix(tag)?.to_string();
            let parsed = parse_version(&version)?;
            let assets = r["assets"].as_array()?;
            let url = |suffix: &str| {
                assets.iter().find_map(|a| {
                    let name = a["name"].as_str()?;
                    (name.ends_with(suffix)).then(|| a["browser_download_url"].as_str().map(str::to_string)).flatten()
                })
            };
            let archive_url = url(asset)?;
            let sha_url = url(&format!("{asset}.sha256"))?;
            let notes = r["body"].as_str().unwrap_or("").trim().to_string();
            Some((parsed, Release { version, notes, archive_url, sha_url }))
        })
        .filter(|(v, _)| *v > current)
        .max_by_key(|(v, _)| *v)
        .map(|(_, r)| r)
}

fn http() -> anyhow::Result<reqwest::Client> {
    Ok(jellyfin_client::http_builder()
        .user_agent(concat!("Luminance/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(300))
        .build()?)
}

async fn check() -> anyhow::Result<Option<Release>> {
    let url = std::env::var("LUMINANCE_UPDATE_URL").unwrap_or_else(|_| RELEASES.into());
    let releases: Value = http()?.get(url).send().await?.error_for_status()?.json().await?;
    Ok(newest(&releases, env!("CARGO_PKG_VERSION")))
}

async fn download(c: &reqwest::Client, url: &str) -> anyhow::Result<Vec<u8>> {
    Ok(c.get(url).send().await?.error_for_status()?.bytes().await?.to_vec())
}

/// Lowercase hex SHA-256.
fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the release, checks it, and puts the new program (and launcher entry and
/// icon) in place. Blocking parts run on a worker thread.
async fn install(r: Release) -> anyhow::Result<()> {
    let c = http()?;
    let (archive, sha) = tokio::try_join!(download(&c, &r.archive_url), download(&c, &r.sha_url))?;
    let want = String::from_utf8_lossy(&sha).split_whitespace().next().unwrap_or("").to_lowercase();
    if want.len() != 64 || sha256_hex(&archive) != want {
        bail!("the download didn't match its checksum");
    }
    tokio::task::spawn_blocking(move || put_in_place(&archive)).await?
}

/// Android TV: the checked APK goes to Android's installer, which asks to confirm and then
/// replaces (and closes) the app.
#[cfg(target_os = "android")]
fn put_in_place(apk: &[u8]) -> anyhow::Result<()> {
    let dir = dirs::cache_dir().context("no cache folder")?.join("luminance").join("update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("luminance-tv.apk");
    std::fs::write(&path, apk).context("saving the update")?;
    if !crate::android::install_apk(&path)? {
        bail!("Allow Luminance to install apps (the setting has opened), then try again");
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn put_in_place(archive: &[u8]) -> anyhow::Result<()> {
    let exe = exe_path().context("can't tell where Luminance is installed")?;
    let dir = exe.parent().context("no install folder")?;
    let unpack = dirs::cache_dir().context("no cache folder")?.join("luminance").join("update");
    let _ = std::fs::remove_dir_all(&unpack);
    std::fs::create_dir_all(&unpack)?;
    tar::Archive::new(flate2::read::GzDecoder::new(archive)).unpack(&unpack).context("unpacking the update")?;
    let program = find(&unpack, PROGRAM).context("the update has no program in it")?;
    // Copy next to the old one, then swap in one step: a running program keeps its old file.
    let staged = dir.join(".luminance.update");
    std::fs::copy(&program, &staged).with_context(|| format!("writing to {}", dir.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staged, exe)?;
    // Launcher entry and icon, where install.sh puts them.
    if let Some(data) = dirs::data_dir() {
        for (name, to) in [
            ("luminance.desktop", data.join("applications/luminance.desktop")),
            ("luminance.svg", data.join("icons/hicolor/scalable/apps/luminance.svg")),
        ] {
            if let Some(from) = find(&unpack, name)
                && let Some(parent) = to.parent()
                && std::fs::create_dir_all(parent).is_ok()
            {
                let _ = std::fs::copy(from, &to);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&unpack);
    Ok(())
}

/// A file by name anywhere under `dir`.
#[cfg(not(target_os = "android"))]
fn find(dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(f) = find(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

impl App {
    /// Looks for a newer release. `quiet` is the daily check: it only speaks up when there
    /// is one.
    pub(crate) fn check_for_updates(&mut self, quiet: bool) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Installing(_)) {
            return;
        }
        self.update = UpdateState::Checking;
        self.stats.last_update_check = now_secs();
        self.stats.save();
        self.refresh_about();
        self.spawn(check(), move |app, r| {
            app.update = match r {
                Ok(Some(rel)) => {
                    if quiet {
                        app.notify_for(format!("Luminance {} is out · Settings › About to update", rel.version), 8);
                    }
                    UpdateState::Available(rel)
                }
                Ok(None) => UpdateState::UpToDate,
                Err(e) if quiet => {
                    eprintln!("update check: {e:#}");
                    UpdateState::Idle
                }
                Err(e) => UpdateState::Failed(format!("Couldn't check: {e}")),
            };
            app.refresh_about();
        });
    }

    /// Once a day, when nothing's playing.
    pub(crate) fn update_tick(&mut self) {
        if !self.settings.check_updates || self.playback.is_some() || self.update != UpdateState::Idle || self.client.is_none() {
            return;
        }
        if now_secs().saturating_sub(self.stats.last_update_check) >= CHECK_EVERY.as_secs() {
            self.check_for_updates(true);
        }
    }

    fn refresh_about(&self) {
        if self.screen == crate::Screen::Settings {
            self.refresh_settings();
        }
    }

    pub(crate) fn update_rows(&self) -> Vec<Row> {
        let status = match &self.update {
            UpdateState::Idle => Row::action(Id::Key("update"), "Check for an update now", "Check", ""),
            UpdateState::Checking => Row::action(Id::Key("update"), "Checking for an update…", "", ""),
            UpdateState::UpToDate => {
                Row::action(Id::Key("update"), "Up to date", "Check again", format!("{} is the newest", env!("CARGO_PKG_VERSION")))
            }
            UpdateState::Available(r) if is_dev_build() => Row::action(
                Id::Key("update"),
                format!("Luminance {} is out", r.version),
                "",
                "This copy was built from source: update it with git pull and tools/install.sh",
            ),
            UpdateState::Available(r) => Row::action(
                Id::Key("update"),
                format!("Update to {}", r.version),
                "Install",
                r.notes.lines().find(|l| !l.trim().is_empty()).unwrap_or(INSTALL_HINT).to_string(),
            ),
            UpdateState::Installing(r) => Row::action(Id::Key("update"), format!("Installing {}…", r.version), "", ""),
            // Android's installer has it: it asks to confirm, then replaces and closes the app.
            // Choosing the row again hands it over again (if the prompt was dismissed).
            UpdateState::Installed(v) if cfg!(target_os = "android") => Row::action(
                Id::Key("update"),
                format!("Installing {v}…"),
                "Install again",
                "Confirm the update when Android asks; Luminance then closes. Open it again to use the new version",
            ),
            UpdateState::Installed(v) => {
                Row::action(Id::Key("update"), format!("{v} is installed"), "Restart", "Restart Luminance to start using it")
            }
            UpdateState::Failed(e) => Row::action(Id::Key("update"), "Couldn't update", "Try again", e.clone()),
        };
        vec![
            status.in_section("Updates"),
            Row::toggle(
                Id::Key("check-updates"),
                "Check for updates",
                self.settings.check_updates,
                "Once a day, from the project's releases on GitHub",
            ),
        ]
    }

    /// The update row was selected: check, install or restart.
    pub(crate) fn update_action(&mut self) {
        match self.update.clone() {
            UpdateState::Available(r) if !is_dev_build() => {
                self.update = UpdateState::Installing(r.clone());
                self.refresh_about();
                let version = r.version.clone();
                self.spawn(install(r), move |app, res| {
                    app.update = match res {
                        Ok(()) => UpdateState::Installed(version),
                        Err(e) => UpdateState::Failed(format!("{e:#}")),
                    };
                    app.refresh_about();
                });
            }
            UpdateState::Installed(_) if cfg!(target_os = "android") => self.check_for_updates(false),
            UpdateState::Installed(_) => self.restart(),
            UpdateState::Checking | UpdateState::Installing(_) | UpdateState::Available(_) => {}
            _ => self.check_for_updates(false),
        }
    }

    /// Starts the new program and leaves this one.
    fn restart(&mut self) {
        if self.playback.is_some() {
            self.stop_playback();
        }
        self.restore_refresh_rate();
        self.save_settings();
        let Some(exe) = exe_path() else { return };
        // Let go of the phone port first, so the new copy can listen on it.
        self.stop_remote_now();
        match std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn() {
            Ok(_) => std::process::exit(0),
            Err(e) => self.notify(format!("Couldn't restart: {e}. Start Luminance again to use the update.")),
        }
    }
}

const INSTALL_HINT: &str = if cfg!(target_os = "android") {
    "Downloads it and hands it to Android to install"
} else {
    "Downloads and installs it, then restarts"
};

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, assets: &[&str]) -> Value {
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false, "body": "Notes",
            "assets": assets.iter().map(|n| serde_json::json!({"name": n, "browser_download_url": format!("https://x/{n}")})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn picks_newest_desktop_release() {
        let list = Value::Array(vec![
            release("remote-v9.0.0", &["luminance-remote-9.0.0.apk"]),
            release("desktop-v0.3.0", &["luminance-0.3.0-linux-x86_64.tar.gz"]), // no checksum
            release("desktop-v0.2.0", &["luminance-0.2.0-linux-x86_64.tar.gz", "luminance-0.2.0-linux-x86_64.tar.gz.sha256"]),
            release("desktop-v0.10.0", &["luminance-0.10.0-linux-x86_64.tar.gz", "luminance-0.10.0-linux-x86_64.tar.gz.sha256"]),
        ]);
        let r = newest(&list, "0.1.0").unwrap();
        assert_eq!(r.version, "0.10.0");
        assert!(r.sha_url.ends_with(".sha256"));
        assert_eq!(newest(&list, "0.10.0"), None);
        assert_eq!(parse_version("1.2"), None);
    }

    #[test]
    fn picks_newest_tv_release() {
        let list = Value::Array(vec![
            release("desktop-v0.9.0", &["luminance-0.9.0-linux-x86_64.tar.gz", "luminance-0.9.0-linux-x86_64.tar.gz.sha256"]),
            release("androidtv-v0.4.0", &["luminance-tv-0.4.0.apk"]), // no checksum
            release("androidtv-v0.4.1", &["luminance-tv-0.4.1.apk", "luminance-tv-0.4.1.apk.sha256"]),
        ]);
        let r = newest_for(&list, "0.3.0", ("androidtv-v", ".apk")).unwrap();
        assert_eq!(r.version, "0.4.1");
        assert!(r.archive_url.ends_with("luminance-tv-0.4.1.apk"));
        assert!(r.sha_url.ends_with("luminance-tv-0.4.1.apk.sha256"));
    }

    #[test]
    fn checksum_is_hex_sha256() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
