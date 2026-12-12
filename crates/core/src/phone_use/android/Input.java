// Persistent Android input for the device panel. Runs as the authorized adb
// shell, which may inject input, and reads one command per line:
//   d X Y | m X Y | u X Y   touch down, move, up at screen pixels
//   k CODE                  press and release a key code
//   t HEX                   type the UTF-8 text, hex encoded, with the virtual keyboard map
// Every command is answered on its own line with "ok" or "err MESSAGE".
// `adb shell input` starts a new runtime for each event; this one starts once.
import android.os.Build;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Method;

public final class Input {
    // InputManager.INJECT_INPUT_EVENT_MODE_ASYNC: events keep their order in the dispatcher.
    private static final int ASYNC = 0;
    private static Object manager;
    private static Method inject;
    private static long downTime;

    public static void main(String[] args) throws Exception {
        // The class is already loaded; remove it before accepting any input.
        if (!new File(args[0]).delete()) return;
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), true, "UTF-8");
        Class<?> type = Class.forName(Build.VERSION.SDK_INT >= 34
                ? "android.hardware.input.InputManagerGlobal"
                : "android.hardware.input.InputManager");
        manager = type.getDeclaredMethod("getInstance").invoke(null);
        inject = type.getMethod("injectInputEvent", InputEvent.class, int.class);
        KeyCharacterMap keys = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, "UTF-8"));
        out.println("ready");
        String line;
        while ((line = in.readLine()) != null) {
            String reply;
            try {
                reply = handle(line.split(" "), keys) ? "ok" : "err The device rejected the input.";
            } catch (Throwable error) {
                reply = "err " + String.valueOf(error).replace('\n', ' ');
            }
            out.println(reply);
        }
    }

    private static boolean handle(String[] command, KeyCharacterMap keys) throws Exception {
        long now = SystemClock.uptimeMillis();
        switch (command[0]) {
            case "d":
            case "m":
            case "u": {
                int action;
                if (command[0].equals("d")) {
                    downTime = now;
                    action = MotionEvent.ACTION_DOWN;
                } else {
                    action = command[0].equals("m") ? MotionEvent.ACTION_MOVE : MotionEvent.ACTION_UP;
                }
                MotionEvent event = MotionEvent.obtain(downTime, now, action,
                        Float.parseFloat(command[1]), Float.parseFloat(command[2]), 0);
                event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
                try {
                    return send(event);
                } finally {
                    event.recycle();
                }
            }
            case "k": {
                int code = Integer.parseInt(command[1]);
                return send(key(now, KeyEvent.ACTION_DOWN, code)) && send(key(now, KeyEvent.ACTION_UP, code));
            }
            case "t": {
                KeyEvent[] events = keys.getEvents(new String(hex(command[1]), "UTF-8").toCharArray());
                if (events == null) throw new IllegalArgumentException("Text the keyboard cannot type");
                for (KeyEvent event : events) {
                    if (!send(KeyEvent.changeTimeRepeat(event, now, 0))) return false;
                }
                return true;
            }
            default:
                throw new IllegalArgumentException("Unknown command");
        }
    }

    private static KeyEvent key(long now, int action, int code) {
        return new KeyEvent(now, now, action, code, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0,
                InputDevice.SOURCE_KEYBOARD);
    }

    private static byte[] hex(String text) {
        byte[] bytes = new byte[text.length() / 2];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) Integer.parseInt(text.substring(i * 2, i * 2 + 2), 16);
        }
        return bytes;
    }

    private static boolean send(InputEvent event) throws Exception {
        return (Boolean) inject.invoke(manager, event, ASYNC);
    }
}
