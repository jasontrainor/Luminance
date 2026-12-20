//! Several saved accounts (users and servers) to switch between, and approving another
//! device's Quick Connect code.

use crate::app::App;
use crate::screens::settings::{Id, Row};
use crate::settings::Settings;
use jellyfin_client::{JellyfinClient, Session};
use std::path::PathBuf;

fn accounts_path() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("accounts.json"))
}

/// Every account signed in to on this computer (tokens included, so the file is private).
pub fn load_accounts() -> Vec<Session> {
    accounts_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_accounts(list: &[Session]) {
    let Some(path) = accounts_path() else { return };
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(list)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, &path)
    };
    if let Err(e) = write() {
        eprintln!("accounts: {e}");
    }
}

fn same_account(a: &Session, b: &Session) -> bool {
    a.user_id == b.user_id && a.server_url.trim_end_matches('/') == b.server_url.trim_end_matches('/')
}

/// "Jason on Living room server".
pub fn account_label(s: &Session) -> String {
    format!("{} on {}", s.user_name, s.server_name.clone().unwrap_or_else(|| s.server_url.clone()))
}

impl App {
    /// Remembers the account just signed in to.
    pub(crate) fn remember_account(&mut self, s: &Session) {
        let mut list = load_accounts();
        list.retain(|x| !same_account(x, s));
        list.insert(0, s.clone());
        save_accounts(&list);
    }

    /// Drops the signed-in account from the saved list (sign out). Returns the next one, if any.
    pub(crate) fn forget_current_account(&mut self) -> Option<Session> {
        let current = self.client.as_ref().and_then(|c| c.session());
        let mut list = load_accounts();
        if let Some(c) = &current {
            list.retain(|x| !same_account(x, c));
        }
        save_accounts(&list);
        list.into_iter().next()
    }

    pub(crate) fn account_rows(&self) -> Vec<Row> {
        let current = self.client.as_ref().and_then(|c| c.session());
        let mut rows = vec![Row::action(
            Id::Key("account"),
            current.as_ref().map(|s| s.user_name.clone()).unwrap_or_default(),
            current.as_ref().and_then(|s| s.server_name.clone()).unwrap_or_default(),
            current.as_ref().map(|s| s.server_url.clone()).unwrap_or_default(),
        )
        .in_section("Signed in")];
        rows.extend(self.profile_rows());
        let others: Vec<Session> =
            load_accounts().into_iter().filter(|a| current.as_ref().is_none_or(|c| !same_account(a, c))).collect();
        for (i, a) in others.iter().enumerate() {
            let row = Row::choice(
                Id::KeyArg("saved-account", format!("{}|{}", a.server_url, a.user_id)),
                &account_label(a),
                &[("saved", "Saved"), ("switch", "Switch to this account"), ("forget", "Forget it"), ("cancel", "Cancel")],
                "saved",
                if i == 0 { "Select one to switch to it or forget it" } else { "" },
            );
            rows.push(if i == 0 { row.in_section("Other accounts") } else { row });
        }
        rows.push(
            Row::action(Id::Key("add-account"), "Add another account", "›", "Another user, or another server")
                .in_section(if others.is_empty() { "Other accounts" } else { "" }),
        );
        rows.push(
            Row::action(
                Id::Key("quick-connect"),
                "Approve a Quick Connect code",
                "",
                "Sign in another device (a phone, a TV) as you, with the code it shows",
            )
            .in_section("Other devices"),
        );
        rows.push(Row::action(Id::SignOut, "Sign out", "", "").in_section(""));
        rows
    }

    pub(crate) fn saved_account_choice(&mut self, key: &str, value: &str) {
        let Some((url, user)) = key.split_once('|') else { return };
        let list = load_accounts();
        let Some(acc) = list.iter().find(|a| a.server_url == url && a.user_id == user).cloned() else { return };
        match value {
            "switch" => self.switch_account(acc),
            "forget" => {
                let rest: Vec<Session> = list.into_iter().filter(|a| !same_account(a, &acc)).collect();
                save_accounts(&rest);
            }
            _ => {}
        }
    }

    /// Signs in as a saved account (its token is reused; no password needed).
    pub(crate) fn switch_account(&mut self, acc: Session) {
        let name = account_label(&acc);
        match JellyfinClient::with_session(acc, self.device.clone(), jellyfin_client::default_cache_dir()) {
            Ok(client) => {
                let _ = self.player.stop();
                self.playback = None;
                if let Some(t) = self.session_task.take() {
                    t.abort();
                }
                self.signed_in(client, true);
                self.notify(format!("Signed in as {name}"));
            }
            Err(e) => self.notify(format!("Couldn't switch: {e}")),
        }
    }

    /// Opens sign-in for another account; Back there returns to this one.
    pub(crate) fn add_account(&mut self) {
        self.show_login();
    }

    pub(crate) fn start_quick_connect_approval(&mut self) {
        self.quick_code.clear();
        self.osk_open(crate::osk::OskTarget::QuickCode);
    }

    pub(crate) fn approve_quick_connect(&mut self) {
        let code: String = self.quick_code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if code.is_empty() {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.authorize_quick_connect(&code).await }, |app, r| match r {
            Ok(true) => app.notify("Approved: the other device is signing in"),
            Ok(false) => app.notify("That code was not accepted"),
            Err(e) => app.notify(format!("Couldn't approve: {e}")),
        });
    }
}
