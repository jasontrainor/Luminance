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

- **Sound presets** that switch instantly while playing: Normalize, Night (loud scenes quieter,
  quiet voices louder) and Dialog boost (clearer voices; folds surround to stereo with the centre
  raised). Remembered per show. Every preset ends in a limiter so nothing clips.
- **Volume** of the app itself (not the system): mouse wheel or touchpad over the video, 5% a
  notch, up to 130%. Remembered per show (Settings → Remember volume per show).
- Home with Continue Watching, Next Up and Latest per library; library grids; search; series
  pages with seasons and episodes. Lists scroll with the wheel, touchpad or drag; rows and
  episode strips also have ‹ › buttons.
- **Sort and filter** each library: sort by name, rating, date added, date played, release date,
  runtime and more; filter by watched state, favourites, genres, years, parental rating, tags,
  features (subtitles, trailer, extras, theme song/video), video (4K, HD, SD, 3D, Blu-ray, DVD),
  series status and first letter. Remembered per library.
- Skip intro / recap / credits buttons from Jellyfin media segments.
- Next episode plays automatically.
- Direct play of nearly everything (mpv), hardware decoding, progress reported to the server.
- Quick Connect sign-in (approve from your phone), and server discovery on the LAN.
- Start in a window or full screen (Settings); F11 / double-click switches for now only.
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
