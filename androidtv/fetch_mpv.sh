#!/bin/bash
# Fetches libmpv and its ffmpeg libraries for Android from the mpv-android project's release
# APKs (same build mpv-android ships) into mpv-libs/<abi>/. Not committed: GPL binaries.
set -euo pipefail
cd "$(dirname "$0")"  # libraries go to androidtv/mpv-libs
RELEASE=${MPV_ANDROID_RELEASE:-2026-09-17}
for ABI in armeabi-v7a arm64-v8a; do
  [ -f "mpv-libs/$ABI/libmpv.so" ] && continue
  tmp=$(mktemp -d)
  curl -fsSL -o "$tmp/mpv.apk" \
    "https://github.com/mpv-android/mpv-android/releases/download/$RELEASE/app-default-$ABI-release.apk"
  mkdir -p "mpv-libs/$ABI"
  unzip -q -o -j "$tmp/mpv.apk" "lib/$ABI/*" -d "mpv-libs/$ABI"
  rm -f "mpv-libs/$ABI/libplayer.so" && rm -rf "$tmp"
  echo "mpv-libs/$ABI ready"
done
