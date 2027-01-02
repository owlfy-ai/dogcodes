# Native window tests on macOS 14.4+

Use only with permission to test the desktop and a dedicated fixture executable. The host must have a separate application ID, use test data, and omit account, keychain, microphone, global shortcut and production network services. A temporary home alone does not isolate Keychain. Never inject this library into a normal application. The recorder uses ScreenCaptureKit for a single NSWindow owned by this process. It has no desktop, audio or other-process fallback.

Build with `sh build.sh /absolute/private/build-dir` and link the fixture against libdogframes.dylib there. Set up a hidden native window using the real renderer. From a worker thread with a running AppKit event loop, for each index from 0 through DOGCODES_REOPENS:

1. Create a fresh directory under DOGCODES_TEST_DATA named CASE-00, CASE-01, etc. Use the value of CASE and a two-digit index.
2. Call `void *dog_record(NSWindow *, const char *folder)` before revealing. Fail on NULL. Retain the window until recording stops. Report late=true if the window became visible before recording began.
3. Call `void dog_reveal(const char *folder)` immediately before the real show request when possible. Exercise a real control and assert the changed state. Call `int dog_stop(void *)` before closing. A negative result means capture failed. Check that close succeeded.
4. Write a receipt to stderr, e.g. `TEST settings 0 frames=20 late=false interaction=true closed=true`. Use the actual returned frame count and observed flags.

Run `python3 run.py /path/to/test-host --revision "$HEAD_SHA" --cases settings plugins --reopens 10` with Python 3.11+ and Pillow. Each case starts a fresh process. The private report directory contains original timestamped frames, hashes and per-open results. The runner checks for near-white or featureless content and insufficient evidence. It checks all frames if no reveal timestamp was provided. ScreenCaptureKit supplies changed frames at up to 60 Hz, so the absence of a captured flash cannot rule out every display artifact. Keep this evidence local. These results supplement code review and do not override delivery gates.
