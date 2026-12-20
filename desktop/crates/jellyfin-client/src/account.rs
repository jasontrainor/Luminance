//! The signed-in user's own account: name, password and profile picture.
//!
//! Jellyfin 10.10 moved these calls from `/Users/{id}/…` to query-string forms
//! (`/Users?userId=`, `/Users/Password`, `/UserImage`); each call tries the newer form first
//! and falls back to the older one when the server doesn't know it.

use crate::client::{JellyfinClient, urlencode_path};
use crate::error::{Error, Result};
use base64::Engine;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

/// What the account page shows about the signed-in user.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserInfo {
    /// User id.
    pub id: String,
    /// Display and sign-in name.
    pub name: Option<String>,
    /// Whether signing in needs a password.
    pub has_password: bool,
    /// Tag of the profile picture, if there is one.
    pub primary_image_tag: Option<String>,
    /// Last sign-in (ISO 8601).
    pub last_login_date: Option<String>,
}

/// The newer route is missing on this server: try the older one.
fn route_missing(e: &Error) -> bool {
    matches!(e, Error::Http(404 | 405, _))
}

impl JellyfinClient {
    /// `GET /Users/Me`.
    pub async fn me(&self) -> Result<UserInfo> {
        self.require_session()?;
        self.send_json(self.request(Method::GET, "/Users/Me")).await
    }

    /// Renames the signed-in user (their sign-in name too). Keeps the session's name in step.
    pub async fn rename_me(&self, new_name: &str) -> Result<()> {
        let s = self.require_session()?;
        let name = new_name.trim();
        if name.is_empty() {
            return Err(Error::Http(400, "The name can't be empty".into()));
        }
        // The update takes the whole user object back; change only the name in it.
        let mut user: Value = self.send_json(self.request(Method::GET, "/Users/Me")).await?;
        user["Name"] = json!(name);
        let new = self.request(Method::POST, "/Users").query(&[("userId", &s.user_id)]).json(&user);
        match self.send(new).await {
            Err(e) if route_missing(&e) => {
                let path = format!("/Users/{}", urlencode_path(&s.user_id));
                self.send(self.request(Method::POST, &path).json(&user)).await?;
            }
            r => {
                r?;
            }
        }
        self.set_user_name(name);
        Ok(())
    }

    /// Changes the signed-in user's password. `current` is empty for an account without one.
    pub async fn change_password(&self, current: &str, new: &str) -> Result<()> {
        let s = self.require_session()?;
        let body = json!({ "CurrentPw": current, "NewPw": new });
        let rb = self.request(Method::POST, "/Users/Password").query(&[("userId", &s.user_id)]).json(&body);
        match self.send(rb).await {
            Err(e) if route_missing(&e) => {
                let path = format!("/Users/{}/Password", urlencode_path(&s.user_id));
                self.send(self.request(Method::POST, &path).json(&body)).await.map(|_| ())
            }
            r => r.map(|_| ()),
        }
    }

    /// Sets the profile picture. `content_type` is `image/jpeg`, `image/png` or `image/webp`.
    pub async fn set_my_image(&self, bytes: &[u8], content_type: &str) -> Result<()> {
        let s = self.require_session()?;
        // Jellyfin takes the picture base64-encoded.
        let body = base64::engine::general_purpose::STANDARD.encode(bytes);
        let build = |path: &str, query: bool| {
            let mut rb = self.request(Method::POST, path).header(reqwest::header::CONTENT_TYPE, content_type).body(body.clone());
            if query {
                rb = rb.query(&[("userId", &s.user_id)]);
            }
            rb
        };
        match self.send(build("/UserImage", true)).await {
            Err(e) if route_missing(&e) => {
                let path = format!("/Users/{}/Images/Primary", urlencode_path(&s.user_id));
                self.send(build(&path, false)).await.map(|_| ())
            }
            r => r.map(|_| ()),
        }
    }

    /// Removes the profile picture.
    pub async fn delete_my_image(&self) -> Result<()> {
        let s = self.require_session()?;
        let rb = self.request(Method::DELETE, "/UserImage").query(&[("userId", &s.user_id)]);
        match self.send(rb).await {
            Err(e) if route_missing(&e) => {
                let path = format!("/Users/{}/Images/Primary", urlencode_path(&s.user_id));
                self.send(self.request(Method::DELETE, &path)).await.map(|_| ())
            }
            r => r.map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_missing_only_for_unknown_routes() {
        assert!(route_missing(&Error::Http(404, String::new())));
        assert!(route_missing(&Error::Http(405, String::new())));
        assert!(!route_missing(&Error::Http(403, String::new())));
        assert!(!route_missing(&Error::Unauthorized));
    }
}
