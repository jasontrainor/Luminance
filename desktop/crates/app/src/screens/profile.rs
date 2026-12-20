//! The signed-in user's own account (Settings → Account): name, password and profile
//! picture. Everything else about users stays in Jellyfin's own dashboard.

use crate::app::App;
use crate::osk::OskTarget;
use crate::picker::Purpose;
use crate::screens::settings::{Id, Page, Row};
use crate::ChoiceVm;
use jellyfin_client::{Error, UserInfo};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Pictures offered from this computer, newest first.
const MAX_FILES: usize = 40;
/// Longest side of an uploaded picture; bigger ones are scaled down first.
const MAX_SIDE: u32 = 800;

/// Text typed for the account's name and password, between keyboard steps.
#[derive(Default)]
pub struct ProfileEdit {
    pub name: String,
    pub current_password: String,
    pub new_password: String,
    pub confirm_password: String,
}

/// The server refused: say why in words.
fn refusal(e: &Error, what: &str) -> String {
    match e {
        Error::Http(403, _) => format!("Your account isn't allowed to change its {what} (a server setting)"),
        Error::Http(400, m) if !m.trim().is_empty() => format!("The server didn't accept it: {}", m.trim()),
        Error::Unauthorized => "The server says the current password isn't right".into(),
        e => format!("Couldn't change the {what}: {e}"),
    }
}

/// JPEG, PNG and WebP files in the usual picture folders, newest first.
fn picture_files() -> Vec<(PathBuf, SystemTime)> {
    let mut dirs: Vec<PathBuf> = [dirs::picture_dir(), dirs::download_dir(), dirs::desktop_dir()].into_iter().flatten().collect();
    dirs.dedup();
    let mut out = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                continue;
            }
            if let Ok(meta) = e.metadata()
                && meta.is_file()
            {
                out.push((p, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.1));
    out.truncate(MAX_FILES);
    out
}

/// Reads a picture, scales it down if it's big, and returns JPEG bytes.
pub fn prepare_picture(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read it: {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|_| "That file isn't a picture this app can read".to_string())?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img.to_rgb8())
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .map_err(|e| format!("Couldn't prepare it: {e}"))?;
    Ok(out.into_inner())
}

impl App {
    /// Fetches the account's details when Settings → Account opens.
    pub(crate) fn load_me(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.me().await }, |app, r| {
            if let Ok(me) = r {
                app.me = Some(me);
                if app.screen == crate::Screen::Settings && app.settings_ui.page == Page::Account {
                    app.refresh_settings();
                }
            }
        });
    }

    /// The "Your profile" rows of the Account page.
    pub(crate) fn profile_rows(&self) -> Vec<Row> {
        let me: Option<&UserInfo> = self.me.as_ref();
        let name = me
            .and_then(|m| m.name.clone())
            .or_else(|| self.client.as_ref().and_then(|c| c.session()).map(|s| s.user_name))
            .unwrap_or_default();
        let has_picture = me.is_some_and(|m| m.primary_image_tag.is_some());
        let password = match me.map(|m| m.has_password) {
            Some(false) => "None set",
            _ => "Change",
        };
        vec![
            Row::action(Id::Key("profile-name"), "Name", name, "Also the name you sign in with").in_section("Your profile"),
            Row::action(
                Id::Key("profile-password"),
                "Password",
                password,
                "Other devices signed in as you may have to sign in again",
            ),
            Row::action(
                Id::Key("profile-picture"),
                "Profile picture",
                if has_picture { "Change" } else { "Add" },
                "From this computer's Pictures, Downloads or Desktop · or from the phone remote",
            ),
        ]
    }

    pub(crate) fn profile_action(&mut self, key: &str) -> bool {
        match key {
            "profile-name" => {
                self.profile.name = self
                    .me
                    .as_ref()
                    .and_then(|m| m.name.clone())
                    .or_else(|| self.client.as_ref().and_then(|c| c.session()).map(|s| s.user_name))
                    .unwrap_or_default();
                self.osk_open(OskTarget::AccountName);
            }
            "profile-password" => {
                self.profile = ProfileEdit { name: std::mem::take(&mut self.profile.name), ..Default::default() };
                if self.me.as_ref().is_some_and(|m| !m.has_password) {
                    self.osk_open(OskTarget::NewPassword);
                } else {
                    self.osk_open(OskTarget::CurrentPassword);
                }
            }
            "profile-picture" => self.open_picture_picker(),
            _ => return false,
        }
        true
    }

    /// After each keyboard step of the name and password changes.
    pub(crate) fn profile_osk_done(&mut self, target: OskTarget) {
        match target {
            OskTarget::AccountName => self.rename_account(),
            OskTarget::CurrentPassword => self.osk_open(OskTarget::NewPassword),
            OskTarget::NewPassword => {
                if self.profile.new_password.is_empty() {
                    self.notify("A password can't be empty");
                } else {
                    self.osk_open(OskTarget::ConfirmPassword);
                }
            }
            OskTarget::ConfirmPassword => self.change_password(),
            _ => {}
        }
    }

    fn rename_account(&mut self) {
        let name = self.profile.name.trim().to_string();
        let current = self.client.as_ref().and_then(|c| c.session()).map(|s| s.user_name).unwrap_or_default();
        if name.is_empty() || name == current {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        let n = name.clone();
        self.spawn(async move { client.rename_me(&n).await }, move |app, r| match r {
            Ok(()) => {
                // The saved account carries the new name.
                if let Some(s) = app.client.as_ref().and_then(|c| c.session()) {
                    app.remember_account(&s);
                    if let Err(e) = crate::screens::login::save_session(&s) {
                        eprintln!("save session: {e}");
                    }
                }
                if let Some(me) = app.me.as_mut() {
                    me.name = Some(name.clone());
                }
                app.notify(format!("You're now {name}"));
                app.refresh_settings();
            }
            Err(e) => app.notify(refusal(&e, "name")),
        });
    }

    fn change_password(&mut self) {
        let edit = std::mem::take(&mut self.profile);
        self.profile.name = edit.name;
        if edit.new_password != edit.confirm_password {
            return self.notify("The two new passwords are different; nothing was changed");
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn(
            async move { client.change_password(&edit.current_password, &edit.new_password).await },
            |app, r| match r {
                Ok(()) => {
                    if let Some(me) = app.me.as_mut() {
                        me.has_password = true;
                    }
                    app.notify("Password changed");
                    app.refresh_settings();
                }
                Err(Error::Http(400 | 401 | 403, _)) | Err(Error::Unauthorized) => {
                    app.notify("The current password isn't right; nothing was changed")
                }
                Err(e) => app.notify(refusal(&e, "password")),
            },
        );
    }

    fn open_picture_picker(&mut self) {
        let files = picture_files();
        let has_picture = self.me.as_ref().is_some_and(|m| m.primary_image_tag.is_some());
        let mut choices: Vec<ChoiceVm> = files
            .iter()
            .map(|(p, _)| ChoiceVm {
                label: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into(),
                detail: p.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().to_string()).unwrap_or_default().into(),
                ..Default::default()
            })
            .collect();
        if has_picture {
            choices.push(ChoiceVm { label: "Remove the picture".into(), detail: "Back to your initial".into(), ..Default::default() });
        }
        if choices.is_empty() {
            return self.notify("No pictures in Pictures, Downloads or Desktop · the phone remote can send one");
        }
        let hint = "Newest first · or on the phone: Settings → Profile picture";
        let files = files.into_iter().map(|(p, _)| p).collect();
        self.open_picker(Purpose::ProfilePicture { files, has_picture }, "Profile picture", hint, choices);
    }

    pub(crate) fn profile_picture_chosen(&mut self, files: Vec<PathBuf>, i: usize) {
        let Some(path) = files.get(i).cloned() else {
            return self.remove_profile_image();
        };
        self.notify("Sending the picture…");
        self.spawn(async move { tokio::task::spawn_blocking(move || prepare_picture(&path)).await }, |app, r| {
            match r {
                Ok(Ok(bytes)) => app.set_profile_image(bytes, "image/jpeg".into(), None),
                Ok(Err(e)) => app.notify(e),
                Err(e) => app.notify(format!("Couldn't prepare it: {e}")),
            }
        });
    }

    /// Uploads a new profile picture (from this computer or the phone). `reply` answers the phone.
    pub fn set_profile_image(&mut self, bytes: Vec<u8>, content_type: String, reply: Option<remote_server::ProfileImageReply>) {
        let Some(client) = self.client.clone() else {
            if let Some(r) = reply {
                let _ = r.send(Err((remote_server::ErrorCode::Unavailable, "The TV isn't signed in".into())));
            }
            return;
        };
        let who = client.session().map(|s| s.user_name).unwrap_or_default();
        self.spawn(async move { client.set_my_image(&bytes, &content_type).await }, move |app, r| {
            let answer = match r {
                Ok(()) => {
                    let msg = format!("Profile picture changed for {who}");
                    app.notify(msg.clone());
                    app.load_me();
                    Ok(msg)
                }
                Err(e) => {
                    let msg = refusal(&e, "picture");
                    app.notify(msg.clone());
                    Err((remote_server::ErrorCode::Internal, msg))
                }
            };
            if let Some(r) = reply {
                let _ = r.send(answer);
            }
        });
    }

    fn remove_profile_image(&mut self) {
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.delete_my_image().await }, |app, r| match r {
            Ok(()) => {
                app.notify("Profile picture removed");
                app.load_me();
            }
            Err(e) => app.notify(refusal(&e, "picture")),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_pictures_are_scaled_down_to_jpeg() {
        let dir = std::env::temp_dir().join(format!("lum-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.png");
        image::RgbaImage::from_pixel(2000, 1000, image::Rgba([200, 100, 50, 255])).save(&path).unwrap();
        let jpeg = prepare_picture(&path).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (800, 400));
        assert!(prepare_picture(&dir.join("missing.png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
