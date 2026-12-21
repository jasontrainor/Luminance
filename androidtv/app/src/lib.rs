//! Luminance for Android TV: the native side of `TvActivity`.
//!
//! The app itself is the desktop's `app` crate (`luminance_app::run_android`); this crate is
//! the library the activity loads, with the JNI functions it calls.

#![cfg(target_os = "android")]

use jni::JNIEnv;
use jni::objects::{JClass, JObject, JString};
use jni::sys::jint;

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    if let Err(e) = luminance_app::run_android(app) {
        eprintln!("luminance: {e:#}");
    }
    // The activity is gone. Slint can't start twice in one process, and Android may reuse
    // this one for the next launch, so end it.
    std::process::exit(0);
}

/// The video layer appeared, changed size, or (surface null) is going away.
#[unsafe(no_mangle)]
extern "system" fn Java_app_luminance_tv_TvActivity_nativeVideoSurface(
    mut env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) {
    luminance_app::android::video_surface(&mut env, &surface, width, height);
}

/// A key Slint doesn't map (media keys, gamepad buttons), as an action name ("play_pause").
#[unsafe(no_mangle)]
extern "system" fn Java_app_luminance_tv_TvActivity_nativeKey(mut env: JNIEnv, _class: JClass, action: JString) {
    luminance_app::android::key(&mut env, &action);
}
