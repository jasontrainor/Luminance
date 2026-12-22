package app.luminance.remote

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import java.util.UUID
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.KeyEvent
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
 *  - updatesDir: where a downloaded update APK goes.
 *  - installApk(path): hands the APK to Android's package installer (no "open with"
 *    choice). Returns "started", or "permission" after opening the "Install unknown apps"
 *    setting for this app.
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
                    val path = call.arguments as String
                    // Copying the APK into the installer takes a moment: off the UI thread.
                    Thread {
                        val reply = runCatching { installApk(path) }
                        main.post {
                            reply.fold(
                                { result.success(it) },
                                { result.error("install", it.message, null) },
                            )
                        }
                    }.start()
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

    private val main = Handler(Looper.getMainLooper())

    /** Only our own installer callbacks are acted on. */
    private val installNonce = UUID.randomUUID().toString()
    private var installReceiver: BroadcastReceiver? = null

    /**
     * Gives the APK to Android's package installer. Android asks to confirm the update; on
     * Android 12+, once Luminance has installed itself, later updates go through without
     * asking.
     */
    private fun installApk(path: String): String {
        if (!packageManager.canRequestPackageInstalls()) {
            main.post {
                startActivity(
                    Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))
                )
            }
            return "permission"
        }
        main.post { listenForInstall() }
        val installer = packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(packageName)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
        }
        val apk = File(path)
        params.setSize(apk.length())
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            apk.inputStream().use { input ->
                session.openWrite("luminance-remote.apk", 0, apk.length()).use { out ->
                    input.copyTo(out, 1 shl 16)
                    session.fsync(out)
                }
            }
            val status = Intent(INSTALL_STATUS).setPackage(packageName).putExtra("nonce", installNonce)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
            session.commit(PendingIntent.getBroadcast(this, id, status, flags).intentSender)
        }
        return "started"
    }

    private fun listenForInstall() {
        if (installReceiver != null) return
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.getStringExtra("nonce") != installNonce) return
                when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                    PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                        @Suppress("DEPRECATION")
                        val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                        confirm?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let { startActivity(it) }
                    }
                    PackageInstaller.STATUS_SUCCESS -> {}
                    PackageInstaller.STATUS_FAILURE_ABORTED ->
                        Toast.makeText(context, "Update cancelled", Toast.LENGTH_LONG).show()
                    else -> {
                        val why = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
                        Toast.makeText(context, "Update not installed" + (why?.let { ": $it" } ?: "") + " ($status)", Toast.LENGTH_LONG).show()
                    }
                }
            }
        }
        val filter = IntentFilter(INSTALL_STATUS)
        // Exported so the system's installer can reach it; the nonce keeps others out.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED)
        } else {
            registerReceiver(receiver, filter)
        }
        installReceiver = receiver
    }

    override fun onDestroy() {
        installReceiver?.let { unregisterReceiver(it) }
        installReceiver = null
        super.onDestroy()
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

    companion object {
        private const val INSTALL_STATUS = "app.luminance.remote.INSTALL_STATUS"
    }
}
