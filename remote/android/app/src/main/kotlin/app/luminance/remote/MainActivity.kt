package app.luminance.remote

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.KeyEvent
import androidx.core.content.FileProvider
import java.io.File
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

/**
 * Adds a small platform channel ("luminance/platform"):
 *  - deviceName: the user-visible phone name ("Galaxy S24 Ultra"), for pairing.
 *  - setInterceptVolumeKeys(bool): while on, the hardware volume keys are sent to
 *    Dart as "volumeKey" ("up"/"down") instead of changing the phone's volume.
 *  - appVersion: this app's version name ("1.0.0").
 *  - updatesDir: where a downloaded update APK goes (shared with the installer through
 *    the FileProvider in AndroidManifest.xml).
 *  - installApk(path): hands the APK to Android's installer. Returns "started", or
 *    "permission" after opening the "Install unknown apps" setting for this app.
 *  - openUrl(url): opens a web page (IMDb, ...) in the app that handles it, or the browser.
 *    Returns false when nothing can open it.
 */
class MainActivity : FlutterActivity() {
    private var channel: MethodChannel? = null
    private var interceptVolume = false

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val ch = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "luminance/platform")
        ch.setMethodCallHandler { call, result ->
            when (call.method) {
                "deviceName" -> result.success(deviceName())
                "setInterceptVolumeKeys" -> {
                    interceptVolume = call.arguments as? Boolean ?: false
                    result.success(null)
                }
                "appVersion" -> result.success(
                    packageManager.getPackageInfo(packageName, 0).versionName ?: "0.0.0"
                )
                "updatesDir" -> {
                    val dir = File(cacheDir, "updates")
                    dir.mkdirs()
                    result.success(dir.absolutePath)
                }
                "installApk" -> {
                    try {
                        result.success(installApk(call.arguments as String))
                    } catch (e: Exception) {
                        result.error("install", e.message, null)
                    }
                }
                "openUrl" -> {
                    val url = call.arguments as? String ?: ""
                    if (!url.startsWith("https://") && !url.startsWith("http://")) {
                        result.success(false)
                    } else {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                            result.success(true)
                        } catch (e: android.content.ActivityNotFoundException) {
                            result.success(false)
                        }
                    }
                }
                else -> result.notImplemented()
            }
        }
        channel = ch
    }

    private fun installApk(path: String): String {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
            startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))
            )
            return "permission"
        }
        val uri = FileProvider.getUriForFile(this, "$packageName.updates", File(path))
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        startActivity(intent)
        return "started"
    }

    private fun deviceName(): String {
        val named = try {
            Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
        } catch (e: Exception) {
            null
        }
        if (!named.isNullOrBlank()) return named
        val maker = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
        val model = Build.MODEL
        return if (model.startsWith(maker, ignoreCase = true)) model else "$maker $model"
    }

    // dispatchKeyEvent runs before the Flutter view sees the key.
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val code = event.keyCode
        if (interceptVolume &&
            (code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN)
        ) {
            if (event.action == KeyEvent.ACTION_DOWN) {
                channel?.invokeMethod(
                    "volumeKey",
                    if (code == KeyEvent.KEYCODE_VOLUME_UP) "up" else "down",
                )
            }
            return true
        }
        return super.dispatchKeyEvent(event)
    }
}
