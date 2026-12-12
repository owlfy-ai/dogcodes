# Phone Use

Open **Device** from a conversation's header. The sidebar lists the iOS
simulators and Android emulators on the project's execution host, with their
release and whether they run. **Open** shows a running one and **Start** boots
a stopped one. Closing the sidebar stops the viewer. **All devices** clears the
conversation's selection and returns to the list; **Power off simulator** in the
device's menu stops the simulator. The list's switch allows Agent control.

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
- Android needs Android SDK Platform-Tools and an AVD. Starting a stopped AVD
  also requires Android Emulator. Set `ANDROID_HOME` if the SDK uses a custom
  path. Add `ffmpeg` to the host's `PATH` for the live video preview.
- Screenshot preview stays available while video starts or if its helper
  is unavailable. The desktop retrieves frames from the same SSH execution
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
sidebar, requests are scoped to a task and use the project's execution host.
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

The ignored `live_checks::preview_timings` test prints preview timings for
`DOGCODES_TEST_PERF_DEVICE` (`ios:<udid>` or `android:<serial>`). Measured on
an M-series Mac with local simulators, December 2026:

| | iOS Simulator | Android Emulator (API 37) |
| --- | --- | --- |
| First frame (screenshot) | 2.0–3.0 s | 3.7 s |
| First stream frame | 5.7–9.1 s | Only after the screen changes |
| Action to changed frame, median (min–max) | 0.61 s (0.46–0.64 s) | 1.2 s (0.40–4.7 s) |
| New frames per second while scrolling | 4.2 | 4.8 |

The preview reads at most 12 JPEG frames per second. New frames per second
count only frames that differ, so they depend on how often the gestures
change the screen. Android's H.264 stream holds each frame until the next one
starts, so a still screen produces no stream frame and the preview falls back
to a screenshot. After an animation, the stream can show the frame before the
last one for up to 2 seconds. Input from one conversation delays that
conversation's preview reads until it finishes.
