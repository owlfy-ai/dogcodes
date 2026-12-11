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
  0.21.41 for element trees inside apps; its first snapshot on a host builds an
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
projects. Use **Take control** to interrupt agent input and **Return to Agent**
to allow it again.

`device_snapshot` lists the elements on screen as refs (`e1`, `e2`…) with their
labels, values and positions, and `device_action` can tap a ref from the latest
snapshot instead of coordinates. Android reads the full uiautomator tree. On
iOS, the `serve-sim` helper reads a full tree on the home screen, but many apps
report almost nothing through it. When the app in front is known, because the
Agent launched it or passed its bundle ID as `app`, `agent-device` reads that
app's complete tree through its XCUITest runner, as T3 does. Otherwise, or if
the reader is unavailable, the snapshot says so and the Agent falls back to a
screenshot and coordinates. Closing the device stops the reader's daemon and
runner; it does not quit the app.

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
