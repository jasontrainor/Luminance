# jf_fe: Jellyfin front-end plan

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
- Browse libraries on the phone and send an item to the TV.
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

## Status

**Phase 0 (in progress, 2026-12-19)**
- Done: Cargo workspace; `player` crate (audio presets as lavfi graphs; a libmpv wrapper with live
  `af` switching and channel-layout-aware Dialog boost); `app` test app (mpv rendering under the
  Slint overlay through the rendering notifier, preset buttons, Start-in setting saved to
  `~/.config/jf_fe/settings.toml`, windowed size remembered).
- **Verified on the TV PC (KDE Plasma Wayland, RTX 4080):** video plays under the overlay with
  NVDEC hardware decoding and 0 dropped frames; presets switch live mid-play (mpv rebuilds the
  lavfi graph, no errors). Fix found while testing: files must load only after the render context
  exists, otherwise mpv starts audio-only.
- Measured loudness on 5 min of a TV episode (EBU R128): Off I -15.2 LUFS / LRA 7.0 LU;
  Normalize -13.1 / 5.0; Night -15.0 / 3.1 (makeup tuned to 10 dB); Dialog boost -15.4 / 4.0.
- Not yet tried by a person: hearing the presets, F11/full-screen toggle, Start-in across restarts.
- Not started: Flutter remote skeleton (Flutter SDK not installed; Android SDK is in
  `~/Android/Sdk`), `protocol/` schema.

Debug switches for the test app: `JF_FE_DEBUG=1` (status every second), `JF_FE_DEMO=1` (cycles
presets every 4 s), `JF_FE_SNAPSHOT=<dir>` (saves window frames as PPM every 5 s),
`JF_FE_MPV_LOG=<file>` (verbose mpv log).

## Machine prerequisites

- `libmpv-dev` (installed; libmpv 2.5)
- Flutter SDK (not installed yet) + Android SDK (`~/Android/Sdk`: platforms 34–36, build-tools to 36.1, NDK)
- Test phone: Galaxy S24 Ultra over wireless adb; install only with `s24 install <apk>`.
