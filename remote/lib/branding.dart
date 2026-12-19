/// Everything that names the app lives here (Dart side), so a rename is one edit.
///
/// The Android side (application id and launcher label) is set at the top of
/// `android/app/build.gradle.kts`.
library;

/// Name shown in the app.
const String kAppName = 'Luminance Remote';

/// Name of the desktop app the remote controls (used in help text).
const String kDesktopAppName = 'Luminance';

/// mDNS service type the desktop advertises (protocol v1).
const String kServiceType = '_luminance._tcp';

/// Default desktop port (protocol v1).
const int kDefaultPort = 47800;

/// Protocol version this remote speaks.
const int kProtocolVersion = 1;

/// GitHub repository whose releases carry the remote's APK (tags `remote-vX.Y.Z`).
const String kReleasesRepo = 'jasontrainor/Luminance';

/// Tag prefix of remote releases (desktop releases use other tags).
const String kReleaseTagPrefix = 'remote-v';
