# Open-source computer-use execution-layer drivers vs. Cua Driver (state as of 2026-12-15)

Scope: the layer that observes (accessibility tree, screenshots) and operates (mouse/keyboard/semantic actions) a desktop, judged for embedding as a sidecar behind an MCP stdio proxy shared by many coding agents. Model quality is out of scope. GitHub figures (stars, push dates, releases) were pulled live through the GitHub API on 2026-12-15 unless noted otherwise.

## 1. Current state of Cua Driver (trycua/cua, libs/cua-driver)

### Takeaway
Cua Driver is very actively maintained. The Rust driver ships as `cua-driver-rs-v*` and has gone from v0.38.0 (2026-10-21) to v0.76.3 (2026-12-15), with several releases a week. It is MIT and fully standalone, and the Cua Cloud shutdown on 2026-10-18 did not affect it; Cua now points users of its deprecated packages to the Driver. The pinned v0.38.0 is about 38 minor versions behind. Two points matter most for dog.codes. On macOS, the supported embedding contract does not allow a sidecar to launch a raw `cua-driver serve` outside `CuaDriver.app` or an embedding host. And background delivery is strong on macOS, partial on Windows, and mostly refused on Linux.

### Cited Findings
**Release cadence and versions**
- The latest release is `cua-driver-rs-v0.76.3`, published 2026-12-15. 0.76.1 and 0.76.2 also came out the same day, and 0.73.1–0.73.7 came out Dec 5–8, plus nightlies. — [GitHub releases](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3)
- v0.38.0 (the version dog.codes pins) was published 2026-10-21. — [GitHub release cua-driver-rs-v0.38.0](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.38.0)
- The release notes say GitHub's "Pre-release" label is used only to stop the monorepo "Latest" pointer from moving. A plain SemVer is a stable release, published to npm and PyPI on stable channels. Assets are signed with Sigstore. — [v0.76.3 release notes](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3)
- Repo activity: 35,840 stars, MIT, Rust as the primary language, last push 2026-12-15. — [trycua/cua](https://github.com/trycua/cua)
- Artifact sizes for v0.76.3: macOS universal tarball 69 MB (a "universal-binary" variant is 43 MB), Linux x86_64 29 MB, Windows x86_64 31 MB, Python wheels 26–41 MB. It ships universal macOS, Windows x86_64/arm64 and Linux "preview" builds. — [v0.76.3 assets](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3)

**Product and licensing position after Cua Cloud**
- "Cua Cloud and Fleets ended on 18 October 2026." `on="cloud"`, `cua fleet`, `cua pools`, `FLEETS_TOKEN` and similar now fail with an error. Local sandboxes, your own AWS/GCP/Modal account, and Cua Spaces still work. The page does not list Cua Driver as shut down; it recommends Cua Driver as the replacement for `cua-computer`, `cua-computer-server`, `cua-agent` and `cua-core`. — [Cua docs: Cua Cloud ended](https://cua.ai/docs/cua-sdk/guides/cua-cloud-ended)
- Deprecated and no longer maintained: `cuabot` ("has known security issues… Do not run it"), `cua-computer`, `cua-computer-server`, `cua-agent`, `cua-core`, `cua-bench-ui`, and the xfce, Kasm and qemu Docker images. — [Cua docs](https://cua.ai/docs/cua-sdk/guides/cua-cloud-ended); [trycua/cua README](https://github.com/trycua/cua)
- The company's commercial focus has moved to Cua Spaces, a desktop app for macOS 26+, licensed FSL-1.1-MIT, with Pro at $18/mo and Teams at $30/seat/mo. The README says "Everything outside Cua Spaces and Cua Driver Bench is MIT-licensed… Cua Driver… The MIT parts never depend on the FSL parts." — [trycua/cua README](https://github.com/trycua/cua)
- License trap: Cua Driver Bench moved to FSL-1.1-MIT ("versions published before 11 Oct 2026… were MIT"). The optional `cua-perception` extension (OmniParser icon detector) is AGPL-3.0-only and is now "frozen: no new work". The README says the default MIT driver works without it. — [trycua/cua README](https://github.com/trycua/cua); [libs/cua-driver/README.md](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)

**Embedding and MCP model (relevant to a sidecar behind an MCP stdio proxy)**
- "Background computer-use driver for any agents. Speaks MCP over stdio." Interfaces: `cua-driver mcp` for MCP, a CLI, and typed SDKs (UniFFI Rust core, with Python and npm packages built from it). — [libs/cua-driver/README.md](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)
- Observations carry `snapshot_id` and `element_token`. `--text-only` swaps screenshots for a text note while leaving those IDs unchanged. If the daemon restarts, the stdio proxy keeps the MCP session alive, but the agent must re-read state before reusing snapshot IDs or element tokens. — [libs/cua-driver/README.md](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)
- macOS embedding contract: "Directly spawning a raw `cua-driver serve` outside `CuaDriver.app` without embedded mode is unsupported: it has no stable bundle identity for TCC attribution." The supported route is for the macOS app that owns the grants to use `EmbeddedCuaDriverHost` to spawn a private daemon. "A gateway, terminal, or unrelated helper must not spawn the daemon on the app's behalf." — [libs/cua-driver/README.md](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)

**Platform support and known limitations (official platform-support page)**
- Accessibility APIs: Windows UI Automation; macOS Accessibility (plus Quartz/HID and ScreenCaptureKit); Linux AT-SPI, plus X11/EWMH on X11. — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- Windows UIPI: "a lower-integrity process cannot inject input into a higher-integrity (elevated) app." Elevated targets refuse, and the `background_uipi_blocked` fixture is listed as an open evidence gap. Some background Chromium gestures are unproven. — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- macOS minimum, where sources conflict: the driver README says it "runs on macOS 14 or later". The platform-support page cites macOS 14 only for ScreenCaptureKit cursor exclusion. The v0.76.3 Python wheel is tagged `macosx_13_0_universal2`. The "macOS 13+" figure in dog.codes' brief therefore matches the wheel tag but not the README, which says 14+. — [driver README](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md); [platform support](https://cua.ai/docs/cua-driver/concepts/platform-support); [v0.76.3 assets](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3)
- macOS gaps: off-Space SwiftUI trees, keyboard commits to minimized windows, apps that accept only HID-tap input, and some background scroll and drag shapes. For off-Space windows the driver probes only the first 2,000 AX element ids, then returns `ax_window_unresolved`. — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- Linux: X11 is "Supported with toolkit limits". Native Wayland is opt-in (`CUA_DRIVER_RS_ENABLE_WAYLAND=1`); otherwise it routes through XWayland. Status by compositor:
  - Sway: supported with limits.
  - niri: supported with limits (≥25.08, no background input).
  - GNOME/Mutter: supported with limits; needs a bundled Shell helper and one Shell restart.
  - KDE/KWin: **Experimental**. Raw input works only in the foreground, and only with the optional KWin helper.
  - Hyprland/Omarchy: **Experimental**, with agent seats via a plugin.
  - Standard Wayland: "Ordinary clients cannot send raw input to unfocused, occluded windows. AT-SPI actions still work in the background."
  - On Wayland, captures report the cursor as `not_excluded`.
  - — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- Browser routes: trusted background clicks for Chrome/Edge on Windows and Chrome on macOS. Chrome on Linux X11 returns `browser_input_trust_unavailable`. Brave, Vivaldi, Opera and Arc are "Detected, not release-accepted". Tauri, WKWebView, WebKitGTK, Safari and Firefox get a clean refusal of browser routes and fall back to native AX plus pixels. — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- The cursor is not suppressed for off-workspace targets (Windows virtual desktops, Linux workspaces). The page gives no latency numbers. — [Cua platform support](https://cua.ai/docs/cua-driver/concepts/platform-support)
- Self-reported gaps in its own benchmark: a 50 ms pop-up flash on macOS, no background drag on macOS, Windows app activation, and Linux limits. — [Cua Driver Bench blog](https://cua.ai/blog/cua-driver-bench)

### Inferences
- Cloud risk is low for the Driver itself. The vendor has explicitly repositioned the Driver as the MIT, standalone surviving product, and it is the recommended migration target. The real risk is that business focus is now on FSL-licensed Spaces. That makes the MIT Driver a "loss-leader" whose roadmap may favor Spaces integration. The MIT license allows forking if needed.
- Staying on v0.38.0 means missing about 8 weeks of fixes at a several-releases-per-week pace. The ID and transport contract (snapshot_id, element_token, the proxy surviving daemon restarts) should be re-verified on upgrade.
- The macOS TCC embedding rule is the main sidecar constraint. dog.codes should either embed through `EmbeddedCuaDriverHost` inside the dog.codes .app, so grants attach to dog.codes, or rely on a user-installed `CuaDriver.app` daemon. A bare binary spawned by a proxy is officially unsupported.

### Gaps
- No official latency or per-call timing numbers for Cua Driver.
- Unpacked binary size was not measured; the 43–69 MB macOS and 29–31 MB Windows/Linux figures are compressed archive sizes.
- No public changelog diff from 0.38 to 0.76 was compiled. Individual release notes exist, but there is no aggregated list of breaking changes.

## 2. Other open-source drivers/harnesses: who exists and who is actively maintained

### Takeaway
Several projects shipped releases in December 2026:
- **Cross-platform:** Vercel Labs' **agent-desktop**, Apache-2.0 Rust, 29k stars, the closest like-for-like Cua Driver competitor. **iFurySt/open-computer-use** is MIT; its macOS runtime is mature, and its Go Windows and Linux runtimes are experimental.
- **Windows-only:** **CursorTouch/Windows-MCP** (MIT, Python).
- **macOS-only:** **openclaw/Peekaboo** (MIT, Swift).
- **Linux:** **agent-sh/computer-use-linux** (MIT, Rust, AT-SPI).
- **Full agents rather than drivers:** UFO and Agent S.

Several once-prominent options are archived or stale: browser-use/macOS-use, bytedance/UI-TARS-desktop, mediar-ai/terminator, mcp-server-macos-use and nut.js.

### Cited Findings
**Active as of December 2026**
- **vercel-labs/agent-desktop.** 29,047 stars, Apache-2.0, Rust, last push 2026-12-15. Recent releases: v1.4.1 (2026-12-09), v1.4.0 (2026-12-01), v1.3.1 (2026-11-13). It describes itself as "Computer use for AI agents: see and operate desktop apps on macOS, Windows, and Linux through the OS accessibility tree." — [GitHub](https://github.com/vercel-labs/agent-desktop); [releases](https://github.com/vercel-labs/agent-desktop/releases)
- **iFurySt/open-computer-use**, renamed from open-codex-computer-use; the old name redirects. 3,258 stars, MIT, Swift, last push 2026-12-13. Releases v1.1.1 to v1.1.7 between Oct 15 and Dec 10, 2026. It was "inspired by OpenAI's Codex Computer Use". — [GitHub](https://github.com/iFurySt/open-computer-use); [releases](https://github.com/iFurySt/open-computer-use/releases)
- **CursorTouch/Windows-MCP.** 12,943 stars, MIT, Python, last push 2026-12-14. Releases v0.8.5 (Aug) to v0.9.1 (2026-12-02). It claims "2M+ Users in Claude Desktop Extensions" and is listed in the MCP Registry. — [GitHub](https://github.com/CursorTouch/Windows-MCP)
- **CursorTouch/MacOS-MCP** (same team as Windows-MCP). 267 stars, MIT, Python, latest release v0.4.7 (2026-11-02). — [GitHub](https://github.com/CursorTouch/MacOS-MCP)
- **openclaw/Peekaboo**, formerly steipete/Peekaboo. 5,620 stars, MIT, Swift. Releases v4.9.5 to v4.9.12 between Oct 17 and Dec 13, 2026. — [GitHub](https://github.com/openclaw/Peekaboo)
- **agent-sh/computer-use-linux.** 1,050 stars, MIT, Rust, last push 2026-12-15. It describes itself as "semantic AT-SPI trees, screenshots, window targeting, and input across GNOME, KDE". — [GitHub](https://github.com/agent-sh/computer-use-linux)
- **browser-use/macos-harness** (1,033 stars, MIT, Python, pushed 2026-12-14) and **browser-use/windows-harness** (86 stars, MIT, pushed 2026-12-06). These are the "thinnest harness" from browser-use and replace the archived macOS-use. — [macos-harness](https://github.com/browser-use/macos-harness); [windows-harness](https://github.com/browser-use/windows-harness)
- **microsoft/UFO** (UFO² / UFO³ Galaxy). 10,242 stars, MIT, Python. Latest release v3.0.10 (2026-09-22). Last commits 2026-10-14 were security/CWE fixes. UFO² entered Long-Term Support in Apr 2025, and UFO³ Galaxy (Nov 2025) is "in active development". — [GitHub](https://github.com/microsoft/UFO); [releases](https://github.com/microsoft/UFO/releases)
- **simular-ai/Agent-S.** 13,190 stars, Apache-2.0, now with a Swift desktop app. Releases v0.3.13 to v0.3.20 (Dec 1–13, 2026). Agent S4 was released 2026-10-20. This is now an end-user agent app (macOS 14+, Windows 10/11) rather than an embeddable driver. — [GitHub](https://github.com/simular-ai/Agent-S)
- **Linux AT-SPI / KDE niche (small projects):** isac322/kwin-mcp (92 stars, MIT, Python, pushed 2026-12-15; KDE Plasma 6 Wayland, isolated KWin virtual sessions); ahmetadakli/kde-desktop-mcp (5 stars, Rust, AT-SPI + uinput + KWin scripting); linux-desktop-mcp (PyPI, AT-SPI2 + ydotool); deskwright (MCP + GNOME Shell extension); albilu/DesktopKit (GTK/GNOME, PyGObject). — [kwin-mcp](https://github.com/isac322/kwin-mcp); [kde-desktop-mcp](https://github.com/ahmetadakli/kde-desktop-mcp); [linux-desktop-mcp](https://pypi.org/project/linux-desktop-mcp/); [deskwright](https://pypi.org/project/deskwright/); [DesktopKit](https://github.com/albilu/desktopkit)
- **Anthropic reference implementation** (anthropics/claude-quickstarts/computer-use-demo). Still maintained: commits on 2026-10-23 and 2026-10-29. Execution is `xdotool` plus `gnome-screenshot`/`scrot` against an X11 `DISPLAY` inside Docker. It supports tool versions up to `computer_20251124` (adds `zoom`). — [computer.py](https://github.com/anthropics/claude-quickstarts/blob/main/computer-use-demo/computer_use_demo/tools/computer.py); [repo](https://github.com/anthropics/claude-quickstarts)
- **e2b-dev/desktop.** 1,587 stars, Apache-2.0, last release July 2026. A cloud Linux desktop sandbox SDK, not a local-host driver. — [GitHub](https://github.com/e2b-dev/desktop)
- **pywinauto.** 6,506 stars, BSD-3, last push 2026-11-08. A UIA/Win32 library, a possible building block rather than an agent driver. — [GitHub](https://github.com/pywinauto/pywinauto)

**Archived, stale or pivoted**
- **bytedance/UI-TARS-desktop is archived** (`archived: true`). It has 39,599 stars and is Apache-2.0. The last release was v0.3.1 (2026-10-08); before that, v0.3.0 (2025-11). Its local and remote "operators" (nut.js-based computer operator, browser operator) were part of this repo. — [GitHub](https://github.com/bytedance/UI-TARS-desktop)
- **browser-use/macOS-use is archived.** Last push 2025-03-05, 2,001 stars, MIT. — [GitHub](https://github.com/browser-use/macOS-use)
- **mediar-ai/terminator.** 1,681 stars, MIT, Rust. Last release v0.24.32 (2026-04-05); last commit 2026-06-02 ("publish Rust crates to crates.io"). Recent commits include SEO pages. The company's focus moved to the commercial "Mediar IDE (Cursor for Windows automation)", in public access since 01/09/26. — [GitHub](https://github.com/mediar-ai/terminator)
- **mediar-ai/mcp-server-macos-use.** 365 stars, license "NOASSERTION" (unclear), Swift, one release v0.1.0 (2026-03-10), last push 2026-09-30. — [GitHub](https://github.com/mediar-ai/mcp-server-macos-use)
- **ashwwwin/automation-mcp** (macOS, TypeScript, MIT). Last push 2025-06-11. — [GitHub](https://github.com/ashwwwin/automation-mcp)
- **nut-tree/nut.js.** Last push 2024-05-01, and the GitHub API reports no license. — [GitHub](https://github.com/nut-tree/nut.js)
- **xlang-ai/OpenCUA** (883 stars, MIT, last push 2026-05-25). A model, dataset and data-collection framework (AgentNet), not an execution driver; it was a NeurIPS 2025 Spotlight. — [GitHub](https://github.com/xlang-ai/OpenCUA)
- **microsoft/OmniParser** (25,682 stars, repo CC-BY-4.0, active 2026-11-25). A vision parser, not an input driver. Cua notes that its icon-detect model artifact is AGPL-3.0. — [OmniParser](https://github.com/microsoft/OmniParser); [Cua README licensing](https://github.com/trycua/cua)

### Inferences
- The only actively maintained, permissively licensed, cross-platform (Win/macOS/Linux) AX-tree drivers with an MCP stdio mode and a single native binary are **Cua Driver**, **agent-desktop** and **open-computer-use**. Of these, open-computer-use's Windows and Linux runtimes are self-described as experimental.
- UI-TARS-desktop and macOS-use should be dropped from consideration; terminator should be treated as at-risk.

### Gaps
- I did not find maintenance data for any OpenAI or Codex open-sourced driver. Codex Computer Use itself is a closed ChatGPT plugin.
- No primary source was found on whether nut.js moved to commercial or closed binaries; I only observed the absence of commits since 2024-05.

## 3. Execution-layer property comparison

### Takeaway
On execution-layer design, **agent-desktop** is the closest analogue to Cua Driver:
- Rust core with a per-OS `PlatformAdapter` (macOS AX, Windows UIA, Linux AT-SPI).
- Snapshot-scoped refs (`@snapshot:eN`), with `STALE_REF` and `AMBIGUOUS_TARGET` errors.
- Headless ref actions that do not move the pointer or take focus.
- MCP over stdio, plus a C library for in-process embedding.
- Archives about 2–5 MB, versus Cua's 29–69 MB.

**open-computer-use** has a mature, deeply engineered macOS background path (postToPid, SkyLight `sky_click`, AX semantic actions). Its Windows path (Go plus a PowerShell UIA bridge per call) and Linux path (Go plus D-Bus AT-SPI) are experimental. **Windows-MCP** is the most widely deployed Windows option but is Python and mostly foreground. **UFO²** is the only one with an OS-level isolated-desktop approach (PiP), but it is a full agent framework, not an embeddable driver.

### Cited Findings
**vercel-labs/agent-desktop** — [README](https://github.com/vercel-labs/agent-desktop)
- Platforms and APIs: "the AX API on macOS, UI Automation on Windows, or AT-SPI on Linux". One platform crate per binary, chosen at compile time behind the `PlatformAdapter` trait.
- Model: snapshot JSON with `snapshot_id` and a ref per element (e.g. `@s8f3k2p9:e8`). "Refs belong to their snapshot". UI changes yield `STALE_REF` or `AMBIGUOUS_TARGET`. `snapshot --skeleton` and `--root` support drill-down in dense apps.
- Background: "Headless by default. Ref actions use the accessibility API without moving the pointer or taking focus." There is a `--headed` flag.
- MCP: `agent-desktop mcp` serves 57 operational commands as stdio tools (`desktop_snapshot`, `desktop_click`…). A `--read-only` mode serves only non-mutating commands.
- Embedding: "ships as a CLI and a C library". Batch JSON is supported, with the caveat that batch text appears in process arguments.
- Install via npm (native binaries for x64 and ARM64) or brew.
- Release asset sizes, v1.4.1: CLI tarballs 1.9 MB (Windows) to 4.3 MB (Linux); FFI library 1.7–4.6 MB. — [v1.4.1 assets](https://github.com/vercel-labs/agent-desktop/releases/tag/v1.4.1)
- No latency figures in the README.

**iFurySt/open-computer-use (OCU)** — [README](https://github.com/iFurySt/open-computer-use); [ARCHITECTURE.md](https://github.com/iFurySt/open-computer-use/blob/main/docs/ARCHITECTURE.md)
- Architecture: macOS runtime in Swift (requires macOS 14.0+, Accessibility and Screen Recording). An "experimental" Windows runtime is a Go binary that embeds a PowerShell `System.Windows.Automation` bridge, falling back to Win32 `PostMessage`/`SendMessage`. An "experimental" Linux runtime is a Go binary using in-process D-Bus AT-SPI2. All expose the same 9 tools; a Codex plugin adds a persistent Node `js` REPL.
- macOS background mechanics:
  - Click falls back from AX semantic actions (`AXPress`/`AXConfirm`/`AXOpen`) to `CGEvent.postToPid`.
  - An explicit `sky_click` uses SkyLight `SLPSPostEventRecordTo` to make the target "synthetic-active" without defocusing the real front app.
  - Global HID events require `OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS=1`.
  - Keyboard goes through `postToPid` and AX text writes.
- Windows by default does not launch apps or `SetFocus`; enabling those takes explicit env flags. The docs say "Windows has no background input model equivalent to macOS AX for all toolkits". UIA must run inside a logged-in desktop session (it fails over detached SSH).
- Element model: `element_index` per snapshot. A tree budget of 1,200 nodes and 64 levels deep by default. A batched `call --calls` sequence reuses `element_index` state in one process.
- Also ships "Locked Use" (operating while the Mac is locked, behind a full-screen shield).
- MCP: stdio. One-command installers for Codex, Claude, Gemini and opencode.
- Release v1.1.7 assets: macOS .app zip 10 MB; Linux and Windows CLI 1–2 MB. — [v1.1.7](https://github.com/iFurySt/open-computer-use/releases/tag/v1.1.7)

**CursorTouch/Windows-MCP** — [README](https://github.com/CursorTouch/Windows-MCP)
- Windows 10/11 only; current package requires Python 3.14+; UIA-based with no CV or fine-tuned model.
- "Typical latency between actions… ranges from 0.2 to 0.5 secs".
- `use_dom=True` web mode for Chrome, Edge and Firefox (Firefox via IAccessible2 fallback).
- Transports: stdio, SSE and streamable-http. Can be installed as a per-user Scheduled Task. `WaitFor` polling tool; "Windows-MCP does not elevate itself."
- It has a "relaxed mode" where agents "should prefer background work". These are tool-use guidelines, not an enforced background-input layer.

**CursorTouch/MacOS-MCP** — [README](https://github.com/CursorTouch/MacOS-MCP)
- macOS 12–15, Python (`uvx macos-mcp`), Accessibility API plus AppleScript.
- Transports: stdio, SSE and HTTP; installs as a launchd agent. Needs Accessibility and Screen Recording.

**openclaw/Peekaboo** — [README](https://github.com/openclaw/Peekaboo)
- macOS 15+ (source builds need Swift 6.2, Node 22).
- Snapshot with "opaque element IDs". "Targeted semantic and typed CLI input uses background delivery when Peekaboo can resolve the process." Background-only Agent/MCP policy requires a fresh exact snapshot. App/PID-only chords require explicit foreground consent.
- Ships as CLI, menu-bar app and MCP (npm). It also has a built-in agent, so it is more than a driver.
- Community ports: PeekabooWin (JS + PowerShell) and PeekabooX (Linux, Rust + Python).

**mediar-ai/terminator** — [README](https://github.com/mediar-ai/terminator)
- **Windows only** ("macOS and Linux are not supported"). Rust core with a Node MCP agent (`npx terminator-mcp-agent`), "Playwright for Windows".
- Claims it "Doesn't take over your cursor or keyboard" and ">95% success rate". That figure is marketing, with no methodology.
- Selector model: `name:`, `role:`, `window:`.

**mediar-ai/mcp-server-macos-use** — [README](https://github.com/mediar-ai/mcp-server-macos-use)
- Swift, stdio MCP over `MacosUseSDK`.
- Every action (click by coordinate, type, key) targets a PID and then re-traverses the AX tree (`traverseBefore`/`traverseAfter`, `onlyVisibleElements`). This is an "act + observe" combined call.

**microsoft/UFO²/UFO³** — [README](https://github.com/microsoft/UFO); [arXiv 2504.14603](https://arxiv.org/abs/2504.14603)
- Windows-native control via UIA, Win32 and WinCOM, with hybrid GUI+API actions. Hybrid control detection "fuses Windows UI Automation (UIA) with vision-based parsing".
- Speculative multi-action batching, claimed to cut LLM calls by 51%.
- The PiP interface "enables automation within an isolated virtual desktop, allowing agents and users to operate concurrently without interference".
- UFO³ Galaxy adds Linux and Android device agents over the AIP WebSocket protocol, with MCP for tools. Python 3.10/3.11, MIT.
- No latency numbers in the README.

**Anthropic computer-use-demo** — [computer.py](https://github.com/anthropics/claude-quickstarts/blob/main/computer-use-demo/computer_use_demo/tools/computer.py)
- X11-in-Docker only (`xdotool mousemove/click/key`, `gnome-screenshot` or `scrot`).
- Screenshot-only: no accessibility tree and no background operation. It assumes a dedicated virtual display.

**Linux AT-SPI options**
- agent-sh/computer-use-linux combines a screenshot with an AT-SPI tree for a chosen app; input tools accept element indices or selectors backed by AT-SPI. It includes a setup step to enable GNOME's accessibility bridge. — [README via jsDelivr](https://cdn.jsdelivr.net/gh/agent-sh/computer-use-linux@main/README.md); [GitHub](https://github.com/agent-sh/computer-use-linux)
- kwin-mcp runs target apps in an isolated KWin virtual session (KDE Plasma 6 Wayland), so the host desktop is untouched. This is an isolation approach for the KDE gap where Cua is only Experimental. — [PyPI kwin-mcp](https://pypi.org/project/kwin-mcp/0.4.0/)

### Inferences
- **Summary matrix.** "Background" means pointer and focus untouched where the platform allows. Release cadence is based on 2026 releases.

| Driver | Win UIA | macOS AX | Linux AT-SPI / X11 / Wayland | Background | Snapshot/element model | Batching | MCP stdio | Embed form | Lang | License | Archive size | Cadence (2026) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Cua Driver | Yes | Yes (14+; wheel 13) | Yes / X11 / opt-in, compositor-specific | Strongest on macOS; partial on Win; mostly refused on Linux | `snapshot_id` + `element_token` | (not verified in this pass) | Yes, plus a proxy that survives daemon restarts | Daemon, UniFFI SDK, `EmbeddedCuaDriverHost` | Rust | MIT (perception ext AGPL) | 29–69 MB | Several per week |
| agent-desktop | Yes | Yes | Yes (AT-SPI) | Headless ref actions | `@snap:eN` refs, STALE_REF | Batch JSON | Yes | CLI + C lib | Rust | Apache-2.0 | 2–5 MB | ~2–3 per month |
| open-computer-use | Experimental (PowerShell UIA) | Yes (14+) | Experimental (D-Bus AT-SPI) | Strong on macOS; best-effort on Win | `element_index` | `call --calls` | Yes | CLI/MCP binary | Swift + Go | MIT | 1–10 MB | ~weekly |
| Windows-MCP | Yes | — | — | Mostly foreground | UIA state tree | — | stdio/SSE/HTTP | Python pkg | Python 3.14 | MIT | n/a (PyPI) | Monthly |
| Peekaboo | — | Yes (15+) | — | Background when the process resolves | Opaque element IDs | — | Yes | CLI/MCP | Swift | MIT | — | Weekly |
| terminator | Yes | — | — | Claimed | Selectors | YAML workflows | Yes (npx) | Rust crate + Node | Rust | MIT | — | Stalled since 2026-04 |
| UFO² | Yes (+Win32/COM) | — | (UFO³ Linux agent) | PiP isolated desktop | UIA + vision | Speculative multi-action | Internal MCP | Framework | Python | MIT | — | Every 1–2 months |
| computer-use-linux | — | — | AT-SPI, GNOME/KDE | Unknown | Element index | — | Yes | CLI/MCP | Rust | MIT | — | Active |
| Anthropic demo | — | — | X11 xdotool only | No (dedicated display) | Screenshot only | — | No | Reference code | Python | MIT | — | Maintained |

- For a 16-agent MCP stdio proxy, agent-desktop's snapshot-ref contract is nearly isomorphic to Cua's `snapshot_id`/`element_token`, so it is the most realistic drop-in alternative or fallback. Its much smaller binary and its C FFI are attractive. Cua Driver remains ahead on documented background-delivery engineering: per-platform refusal codes, browser-trust routes, and agent seats on Hyprland.
- On macOS, open-computer-use is the most transparent reference implementation of background input techniques (postToPid, SkyLight). That is useful for debugging Cua's macOS gaps even if dog.codes does not adopt it.
- For Windows elevated (UIPI) targets, none of the surveyed drivers documents a solution. The OS rule applies to all of them unless the driver itself runs elevated.

### Gaps
- No published latency for agent-desktop, OCU, Peekaboo or Cua Driver. Windows-MCP's 0.2–0.5 s is self-reported.
- Whether agent-desktop's Linux backend supports Wayland background input was not verified.
- Windows-MCP's exact background semantics (whether it uses UIA patterns without SendInput) were not verified beyond README guidance.
- Unpacked or installed binary sizes were not measured for any project.
- UFO² PiP internals: the abstract does not describe the mechanism. That it is a Remote Desktop loopback session is my recollection, not verified here.

## 4. Head-to-head comparisons and benchmarks of execution layers

### Takeaway
The only controlled, driver-swapped benchmark found is **Cua Driver Bench** (Cua plus Scale AI, Nov 2026). It held the model fixed (Claude Sonnet 5.5) and scored task success, GUI-only operation and "user undisturbed". cua-driver 0.38.0 led, but the benchmark is vendor-authored and partly vendor-run. Background pass rates were low everywhere outside macOS (Windows best 28%, Linux 13%), and background hover was 0/20 for all drivers. Other "comparisons" are roundup blogs or self-reported numbers.

### Cited Findings
- Method: 10 public tasks; background condition with a "User activity" window typing 1 char/s; full pass = task done (programmatic checker) AND GUI-only AND none of 8 disturbance criteria; 5 trials/task, 40 background trials per driver per OS; Wilson 95% CIs. Drivers: cua-driver 0.38.0, agent-desktop 1.2.0 (Vercel Labs), browser-use (macos-harness 0.2.1 / windows-harness 0.2.2), Codex Computer Use (OpenAI plugin driven by Claude). — [Cua Driver Bench blog](https://cua.ai/blog/cua-driver-bench)
- **macOS background full pass:** cua-driver 23/40 (58%, CI 42–71%); Codex CU 13/40 (33%, run by Cua); agent-desktop 8/40 (20%); browser-use 1/40 (3%). — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench)
- **Windows background (all run by Cua):** cua-driver 11/40 (28%); browser-use 8/40 (20%); agent-desktop and Codex 0/40. cua-driver completed 26/40 tasks, but 15 of those disturbed the user. — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench)
- **Linux XFCE background:** cua-driver 5/40 (13%, Scale); agent-desktop 5/40 (13%, Cua). In Scale's run, cua-driver refused background delivery in 37/40 trials. — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench)
- **Foreground:** macOS cua-driver 78%, agent-desktop 70%, browser-use 64%, Codex 53%. Linux cua-driver 84% (Scale; Cua's cross-check gave 76%), agent-desktop 68%. — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench)
- **Disturbance detail, macOS background:**
  - Window raised over the user's window: browser-use 34, Codex 22, agent-desktop 14, cua-driver 3.
  - Lost keyboard focus: browser-use 24, agent-desktop 14, Codex 7, cua-driver 0.
  - Drag (MB-09) background: 0/5 for both cua-driver and agent-desktop on macOS; cua-driver 5/5 on Windows.
  - Hover (MB-11) background: 0/20 across all drivers.
  - — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench)
- **Caveats stated by the source:** Cua builds cua-driver and wrote the tasks and harness; the Scale and Cua runners are "not strictly like-for-like"; some foreground gaps are within noise; there are no latency numbers. The page header date (Oct 16, 2025) conflicts with its byline (published Nov 6, 2026). — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench). Secondary coverage gives the same 58% headline. — [AICoder news](https://aicoder.com/news/news-20261106-cua-driver-bench-scale-agentenv-macos-bg-58)
- **Bench reproducibility:** code is in `libs/cua-driver-bench`, now FSL-1.1-MIT. Scale's runner is at earakely-scale/agentenv-cua-driver-bench, and results are on Hugging Face. — [Cua Driver Bench](https://cua.ai/blog/cua-driver-bench); [trycua/cua README](https://github.com/trycua/cua)
- **Latency claims (secondary or self-reported; low confidence):**
  - A macos-use.dev write-up reports persistent osascript at about 5 ms per call versus about 600–1200 ms per click for AX + CGEvent. — [macos-use.dev](https://macos-use.dev/t/mcp-latency-by-backend)
  - omni-desktop-mcp self-reports 3–3.7× faster UIA tree queries on Edge and Electron. — [PyPI omni-desktop-mcp](https://pypi.org/project/omni-desktop-mcp/0.4.1/)
  - patryksztuczka/open-computer-use (0 stars) publishes "Codex comparison benchmarks". — [GitHub](https://github.com/patryksztuczka/open-computer-use)
  - Windows-MCP self-reports 0.2–0.5 s between actions. — [Windows-MCP](https://github.com/CursorTouch/Windows-MCP)
- **Roundups** (pinggy, dev.to) rank AX-tree MCP servers (Windows-MCP, Peekaboo, OCU, Cua Driver) over screenshot-only ones on speed and tokens. These are opinion pieces, not controlled studies. — [Pinggy blog](https://pinggy.io/blog/best_computer_use_mcp_servers/); [DEV Community](https://dev.to/saptadev27/let-ai-control-your-desktop-the-best-computer-use-mcp-servers-in-2026-49k4)

### Inferences
- The bench favors cua-driver on macOS mainly because it avoids disturbing the user: agent-desktop completed 21/40 macOS background tasks against cua-driver's 25, but disturbed the user 13 times against 2. On Linux, the two are effectively tied. On Windows, no driver is good at background operation. dog.codes should treat "background" as macOS-first and make foreground fallback explicit on Windows and Linux.
- The bench pinned cua-driver at 0.38.0, the same version dog.codes pins. Results for 0.76.x are unpublished, and agent-desktop has advanced from 1.2.0 to 1.4.1 since. A rerun on current versions, using the bench's open runner, would be the credible next step.

### Gaps
- No independent, third-party, cross-vendor execution-layer benchmark was found. Windows-MCP, OCU, Peekaboo, terminator and UFO² were not in any controlled head-to-head.
- No standardized per-call latency benchmark exists across drivers.
