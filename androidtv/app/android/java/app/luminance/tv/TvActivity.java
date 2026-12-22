package app.luminance.tv;

import android.app.NativeActivity;
import android.content.Context;
import android.graphics.PixelFormat;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioTrack;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.util.Log;
import android.view.KeyEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.view.WindowManager;

/**
 * Luminance on Android TV.
 *
 * NativeActivity: Slint draws the interface into the window, made translucent. Behind it a
 * SurfaceView is the video layer: mpv decodes straight onto it with the TV's decoder, so the
 * picture never passes through the GPU (full 4K, HDR handled by the TV).
 *
 * The video surface has its own callback object: NativeActivity implements
 * SurfaceHolder.Callback for the window's surface, and overriding those methods here would
 * take the window away from the native code.
 */
public class TvActivity extends NativeActivity {
    private static final String TAG = "Luminance";

    static {
        System.loadLibrary("luminance");
    }

    /** The video surface appeared or changed size (surface != null), or went away (null). */
    private static native void nativeVideoSurface(Surface surface, int width, int height);

    /** A key the native side doesn't see (media keys, gamepad buttons), as an action name. */
    private static native void nativeKey(String action);

    private WifiManager.MulticastLock multicast;

    private final SurfaceHolder.Callback videoCallback = new SurfaceHolder.Callback() {
        @Override
        public void surfaceCreated(SurfaceHolder holder) {}

        @Override
        public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            nativeVideoSurface(holder.getSurface(), width, height);
        }

        @Override
        public void surfaceDestroyed(SurfaceHolder holder) {
            // Synchronous: mpv lets go of the surface before this returns.
            nativeVideoSurface(null, 0, 0);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setFormat(PixelFormat.TRANSLUCENT);
        // The keyboard only when the app asks (Slint keeps a hidden text view focused), and a
        // TV screen that stays on while Luminance is open.
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN
                | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        SurfaceView video = new SurfaceView(this);
        video.setFocusable(false);
        video.getHolder().addCallback(videoCallback);
        addContentView(video, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        // The phone remote finds the TV over mDNS, which needs multicast on Wi-Fi.
        WifiManager wifi = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (wifi != null) {
            multicast = wifi.createMulticastLock("luminance-remote");
            multicast.setReferenceCounted(false);
            multicast.acquire();
        }
    }

    @Override
    protected void onDestroy() {
        if (multicast != null && multicast.isHeld()) {
            multicast.release();
        }
        super.onDestroy();
    }

    /** Media keys and gamepad buttons, which the native side doesn't receive. */
    private static String action(int keyCode) {
        switch (keyCode) {
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE:
            case KeyEvent.KEYCODE_MEDIA_PLAY:
            case KeyEvent.KEYCODE_MEDIA_PAUSE:
            case KeyEvent.KEYCODE_BUTTON_X:
                return "play_pause";
            case KeyEvent.KEYCODE_MEDIA_FAST_FORWARD:
            case KeyEvent.KEYCODE_MEDIA_NEXT:
            case KeyEvent.KEYCODE_BUTTON_R2:
                return "seek_forward";
            case KeyEvent.KEYCODE_MEDIA_REWIND:
            case KeyEvent.KEYCODE_MEDIA_PREVIOUS:
            case KeyEvent.KEYCODE_BUTTON_L2:
                return "seek_back";
            case KeyEvent.KEYCODE_MEDIA_STOP:
            case KeyEvent.KEYCODE_BUTTON_B:
            case KeyEvent.KEYCODE_BUTTON_SELECT:
                return "back";
            case KeyEvent.KEYCODE_BUTTON_A:
                return "select";
            case KeyEvent.KEYCODE_BUTTON_Y:
            case KeyEvent.KEYCODE_BUTTON_START:
                return "menu";
            case KeyEvent.KEYCODE_BUTTON_L1:
                return "prev_tab";
            case KeyEvent.KEYCODE_BUTTON_R1:
                return "next_tab";
            case KeyEvent.KEYCODE_BUTTON_MODE:
                return "home";
            case KeyEvent.KEYCODE_INFO:
                return "info";
            case KeyEvent.KEYCODE_SEARCH:
                return "search";
            default:
                return null;
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        String action = action(event.getKeyCode());
        if (action == null) {
            return super.dispatchKeyEvent(event);
        }
        boolean repeats = action.startsWith("seek_");
        if (event.getAction() == KeyEvent.ACTION_DOWN && (event.getRepeatCount() == 0 || repeats)) {
            nativeKey(action);
        }
        return true;
    }

    /**
     * The audio outputs and what each can play, one line each:
     * {@code type|name|encodings|channel counts|sample rates|formats sent untouched now}.
     * The last field is what AudioTrack can pass through on the current route (HDMI and
     * optical outputs only); it's what decides whether passthrough is heard.
     */
    /** The TV's name as set in its settings ("Living Room TV"), else its model. Called from Rust. */
    public String deviceName() {
        try {
            String name = Settings.Global.getString(getContentResolver(), Settings.Global.DEVICE_NAME);
            if (name != null && !name.trim().isEmpty()) return name.trim();
        } catch (Exception e) {
            Log.w("Luminance", "device name", e);
        }
        return Build.MODEL;
    }

    public String audioOutputs() {
        AudioManager am = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        if (am == null) {
            return "";
        }
        String direct = directFormats();
        StringBuilder out = new StringBuilder();
        for (AudioDeviceInfo d : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            int type = d.getType();
            if (!isListener(type)) {
                continue;
            }
            boolean digital = type == AudioDeviceInfo.TYPE_HDMI || type == AudioDeviceInfo.TYPE_HDMI_ARC
                    || type == 29 /* TYPE_HDMI_EARC */ || type == AudioDeviceInfo.TYPE_LINE_DIGITAL;
            out.append(type).append('|')
                    .append(String.valueOf(d.getProductName()).replace('|', ' ')).append('|')
                    .append(join(d.getEncodings())).append('|')
                    .append(join(d.getChannelCounts())).append('|')
                    .append(join(d.getSampleRates())).append('|')
                    .append(digital ? direct : "").append('\n');
        }
        return out.toString();
    }

    /** Outputs a person listens through (not telephony, buses or sources). */
    private static boolean isListener(int type) {
        switch (type) {
            case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER:
            case AudioDeviceInfo.TYPE_WIRED_HEADSET:
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
            case AudioDeviceInfo.TYPE_LINE_ANALOG:
            case AudioDeviceInfo.TYPE_LINE_DIGITAL:
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP:
            case AudioDeviceInfo.TYPE_HDMI:
            case AudioDeviceInfo.TYPE_HDMI_ARC:
            case AudioDeviceInfo.TYPE_USB_DEVICE:
            case AudioDeviceInfo.TYPE_USB_ACCESSORY:
            case AudioDeviceInfo.TYPE_AUX_LINE:
            case AudioDeviceInfo.TYPE_USB_HEADSET:
            case 26: // TYPE_BLE_HEADSET
            case 27: // TYPE_BLE_SPEAKER
            case 29: // TYPE_HDMI_EARC
                return true;
            default:
                return false;
        }
    }

    /** Encoded formats AudioTrack can send untouched on the current route (Android 10+). */
    private static String directFormats() {
        if (Build.VERSION.SDK_INT < 29) {
            return "";
        }
        int[] encodings = {
            AudioFormat.ENCODING_AC3, AudioFormat.ENCODING_E_AC3, AudioFormat.ENCODING_DTS,
            AudioFormat.ENCODING_DTS_HD, AudioFormat.ENCODING_DOLBY_TRUEHD,
        };
        AudioAttributes attrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                .build();
        StringBuilder out = new StringBuilder();
        for (int e : encodings) {
            try {
                AudioFormat f = new AudioFormat.Builder()
                        .setEncoding(e)
                        .setSampleRate(48000)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                        .build();
                if (AudioTrack.isDirectPlaybackSupported(f, attrs)) {
                    if (out.length() > 0) out.append(',');
                    out.append(e);
                }
            } catch (RuntimeException ex) {
                Log.w(TAG, "direct playback check " + e + ": " + ex);
            }
        }
        return out.toString();
    }

    private static String join(int[] values) {
        StringBuilder out = new StringBuilder();
        for (int v : values) {
            if (out.length() > 0) out.append(',');
            out.append(v);
        }
        return out.toString();
    }
}
