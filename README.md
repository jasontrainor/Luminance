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
  quiet voices louder), Dialog boost and Custom. Remembered per show; every preset ends in a
  limiter so nothing clips.
- **Custom sound**, your own chain, set on the TV or in detail on the phone:
  - noise reduction; centre (dialog) lift, with voice extraction so it works on stereo too; a
    speech leveller; a de-esser
  - a leveller; a compressor (threshold, ratio, knee, attack, release, makeup, blend, RMS or
    peak); a 3-band multiband compressor; a dynamic EQ band that tames booms
  - bass and treble shelves, low and high cut, a 10-band equalizer; sub boost and virtual bass
  - stereo width, crossfeed (adjustable or bs2b), upmix to 5.1; level and delay per speaker
  - keep loudness or hold dialogue at a set level; limiter, soft clip or psychoacoustic
    clipper, and the ceiling
- **Sound profiles**: save several Custom sounds ("Headphones", "Late night"), remembered per
  show, and switched automatically by the output in use (headphones plugged in, soundbar on).
  **Hold to hear the original** on the phone to compare.
- The phone draws the compressor's curve with the sound's level on it, shows before/after
  meters, and offers starting points (Night, Gentle, Clear voices, Headphones, Flat). Slider
  moves are heard at once, without a gap in the sound.
- **App volume** (not the system's): mouse wheel over the video, the volume bar, or the phone.
  Remembered per show.
- **Output device, speaker layout** (stereo, 5.1, 7.1) and **passthrough** of Dolby Digital,
  Dolby Digital Plus, TrueHD, DTS and DTS-HD to a receiver or soundbar. Settings › Audio shows
  what the connected TV or receiver says it can play, and marks each format supported or not.
- **Speaker test**: a burst of noise from each speaker in turn, with a room diagram.
- **Loudness learning per show**: how loud each show is gets measured while it plays, and its
  next episode starts at an even level.
- **Live loudness meter** in the Sound panel: the original sound and what you hear, and the
  range from quiet to loud before and after the preset.
- **Compare presets on this scene**: the same few seconds with each preset in turn, to pick
  the clearest voices.
- **Lip sync per output**: the audio delay is kept for each device (TV speakers, soundbar,
  receiver) and set again whenever it's in use.

**Picture**
- Hardware decoding, picture quality (fast / balanced / high), smooth motion, and
  **refresh-rate matching** on KDE Plasma (23.976 Hz for film, back afterwards).
- **Ambient light with HyperHDR** (Settings › Video › Ambient light, off by default): the
  playing picture goes to HyperHDR's Flatbuffers server, so LEDs behind the TV follow the
  film. Only the video, never the menus or subtitles; the lights go back to HyperHDR's other
  sources when playback stops. Address, priority and update rate are settings, with a test. On
  Android TV, where the picture can't be read, Jellyfin sends a tiny copy of the film
  alongside it (160 wide, transcoded on the server) and that drives the lights, kept in step
  with playback.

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
  the credits; **Are you still watching?** after a few episodes in a row. At the end of a
  season, how much time skipping saved.
- Direct play of nearly everything (mpv); optional streaming-quality cap (server converts).
- **Playback info** (`i`, or More → Playback info): how it's delivered (direct play, direct
  stream or transcode, and why), the file, source and decoded video, decoder, colour and HDR,
  audio codec, channels, passthrough and output, subtitles, refresh rate, dropped and late
  frames, A/V sync. Also on the phone's Now Playing screen, so the picture stays clear.
- **Play on another device** (hand over to a phone, TV or browser) and **SyncPlay** (watch
  together with other Jellyfin apps).
- Casting from other Jellyfin apps to Luminance; MPRIS media keys.

**Browsing**
- Home with Continue Watching, Next Up, Upcoming episodes, Favourites and Latest per library,
  in your order; libraries can be hidden.
- **Suggestions**: Because you watched … (like your latest film or show) and Picked for you
  (from everything you've watched, recent plays counting more); **mood rows**: Short on time,
  Highly rated and not yet seen, Shows you haven't started, Watch again.
- Library grids with **sort and filter** (watched state, favourites, genres, years, parental
  rating, tags, features, video quality, series status, first letter), remembered per library.
- Film and show pages with **cast & crew** (each opens a page of their work), **extras and
  trailers** (online trailers through yt-dlp), **more like this**, the **studio or network**,
  and optional theme music.
- **Studios** (film libraries) and **Networks** (show libraries) pages of logo cards, each
  opening what came from there. Logos come from the server, else from Jellyfin's public
  studio artwork collection.
- **Episodes by theme** (Themes, in a show library): every Christmas, Halloween,
  Thanksgiving, New Year, Valentine's, Easter, wedding or birthday episode of every show in one
  grid, matched on titles, stories and when they first aired; or **search episode stories** for
  any word ("road trip", "dressed up").
- Favourites, Playlists (add to playlist, Play all), Collections and **Live TV** (channels,
  guide, recordings) tabs; search by films, shows, episodes or people.

**Everything else**
- Mouse, keyboard, any gamepad, or the phone remote; on-screen keyboard, or **type on the
  phone**: its keyboard opens by itself when a text field opens on the TV.
- **The TV's settings on the phone**: every Settings page (TV settings in the phone's menu), and
  while something plays, **Player settings** (speed, audio and subtitle timing, aspect, zoom,
  chapters, version, quality), and the **Custom sound** editor.
- **The library on the phone**, laid out like the TV: a hero to carry on with, libraries
  sorted and filtered (name, date added, year, rating… unwatched, in progress, favourites)
  with an **A–Z scroller** down the edge, and pages for films, shows and episodes (seasons,
  episodes, cast, links, Resume / From start, Watched, Favourite) that play on the TV.
- The phone's Now Playing screen shows **about this episode**: the story, cast photos, crew,
  and links to IMDb and other sites (opened in the IMDb app or the browser).
- Quick Connect sign-in and LAN discovery; **several saved accounts** to switch between;
  approve another device's Quick Connect code.
- **Your account**: change your name, password and profile picture (from this computer's
  Pictures, Downloads or Desktop, or sent from the phone). Server management stays in
  Jellyfin's dashboard.
- Optional **screensaver** (off by default): the library's backdrops with the time.
- A keyboard types straight into the on-screen keyboard.
- Start in a window or full screen; 12/24-hour clock.
- Opens to cached data at once, then refreshes from the server. A **startup report**
  (Settings → About) shows how long each step took, against the usual.
- **Updates itself** from GitHub releases (Settings → About).

## Build and run (desktop)

Needs Rust (1.96+), `libmpv-dev` and a GPU with OpenGL 3.3.

```sh
cd desktop
cargo run -p app --release
```

Controls: arrows / D-pad move, Enter / A select, Esc / Backspace / B back, Space / X play-pause,
M / Y / Start opens the Sound panel in the player and Sort & filter in a library, F11 full screen, `/` search,
LB / RB switch tabs, LT / RT seek, `i` playback info.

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
it and hand it to Android's package installer (Android asks to confirm; on Android 12+ later
updates go through without asking once the app has updated itself). Phones can only
download releases from a public repo.

### Releasing an Android TV update

After a desktop release (the TV app shares its version): `python3 -I tools/release_tv.py
"What changed"` builds `androidtv/app`, signs it with the release key and publishes
`androidtv-vX.Y.Z` with the APK and its `.sha256`. The TV looks once a day and offers it in
Settings → About; the checked APK goes to Android's package installer, which asks to confirm,
replaces the app and closes it.

### Releasing a desktop update

```sh
python3 -I tools/release_desktop.py 0.2.0 "What changed"
```

This sets the version, builds, packs the program with its launcher entry and icon as
`luminance-0.2.0-linux-x86_64.tar.gz` (plus a `.sha256`), commits and pushes the bump, and
publishes a GitHub release tagged `desktop-v0.2.0`. Installed copies look once a day and offer
it in Settings → About; copies built from source update with `git pull` and `tools/install.sh`.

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
