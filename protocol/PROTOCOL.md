# Desktop <-> remote protocol, version 1

The desktop app runs a small server on the LAN. The Android remote finds it with mDNS, pairs
once with a PIN shown on the TV, then controls the desktop over a WebSocket.

- **Discovery:** mDNS service type `_luminance._tcp.local.`, default port **47800**.
  TXT records: `name=<desktop display name>`, `id=<desktop instance id>`, `proto=1`.
  The remote also accepts a manually entered `host[:port]`.
- **WebSocket:** `ws://<host>:<port>/ws`. Text frames, one JSON object each, always with a
  `"type"` field (snake_case). Unknown fields are ignored; unknown `type`s get an
  `error` with code `unknown_type`.
- **Images:** `GET http://<host>:<port>/image/<item_id>?type=Primary&w=<px>&token=<pair token>`.
  The desktop fetches from Jellyfin (with its own credentials) and returns the bytes. The remote
  never sees Jellyfin credentials. `type` is a Jellyfin image type: `Primary`, `Backdrop`,
  `Thumb`, `Logo`.
- **Health:** `GET /health` returns `{"ok":true,"proto":1,"name":"..."}`.

`schema.json` is the source of truth; `examples/*.json` hold one valid message each (the file
name is the message type). Both the Rust (`remote-server`) and Dart (`remote/`) test suites parse
every example.

## Connection and pairing

```
remote                                     desktop
  hello {device_id, device_name, token?} ->
                                        <- welcome {paired: true, ...}          (token valid)
                                        <- welcome {paired: false, ...}         (no/invalid token)
  pair_request {}                       ->      desktop shows a 4-digit PIN on the TV
                                        <- pair_prompt {}
  pair_confirm {pin}                    ->
                                        <- paired {token}                       (PIN right)
                                        <- error {code: "bad_pin"}             (PIN wrong; 5 tries, then a new PIN)
                                        <- state {...}                          (after paired / welcome paired)
```

- `hello` must be the first message. Before pairing, only `hello`, `pair_request`,
  `pair_confirm` and `ping` are accepted; anything else gets `error {code: "not_paired"}`.
- The token is opaque (32+ random chars). The desktop stores paired devices
  (device_id, device_name, token) and keeps them across restarts.
- `ping {}` -> `pong {}` at any time. The remote pings every 15 s; either side drops the
  connection after 45 s of silence.

## Remote -> desktop (after pairing)

| type | fields | meaning |
|---|---|---|
| `nav` | `action`: `up` `down` `left` `right` `select` `back` `home` `menu` | Same as a D-pad/controller press |
| `text` | `text`, `submit?` (bool) | Replaces the text of the field in use (search, sign-in, names, codes); `submit` accepts it, like Enter |
| `playback` | `action`: `play_pause` `play` `pause` `stop` `seek_relative` `seek_absolute` `next` `previous`; `value` (seconds, for seeks) | Transport control |
| `set_volume` | `level` 0–100 | Player volume |
| `set_mute` | `muted` | |
| `set_audio_preset` | `preset`: `off` `normalize` `night` `dialog_boost` `custom` | Sound preset (`custom` is the user's own chain, see `sound`) |
| `set_audio_track` | `index` (Jellyfin stream index) | |
| `set_subtitle_track` | `index` or `null` (off) | |
| `browse` | `request_id`, `path`, `parent_id?`, `start?`, `limit?`, `search?`, `sort?`, `descending?`, `filter?`, `letters?` | See below; answered by `browse_result` |
| `details` | `request_id`, `item_id`, `played?`, `favorite?` | Cast, crew and links of an item; answered by `details_result`. With `played` or `favorite` the desktop marks the item that way first |
| `settings` | `request_id`, `page?` | A page of the desktop's settings; answered by `settings_result` |
| `settings_change` | `request_id`, `page`, `id`, `value?` | Changes a row; answered by the page as it is after |
| `playback_info` | `request_id` | Technical details of what's playing; answered by `playback_info_result` |
| `sound` | `request_id` | The Custom sound's controls and the loudness meters; answered by `sound_result` |
| `set_sound` | `request_id`, `values` (control id → number), `reset?`, `profile?`, `action?`, `name?`, `bypass?` | Changes the Custom sound (see below); answered by `sound_result` |
| `set_profile_image` | `request_id`, `data` (base64), `content_type` (`image/jpeg`, `image/png`, `image/webp`) | New profile picture for the Jellyfin account signed in on the desktop (1.5 MB at most); answered by `profile_image_result` |
| `play_item` | `item_id`, `resume` (bool) | Plays on the desktop |
| `get_state` | — | Desktop replies with `state` |

### browse

`path` values:
- `home`: returns `rows` (Continue Watching, Next Up, Latest per library), no `items`.
- `views`: the user's libraries as `items`.
- `items`: children of `parent_id` (a library, series, season, folder), paged by `start`/`limit`.
  With `search` and no `parent_id`, searches the whole library.

For a library's `items`:
- `sort`: `name` (default, A→Z), `added`, `year`, `release`, `rating`, `critic`, `played`,
  `plays`, `runtime`, `parental`, `episode-added` or `random`. Each has its usual order (names
  A→Z, dates and ratings newest/highest first); `descending: true` reverses it.
- `filter`: `unwatched`, `watched`, `resumable` (partly watched) or `favourites`.
- `letters: true` (name sort A→Z only, ask with the first page): the result also has
  `letters`, the index of the first title under each letter that has any, e.g.
  `{"#": 0, "A": 3, "B": 11}`, for an A–Z scroller. Titles are filed by Jellyfin's sort name
  (so "The Beatles" is under B); `#` is figures and symbols.

`browse_result {request_id, rows?, items?, total?}`. An item:
`{id, name, type, subtitle?, year?, runtime_seconds?, played?, progress?, has_children}`,
where `type` is the Jellyfin item type (`Movie`, `Series`, `Season`, `Episode`, `CollectionFolder`, ...),
`progress` is 0–1 for partly watched, and `has_children` says whether to browse into it rather than play.
Optional: `unplayed` (unwatched episodes of a show or season), `index` (episode or season number)
and, for episodes only, `overview`.
A row: `{title, items}`.

## Desktop -> remote

| type | fields |
|---|---|
| `welcome` | `proto` (1), `name`, `paired` |
| `pair_prompt` | — |
| `paired` | `token` |
| `state` | `screen` (`home` `library` `item` `player` `settings` `login`), `now_playing` (object or `null`), `text_field` (object or `null`, may be missing) |
| `browse_result` | as above |
| `details_result` | `request_id`, `item` (see below) |
| `settings_result` | `request_id`, `id`, `title`, `parent?`, `rows` (see below) |
| `playback_info_result` | `request_id`, `playing`, `title?`, `sections`: `[{title, rows: [{label, value}]}]` (empty when nothing plays) |
| `sound_result` | `request_id`, `preset`, `playing`, `controls`, `meter?`, `profile`, `profiles`, `output?`, `bound`, `bypass` (see below) |
| `profile_image_result` | `request_id`, `message` (what happened, to show the user) |
| `error` | `code`, `message`, `request_id?` |
| `pong` | — |

`text_field`, while a text field is in use on the desktop (its on-screen keyboard is open,
or the search box): `{"label": "Search", "text": "beav", "secret": false}`. The remote can
open the phone's keyboard for it; `secret` fields (passwords) should be typed hidden.

`now_playing`:
```json
{
  "item_id": "…", "title": "Born to Be Beavers", "subtitle": "The Angry Beavers · S1E1",
  "position": 12.5, "duration": 661.0, "paused": false,
  "volume": 100, "muted": false, "audio_preset": "night",
  "audio_tracks": [{"index": 1, "label": "English · Stereo", "selected": true}],
  "subtitle_tracks": [{"index": 3, "label": "English", "selected": false}]
}
```

The desktop sends `state` on connect, whenever something in it changes, and at most once per
second for position changes while playing.

`details_result` `item`: `{id, name, type, overview?, year?, premiere_date?, official_rating?,
community_rating?, genres, people, links}`. A person is `{id, name, role?, kind, has_image, show_cast?}`
(`kind`: `Actor`, `GuestStar`, `Director`, `Writer`, ...); with `has_image` their photo is
`/image/<id>?type=Primary`. A link is `{name, url}` (IMDb, TMDB, ...). For an episode, `people`
holds the episode's cast and crew, then the show's regular cast (`show_cast: true`), and `links` the episode's pages
then the show's (named with `· show`).
Also, when known: `tagline`, `runtime_seconds`, `played`, `favorite`, `resume_seconds` and `progress`
(partly watched), `series_id`, `series_name`, `season_id`, `index` and `parent_index` (episode and
season number), `logo_id` and `backdrop_id` (the item whose `Logo`/`Backdrop` picture to show: an
episode's are usually its show's), and for a show `next_up`, the episode Play starts (an item as in
`browse_result`). `play_item` with a show's id plays that episode.

### settings

The desktop's Settings screen, page by page, plus `player` (speed, timing, aspect, zoom,
chapters, version, quality) while something plays. `page` is a page key
(`top` when omitted); a `link` row's `page` names the page it opens. A row is
`{id, kind, label, hint?, section?, value?, on?, options?, current?, page?}`, `kind` one of:

- `link`: opens `page` (ask for it with `settings`).
- `toggle`: `on`; change with `value` `true` or `false`.
- `choice`: `options` (`{key, label}`) and `current`; change with an option's key.
- `action`: does something on the desktop; change with no `value`.
- `stepper`: `value` shows the setting; change with `+1` or `-1`.

`settings_change` answers with the page as it is after the change (or `error`, `not_found` for
a row or page that doesn't exist). `section`, when set, heads a group starting at that row.

### sound

The Custom sound is a chain of stages: Clean-up (noise reduction), Dialog (centre lift,
voice extraction for stereo, speech leveller, de-esser), Leveller, Compressor, Multiband,
Dynamic EQ, Tone (shelves, low and high cut), Equalizer (ten bands), Bass (sub boost, virtual
bass), Stereo (width, crossfeed, upmix to 5.1), Speakers (level and delay per speaker) and
Output (keep loudness, dialogue level target, peak control, ceiling). The desktop describes
every control, so the remote draws them without knowing the list:

`{id, section, label, hint?, kind, min, max, step, unit?, log?, value, display, options?, active}`

- `kind`: `slider` (a number from `min` to `max`, snapped to `step`; `log` asks for a log-scale
  slider), `toggle` (0 or 1) or `choice` (an index into `options`).
- `display` is the value as the TV shows it (`−24 dB`, `6:1`, `Auto`).
- `active` is false when the control does nothing as things stand (its stage is off).

`set_sound` applies, in order: `action` on the active profile (`new` with `name` copies it under
that name, `rename` with `name`, `delete`, `bind`/`unbind` it to the output in use), a switch to
`profile`, `reset` (a section, `all`, or `sound`: everything but Speakers and Output), then
`values`. Anything but `rename`, `bind` and `unbind` alone makes Custom the sound in use.
`bypass` `true` plays the original sound (A/B) until `false`; nothing is remembered.

Values are clamped and snapped by the desktop, so the reply's `value`s are the ones in effect. Most slider moves change the running filters without rebuilding the audio chain, so
a remote may send changes as a finger drags (one at a time, waiting for each reply).
Unknown ids answer `error` `not_found`.

`meter`, while something plays: `{in_momentary, out_momentary, in_short, out_short, range_in?,
range_out?, level_db, match_db, note?}`: loudness of the original and of what's heard (LUFS;
momentary 400 ms, short-term 3 s), their loudness ranges (LU) once measured, the show's
levelling gain and the loudness-match gain (dB), and the levelling in words. The remote asks
a few times a second while it shows them.

`profile` is the active saved profile and `profiles` every one. `output` names the output in
use (with its port when the device has several, such as speakers and headphones), and `bound`
says the active profile switches in whenever that output is in use. `bypass` is the A/B state.

### playback_info

The same details the desktop's info panel shows, as titled sections of label/value rows
(Playback, Video, Audio, Subtitles, Display & smoothness). Values are display text. The remote
asks about once a second while it shows them. WebSocket messages may be up to 2 MiB (room for
a profile picture).

## Error codes

`not_paired`, `bad_pin`, `pairing_locked` (too many tries; a new PIN is shown), `unknown_type`,
`bad_request`, `not_found`, `unavailable` (e.g. not logged in to Jellyfin), `internal`.
