fn main() {
    slint_build::compile("ui/probe.slint").expect("Slint build failed");
    // libmpv and its ffmpeg libraries for this ABI (fetch_mpv.sh; build_apk.sh sets this).
    if let Ok(dir) = std::env::var("MPV_ANDROID_LIBS") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    println!("cargo:rerun-if-env-changed=MPV_ANDROID_LIBS");
}
