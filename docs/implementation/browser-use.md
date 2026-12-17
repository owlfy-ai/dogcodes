# Browser Use

Open **Browser** in the conversation sidebar. Enter an HTTP or HTTPS URL,
or select a loopback origin found in this conversation’s recent messages
and running terminal output. Suggestions omit paths and query strings.
Selecting an origin opens it on the conversation host.

## Browser engine

On first desktop launch DogCodes downloads the matching CEF minimal
archive from [the CEF distribution server](https://cef-builds.spotifycdn.com/).
The desktop embeds a small launcher. It checks the download length and
pinned SHA-256 before extracting the runtime into browser-profiles/runtime.
A partial file can resume. Download and installation do not start Chromium.
Open the Browser tab to see progress or retry after failure.

Local desktop navigation, Agent browser tools and automated UI acceptance
require the built-in CEF browser. If CEF is unavailable, finish installation
or retry from the Browser tab. An existing system-browser page cannot migrate
engines. Use a new tab for CEF.

For Web, Electron renderer and Rust/Tauri frontend checks, serve the frontend
separately and use `dogcodes_browser` to inspect and interact with the preview.
Automatic checks use private CEF pages. A failed preview does not trigger
desktop control. Report any unverified native behavior separately.

Temporary CEF contexts use in-memory storage and a mock keychain. Named
profiles use a separate cef directory and the DogCodes Browser Safe Storage
service on macOS. System Chromium credentials are not needed for setup.

**Install / update** downloads Chrome Headless Shell from Google on demand.
DogCodes pins the version, archive size and SHA-256 for each platform in
apps/desktop/src-tauri/src/browser_component.rs. Update those values together
when shipping a new engine. The installer checks the archive and launches
an isolated test browser before switching versions. Close tabs using the
fallback before updating or uninstalling it. Uninstalling preserves profiles.

For SSH conversations, use **More → Browser engine**
to check the host. Install Chrome or Chromium on that host and reload the
check. Remote checks never install software.

## Agent access

Compatible agents receive browser tools by default, including for named
profiles. An agent can interact with sites signed in to the active profile.
Explicit restrictions in `access.json` under the browser profile root still
apply to the global, project and profile scopes. Manual browsing is independent
of Agent access.

Choose a temporary or named profile before opening a page. To import a
sign-in, select a named profile, choose **Import sign-in**, select the file
format and enter a hostname. Review the destination and select the file.
Chrome, Safari and cookie JSON are supported. Only cookies matching the
specified host are imported. Remote conversations use isolated profiles.

## Marking a page in the sidebar

Choose the pointer in the address bar. Use Select (V) to inspect the
element under the cursor, Region (R) to drag a rectangle, Draw (D) to mark
a screenshot with one or more strokes, or Erase (E) to remove a target or
stroke. With manual control you can scroll before making a selection.
Enter a note next to the selection and press Enter to attach it. Escape
clears the selection and a second Escape returns to browsing.

In local Fit mode at 100% the picker runs in the main frame of
the visible CEF page. The native surface stays mounted. An isolated CDP
world owns a closed shadow root and a controller retained by Rust. The
input activity signal cannot invoke desktop commands.
The renderer hit-tests and redraws the selected DOM node locally, including
during scrolling and animation. Regions and ink use document coordinates.
A selection does not follow a replacement node or enter child frames.

While the picker is open the desktop checks the controller every 120 ms.
Only a confirmed attachment triggers a crop. The overlay hides its controls
before capture, leaving any ink in the image. Navigation, tab changes and
control release dispose of the controller. Session IDs guard against late
cleanup. An isolated world shares the document with the site. Do not enter
secrets in a note on an untrusted page.

Device emulation, custom zoom and remote
sessions use the desktop overlay on preview images. The device icon opens
the viewport controls. Start recording from More.

## Locating and acting on elements

Call `browser_snapshot` with no arguments to start a new snapshot. Pass
`nextOffset` back as `offset` to read another page of the same snapshot.
Each page contains up to 220 rows. A fresh snapshot invalidates previous
references. The service retains up to 20,000 rows and reports `incomplete`
if the limit is reached or a frame tree cannot be read. Use `parentRef`
and `frameRef` to follow the hierarchy. Optional bounds use CSS pixels
relative to the containing document.

Prefer a reference for `browser_click`. The service checks stability,
hit testing and disabled controls before dispatch. Coordinate clicks
target a position directly. After actions with side effects, inspect
the result with a fresh snapshot or screenshot. A successful input
dispatch alone cannot establish that a site saved a change.
Chromium attaches separate iframe targets and stores each reference with
its CDP session and outer frame chain. Clicking inside a remote frame
checks the target locally and checks each enclosing iframe for occlusion.
Re-read the snapshot when a frame navigates or detaches. Rotated iframe
targets and inaccessible shadow content have limited support.

### Agent tools

| Task | MCP calls |
| --- | --- |
| Inspect the active page | `browser_status`, `browser_snapshot`, `browser_screenshot` |
| Manage pages | `browser_navigate`, `browser_tabs`, `browser_resize`, `browser_close` |
| Interact | `browser_click`, `browser_hover`, `browser_drag`, `browser_scroll` |
| Edit | `browser_type`, `browser_key`, `browser_fill`, `browser_select`, `browser_upload` |
| Synchronize | `browser_wait_for`, `browser_dialog` |
| Inspect runtime behavior | `browser_console`, `browser_network`, `browser_evaluate` |
| Record a demonstration | `browser_record` |

Use `browser_tabs` to list, create, switch or close accessible tabs.
Waits check a top-level CSS selector, visible text or both, with a maximum
15 second timeout. The wait releases the page lock between probes and
stops if control, permissions or the active tab changes. Drag endpoints
must fit in the same viewport. Click accepts a button and click count.
Scroll accepts deltaX and a reference to a scroll container.

Upload takes a base name and up to 48,000 base64 characters of inline
file data. Local filesystem paths are rejected. Evaluation requests
Chromium's side-effect check on HTTP(S) pages and limits serialized output
to 32 KiB. Console and HTTP summaries keep the most recent 100 items each.
The network log excludes request bodies, headers and query parameters.
Treat console messages, path segments and expression results as potentially
sensitive. Common credential labels are redacted in console output, but
arbitrary application secrets cannot reliably be identified.

## Viewing and control

Tabs use independent Chromium sessions. The service permits four live
pages across conversations. A named profile can only be open once.
The Agent works on the active tab. Switches invalidate element references.
Local CEF tabs share control automatically. Agent activity keeps the native
surface visible. The renderer reports only input categories from trusted
events in an isolated world. Matching signals during CDP input dispatch
are ignored. New Agent mutations wait for 750 ms of quiet after a click or
scroll and 2 seconds after text entry. Drags, IME composition, editing the
address bar and picking elements extend the hold. Reads remain available.
The wait releases the page lock and rechecks the tab, access and turn.
After 5 seconds of continued activity the call returns a retryable error.
Commands already dispatched are not interrupted.

SSH previews and paired phone users still use explicit takeover and release.
Preset dimensions, rotation, zoom and the preferred color scheme change the
emulated viewport. The floating panel stays inside the desktop window.

In streamed previews the panel forwards pointer presses, movement,
releases, button identity and click counts. Adjacent unsent moves
coalesce and wheel deltas accumulate on both axes. Use the system
copy shortcut to copy selected text and paste to insert plain text.
Escape cancels the picker or goes to the page. Use Cmd/Ctrl+F to search, Enter for
the next occurrence and Shift+Enter for the previous one. Page actions
also offer screenshot export and attachment to the composer.

The visible desktop panel records at a target of 30 fps with pointer
feedback. Recording stops after two minutes or as the clip approaches
the 24 MiB limit. The user chooses the export destination. An Agent
recording request remains pending until the panel acknowledges it.
Poll `browser_record` without arguments to check actual recording state.

Chromium supplies JPEG frames via CDP screencast. Viewers drive
acknowledgements so a hidden panel stops requesting new frames.
The service keeps only the latest frame and skips unchanged image
payloads when the desktop supplies the last sequence number. The Tauri
response carries a JSON header, LF and optional binary JPEG. Explicit
screenshots, initial images and fallback captures use Page.captureScreenshot.
On SSH the transport drains partial packets across samples and pipelines
title and history requests separately from frame delivery.

The Chromium host runs separately from the desktop UI and talks to the
daemon through inherited pipes. It forwards DevTools commands to the
embedded page. In the normal fit mode, manual input goes directly to a
native window. macOS uses a borderless panel aligned with the sidebar.
Windows and X11 use the desktop window as the native parent. Native
Wayland surfaces need a separate implementation. The host hides the
window when placement updates stop. Custom viewport emulation, remote
viewing and recording use CDP images from the
same target. SSH sessions continue to run Chromium on the SSH host.

On a paired phone, open **Browser** from the conversation menu.
The host streams changed frames with browser_watch. Compatible hosts
advertise browser_control for navigation, tab management, takeover, taps,
vertical scrolling and keyboard input. Older streaming hosts remain view-only.
The paired API excludes profile changes, imports and Agent access settings.
After a transport change the phone subscribes again without replaying inputs.

## Verification

To check local Agent navigation and acceptance with the installed CEF engine,
set `DOGCODES_TEST_CEF_PROFILES` to the desktop's `browser-profiles` directory.
The tests use temporary pages and local fixtures.

```sh
cargo test --locked -p agent-core --lib -- --ignored --test-threads=1 acceptance_uses_installed_cef embedded_agent_yields_and_resumes
```

Run the agent-core browser_use tests, including ignored Chromium cases on
a host with Chromium installed. The desktop paired_browser_subscription
test exercises the paired command allowlist and a live page. In the mobile
repository, browser_view_page_test.dart checks command targeting, text
input and stale frames after a connection change. For native discovery,
set DOGCODES_TEST_BROWSER_TOO=1 with the agent-tape native_phone_tool_discovery
fixture to require both tool catalogs.

The Chromium regression fixture exercises covered and disabled buttons,
focus, nested controls, pagination, stale references, pointer input and
static frame suppression. Run it with the rest of the browser suite.

```sh
cargo test --locked -p agent-core --lib browser_use:: -- --include-ignored --nocapture --test-threads=1
cargo test --locked -p desktop --lib paired_browser_subscription -- --ignored
(cd apps/desktop && node_modules/.bin/vitest run src/BrowserPanel.test.tsx)
```

Run `node scripts/browser-use-acceptance.mjs --cef` for a clean installation
and an isolated temporary Chromium tab. It downloads the real platform
archive. The scenario checks the install gate, navigation, screenshot,
page search, a CDP click and the native picker. It verifies a moving
element, note input, region capture, stroke erasure and pixels in the
exported attachment. It does not measure physical input latency.

The core animation test counts distinct JPEGs. For a native macOS check,
run `node scripts/browser-use-acceptance.mjs` from the repository root
with desktop dependencies installed and ports 14379 and 14380 available.
It builds the isolated review app and mounts the real panel with Tauri IPC.
Keep the window visible. The test checks recording, find, screenshots,
at least 30 distinct loaded images per second sampled at animation frames
and a click-to-pixel P95 of at most 100 ms over 30 clicks. It measures from
the browser command to the loaded image, excluding physical mouse and
monitor latency. The acceptance build uses temporary storage.
On macOS or Linux, add `--fallback` to download and verify the pinned engine
in that storage, force a failed primary launch, repeat the performance checks
and uninstall the fallback. This mode needs access to Google’s download host.

For an isolated SSH connection on a host with OpenSSH and Chromium, run
the following from the repository root. Omit the environment variable
for loopback without injected latency. This fixture does not simulate
packet loss or bandwidth limits.

```sh
cargo build --locked -p target-shim -p target-link --examples --bins
DOGCODES_TEST_SSH_ONE_WAY_MS=20 cargo test --locked -p target-link --test local_sshd browser_preview_from_an_ssh_execution_host -- --ignored --nocapture
```
