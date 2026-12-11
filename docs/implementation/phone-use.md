# Phone Use

Open **Device** from a conversation's header. Choose a simulator on the
project's execution host and select **Start** if it is stopped. Closing the
sidebar stops the viewer. Use **Detach device** to clear the conversation's
selection or **Power off simulator** to stop the simulator.

Click or drag on the display and type into the focused simulator. The toolbar
also exposes navigation, rotation, screenshots, recording, and device tools.
A screenshot can be attached to the conversation. The tools menu can inspect
the current accessibility tree, list and launch apps, install a project-relative
`.app` or `.apk` build, open an HTTP(S) URL, and change appearance.

## Host setup

- iOS needs macOS, Xcode, an installed iOS runtime, and a simulator. For input
  and live video, select **Set up iOS input** on an Apple silicon host with
  Node.js 20 or newer. This installs the pinned Expo `serve-sim` helper on the
  execution host. Its control server binds to that host's loopback interface.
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
to allow it again. Finishing or stopping a turn revokes its tool lease. Device
selections and agent permissions belong to the current conversation for the
life of the service.

The paired-owner workspace API also advertises `phone_use`. Like the desktop
sidebar, requests are scoped to a task and use the project's execution host.

## Verification

Run `cargo test --locked -p agent-core phone_use:: --lib` for device-discovery,
frame parsing, and agent-permission tests. The ignored `live_simulators` test
uses a booted test iOS simulator (set `DOGCODES_TEST_IOS_UDID`) and a disposable
Android AVD (set `DOGCODES_TEST_ANDROID_AVD`). It synchronizes with real SDKs,
sends gestures and shuts down its test AVD. To use a separately provisioned
compatible Expo helper, set `DOGCODES_PHONE_IOS_TOOL_PATH` to its Node entry
point on the execution host.
