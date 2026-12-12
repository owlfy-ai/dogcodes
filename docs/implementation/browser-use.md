# Browser Use

Open **Browser** in the conversation sidebar. Enter an HTTP or HTTPS URL,
or select a loopback origin found in this conversation’s recent messages
and running terminal output. Suggestions omit paths and query strings.
Selecting an origin opens it on the conversation host.

## Agent access

Open **Browser access for Agent** and enable the project. The global switch
must also be on. A named profile needs an additional grant. Manual browsing
works independently of these grants. Enabling access supplies tools on the
next eligible turn. Disabling access blocks subsequent tool calls on existing
leases. Policy is stored in access.json under the browser profile root.

Choose a temporary or named profile before opening a page. To import a
sign-in, select a named profile, choose **Import sign-in**, select the file
format and enter a hostname. Review the destination and select the file.
Chrome, Safari and cookie JSON are supported. Only cookies matching the
specified host are imported. Remote conversations use isolated profiles.

## Viewing and control

Tabs use independent Chromium sessions. The service permits four live
pages across conversations. A named profile can only be open once.
The Agent works on the active tab. Switches invalidate element references.
Take control to type or click, then return control to allow Agent actions.
Preset dimensions, rotation, zoom and the preferred color scheme change the
emulated viewport. The floating panel stays inside the desktop window.

On a paired phone, open **Browser** from the conversation menu.
The host streams changed frames with browser_watch. Compatible hosts
advertise browser_control for navigation, tab management, takeover, taps,
vertical scrolling and keyboard input. Older streaming hosts remain view-only.
The paired API excludes profile changes, imports and Agent access settings.
After a transport change the phone subscribes again without replaying inputs.

## Verification

Run the agent-core browser_use tests, including ignored Chromium cases on
a host with Chromium installed. The desktop paired_browser_subscription
test exercises the paired command allowlist and a live page. In the mobile
repository, browser_view_page_test.dart checks command targeting, text
input and stale frames after a connection change. For native discovery,
set DOGCODES_TEST_BROWSER_TOO=1 with the agent-tape native_phone_tool_discovery
fixture to require both tool catalogs.
