#!/bin/bash
# Builds Luminance for Android TV (armeabi-v7a: many TVs, like the Bravia, are 32-bit only)
# and signs it with the debug key. Needs the Android SDK and NDK in ~/Android/Sdk, the
# armv7-linux-androideabi Rust target, and the mpv libraries (../fetch_mpv.sh gets them).
set -euo pipefail
cd "$(dirname "$0")"
SDK=${ANDROID_SDK:-$HOME/Android/Sdk}
BT=$SDK/build-tools/36.1.0
NDK=${ANDROID_NDK:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}
TC=$NDK/toolchains/llvm/prebuilt/linux-x86_64
ABI=armeabi-v7a
TARGET=armv7-linux-androideabi
../fetch_mpv.sh
LIBS=$(cd .. && pwd)/mpv-libs/$ABI

# Cross-compiling: linker and C/C++ compilers from the NDK. Skia (Slint's Android renderer)
# has no prebuilt for 32-bit Android and builds from source the first time; the mpv bindings
# are generated for 32-bit (the crate's pregenerated ones are 64-bit only).
export ANDROID_NDK=$NDK
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER=$TC/bin/armv7a-linux-androideabi26-clang
export CC_armv7_linux_androideabi=$TC/bin/armv7a-linux-androideabi26-clang
export CXX_armv7_linux_androideabi=$TC/bin/armv7a-linux-androideabi26-clang++
export AR_armv7_linux_androideabi=$TC/bin/llvm-ar
export BINDGEN_EXTRA_CLANG_ARGS_armv7_linux_androideabi="--sysroot=$TC/sysroot --target=armv7a-linux-androideabi26"
export MPV_ANDROID_LIBS=$LIBS

OUT=target/apk
rm -rf "$OUT" && mkdir -p "$OUT/lib/$ABI" "$OUT/classes"

cargo build --release --target $TARGET
cp target/$TARGET/release/libluminance.so "$OUT/lib/$ABI/"
for f in libmpv libavcodec libavdevice libavfilter libavformat libavutil libswresample libswscale libc++_shared; do
  cp "$LIBS/$f.so" "$OUT/lib/$ABI/"
done

javac --release 11 -Xlint:-options -cp "$SDK/platforms/android-34/android.jar" -d "$OUT/classes" \
  $(find android/java -name '*.java')
"$BT/d8" --release --min-api 26 --lib "$SDK/platforms/android-34/android.jar" --output "$OUT" \
  $(find "$OUT/classes" -name '*.class')

"$BT/aapt2" compile --dir android/res -o "$OUT/res.zip"
# The app's version is the desktop workspace's (the same app; Settings › About shows it).
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' ../../desktop/Cargo.toml | head -1)
IFS=. read -r MA MI PA <<< "$VERSION"
"$BT/aapt2" link -o "$OUT/base.apk" --manifest android/AndroidManifest.xml \
  --version-name "$VERSION" --version-code $((MA * 10000 + MI * 100 + PA)) --replace-version \
  -I "$SDK/platforms/android-34/android.jar" "$OUT/res.zip"
(cd "$OUT" && zip -q -r base.apk lib classes.dex)
"$BT/zipalign" -f -p 4 "$OUT/base.apk" "$OUT/aligned.apk"
# Signed with the release key when KEY_PROPERTIES names a key.properties (storeFile,
# storePassword, keyAlias, keyPassword; passwords go to apksigner through the environment),
# else with this machine's debug key.
if [ -n "${KEY_PROPERTIES:-}" ]; then
  prop() { sed -n "s/^$1=//p" "$KEY_PROPERTIES"; }
  KS_PASS=$(prop storePassword) KEY_PASS=$(prop keyPassword) "$BT/apksigner" sign \
    --ks "$(prop storeFile)" --ks-key-alias "$(prop keyAlias)" --ks-pass env:KS_PASS --key-pass env:KEY_PASS \
    --out luminance-tv.apk "$OUT/aligned.apk"
else
  "$BT/apksigner" sign --ks "$HOME/.android/debug.keystore" --ks-pass pass:android \
    --key-pass pass:android --out luminance-tv.apk "$OUT/aligned.apk"
fi
ls -la luminance-tv.apk
