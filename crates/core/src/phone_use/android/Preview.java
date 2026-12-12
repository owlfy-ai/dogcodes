// Read-only Android preview for devices without screenrecord. Runs as the
// authorized adb shell, using the same screencap command as the PNG fallback.
import android.graphics.Bitmap;
import java.io.DataInputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;

public final class Preview {
    private static int word(DataInputStream in) throws Exception {
        return Integer.reverseBytes(in.readInt());
    }

    public static void main(String[] args) throws Exception {
        // The class is already loaded. Unlink before capturing anything, even if
        // the USB connection later drops and the shell cannot run its trap.
        if (!new java.io.File(args[0]).delete()) return;
        if (android.os.Build.VERSION.SDK_INT < 26) return;
        FileOutputStream out = new FileOutputStream(FileDescriptor.out);
        ByteArrayOutputStream jpeg = new ByteArrayOutputStream(256 * 1024);
        Bitmap bitmap = null;
        byte[] pixels = null;
        // The next capture can start while the previous JPEG is encoded.
        // A bounded pipe applies backpressure instead of queuing old frames.
        ProcessBuilder command = new ProcessBuilder("/system/bin/screencap");
        Process capture = command.start();
        try {
            while (true) {
                long started = System.nanoTime();
                try (DataInputStream input = new DataInputStream(capture.getInputStream())) {
                    int width = word(input), height = word(input), format = word(input);
                    if (width < 1 || height < 1 || width > 8192 || height > 8192 ||
                            width * height > 12000000 || (format != 1 && format != 2)) {
                        throw new IllegalStateException("Unsupported capture format");
                    }
                    word(input); // dataspace
                    if (bitmap == null || bitmap.getWidth() != width || bitmap.getHeight() != height) {
                        if (bitmap != null) bitmap.recycle();
                        bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                        bitmap.setHasAlpha(false);
                        pixels = new byte[width * height * 4];
                    }
                    input.readFully(pixels);
                    if (input.read() != -1 || capture.waitFor() != 0) return;
                }
                // At most one finite capture can outlive a broken ADB connection.
                capture = command.start();
                bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(pixels));
                jpeg.reset();
                if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 78, jpeg)) return;
                jpeg.writeTo(out);
                long remaining = 66 - (System.nanoTime() - started) / 1000000;
                if (remaining > 0) Thread.sleep(remaining);
            }
        } finally {
            capture.destroy();
        }
    }
}
