//! The Linux app. Everything lives in the library (shared with the Android TV app).

fn main() -> anyhow::Result<()> {
    luminance_app::run_desktop()
}
