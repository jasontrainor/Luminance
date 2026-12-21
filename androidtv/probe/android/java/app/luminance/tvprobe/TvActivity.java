package app.luminance.tvprobe;

import android.app.NativeActivity;
import android.graphics.PixelFormat;
import android.os.Bundle;
import android.util.Log;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.view.WindowManager;

/**
 * NativeActivity (Slint draws the interface into the window) with a SurfaceView behind it.
 * mpv decodes straight onto the SurfaceView (MediaCodec, the TV's own video layer), so video
 * never passes through the GPU: full 4K, and HDR handled by the TV. The window above is
 * translucent, so the interface shows over the picture wherever it isn't transparent.
 *
 * The video surface has its own callback object: NativeActivity itself implements
 * SurfaceHolder.Callback for the window's surface, and overriding those methods here would
 * take the window away from the native code.
 */
public class TvActivity extends NativeActivity {
    private static final String TAG = "LuminanceTv";

    static {
        System.loadLibrary("luminance_tv");
    }

    /** The video surface appeared or changed size (surface != null), or went away (null). */
    private static native void nativeVideoSurface(Surface surface, int width, int height);

    private final SurfaceHolder.Callback videoCallback = new SurfaceHolder.Callback() {
        @Override
        public void surfaceCreated(SurfaceHolder holder) {
            Log.i(TAG, "video surface created");
        }

        @Override
        public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            Log.i(TAG, "video surface " + width + "x" + height);
            nativeVideoSurface(holder.getSurface(), width, height);
        }

        @Override
        public void surfaceDestroyed(SurfaceHolder holder) {
            Log.i(TAG, "video surface destroyed");
            // Synchronous: mpv lets go of the surface before this returns.
            nativeVideoSurface(null, 0, 0);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setFormat(PixelFormat.TRANSLUCENT);
        // The keyboard only when the app asks for it (Slint keeps a hidden text view focused).
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN
                | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING);
        SurfaceView video = new SurfaceView(this);
        video.setFocusable(false);
        video.getHolder().addCallback(videoCallback);
        addContentView(video, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        Log.i(TAG, "created");
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        Log.i(TAG, "window surface created");
        super.surfaceCreated(holder);
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        Log.i(TAG, "window surface " + width + "x" + height + " format " + format);
        super.surfaceChanged(holder, format, width, height);
    }
}
