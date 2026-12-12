// Run only under an authorized adb shell. Mirror the default layer stack onto
// a non-secure encoder surface. No APK, audio capture or files containing frames.
import android.graphics.Rect;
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
        while (true) capture(out, bounds());
    }

    private static void capture(DataOutputStream out, Rect screen) throws Exception {
        int width = screen.width(), height = screen.height();
        if (width <= 0 || height <= 0) throw new IllegalArgumentException();
        double scale = Math.min(1.0, 1920.0 / Math.max(width, height));
        int w = Math.max(16, (int)Math.round(width * scale / 16) * 16);
        int h = Math.max(16, (int)Math.round(height * scale / 16) * 16);
        MediaFormat format = MediaFormat.createVideoFormat("video/avc", w, h);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
        format.setInteger(MediaFormat.KEY_BIT_RATE, 8000000);
        format.setInteger(MediaFormat.KEY_FRAME_RATE, 60);
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
        format.setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 500000L);
        Class<?> sc = Class.forName("android.view.SurfaceControl");
        IBinder display = (IBinder)sc.getMethod("createDisplay", String.class, boolean.class)
                .invoke(null, "DogCodes", false);
        try {
            MediaCodec codec = MediaCodec.createEncoderByType("video/avc");
            try {
                codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
                Surface surface = codec.createInputSurface();
                try {
                    sc.getMethod("openTransaction").invoke(null);
                    try {
                        sc.getMethod("setDisplaySurface", IBinder.class, Surface.class).invoke(null, display, surface);
                        sc.getMethod("setDisplayProjection", IBinder.class, int.class, Rect.class, Rect.class)
                                .invoke(null, display, 0, screen, new Rect(0, 0, w, h));
                        sc.getMethod("setDisplayLayerStack", IBinder.class, int.class).invoke(null, display, 0);
                    } finally {
                        sc.getMethod("closeTransaction").invoke(null);
                    }
                    codec.start();
                    stream(codec, out, screen);
                } finally { surface.release(); }
            } finally { codec.release(); }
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
