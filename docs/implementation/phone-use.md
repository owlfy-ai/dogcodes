# Phone Use

Open **Device** from a conversation's header. The sidebar lists the iOS
simulators and Android emulators on the project's execution host, with their
release and whether they run. **Open** shows a running one and **Start** boots
a stopped one. Closing the sidebar stops the viewer. **All devices** clears the
conversation's selection and returns to the list; **Power off simulator** in the
device's menu stops the simulator. The list's switch allows Agent control.

Use **Device host** to follow the project, select this computer, or select
a connected SSH target. Switching hosts clears the selection and revokes
Agent control. Installing a project file requires the device and workspace
to share a host. **Device dependencies** lists the detected tools and can
install the pinned agent-device version on the selected host.

Device tabs keep shortcuts to previously selected devices. Switching tabs
changes the active device for the conversation, including its Agent. A
shortcut does not hold a background preview or a manual control lease.
Closing a tab leaves the device running. **Float panel** opens a movable,
resizable panel inside the desktop window.

On a physical Android phone, filling a field or entering non-ASCII text
requires explicit permission for the test keyboard from the device menu.
The grant expires when the selection changes. Disabling it stops the helper
session. It does not uninstall a keyboard package from Android.

The open device is shown in a phone frame. Click or drag on the display and
type into the focused simulator. The control bar beside it holds Home (and Back
and Recents on Android), rotation, appearance, screenshots, recording, and
device tools. `apps/desktop/phone-panel-fixture.html` previews these states
with sample devices.
A screenshot can be attached to the conversation. The tools menu can list the
elements on screen, list and launch apps, install a project-relative `.app` or
`.apk` build, open an HTTP(S) URL, and change appearance, text size,
accessibility settings, the simulated location and app permissions, or send an
iOS test notification. The text size and accessibility menus read the device
first and mark its current values.

## Host setup

- iOS needs macOS, Xcode, an installed iOS runtime, and a simulator. For input
  and live video, select **Set up iOS input** on an Apple silicon host with
  Node.js 20 or newer. This installs the pinned Expo `serve-sim` helper on the
  execution host. Its control server binds to that host's loopback interface.
  With Node.js 22.12 or newer it also installs Callstack's `agent-device`
  0.21.41 for element trees inside apps. Preparing the inspector on a new host builds an
  XCUITest runner, which takes about two minutes and adds a runner app to the
  simulator.
- Android needs Android SDK Platform-Tools and an authorized phone or AVD.
  Starting a stopped AVD also requires Android Emulator. Set `ANDROID_HOME`
  for a custom SDK path. The desktop uses WebCodecs to decode H.264 from
  `screenrecord` or the iOS helper's AVCC endpoint. Only the Android JPEG
  fallback for `screenrecord` needs `ffmpeg`.
- When a physical phone lacks `screenrecord` or cannot start it, the desktop
  tries a bundled `MediaCodec` helper over authorized ADB. It mirrors the
  default display onto an encoder surface through `DisplayManager`, with
  `SurfaceControl` as a fallback for older Android versions. Hardware that
  rejects the requested settings gets a second attempt at up to 1280 pixels,
  30 fps and 3 Mbps. Availability depends on OS version and vendor.
  The longest encoded side is capped at 1920 pixels. The stream carries
  logical screen dimensions separately so touch coordinates stay accurate.
  A change of logical dimensions recreates the encoder. Protected content
  may appear black. No audio is captured.
- Android helpers run via `app_process` as the shell user and remove their
  temporary DEX before processing. No APK is installed for streaming.
  Incompatible viewers or devices use JPEG or PNG preview. To rebuild the
  checked-in DEX files, set `ANDROID_HOME`, install
  platform 36 and build-tools 36.0.0, then run
  `sh crates/core/src/phone_use/android/build.sh` with a JDK on PATH.
- An iOS screenshot covers slow video startup. If no picture is decoded
  within 25 seconds on iOS or 12 seconds on Android, the panel switches to
  still frames. Reopening the panel retries video. The desktop retrieves frames from the same SSH execution
  target connection it uses to run agents. A development server opened by a
  remote simulator must be reachable from that simulator's host.

## Agent control

Enable **Allow Agent control** in the device menu before starting a turn.
Compatible agents receive the same `device_*` MCP tools on local and SSH
projects. **Take control** interrupts agent input and other conversations'
input on the same simulator. **Return to Agent** releases control. Other
conversations can keep viewing the simulator while you control it.

`device_snapshot` lists elements with references such as `e1@12` alongside
their labels, values and positions. To tap an element, pass its full reference
from the latest snapshot to `device_action`. Inspect again after input from any
conversation on the same device.

`device_find` matches elements by exact text, identifier or role, and
`device_wait` repeats it until a match appears, or with `absent` until none
remains in a complete tree. A tree with truncated fields or omitted elements
never counts as the element being gone. A wait ends at once when you take
control or turn off **Allow Agent control**, and does not start while you are
in control.

Android reads the full uiautomator tree. On iOS, the `serve-sim` preview helper
reads the home screen tree and provides limited results within apps. To read
an app's full tree, choose **Prepare app inspection** in the Device panel or
call `device_action` with `type: "prepareInspector"` and the bundle ID. This
opens the app and starts the XCUITest reader. Subsequent snapshots read the
prepared app without opening another app. If the reader is unavailable, use
a screenshot and coordinates. Detaching the last conversation stops the
simulator's preview helper and releases its reader. The app stays open.

Agents can also change test settings: text size, location, app permissions,
reduce motion, increase contrast, reduce transparency, borders and VoiceOver on
iOS, the network on Android, and send an iOS push notification.
`device_close` with `shutdown` also powers the simulator off. The iOS
accessibility switches and notification permission use the iOS helper; the
Android Emulator cannot clear a location, only set another. Finishing or stopping a turn revokes its tool lease. Device
selections and agent permissions belong to the current conversation for the
life of the service.

The paired-owner workspace API also advertises `phone_use`. Like the desktop
sidebar, requests are scoped to a task and use the selected device host.
The phone's Device page refreshes the simulator inventory and frames after a
reconnect. It never replays an operation submitted on the previous connection.

## Verification

Run `cargo test --locked -p agent-core phone_use:: --lib` for device-discovery,
frame and element parsing, and agent-permission tests. The ignored
`live_elements_and_settings` test needs an already booted iOS simulator
(`DOGCODES_TEST_IOS_UDID`) and a running Android emulator
(`DOGCODES_TEST_ANDROID_SERIAL`). It taps elements on both, including one
inside the iOS Settings app, and sets each test setting, then turns it back.
`DOGCODES_PHONE_IOS_READER_PATH` and `DOGCODES_PHONE_IOS_READER_STATE` point
it at a separately installed `agent-device` and its state folder. The ignored `live_simulators` test
uses a booted test iOS simulator (set `DOGCODES_TEST_IOS_UDID`) and a disposable
Android AVD (set `DOGCODES_TEST_ANDROID_AVD`). It synchronizes with real SDKs,
sends gestures and shuts down its test AVD. To use a separately provisioned
compatible Expo helper, set `DOGCODES_PHONE_IOS_TOOL_PATH` to its Node entry
point on the execution host.

The ignored `mcp::tests::ios_automation_roundtrip` and
`android_automation_roundtrip` tests drive the `device_*` tools end to end. On
iOS it prepares Settings, long-presses and pinches, fills the search field by
element reference, waits until the field reads back the exact text, and checks
that taking control and revoking agent access each end a pending wait.

## Remote H.264 quality

Remote viewers share a bandwidth estimate per execution host. At startup
and approximately every 12 seconds during playback, the service times a
96 KiB sample over the same SSH target connection. The timer starts at the
first byte. Two consistent lower readings reduce quality. Three higher ones
raise it. A tier change restarts capture and can briefly interrupt video.
Local viewers do not send these probes.

| Transfer time | Target bitrate | Target fps | Long edge |
| --- | ---: | ---: | ---: |
| Up to 95 ms | 4 Mbps | 60 | 1600 px |
| 96 to 240 ms | 1.6 Mbps | 30 | 1280 px |
| Over 240 ms or 1.2 s probe timeout | 0.6 Mbps | 20 | 800 px |

Remote Android starts with the bundled encoder. If it cannot run,
`screenrecord` uses the selected bitrate at the device's own dimensions.
The iOS helper takes the tier at launch. The desktop remains on the
existing authenticated SSH transport. A loopback SSH test verifies
configuration, key frame, and JPEG fallback delivery. Tier changes have
unit coverage. The test does not model real WAN congestion or packet loss.

## December 2026 WebKit comparison

A DogCodes debug build mounted the real PhonePanel in an isolated WKWebView.
The comparison loaded the stream client and canvas sink from t3code
`ec00ae1758` in that same window. Both read from the same Expo 0.14.6 helper,
using 738×1600 AVCC video on the iOS 27 simulator. During each paired run
the same desktop touch commands performed eight alternating drags in Settings.
Only runs where the window stayed visible were counted.

| Viewer | Warm first video draw | Canvas draws/s during scrolling |
| --- | ---: | ---: |
| DogCodes | 247 ms, 67 ms | 51.2, 50.2 |
| t3 stream client | 45 ms, 52 ms | 51.1, 50.5 |

DogCodes times include mounting the panel and retrieving its session.
The t3 measurements start at client creation and exclude the rest of the t3
application. The rates count canvas draws including repeated pictures.
A separate six-drag trial with each client's own input path detected changes
in a downsampled screen region, but residual scroll motion could trigger the
detector before an input took effect. This does not establish touch latency.

Starting from a booted simulator with a cold helper, the updated panel drew
video in 3.70–4.03 s in repeat runs. The pinned helper now starts directly
in streaming mode, avoiding optional capability setup. This mode depends on
the pinned package's internal worker flag. Recheck video, HID, launch and
cleanup when upgrading. An already running helper can resume while the full
simulator and Android device list is loading.

The Android 12 USB phone and API 37 emulator both produced H.264 configuration
and IDR samples with the high and low encoder settings. The phone test sent
no inputs. Other manufacturers and OS variants remain unverified.

## Earlier H.264 desktop measurements

On macOS, a debug DogCodes build with an isolated profile mounted the real
PhonePanel in WKWebView. Timings begin at panel mount after device selection,
include inventory refresh and end at the first Tauri packet or canvas draw.
The iOS simulator was already booted. The warm run reused the same input
helper. These figures are one local run, December 2026.

| Target | First packet | First video draw | Canvas draws/s |
| --- | ---: | ---: | ---: |
| iOS, cold helper | 10.23 s | 10.25 s | — |
| iOS, warm helper | 1.47 s | 1.48 s | 48.8 |
| Android emulator, API 37 | 1.70 s | 1.72 s | 42.8 |
| Android phone, API 31 over USB | 1.97 s | 1.98 s | 49.0 |

The iOS cold run showed a screenshot after 5.15 s. Simulator rates cover
eight alternating drags in Settings via the desktop touch command. The phone
ran passively for six seconds, drawing 294 frames at 864×1920 with a logical
screen of 1020×2250. Counts include repeated pictures. They measure calls
to draw decoded frames, not display refresh or touch-to-photon latency.

## Still image fallback benchmarks

The ignored `live_checks::preview_timings` test measures the fallback path for
`DOGCODES_TEST_PERF_DEVICE` (`ios:<udid>` or `android:<serial>`). Measured on
an M-series Mac with local simulators, December 2026:

| | iOS Simulator | Android Emulator (API 37) |
| --- | --- | --- |
| First frame (screenshot) | 2.0–3.0 s | 3.7 s |
| First stream frame | 5.7–9.1 s | Only after the screen changes |
| Action to changed frame, median (min–max) | 0.61 s (0.46–0.64 s) | 1.2 s (0.40–4.7 s) |
| New frames per second while scrolling | 4.2 | 4.8 |

The table above is the earlier baseline. The fallback pump samples changing
images at up to 30 Hz, shares the latest frame across viewers, and omits
unchanged images. A live frame can preempt a slower screenshot. Android
`screenrecord` can hold the last frame until the screen changes again. After
500 ms without video the viewer checks the screen directly. Local Android
emulators use raw capture and host JPEG encoding when possible. Full screenshots
and agent captures remain PNG.

On an Apple M3 Max with a headless API 37 AVD and host GPU acceleration, the
same-session timing test gave these results before and after the latest changes.

| Service measurement | Before | After |
| --- | ---: | ---: |
| First preview image | 2.28 s | 0.61 s |
| Median action to changed frame, six actions | 486 ms | 151 ms |
| Changed frames/s over five seconds scrolling Settings | 18.2 | 26.8 |
| Requested polling interval | 50 ms | 33 ms |

These measure service responses, including image encoding, before WebView
painting. A changed image digest can also reflect an encoder change.
Renderer choice matters. Local Apple Silicon launches request the host GPU.
Other targets keep their configured renderer.

The ignored `passive_android_preview` test requires `DOGCODES_TEST_ANDROID_SERIAL`.
It sends no input. On a USB Android 12 device without `screenrecord` it received
35 captures in six seconds including startup, with a first frame at 0.88 s.
JPEG payloads averaged about 165 kB versus 1.99 MB for a PNG sample. The
capture count includes identical images and does not measure display FPS.

On the dedicated iOS 27 Simulator the final run measured a 1.91 s first
screenshot, 7.28 s to live video, 350 ms median action to changed frame and
12.6 changed frames/s. The first run before the local screenshot and input
changes measured 3.34 s, 18.08 s, 790 ms and 13.2 changed frames/s respectively.
Helper startup varies with warm caches and host load.
