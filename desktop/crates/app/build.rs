fn main() {
    slint_build::compile("ui/main.slint").expect("compile main.slint");
    // Android: libmpv and its ffmpeg libraries come from mpv-android (androidtv/fetch_mpv.sh);
    // the Android TV build script says where.
    println!("cargo:rerun-if-env-changed=MPV_ANDROID_LIBS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && let Ok(dir) = std::env::var("MPV_ANDROID_LIBS")
    {
        println!("cargo:rustc-link-search=native={dir}");
    }
}
