<p align="center"><img src="docs/branding/luminance-logo.svg" width="420" alt="Luminance"></p>

# Luminance

A fast Jellyfin player for a PC plugged into a TV, with a companion Android remote.
Part of a media suite with Resonance (music) and ROMora (retro games).

- **Desktop** (`desktop/`, Rust): Slint UI drawn on the GPU over mpv video. Works with mouse,
  keyboard, any gamepad, or the phone remote. Linux first.
- **Remote** (`remote/`, Flutter): Android app (Luminance Remote) that finds the desktop on the
  LAN, pairs with a PIN, and works as a D-pad, now-playing screen and browser. Updates itself
  from this repo's GitHub releases.
- **Protocol** (`protocol/`): the desktop↔remote WebSocket protocol, as a spec, JSON Schema and
  examples that both sides test against.

## Features

**Sound**
- **Sound presets** that switch instantly while playing: Normalize, Night (loud scenes quieter,
  quiet voices louder), Dialog boost and Custom (your own compressor values). Remembered per
  show; every preset ends in a limiter so nothing clips.
- **App volume** (not the system's): mouse wheel over the video, the volume bar, or the phone.
  Remembered per show.
- **Output device, speaker layout** (stereo, 5.1, 7.1) and **passthrough** of Dolby Digital,
  Dolby Digital Plus, TrueHD, DTS and DTS-HD to a receiver or soundbar.
- **Speaker test**: a burst of noise from each speaker in turn, with a room diagram.

**Picture**
- Hardware decoding, picture quality (fast / balanced / high), smooth motion, and
  **refresh-rate matching** on KDE Plasma (23.976 Hz for film, back afterwards).

**Languages and subtitles**
- Preferred audio and subtitle languages; subtitles Smart (on when the audio isn't your
  language, else only for foreign parts), Always, Foreign parts only or Off.
- Subtitle size, font, colour, background and position, with a live preview.
- **Find subtitles** online and download them through the server, from the player.

**Playing**
- Redesigned controls: seek bar with **preview frames** (trickplay) and time preview, back
  button, volume bar, tooltips; the More panel has speed, audio and subtitle timing,
  aspect ratio, zoom, chapters, versions and streaming quality.
- Skip intro / recap / credits (or skip intros automatically); **Up next** with a countdown at
  the credits; **Are you still watching?** after a few episodes in a row.
- Direct play of nearly everything (mpv); optional streaming-quality cap (server converts).
- **Play on another device** (hand over to a phone, TV or browser) and **SyncPlay** (watch
  together with other Jellyfin apps).
- Casting from other Jellyfin apps to Luminance; MPRIS media keys.

**Browsing**
- Home with Continue Watching, Next Up, Upcoming episodes, Favourites and Latest per library,
  in your order; libraries can be hidden.
- Library grids with **sort and filter** (watched state, favourites, genres, years, parental
  rating, tags, features, video quality, series status, first letter), remembered per library.
- Film and show pages with **cast & crew** (each opens a page of their work), **extras and
  trailers** (online trailers through yt-dlp), **more like this**, and optional theme music.
- Favourites, Playlists (add to playlist, Play all), Collections and **Live TV** (channels,
  guide, recordings) tabs; search by films, shows, episodes or people.

**Everything else**
- Mouse, keyboard, any gamepad, or the phone remote; on-screen keyboard.
- Quick Connect sign-in and LAN discovery; **several saved accounts** to switch between;
  approve another device's Quick Connect code.
- Start in a window or full screen; 12/24-hour clock.
- Opens to cached data at once, then refreshes from the server.

## Build and run (desktop)

Needs Rust (1.96+), `libmpv-dev` and a GPU with OpenGL 3.3.

```sh
cd desktop
cargo run -p app --release
```

Controls: arrows / D-pad move, Enter / A select, Esc / Backspace / B back, Space / X play-pause,
M / Y / Start opens the Sound panel in the player and Sort & filter in a library, F11 full screen, `/` search,
LB / RB switch tabs, LT / RT seek.

Settings live in `~/.config/luminance/` (`settings.toml`, `session.json`, `remote-pairings.json`);
caches in `~/.cache/luminance/`.

## Build (remote)

```sh
cd remote
flutter build apk --release
```

Release builds are signed with the key named in `remote/android/key.properties` (not in git;
the keystore lives in `~/Android/keys/`). Every update must be signed with that same key, so
back it up. Without the file, builds fall back to the debug key.

### Releasing a remote update

```sh
python3 -I tools/release_remote.py 1.0.1 "What changed"
```

This sets the version, builds the signed APK, commits and pushes the bump, and publishes a
GitHub release tagged `remote-v1.0.1` with the APK. Installed remotes check the releases on
start (at most twice a day, or from Settings → Check for updates), offer the update, download
it and open Android's installer. Phones can only download releases from a public repo.

## Development

```sh
cd desktop
cargo test            # all crates
cargo clippy --all-targets
```

A fake Jellyfin server for working without one (any username signs in; it plays the video you
give it for every item):

```sh
python3 -I tools/mock_jellyfin.py --video ~/Videos/some.mkv --port 8097 [--many 200]
```

Debug switches for the desktop app:

| Variable | Effect |
|---|---|
| `LUMINANCE_DEBUG=1` | Timing log (startup, home loaded) |
| `LUMINANCE_SCRIPT="wait:2 down select text:words"` | Plays navigation actions |
| `LUMINANCE_SNAPSHOT=<dir>` / `LUMINANCE_SNAPSHOT_EVERY=<s>` | Saves window frames as PPM |
| `LUMINANCE_MPV_LOG=<file>` | Verbose mpv log |
| `LUMINANCE_SILENT=1` | Send audio nowhere (tests that play video) |
| `LUMINANCE_DEV_LOGIN=1` | Sign in from `~/.config/luminance/dev-server.toml` (`url`, `username`, `password` or `api_key`) |

The remote server's protocol can be exercised without the desktop app:
`cargo run -p remote-server --example mock_desktop`.

See `docs/PLAN.md` for the roadmap.
