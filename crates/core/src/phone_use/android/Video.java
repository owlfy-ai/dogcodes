// Run only under an authorized adb shell. Mirror the default layer stack onto
// a non-secure encoder surface. No APK, audio capture or files containing frames.
import android.graphics.Rect;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaFormat;
import android.os.IBinder;
import android.view.Surface;
import java.io.DataOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.nio.ByteBuffer;

public final class Video {
    private static Rect bounds() throws Exception {
        Class<?> manager = Class.forName("android.hardware.display.DisplayManagerGlobal");
        Object instance = manager.getMethod("getInstance").invoke(null);
        Object info = manager.getMethod("getDisplayInfo", int.class).invoke(instance, 0);
        return new Rect(0, 0, info.getClass().getField("logicalWidth").getInt(info),
                info.getClass().getField("logicalHeight").getInt(info));
    }

    public static void main(String[] args) throws Exception {
        if (!new java.io.File(args[0]).delete()) return;
        DataOutputStream out = new DataOutputStream(new FileOutputStream(FileDescriptor.out));
        int bitrate = args.length > 1 ? Integer.parseInt(args[1]) : 8000000;
        int fps = args.length > 2 ? Integer.parseInt(args[2]) : 60;
        int limit = args.length > 3 ? Integer.parseInt(args[3]) : 1920;
        while (true) {
            Rect screen = bounds();
            try {
                capture(out, screen, bitrate, fps, limit);
            } catch (IllegalArgumentException | IllegalStateException unsupported) {
                // Some hardware encoders reject portrait 1080p or high frame rates.
                if (fps <= 30 && limit <= 1280) throw unsupported;
                limit = Math.min(1280, limit);
                fps = Math.min(30, fps);
                bitrate = Math.min(3000000, bitrate);
            }
        }
    }

    private static void capture(DataOutputStream out, Rect screen, int bitrate, int fps, int limit) throws Exception {
        int width = screen.width(), height = screen.height();
        if (width <= 0 || height <= 0) throw new IllegalArgumentException();
        double scale = Math.min(1.0, (double)limit / Math.max(width, height));
        int w = Math.max(16, (int)Math.round(width * scale / 16) * 16);
        int h = Math.max(16, (int)Math.round(height * scale / 16) * 16);
        MediaFormat format = MediaFormat.createVideoFormat("video/avc", w, h);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
        format.setInteger(MediaFormat.KEY_BIT_RATE, bitrate);
        format.setInteger(MediaFormat.KEY_FRAME_RATE, fps);
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            format.setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, (float) fps);
        }
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
        format.setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 500000L);
        MediaCodec codec = MediaCodec.createEncoderByType("video/avc");
        try {
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
            Surface surface = codec.createInputSurface();
            try {
                VirtualDisplay mirror = null;
                try {
                    // Recent Android versions removed SurfaceControl.createDisplay.
                    mirror = (VirtualDisplay) DisplayManager.class.getMethod("createVirtualDisplay",
                            String.class, int.class, int.class, int.class, Surface.class)
                            .invoke(null, "DogCodes", w, h, 0, surface);
                } catch (ReflectiveOperationException unavailable) {
                    // Older builds expose only the layer-stack API.
                }
                if (mirror != null) {
                    try {
                        codec.start();
                        stream(codec, out, screen);
                    } finally { mirror.release(); }
                } else {
                    legacyMirror(codec, out, surface, screen, new Rect(0, 0, w, h));
                }
            } finally { surface.release(); }
        } finally { codec.release(); }
    }

    private static void legacyMirror(MediaCodec codec, DataOutputStream out, Surface surface,
                                     Rect screen, Rect target) throws Exception {
        Class<?> sc = Class.forName("android.view.SurfaceControl");
        IBinder display = (IBinder)sc.getMethod("createDisplay", String.class, boolean.class)
                .invoke(null, "DogCodes", false);
        try {
            sc.getMethod("openTransaction").invoke(null);
            try {
                sc.getMethod("setDisplaySurface", IBinder.class, Surface.class).invoke(null, display, surface);
                sc.getMethod("setDisplayProjection", IBinder.class, int.class, Rect.class, Rect.class)
                        .invoke(null, display, 0, screen, target);
                sc.getMethod("setDisplayLayerStack", IBinder.class, int.class).invoke(null, display, 0);
            } finally { sc.getMethod("closeTransaction").invoke(null); }
            codec.start();
            stream(codec, out, screen);
        } finally { sc.getMethod("destroyDisplay", IBinder.class).invoke(null, display); }
    }

    private static void stream(MediaCodec codec, DataOutputStream out, Rect screen) throws Exception {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        byte[] chunk = new byte[65536];
        long checked = System.nanoTime();
        while (true) {
            int index = codec.dequeueOutputBuffer(info, 500000);
            if (index >= 0) {
                ByteBuffer buffer = codec.getOutputBuffer(index);
                // Preserve MediaCodec access unit boundaries across USB and SSH.
                out.writeInt(info.size);
                if (info.size > 0) {
                    out.writeInt(screen.width());
                    out.writeInt(screen.height());
                }
                while (buffer.hasRemaining()) {
                    int count = Math.min(buffer.remaining(), chunk.length);
                    buffer.get(chunk, 0, count);
                    out.write(chunk, 0, count);
                }
                codec.releaseOutputBuffer(index, false);
                if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) return;
            }
            if (System.nanoTime() - checked >= 500000000L) {
                if (!screen.equals(bounds())) return;
                // A write also detects a closed viewer on a completely static screen.
                if (index < 0) out.writeInt(0);
                checked = System.nanoTime();
            }
        }
    }
}
