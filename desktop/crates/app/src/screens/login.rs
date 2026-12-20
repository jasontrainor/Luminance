//! Login: find or type a server, then Quick Connect or username/password.
//! The session is saved so later starts go straight to Home.

use crate::app::App;
use crate::discovery::{self, FoundServer};
use crate::nav::Nav;
use crate::settings::Settings;
use crate::{LoginState, Screen};
use jellyfin_client::{JellyfinClient, PublicUser, QuickConnectState, Session};
use slint::{ComponentHandle, SharedString};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct LoginData {
    pub stage: i32,
    pub servers: Vec<FoundServer>,
    pub users: Vec<PublicUser>,
    pub focus: i32,
    pub candidate: Option<JellyfinClient>,
    pub server_name: String,
    pub quick: Option<QuickConnectState>,
    pub quick_checked: Option<Instant>,
    pub busy: bool,
}

fn session_path() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("session.json"))
}

pub fn load_session() -> Option<Session> {
    let text = std::fs::read_to_string(session_path()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn save_session(s: &Session) -> std::io::Result<()> {
    let path = session_path().ok_or_else(|| std::io::Error::other("no config dir"))?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, &path)
}

fn remove_session() {
    if let Some(p) = session_path() {
        let _ = std::fs::remove_file(p);
    }
}

/// Developer convenience: with LUMINANCE_DEV_LOGIN=1, sign in from ~/.config/luminance/dev-server.toml
/// (`url` plus `api_key` + `username`, or `username` + `password`).
#[derive(serde::Deserialize)]
struct DevServer {
    url: String,
    username: String,
    api_key: Option<String>,
    password: Option<String>,
}

impl App {
    /// First screen: the saved session if there is one, else the login screen.
    pub fn start(&mut self) {
        if let Some(session) = load_session() {
            match JellyfinClient::with_session(session, self.device.clone(), jellyfin_client::default_cache_dir()) {
                Ok(client) => {
                    crate::startup::step("signed-in");
                    return self.signed_in(client, false);
                }
                Err(e) => eprintln!("saved session: {e}"),
            }
        }
        if std::env::var_os("LUMINANCE_DEV_LOGIN").is_some()
            && let Some(path) = Settings::config_dir().map(|d| d.join("dev-server.toml"))
            && let Ok(text) = std::fs::read_to_string(path)
            && let Ok(dev) = toml::from_str::<DevServer>(&text)
        {
            return self.dev_login(dev);
        }
        self.show_login();
    }

    fn dev_login(&mut self, dev: DevServer) {
        let client = match JellyfinClient::new(&dev.url, self.device.clone(), jellyfin_client::default_cache_dir()) {
            Ok(c) => c,
            Err(e) => return self.notify(format!("dev login: {e}")),
        };
        let c = client.clone();
        self.spawn(
            async move {
                match (&dev.api_key, &dev.password) {
                    (Some(k), _) => c.login_with_api_key(k, &dev.username).await,
                    (None, Some(p)) => c.authenticate_by_name(&dev.username, p).await,
                    (None, None) => c.authenticate_by_name(&dev.username, "").await,
                }
            },
            move |app, r| match r {
                Ok(_) => app.signed_in(client, true),
                Err(e) => {
                    app.notify(format!("dev login failed: {e}"));
                    app.show_login();
                }
            },
        );
    }

    pub fn show_login(&mut self) {
        self.login = LoginData { focus: 0, ..Default::default() };
        self.client = None;
        self.history.clear();
        self.show(Screen::Login, false);
        self.sync_login();
        self.spawn(
            async { tokio::task::spawn_blocking(|| discovery::discover(Duration::from_millis(1500))).await.unwrap_or_default() },
            |app, found| {
                if app.screen != Screen::Login || app.login.stage != 0 {
                    return;
                }
                let first = app.login.servers.is_empty() && !found.is_empty();
                app.login.servers = found;
                if first {
                    app.login.focus = 0;
                } else if app.login.servers.is_empty() {
                    app.login.focus = 0; // the address field
                }
                app.sync_login();
            },
        );
    }

    fn sync_login(&self) {
        let Some(ui) = self.ui() else { return };
        let l = ui.global::<LoginState>();
        let d = &self.login;
        l.set_stage(d.stage);
        // Show the address under the name.
        let servers: Vec<crate::ButtonVm> = d
            .servers
            .iter()
            .map(|s| crate::ButtonVm { id: s.id.clone().into(), label: format!("{}  ·  {}", s.name, s.address).into(), icon: "".into() })
            .collect();
        crate::app::sync_list(l.get_servers(), servers, |m| l.set_servers(m));
        let users = App::buttons(&d.users.iter().map(|u| ("user", u.name.as_str(), "")).collect::<Vec<_>>());
        crate::app::sync_list(l.get_users(), users, |m| l.set_users(m));
        l.set_server_name(d.server_name.clone().into());
        l.set_quick_code(d.quick.as_ref().map(|q| q.code.clone()).unwrap_or_default().into());
        l.set_busy(d.busy);
        l.set_focus_index(d.focus);
    }

    fn login_status(&self, text: &str) {
        if let Some(ui) = self.ui() {
            ui.global::<LoginState>().set_status(text.into());
        }
    }

    fn login_items(&self) -> i32 {
        if self.login.stage == 0 { self.login.servers.len() as i32 + 2 } else { self.login.users.len() as i32 + 4 }
    }

    pub fn login_nav(&mut self, nav: Nav) {
        let n = self.login_items();
        match nav {
            Nav::Up | Nav::Left => self.login.focus = (self.login.focus - 1).max(0),
            Nav::Down | Nav::Right => self.login.focus = (self.login.focus + 1).min(n - 1),
            Nav::Select => return self.login_activate(self.login.focus),
            Nav::Back if self.login.stage == 1 => return self.login_activate(self.login.users.len() as i32 + 3),
            // Came here to add an account: Back returns to the one signed in.
            Nav::Back if load_session().is_some() => return self.start(),
            _ => return,
        }
        if let Some(ui) = self.ui() {
            ui.invoke_focus_root();
        }
        self.sync_login();
    }

    pub fn login_hovered(&mut self, i: i32) {
        if self.login.focus != i {
            self.login.focus = i;
            self.sync_login();
        }
    }

    pub fn login_activate(&mut self, i: i32) {
        self.login.focus = i;
        let Some(ui) = self.ui() else { return };
        let l = ui.global::<LoginState>();
        if self.login.stage == 0 {
            let ns = self.login.servers.len() as i32;
            if i < ns {
                let addr = self.login.servers[i as usize].address.clone();
                l.set_address(addr.clone().into());
                return self.connect(addr);
            }
            if i == ns {
                l.set_focus_field(0);
                l.set_focus_request(l.get_focus_request() + 1);
                self.osk_open(crate::osk::OskTarget::Address);
            } else {
                let addr = l.get_address().to_string();
                self.connect(addr);
            }
        } else {
            let nu = self.login.users.len() as i32;
            if i < nu {
                l.set_username(self.login.users[i as usize].name.clone().into());
                self.login.focus = nu + 1;
                l.set_focus_field(1);
                l.set_focus_request(l.get_focus_request() + 1);
            } else if i == nu || i == nu + 1 {
                l.set_focus_field(i - nu);
                l.set_focus_request(l.get_focus_request() + 1);
                self.osk_open(if i == nu { crate::osk::OskTarget::Username } else { crate::osk::OskTarget::Password });
            } else if i == nu + 2 {
                self.sign_in();
            } else {
                self.login.stage = 0;
                self.login.focus = self.login.servers.len() as i32;
                self.login.candidate = None;
                self.login.quick = None;
                self.login_status("");
            }
        }
        self.sync_login();
    }

    /// Enter pressed in a text field: 0 address, 1 username, 2 password.
    pub fn login_field_accepted(&mut self, field: i32) {
        if self.osk.target.is_some() {
            self.osk_close();
        }
        match field {
            0 => self.login_activate(self.login.servers.len() as i32 + 1),
            1 => {
                let nu = self.login.users.len() as i32;
                self.login.focus = nu + 1;
                if let Some(ui) = self.ui() {
                    let l = ui.global::<LoginState>();
                    l.set_focus_field(1);
                    l.set_focus_request(l.get_focus_request() + 1);
                }
                self.sync_login();
            }
            _ => self.sign_in(),
        }
    }

    pub fn login_text(&mut self, text: &str) {
        let Some(ui) = self.ui() else { return };
        let l = ui.global::<LoginState>();
        if self.login.stage == 0 {
            l.set_address(text.into());
        } else if self.login.focus == self.login.users.len() as i32 + 1 {
            l.set_password(text.into());
        } else {
            l.set_username(text.into());
        }
    }

    fn connect(&mut self, address: String) {
        if address.trim().is_empty() {
            return self.login_status("Type your server's address, e.g. http://192.168.1.10:8096");
        }
        let client = match JellyfinClient::new(address.trim(), self.device.clone(), jellyfin_client::default_cache_dir()) {
            Ok(c) => c,
            Err(e) => return self.login_status(&format!("That address doesn't look right: {e}")),
        };
        self.login.busy = true;
        self.login_status("");
        self.sync_login();
        let c = client.clone();
        self.spawn(
            async move {
                let info = c.public_info().await?;
                let users = c.public_users().await.unwrap_or_default();
                let quick = if c.quick_connect_enabled().await.unwrap_or(false) { c.quick_connect_initiate().await.ok() } else { None };
                Ok::<_, jellyfin_client::Error>((info, users, quick))
            },
            move |app, r| {
                app.login.busy = false;
                match r {
                    Ok((info, users, quick)) => {
                        app.login.stage = 1;
                        app.login.server_name = info.server_name.unwrap_or_else(|| "Jellyfin".into());
                        app.login.users = users;
                        app.login.quick = quick;
                        app.login.quick_checked = Some(Instant::now());
                        app.login.candidate = Some(client);
                        app.login.focus = 0;
                        app.login_status("");
                    }
                    Err(e) => app.login_status(&format!("Couldn't reach the server: {e}")),
                }
                app.sync_login();
            },
        );
    }

    fn sign_in(&mut self) {
        let Some(client) = self.login.candidate.clone() else { return };
        let Some(ui) = self.ui() else { return };
        let l = ui.global::<LoginState>();
        let (user, pass) = (l.get_username().to_string(), l.get_password().to_string());
        if user.trim().is_empty() {
            return self.login_status("Enter your username.");
        }
        self.login.busy = true;
        self.sync_login();
        let c = client.clone();
        self.spawn(async move { c.authenticate_by_name(user.trim(), &pass).await }, move |app, r| {
            app.login.busy = false;
            match r {
                Ok(_) => app.signed_in(client, true),
                Err(jellyfin_client::Error::Unauthorized) => {
                    app.login_status("Wrong username or password.");
                    app.sync_login();
                }
                Err(e) => {
                    app.login_status(&format!("Couldn't sign in: {e}"));
                    app.sync_login();
                }
            }
        });
    }

    /// Polls Quick Connect every 3 s while the code is on screen.
    pub fn login_tick(&mut self) {
        if self.screen != Screen::Login || self.login.stage != 1 || self.login.busy {
            return;
        }
        let (Some(q), Some(client)) = (self.login.quick.clone(), self.login.candidate.clone()) else { return };
        if self.login.quick_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.login.quick_checked = Some(Instant::now());
        let c = client.clone();
        self.spawn(
            async move {
                match c.quick_connect_check(&q.secret).await {
                    Ok(true) => c.quick_connect_authenticate(&q.secret).await.map(Some),
                    Ok(false) => Ok(None),
                    Err(e) => Err(e),
                }
            },
            move |app, r| {
                if let Ok(Some(_)) = r
                    && app.screen == Screen::Login
                {
                    app.signed_in(client, true);
                }
            },
        );
    }

    /// Logged in (or session restored): save the session and go Home.
    pub fn signed_in(&mut self, client: JellyfinClient, save: bool) {
        self.me = None;
        if save
            && let Some(s) = client.session()
            && let Err(e) = save_session(&s)
        {
            eprintln!("save session: {e}");
        }
        if let Some(s) = client.session() {
            self.remember_account(&s);
        }
        self.client = Some(client.clone());
        self.remote_client_changed();
        self.start_session_socket();
        self.rt.spawn(async move {
            if let Err(e) = client.post_capabilities().await {
                eprintln!("capabilities: {e}");
            }
        });
        if let Some(ui) = self.ui() {
            let l = ui.global::<LoginState>();
            l.set_password(SharedString::new());
        }
        self.home = Default::default();
        self.has_collections = false;
        self.has_live_tv = false;
        self.check_collections();
        self.check_live_tv();
        self.open_tab(0);
    }

    pub fn sign_out(&mut self) {
        let next = self.forget_current_account();
        if let Some(c) = self.client.take() {
            self.rt.spawn(async move {
                let _ = c.logout().await;
            });
        }
        remove_session();
        if let Some(t) = self.session_task.take() {
            t.abort();
        }
        let _ = self.player.stop();
        self.playback = None;
        self.remote_client_changed();
        match next {
            Some(acc) => self.switch_account(acc),
            None => self.show_login(),
        }
    }
}
