# Luminance for Android TV

The desktop app (`desktop/crates/app`, as the `luminance_app` library) running on Android TV.
Same screens, Jellyfin client, sound presets and phone-remote server; what differs lives in
`desktop/crates/app/src/android.rs` and `android/java/.../TvActivity.java`.

- **Video:** on the TV's own video layer (a SurfaceView behind the translucent window Slint
  draws in; mpv `vo=mediacodec_embed`). Full 4K, HDR handled by the TV, no GPU work. See
  `androidtv/probe/README.md` for why.
- **Subtitles:** drawn by the app from mpv's current subtitle text, in the Subtitles settings'
  look (mpv can't draw on the video layer). Styled ASS and picture subtitles show as text only
  or not at all for now.
- **Audio:** Settings › Audio lists each output and what it can play (Android's AudioManager);
  passthrough formats the output can't take stay decoded instead of playing as silence.
- **Ambient light (HyperHDR):** the TV's video layer can't be read, so a second, silent mpv
  plays a tiny HLS copy of the item from Jellyfin (160 wide, `ambient_stream_url`), renders it
  with libmpv's software renderer and sends the frames to HyperHDR; it's kept within 1.5 s of
  the main player and its transcode is stopped afterwards (`ambient_feed.rs`).
- **Remote and gamepad:** D-pad, OK and Back go through Slint; media keys, Info, Search and
  gamepad buttons through `TvActivity.dispatchKeyEvent`. The phone remote finds the TV over
  mDNS (the activity holds a Wi-Fi multicast lock).
- **Self-update:** from `androidtv-v*` GitHub releases (`update.rs`), installed through
  `TvActivity.installApk` (PackageInstaller session).
- **Not yet:** refresh-rate matching, Android media session (Assistant "pause").

```sh
./build_apk.sh                      # 32-bit ARM (armeabi-v7a), signed with the debug key
adb -s <tv> install -r luminance-tv.apk
```
