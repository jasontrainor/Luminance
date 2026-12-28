# luminance: Jellyfin front-end plan

A Jellyfin client for a PC plugged into a TV, controlled by mouse/keyboard, a gamepad, or a
companion Android remote. Built to add what the official apps lack, starting with audio
normalization/compression and a nicer UI.

## Decisions so far (2026-12-19)

| Topic | Decision |
|---|---|
| Desktop language | Rust |
| Desktop UI | Slint (fallback: egui if video layering fails) |
| Playback | libmpv via its OpenGL render API |
| Remote | Flutter (Android) |
| Platforms | Linux first (Ubuntu 26.04, Wayland + X11); Windows/macOS later |
| Usage | Everyday PC plugged into a TV, so it must work in a window and full-screen |
| Remote scope | Controls the desktop only for now; playing media on the phone is a later feature |

## Architecture

```
┌──────────────────────────┐   LAN: WebSocket + mDNS    ┌────────────────────┐
│ Desktop (Rust)           │ ◄────────────────────────► │ Android remote     │
│  Slint UI + libmpv video │                            │ (Flutter)          │
│  audio filter presets    │   Jellyfin Sessions API    │                    │
│  mouse / kb / gamepad    │ ◄──────┐       ┌─────────► │                    │
└──────────────────────────┘        ▼       ▼           └────────────────────┘
                               ┌─────────────────┐
                               │ Jellyfin server │
                               └─────────────────┘
```

### Desktop crates

| Crate | Job | Key deps |
|---|---|---|
| `jellyfin-client` | Thin REST client: auth, libraries, items, images, playback reporting, sessions | `reqwest`, `serde`, `tokio` |
| `player` | libmpv wrapper, audio filter presets, track selection | `libmpv2` |
| `remote-server` | WebSocket server, mDNS advertisement, PIN pairing | `axum`, `mdns-sd` |
| `app` | Slint UI, focus navigation, input (gamepad/kb/mouse), settings, window mode | `slint`, `gilrs`, `toml` |

### Shared contract

The two apps can't share code, so `protocol/` holds a JSON Schema plus example messages. Rust
(`serde`) and Dart types mirror it, and both test suites run the shared example messages so the
two sides can't drift apart unnoticed.

## Features

### Audio (the headline feature)

mpv's `af` (audio filter) property can change during playback, so presets switch instantly,
including from the remote.

| Preset | Filter chain (ffmpeg lavfi) |
|---|---|
| Off | none |
| Normalize | `dynaudnorm=f=250:g=15` |
| Night mode | `acompressor=threshold=-24dB:ratio=6:attack=5:release=200:makeup=10dB`, then `alimiter` |
| Dialog boost | surround-to-stereo downmix with the center channel +4–6 dB, light compression, limiter |
| Custom | sliders: threshold, ratio, attack, release, makeup gain |

- Every chain ends in a limiter, so nothing clips.
- Music: use Jellyfin's computed loudness (`NormalizationGain`, LUFS) for track/album normalization.
- Presets are remembered per item, per series and per library, with a global default.
- Optional live level meter in the player overlay.

### Window and display mode

- Setting **Start in**: `Windowed` or `Fullscreen` (plus `Same as last time` if wanted).
- Toggling at runtime (F11, controller Select/Back+Start, remote button) changes only the
  current session. The next launch still uses the **Start in** setting.
- Setting **Fullscreen display**: which monitor full-screen uses (the TV), because the PC has
  more than one screen.
- The windowed size and position are remembered.
- The UI scales for distance: a "TV scale" that adapts to the window size, so it stays readable
  from the couch.

### Speed (the user's main complaint about the official apps)

Slowness counts as a bug. Targets, measured on the TV PC:
- Cold start to a usable home screen: < 1 s with cached data; the cached home screen draws
  immediately and refreshes in the background.
- Focus moves and navigation: next frame (< 16 ms). Input is never blocked by network or image
  loading.
- Opening an item page: < 100 ms from cache, with the details filled in as they arrive.
- Play starts: < 1 s to first frame on direct play.

How:
- Native UI (Slint, GPU-drawn): no web view or JavaScript bundle.
- Disk cache for API responses (show stale data, then revalidate) and images.
- Request images at the size they're displayed (`fillWidth`/`fillHeight`/`quality`) from Jellyfin's
  image endpoint, decode them off the UI thread, and prefetch the rows next to the focused one.
- Request only the fields each screen needs (`Fields=`, `EnableImageTypes=`), with paged rows.
- Direct play by default; transcode only when mpv can't play the file.
- A small timing overlay in debug builds, so regressions are visible.

### UI: nicer than the official apps

Direction (to confirm with mockups before building screens):
- Artwork-first: large backdrops behind the focused item, blurred and dimmed. No flat grey grids.
- One clear focus state (scale + glow) that is equally readable with a mouse, gamepad or remote.
- Home: Continue Watching, Next Up, Recently Added rows, plus library rows.
- Item page: backdrop, logo art, one-line metadata, big Play/Resume, then episodes/seasons.
- Player overlay: minimal. A bottom bar with trickplay thumbnails while seeking; audio, subtitle
  and compressor controls one press away.
- Smooth, short animations (≤150 ms) that never block input.

### Input

- One focus-navigation system shared by all inputs.
- Gamepad: D-pad/stick move, A select, B back, LB/RB tabs, LT/RT seek, Start opens the player menu.
- Keyboard: arrows, Enter, Esc/Backspace, Space, F11, plus media keys (MPRIS on Linux).
- The remote sends the same navigation commands, plus richer ones (seek-to, set preset, pick
  track, play item).

### Android remote (v1)

- Finds desktops on the LAN via mDNS; the first connection is confirmed with a PIN shown on the TV.
- D-pad / swipe touchpad, back, home, play/pause, volume, text entry for search.
- Now Playing: artwork, seek bar, audio/subtitle tracks, compressor preset.
- Browse libraries on the phone and send an item to the TV: Luminance-style home, library grids
  with sort, filter and an A–Z scroller (as in Resonance), film/show/episode pages.
- Later: play media on the phone itself.

### Jellyfin integration

- Reports playback progress so resume and "played" status sync.
- Registers as a controllable session, so the official apps and the web UI can cast to it too.

## Phases

| # | Goal | Deliverables |
|---|---|---|
| 0 | Skeleton + de-risk | Cargo workspace, Flutter app, `protocol/`; **test app: mpv video under a Slint overlay on Wayland, with live `af` switching** |
| 1 | Minimum playable | Login, library grid, item page, playback, resume, progress reporting, window mode settings |
| 2 | Audio | Presets, custom sliders, per-item/series/library memory, music normalization |
| 3 | 10-foot UI + input | Final visual design, focus navigation, gamepad, on-screen keyboard, MPRIS |
| 4 | Remote v1 | Discovery, pairing, D-pad, Now Playing, compressor switch, browse and cast |
| 5 | Jellyfin sessions | Cast target for the official apps, server remote commands |
| 6 | Extras | Skip intro/credits, trickplay, music mode, multiple users, phone playback |

## Status (2026-12-20, after the first overnight session)

**Done**
- Phase 0: workspace, mpv under Slint verified on the TV PC (NVDEC, 0 dropped frames), presets
  switch live, loudness measured (see git history for the numbers).
- Phase 1: `jellyfin-client` (password, Quick Connect and API-key sign-in; browse calls with a
  per-user disk cache; playback info; progress reporting; media segments; image cache).
  Desktop screens: Login (LAN discovery + Quick Connect), Home (hero + rows), library grid,
  search, item page (series with seasons/episodes), player, settings.
- Phase 2: presets in the player's Sound panel, remembered per show; default preset setting;
  Custom preset with adjustable threshold/ratio/attack/release/makeup. (Music loudness
  normalization belongs to the music app.)
- Phase 3 (first pass): one focus system for keyboard, mouse, gamepad (gilrs) and remote;
  on-screen keyboard for search and sign-in; MPRIS (media keys, KDE media controls, KDE Connect).
- Phase 4: `remote-server` crate (protocol v1, PIN pairing, mDNS, image proxy), wired into the
  app; Flutter remote app (`remote/`, 55 tests, installed on the S24, interop-tested against
  the mock desktop). mDNS announces IPv4 only.
- Phase 5: Jellyfin session socket, so Jellyfin apps can cast to the desktop and control it.
- Extras: skip intro/credits buttons, next-episode autoplay, start-mode setting.
- 2026-12-20 (after first use): mouse clicks fixed (lists update in place instead of rebuilding
  under the pointer); real scrolling (wheel/touchpad/drag) for grid, settings, panels, home rows
  and episode strips, with ‹ › buttons; keys reveal focus, hover never scrolls; library Sort &
  filter panel, saved per library.

- 2026-12-20: named **Luminance** (repo github.com/jasontrainor/Luminance); orange/yellow brand,
  logo in the app and as icons; per-show volume, wheel volume; redesigned player controls;
  remote self-update from GitHub releases (signed with a release key).

- 2026-12-20 (second round): Settings in sections; audio output, speakers, passthrough and a
  speaker test; video settings and KDE refresh-rate matching; languages and subtitle
  look; playback options (skip lengths, intros, Up next, still watching, quality, versions);
  player More panel (speed, timing, aspect, zoom, chapters); trickplay previews; subtitle
  download; saved accounts and Quick Connect approval; Home layout; cast/people pages,
  extras, trailers, similar, theme music; Favourites/Playlists/Collections/Live TV tabs;
  search by kind; play on another device; SyncPlay. Interface language is English only
  (translations would be needed for others).

- 2026-12-20 (third round): loudness learning per show (EBU R128 meters around the sound
  chain; the next episode starts levelled to -20 LUFS, at most 10 dB either way); a live
  loudness meter with range before/after in the Sound panel; Compare presets on this scene;
  lip sync per audio output (PipeWire default sink when on System default); time saved by
  skipping, with a season-end notice; Home suggestions (Because you watched, Picked for you
  from a genre taste profile) and mood rows; typing on the phone into any TV text field
  (protocol: `text.submit`, `state.text_field`); startup report; desktop self-update from
  `desktop-v*` releases (tools/release_desktop.py).

- 2026-12-21: playback info panel (TV corner, `i` / More) and on the phone (`playback_info`);
  Studios / Networks pages and studio rows on item pages, with logos from the server or
  Jellyfin's studio artwork list; Settings → Account: rename, password, profile picture (from
  the PC or the phone, `set_profile_image`); optional screensaver; physical keyboard typing into
  the on-screen keyboard; grids opened from grids come back with Back.

- 2026-12-26: Custom sound became a full chain (player `custom.rs`: one control table shared
  by the TV panel, the phone and settings.toml): centre lift, leveller, compressor with knee,
  blend and detection, 10-band EQ, width, crossfeed, keep loudness, limiter ceiling. Slider
  moves go to the running filters with `af-command` (no rebuild). Phone: Sound screen
  (`sound` / `set_sound` / `sound_result`, `custom` preset name) with curve, meters, EQ.

- 2026-12-26 (later): Custom grew to ~70 controls in 12 stages (noise reduction, voice
  extraction for stereo, speech leveller, de-esser, multiband via acrossover + 3 acompressors
  because mcompand runs away after dynaudnorm, dynamic EQ, tone, sub/virtual bass, bs2b,
  upmix, per-speaker level/delay, dialogue level target, soft/psy clipping). Sound profiles,
  per show and per output (PipeWire sink + active port, checked every 5 s while playing);
  A/B bypass. Not done: rnnoise speech denoise and binaural headphones (need model/HRTF files).

**Verified**
- Against the real server (12.4.0): discovery and Quick Connect code shown.
- Against `tools/mock_jellyfin.py`: every screen by scripted runs and GPU snapshots; playback
  start/progress/stop reports; resume; skip intro; Sound panel; search. Cold start shows
  cached Home in ~30 ms; first frame ~0.5 s.
- Remote: pairing PIN overlay on the TV with a scripted client; Flutter app against the mock
  desktop over the real protocol.
- MPRIS over D-Bus (metadata, PlayPause); casting via the mock's session socket.
- Real mouse and keyboard input on a virtual X display (Xvfb + XTest) against the mock with 200
  extra movies: tab/card/button clicks, wheel scrolling and paging to the end, filter panel by
  mouse and keys, saved filters after restart, home row ‹ › paging, episode strip wheel.
  (Under XTest each wheel notch arrives as two events; check one notch = one row on real hardware.)

**Not yet verified (needs the owner)**
- Signing in to the real server and browsing the real library (no credentials were available).
  `ApiKey=` query auth on stream URLs is untested against the real server.
- Gamepad in practice, F11/full-screen on the TV, hearing the presets.
- The phone remote against the real desktop app on the phone itself (pairing, D-pad).

**Next**
- Split-per-ABI APK (~18 MB instead of 53 MB).
- Queue handling for "Play next"/"Play last" casts; audio/subtitle index mapping for casts.

## Machine prerequisites

- `libmpv-dev` (installed; libmpv 2.5)
- Flutter SDK (not installed yet) + Android SDK (`~/Android/Sdk`: platforms 34–36, build-tools to 36.1, NDK)
- Test phone: Galaxy S24 Ultra over wireless adb; install only with `s24 install <apk>`.
