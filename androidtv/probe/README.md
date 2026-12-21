# Android TV feasibility test

A small test app, not the product. It answers one question: can Luminance's design (Rust, Slint
interface, mpv playback, the desktop's sound presets) run on an Android TV, smoothly and at 4K?

Tested on a Sony Bravia KD-55X8500G (Android 10, 32-bit only, Mali-G71 GPU, 1920×1080 app
surface) on 2026-12-22.

## Result

Yes, with the video on the TV's own video layer:

| | Video drawn into Slint's OpenGL surface (the desktop way) | TV video layer (this version) |
|---|---|---|
| 1080p H.264 24p | perfect | — |
| 4K HEVC 60p | about half the frames dropped | not tried |
| 4K HDR10 HEVC 24p | 28% of frames dropped | **0 dropped**, A/V sync 0–1 ms, 1.2 s to first frame |
| What reaches the panel | 1080p SDR (mpv tone maps) | full 4K, HDR handled by the TV |

The TV decodes 4K easily; its GPU can't scale every 4K frame to the 1080p surface in time.

## How it works

- `TvActivity` (Java) extends `NativeActivity`: Slint draws into the window, which is made
  translucent, and a `SurfaceView` sits behind it as the video layer.
- mpv decodes onto that surface: `vo=mediacodec_embed`, `hwdec=mediacodec`, `wid` = the
  surface's JNI global reference (as mpv-android does). The video never passes through the GPU.
- mpv can't draw on the picture this way, so the app draws subtitles from mpv's `sub-text`.
  Styled ASS and picture subtitles (PGS, VobSub) would need app-side rendering.
- Sound presets are the desktop's `player` crate, unchanged.

## Notes for a real port

- Passthrough must check the output first: AC3 sent to the TV's own speakers is silent.
- `mediacodec-copy` fails on MediaTek decoders (vendor output format); `mediacodec` works.
- Slint's Android backend always uses Skia. There's no prebuilt Skia for 32-bit Android, so the
  first build compiles it from source.
- libmpv2-sys's pregenerated bindings are 64-bit only; the `use-bindgen` feature regenerates them.
- If mpv ever renders into Slint's GL context with Skia, save and restore the GL state around
  it, or Skia's text goes wrong.
- Don't override `surfaceCreated`/`surfaceChanged`/`surfaceDestroyed` in the activity for the
  video surface: NativeActivity uses those for the window.
- Slint keeps a hidden text view focused, so the TV opens its keyboard unless the window's
  soft-input mode is `STATE_ALWAYS_HIDDEN`.

## Build and run

```sh
./build_apk.sh                      # fetches the mpv-android libraries, builds, signs (debug key)
adb -s <tv> install -r luminance-tv-probe.apk
adb -s <tv> push "<clip>.mkv" /sdcard/Android/data/app.luminance.tvprobe/files/
```

Test clips and `.srt` files go in that folder; the app lists them. It writes `probe.log` and
`mpv.log` there too.
