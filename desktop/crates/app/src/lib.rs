//! Luminance desktop: a fast Jellyfin player for a TV-connected PC.

//! Luminance: the app. `run_desktop` (Linux, the `luminance` binary) and `run_android`
//! (Android TV, called from the `androidtv` crate) share everything after start-up.

#[cfg(target_os = "android")]
pub mod android;
mod ambient;
mod ambient_feed;
mod app;
mod audio_caps;
mod data;
mod discovery;
mod display;
#[cfg(not(target_os = "android"))]
mod gamepad;
#[cfg(not(target_os = "android"))]
mod gl;
mod images;
#[cfg_attr(target_os = "android", path = "mpris_stub.rs")]
mod mpris;
mod nav;
mod osk;
mod picker;
mod remote;
mod remote_settings;
mod remote_sound;
mod screens;
mod sessions;
mod syncplay;
mod update;
mod settings;
mod sound_profiles;
mod startup;
mod stats;
#[cfg(not(target_os = "android"))]
mod video;

use app::{App, with_app};
use nav::Nav;
use player::Player;
use settings::Settings;
#[cfg(not(target_os = "android"))]
use settings::StartMode;
use slint::ComponentHandle;
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

/// Starts the Linux app (the `luminance` binary).
#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> anyhow::Result<()> {
    let _ = app::STARTED.set(std::time::Instant::now());
    // Before an update can replace the file.
    update::exe_path();
    // mpv draws through the rendering notifier, which needs Slint on OpenGL.
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .require_opengl()
        .select()?;
    // Matches packaging/luminance.desktop, so the desktop shows the right name and icon.
    slint::set_xdg_app_id("luminance")?;
    run()
}

/// Starts the Android TV app. Called once per process from the activity's native thread.
#[cfg(target_os = "android")]
pub fn run_android(activity: slint::android::AndroidApp) -> anyhow::Result<()> {
    let _ = app::STARTED.set(std::time::Instant::now());
    android::init(&activity);
    slint::android::init(activity)?;
    run()
}

fn run() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .thread_name("luminance-io")
        .build()?;

    Settings::migrate_old_dirs();
    let settings = Settings::load_or_init();
    let player = Rc::new(Player::new()?);
    startup::step("settings");
    let ui = MainWindow::new()?;

    // Window mode: the setting decides the start; F11 etc. only change the current session.
    #[cfg(not(target_os = "android"))]
    {
        ui.window().set_size(slint::LogicalSize::new(settings.window_width, settings.window_height));
        if settings.start_mode == StartMode::Fullscreen {
            ui.window().set_fullscreen(true);
            ui.set_is_fullscreen(true);
        }
    }

    #[cfg(not(target_os = "android"))]
    let video_ready = video::attach(&ui, player.clone())?;
    #[cfg(target_os = "android")]
    let video_ready = android::attach_video(&player);
    #[cfg(target_os = "android")]
    ui.set_video_layer(true);
    let remote_on = settings.remote_enabled;
    let _app = App::install(App::new(&ui, runtime.handle().clone(), player, video_ready, settings));

    wire_callbacks(&ui);
    with_app(|a| a.mpris = mpris::start());

    #[cfg(not(target_os = "android"))]
    gamepad::start(
        |n| {
            let _ = slint::invoke_from_event_loop(move || {
                with_app(move |a| {
                    // The controller is shared with every other app (a game, an emulator): only
                    // act on it while Luminance's window has the focus.
                    if a.window_focused() {
                        a.nav(n)
                    }
                })
            });
        },
        |name| {
            let _ = slint::invoke_from_event_loop(move || {
                with_app(move |a| {
                    if let Some(n) = &name
                        && a.gamepad.as_ref() != Some(n)
                    {
                        a.notify(format!("Controller connected: {n}"));
                    }
                    a.gamepad = name;
                })
            });
        },
    );

    // Android TV: the app draws subtitles (mpv can't draw on the video layer).
    #[cfg(target_os = "android")]
    let captions = slint::Timer::default();
    #[cfg(target_os = "android")]
    captions.start(slint::TimerMode::Repeated, Duration::from_millis(100), || with_app(|a| a.caption_tick()));

    let ticker = slint::Timer::default();
    ticker.start(slint::TimerMode::Repeated, Duration::from_millis(250), || {
        with_app(|a| {
            a.tick();
            remember_window_size(a);
        })
    });

    // Start once the event loop runs, so the first frame isn't held up.
    slint::Timer::single_shot(Duration::ZERO, move || {
        with_app(move |a| {
            a.apply_player_settings();
            if let Ok(mut p) = crate::screens::home::HOME_PREFS.lock() {
                *p = Some(a.settings.home.clone());
            }
            a.start();
            if remote_on {
                a.start_remote();
            }
        })
    });

    // Snapshots need frames: keep redrawing while they're on.
    let redraw = slint::Timer::default();
    if std::env::var_os("LUMINANCE_SNAPSHOT").is_some() {
        let w = ui.as_weak();
        redraw.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
            if let Some(ui) = w.upgrade() {
                ui.window().request_redraw();
            }
        });
    }

    // Debug aid: LUMINANCE_SCRIPT="wait:2 down down select wait:5 back" plays navigation actions;
    // `text:some_words` types into the active text field (underscores become spaces), and
    // `submit:some_words` also finishes it.
    if let Ok(script) = std::env::var("LUMINANCE_SCRIPT") {
        run_script(&script);
    }

    ui.run()?;

    with_app(|a| {
        a.save_settings();
        if a.playback.is_some() {
            // Leaves the server with a correct resume point.
            a.stop_playback();
        }
        // Put the display back now: the runtime is about to stop.
        if let Some(s) = a.refresh_switched.take() {
            let _ = display::restore(&s);
        }
    });
    // Give the stop report a moment to reach the server.
    runtime.shutdown_timeout(Duration::from_millis(800));
    Ok(())
}

/// Schedules each action of a debug script; `wait:N` pauses N seconds (fractions allowed).
fn run_script(script: &str) {
    let mut at = Duration::from_secs(1);
    for word in script.split_whitespace() {
        if let Some(secs) = word.strip_prefix("wait:").and_then(|s| s.parse::<f64>().ok()) {
            at += Duration::from_secs_f64(secs);
            continue;
        }
        // `text:` types into the field; `submit:` types and finishes, as the phone's Send does.
        if let Some((text, submit)) = word.strip_prefix("text:").map(|t| (t, false)).or(word.strip_prefix("submit:").map(|t| (t, true))) {
            at += Duration::from_millis(400);
            let text = text.replace('_', " ");
            slint::Timer::single_shot(at, move || with_app(move |a| a.remote_text(&text, submit)));
            continue;
        }
        let Some(n) = Nav::parse(word) else {
            eprintln!("script: unknown action {word}");
            continue;
        };
        at += Duration::from_millis(400);
        let word = word.to_string();
        slint::Timer::single_shot(at, move || {
            eprintln!("script: {word:?}");
            with_app(move |a| a.nav(n));
        });
    }
}

fn remember_window_size(a: &mut App) {
    let Some(ui) = a.ui() else { return };
    let w = ui.window();
    if !w.is_fullscreen() && !w.is_maximized() {
        let size = w.size().to_logical(w.scale_factor());
        a.settings.window_width = size.width;
        a.settings.window_height = size.height;
    }
    ui.set_is_fullscreen(w.is_fullscreen());
}

fn wire_callbacks(ui: &MainWindow) {
    ui.on_nav(|s| {
        if let Some(n) = Nav::parse(&s) {
            with_app(move |a| a.nav(n));
        }
    });
    ui.on_typed(|t| match crate::osk::typed_key(&t) {
        Some(k) => {
            with_app(move |a| a.osk_typed(k));
            true
        }
        None => false,
    });
    ui.on_player_wheel(|px| with_app(move |a| a.player_wheel(px)));
    ui.on_key_activity(|| with_app(|a| a.last_activity = std::time::Instant::now()));
    ui.on_activity(|| {
        with_app(|a| {
            if a.screensaver_dismiss() {
                return;
            }
            a.last_activity = std::time::Instant::now();
            if a.screen == Screen::Player {
                a.player_activity();
            }
        })
    });

    let t = ui.global::<Tabs>();
    t.on_hovered(|i| {
        with_app(move |a| {
            // Remember where focus was, to put it back when the pointer leaves the tabs.
            if a.tab_hover_restore.is_none() {
                let content = match a.screen {
                    Screen::Home => a.home.focus_row,
                    Screen::Grid => a.grid.focus,
                    Screen::Settings => a.settings_ui.focus,
                    _ => -1,
                };
                a.tab_hover_restore = Some((content, a.tab_focus));
            }
            a.tab_focus = i as usize;
            match a.screen {
                Screen::Home => a.home.focus_row = -1,
                Screen::Grid if !a.grid.search => a.grid.focus = -1,
                Screen::Settings => a.settings_ui.focus = -1,
                _ => {}
            }
            a.sync_tabs();
            refresh_focus(a);
        })
    });
    t.on_unhovered(|_| {
        with_app(|a| {
            let Some((content, tab)) = a.tab_hover_restore.take() else { return };
            a.tab_focus = tab;
            match a.screen {
                Screen::Home => a.home.focus_row = content,
                Screen::Grid if !a.grid.search => a.grid.focus = content,
                Screen::Settings => a.settings_ui.focus = content,
                _ => {}
            }
            a.sync_tabs();
            refresh_focus(a);
        })
    });
    t.on_clicked(|i| {
        with_app(move |a| {
            a.tab_hover_restore = None;
            a.open_tab(i as usize)
        })
    });

    let h = ui.global::<HomeState>();
    h.on_card_hovered(|r, c| with_app(move |a| a.home_card_hovered(r as usize, c as usize)));
    h.on_card_clicked(|r, c| with_app(move |a| a.home_card_clicked(r as usize, c as usize)));
    h.on_card_play(|r, c| with_app(move |a| a.home_card_play(r as usize, c as usize)));
    h.on_wheel(|d| with_app(move |a| a.home_wheel(d)));

    let g = ui.global::<GridState>();
    g.on_card_hovered(|i| with_app(move |a| a.grid_card_hovered(i as usize)));
    g.on_card_clicked(|i| with_app(move |a| a.grid_card_clicked(i as usize)));
    g.on_card_play(|i| with_app(move |a| a.grid_card_play(i as usize)));
    g.on_tool_hovered(|i| with_app(move |a| a.grid_tool_hovered(i)));
    g.on_tool_clicked(|i| with_app(move |a| a.grid_tool_clicked(i)));
    g.on_panel_hovered(|i| with_app(move |a| a.filter_panel_hovered(i)));
    g.on_panel_clicked(|i| with_app(move |a| a.filter_panel_activate(i)));
    g.on_panel_dismissed(|| with_app(|a| a.close_filter_panel()));
    g.on_scrolled(|first, last| with_app(move |a| a.grid_scrolled(first, last)));
    g.on_letter_clicked(|l| {
        let l = l.to_string();
        with_app(move |a| a.grid_letter(l))
    });
    g.on_search_edited(|t| {
        let t = t.to_string();
        with_app(move |a| {
            a.search_text(t);
            a.osk_refresh();
        })
    });
    g.on_search_accepted(|| {
        with_app(|a| {
            a.osk_close();
            // Enter in the search box: search now, then focus the results.
            a.grid.search_edited_at = Some(std::time::Instant::now() - Duration::from_secs(1));
            a.search_tick();
            if !a.grid.items.is_empty() {
                a.grid_nav(Nav::Down);
            }
        })
    });

    let it = ui.global::<ItemState>();
    it.on_button_hovered(|i| with_app(move |a| a.item_hovered(0, i)));
    it.on_button_clicked(|i| with_app(move |a| a.item_clicked(0, i)));
    it.on_season_hovered(|i| with_app(move |a| a.item_hovered(1, i)));
    it.on_season_clicked(|i| with_app(move |a| a.item_clicked(1, i)));
    it.on_episode_hovered(|i| with_app(move |a| a.item_hovered(2, i)));
    it.on_episode_clicked(|i| with_app(move |a| a.item_clicked(2, i)));
    it.on_episode_play(|i| with_app(move |a| a.item_play_episode(i as usize)));
    it.on_section_play(|s, i| with_app(move |a| a.item_section_play(s as usize, i as usize)));
    it.on_info_close(|| with_app(|a| a.close_item_info()));
    it.on_back_clicked(|| with_app(|a| a.back()));
    it.on_section_hovered(|s, i| with_app(move |a| a.item_hovered(3 + s, i)));
    it.on_section_clicked(|s, i| with_app(move |a| a.item_clicked(3 + s, i)));

    let p = ui.global::<PlayerState>();
    p.on_control_hovered(|i| with_app(move |a| a.player_control_hovered(i)));
    p.on_control_clicked(|i| with_app(move |a| a.player_control_clicked(i)));
    p.on_panel_hovered(|i| with_app(move |a| a.player_panel_hovered(i)));
    p.on_panel_clicked(|i| with_app(move |a| a.player_panel_clicked(i)));
    p.on_seek_to(|t| with_app(move |a| a.player_seek_to(t)));
    p.on_exit_clicked(|| with_app(|a| a.stop_playback()));
    p.on_preview_at(|f| with_app(move |a| a.preview_at(f)));
    p.on_prompt_clicked(|i| with_app(move |a| a.prompt_clicked(i)));
    p.on_volume_to(|v| with_app(move |a| a.set_volume(f64::from(v))));
    p.on_skip_clicked(|| with_app(|a| a.player_skip_clicked()));

    let l = ui.global::<LoginState>();
    l.on_hovered(|i| with_app(move |a| a.login_hovered(i)));
    l.on_activated(|i| with_app(move |a| a.login_activate(i)));
    l.on_field_accepted(|i| with_app(move |a| a.login_field_accepted(i)));
    l.on_text_edited(|| with_app(|a| a.osk_refresh()));

    let o = ui.global::<OskState>();
    o.on_key_hovered(|r, c| with_app(move |a| a.osk_hovered(r as usize, c as usize)));
    o.on_key_clicked(|r, c| with_app(move |a| a.osk_clicked(r as usize, c as usize)));

    let pk = ui.global::<PickerState>();
    pk.on_hovered(|i| with_app(move |a| a.picker_hovered(i)));
    pk.on_clicked(|i| with_app(move |a| a.picker_clicked(i)));
    pk.on_dismissed(|| with_app(|a| a.close_picker()));

    let s = ui.global::<SettingsState>();
    s.on_hovered(|i| with_app(move |a| a.settings_hovered(i)));
    s.on_unhovered(|i| with_app(move |a| a.settings_unhovered(i)));
    s.on_activated(|i| with_app(move |a| a.settings_activate(i)));
    s.on_back_clicked(|| with_app(|a| a.settings_back_clicked()));
    s.on_speaker_clicked(|i| with_app(move |a| a.speaker_clicked(i)));
    s.on_picker_hovered(|i| with_app(move |a| a.settings_picker_hovered(i)));
    s.on_picker_clicked(|i| with_app(move |a| a.settings_picker_choose(i)));
    s.on_picker_dismissed(|| with_app(|a| a.settings_picker_dismissed()));
}

/// Re-applies focus after a tab-bar hover moved it.
fn refresh_focus(a: &mut App) {
    let Some(ui) = a.ui() else { return };
    match a.screen {
        Screen::Home => ui.global::<HomeState>().set_focus_row(a.home.focus_row),
        Screen::Grid => ui.global::<GridState>().set_focus_index(a.grid.focus),
        Screen::Settings => a.refresh_settings(),
        _ => {}
    }
}
