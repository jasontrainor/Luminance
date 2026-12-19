# Luminance Remote (Android)

Flutter remote control for the luminance desktop player. Speaks protocol v1
(`../protocol/PROTOCOL.md`).

## Renaming

The name and ids are kept in two places:

- `lib/branding.dart`: app name shown in the UI, mDNS service type, default port.
- `android/app/build.gradle.kts` (top): `appId` (application id, now `app.luminance.remote`) and
  `appLabel` (launcher name). The Kotlin package/namespace `app.luminance.remote` is internal
  and doesn't need to change.

## Layout

| Path | What |
|---|---|
| `lib/protocol/messages.dart` | One Dart class per protocol message (`fromJson` / `toJson`) |
| `lib/connection/remote_client.dart` | WebSocket client: hello/welcome, PIN pairing, ping every 15 s, 45 s silence watchdog, reconnect with backoff, `state` tracking, browse request/response by `request_id`, optimistic updates |
| `lib/connection/discovery.dart` | mDNS browse for `_luminance._tcp` (package `nsd`, which holds the Wi-Fi multicast lock) |
| `lib/connection/store.dart` | Device id, pairing tokens (per desktop id and address), last desktop (`shared_preferences`) |
| `lib/connection/endpoint.dart` | `host[:port]` parsing, URIs (incl. scoped IPv6 from Android NSD) |
| `lib/platform.dart` + `android/.../MainActivity.kt` | Phone name for pairing; hardware volume keys → desktop volume |
| `lib/ui/` | Connect, pairing, remote (D-pad / touchpad), browse, Now Playing |

## Commands

```sh
export PATH=$HOME/Android/flutter/bin:$PATH
flutter analyze
flutter test                      # protocol examples, connection logic (fake desktop), UI smoke test
SCREENSHOT_DIR=/tmp/shots flutter test test/ui_test.dart   # also saves screenshots
flutter build apk --release       # build/app/outputs/flutter-apk/app-release.apk
s24 install build/app/outputs/flutter-apk/app-release.apk
```

Interop against the Rust mock desktop (needs it running):

```sh
(cd ../desktop && cargo run -q -p remote-server --example mock_desktop -- \
    --port 47811 --no-mdns --pairing-file /tmp/pairings.json > /tmp/mock.log) &
LUMINANCE_PORT=47811 LUMINANCE_MOCK_LOG=/tmp/mock.log flutter test integration/interop_test.dart
```

## Behaviour notes

- On launch it reconnects to the last desktop straight away; "Switch desktop" in the settings
  sheet forgets it.
- While a desktop can't be reached, discovery runs in the background and switches to the
  desktop's new address if it reappears with the same TXT `id`.
- The socket is closed when the app goes to the background and reopened on resume.
- Volume buttons: relative `set_volume` from the last known level (±5); quick presses add up.
- Commands that change `now_playing` (play/pause, seek, volume, mute, preset) update the UI at
  once and are then confirmed by the desktop's next `state`.
