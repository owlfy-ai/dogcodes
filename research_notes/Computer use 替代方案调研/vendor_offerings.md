# Vendor / commercial computer-use offerings and their execution layers (as of 2026-12-15)

Context: dog.codes runs Cua Driver as a sidecar behind its own MCP proxy for 16 coding agents. The question is how the major vendors build computer use, whether any vendor execution layer can be embedded or reused, and what to copy.

Source-quality note: many search hits are 2026 SEO blogs with inconsistent dates. Primary sources (vendor docs, Microsoft Learn) are preferred below. Some findings come from **local inspection of the Codex/ChatGPT install on this machine** (`~/.codex`, Codex app build 26.1212.21740, Computer Use service 26.1213.1002518, signed 2026-12-14). These are cited as "Local inspection" with the file path. Model names in Dec-2026 vendor docs include gpt-6.x "Astra/Sol", Claude Opus/Sonnet/Haiku 5.5, Fable/Mythos 5.x, and Gemini 4 / 3.8 Flash. They are reported as the docs give them.

## 1. OpenAI: Codex / ChatGPT desktop Computer Use plugin, Responses API `computer` tool, Operator / agent / Atlas

### Takeaway
Codex Computer Use is now a ChatGPT/Codex desktop-app feature (macOS and Windows). On macOS it runs in the background through a separately signed helper, `com.openai.sky.CUAService`. That helper combines the Accessibility (AX) tree with ScreenCaptureKit screenshots and has semantic tools such as `get_app_state`, `set_value` and `perform_secondary_action`. On Windows it takes over the foreground. The current "unified-computer-use" plugin wraps browser and desktop control in a JavaScript REPL MCP server (`cua_repl`) instead of discrete tools. OpenAI offers no supported way to use it outside its own app; it is proprietary and tied to OpenAI's code signature and TCC grants. The developer path is the Responses API `computer` tool, where your own code executes every action.

### Cited Findings
**Codex/ChatGPT desktop Computer Use (official docs)**
- Platforms: "Let ChatGPT click, type, and navigate apps on your macOS or Windows computer." Started with `@Computer` (or `@AppName`). It prefers an app's dedicated plugin or MCP when one exists — [OpenAI: Use your computer with ChatGPT](https://learn.chatgpt.com/use-cases/use-your-computer-with-codex)
- macOS: "Computer Use can work in the background while you use other apps." A picture-in-picture preview shows the active app. Windows: "runs on the active desktop and takes over the foreground." The target app must stay visible, so OpenAI suggests a Windows VM or remote control as a workaround — [OpenAI use case](https://learn.chatgpt.com/use-cases/use-your-computer-with-codex); [OpenAI Computer Use docs](https://learn.chatgpt.com/docs/computer-use)
- macOS permissions are Screen Recording and Accessibility, granted to "Codex Computer Use". Per-app prompt offers "Always allow" / "Allow" / "Cancel", and there is an "Always-allowed apps" list. Windows allowlist lives in `$CODEX_HOME/config.toml` under `[computer_use.windows] always_allowed_app_ids` (exe name or AUMID). Admins can disable it via `[features].computer_use = false` in `requirements.toml` and restrict apps through managed config — [OpenAI Computer Use docs](https://learn.chatgpt.com/docs/computer-use)
- Hard restrictions: it cannot automate terminal apps or ChatGPT itself, cannot authenticate as administrator, and cannot approve security/privacy prompts. Signed-in browser sessions are reachable. File edits and shell commands still follow the Codex sandbox; GUI actions are not governed by it — [OpenAI Computer Use docs](https://learn.chatgpt.com/docs/computer-use)
- "Locked use" (macOS only, opt-in) installs an Apple authorization plug-in. It temporarily unlocks the Mac only for an active, trusted Computer Use turn. Local keyboard or pointer input relocks the Mac — [OpenAI Computer Use docs](https://learn.chatgpt.com/docs/computer-use)
- Docs say "two Computer Use tasks against the same app" should be avoided. Recommended model for hard visual tasks is GPT-6.3 Astra — [OpenAI use case](https://learn.chatgpt.com/use-cases/use-your-computer-with-codex); [OpenAI docs](https://learn.chatgpt.com/docs/computer-use)
- Background Computer Use launched 2026-04-16, macOS only at launch, not in EEA/UK/Switzerland at launch. `codex exec` cannot trigger it — [Daniel Vaughan blog (secondary)](https://codex.danielvaughan.com/2026/04/17/codex-app-computer-use-macos-background-gui-automation/). The current official doc only says "in supported regions", so the region limits may be outdated.
- MacStories described Codex as using parallel cursors that do not pull apps to the foreground — [MacStories](https://www.macstories.net/notes/openais-new-codex-app-has-the-best-computer-use-feature-ive-ever-tested/) (via search snippet)

**Execution layer (local inspection of the installed build)**
- Helper app: `~/.codex/computer-use/Codex Computer Use.app`. Bundle ID `com.openai.sky.CUAService`, display name "ChatGPT Computer Use", `LSUIElement` (no Dock icon), min macOS 14.4. It updates itself via Sparkle from an OpenAI feed. Signed with hardened runtime by OpenAI Team ID `2DC432GLL2`, with Apple Events, Contacts and Calendars entitlements — [Local inspection: Info.plist / codesign](file:///Users/macbookpro/.codex/computer-use/Codex%20Computer%20Use.app/Contents/Info.plist)
- Bundle contents: `SkyComputerUseService` (main), `SharedSupport/SkyComputerUseClient.app` (CLI/MCP client, ID `com.openai.sky.CUAService.cli`), `CUALockScreenGuardian.app` (locked use), and resource bundles `Package_ComputerUse`, `Package_SkyPermissions`, `Package_Appshot`, `Package_SlimCore` — [Local inspection](file:///Users/macbookpro/.codex/computer-use/)
- The service links ScreenCaptureKit, ApplicationServices, CoreGraphics and AppKit. It contains symbols for `AXUIElement`, `AXObserver`, `AXPress`, `AXEnhancedUserInterface` and `AXManualAccessibility`; the last two are the switches that turn on the AX tree in Chromium/Electron apps. It also references `/System/Library/PrivateFrameworks/` paths, so it loads at least one private framework at runtime. Which one (e.g. SkyLight) could not be confirmed from strings — [Local inspection](file:///Users/macbookpro/.codex/computer-use/Codex%20Computer%20Use.app/Contents/MacOS/SkyComputerUseService)
- Built-in policy strings include "Computer Use is not allowed to use the app '…'", "not allowed for system security process", hard-coded `com.apple.Terminal` / `com.googlecode.iterm2`, and a `ComputerUseURLBlocklist`. On a blocked browser URL the session is stopped: "Computer Use is not allowed on this URL even if the user navigates to it themselves." — [Local inspection](file:///Users/macbookpro/.codex/computer-use/Codex%20Computer%20Use.app/Contents/MacOS/SkyComputerUseService)
- Legacy plugin `computer-use@openai-bundled` (v1.0.1002518) registered a stdio MCP server `SkyComputerUseClient mcp`. Its tools are `list_apps`, `get_app_state`, `click`, `type_text`, `press_key`, `scroll`, `drag`, `set_value`, `perform_secondary_action`. Manifest: license "Proprietary", keywords include "accessibility" — [Local inspection: ~/.codex/config.toml `[mcp_servers.computer-use]`, plugin.json](file:///Users/macbookpro/.codex/plugins/cache/openai-bundled/computer-use/1.0.1002518/.codex-plugin/plugin.json)
- Current plugin `unified-computer-use@openai-bundled` (v26.1212.21740) is described as "App-managed browser automation runtime".
  - It runs MCP server `cua_repl` = `/Applications/ChatGPT.app/Contents/Resources/cua_node/bin/node_repl --require-browser-access`, exposing only `js`, `js_reset` and `turn_ended`.
  - The model writes JavaScript against a `cua` API: `cua.getState()`, `cua.getApp(name|bundleId|path)`, `cua.createBrowserTab("iab"|"chrome"|"edge"|"dot", url)`, and `cua.computer.start_audio_recording`.
  - Enabled surfaces: `browser,computer`. Backends: `chrome,iab,mcpapps`.
  - `SKY_CUA_SERVICE_PATH` points to the Sky helper above.
  - Env vars `BROWSER_USE_ACCESS_EXECUTOR_ID`, `BROWSER_USE_ACCESS_PIPE_PATH` and `BROWSER_USE_ACCESS_VERIFYING_IDENTITY` suggest the host app brokers and verifies the caller.
  - Plugin hooks (`Stop`, `Interrupt`, `SubagentStop`) call `cua_repl.turn_ended`.
  - A `CUA_REPL_CONFIRMATION_POLICY_CONFIG` env var injects the confirmation policy (e.g. CAPTCHA handling) into the tool instructions.
  - [Local inspection: unified-computer-use .mcp.json and plugin.json](file:///Users/macbookpro/.codex/plugins/cache/openai-bundled/unified-computer-use/26.1212.21740/.mcp.json)

**Responses API `computer` tool (developer path)**
- Tool type is `{type: "computer"}`. A `computer_call` carries an ordered `actions` array, so several actions can be batched: click, double_click, drag, move, scroll, keypress, type, wait, screenshot. Results go back as `computer_call_output` with a `computer_screenshot` (`detail: "original"`) — [OpenAI API guide: computer use](https://developers.openai.com/api/docs/guides/tools-computer-use)
- Current guide examples use gpt-6.2-sol (computer tool) and gpt-6-astra. For GPT-6 Astra, "we recommend code execution": model-written PyAutoGUI or Playwright via function tools such as `exec_py`/`exec_js`. SDK helpers `ComputerToolset`, `BrowserToolset` and `ResponsesToolRunner` exist. computer-use-preview appears only in a migration link — [OpenAI API guide](https://developers.openai.com/api/docs/guides/tools-computer-use)
- Environments are the developer's: local Playwright, local desktop via PyAutoGUI (Docker), or hosted Browserbase, Browser Use, Daytona, E2B Desktop, and OpenAI-hosted browsers via the Agents API. Billing is standard tokens, with screenshots as image input — [OpenAI API guide](https://developers.openai.com/api/docs/guides/tools-computer-use)
- Azure exposes the same `{"type":"computer"}` with gpt-5.4. This is an older state — [Microsoft Learn: Computer Use in Azure OpenAI (classic)](https://learn.microsoft.com/en-us/azure/foundry-classic/openai/how-to/computer-use)

**Operator / ChatGPT agent / Atlas**
- The ChatGPT Atlas browser was retired and stopped working on 2026-08-09. Its browser-agent features moved into ChatGPT and Codex — [OpenAI Help Center](https://help.openai.com/en/articles/20001371); [The Register](https://theregister.com/ai-and-ml/2026/07/10/openais-atlas-browser-doesnt-make-it-to-its-first-birthday/5269818); [TechRadar](https://techradar.com/pro/openai-shuts-down-its-atlas-browser-after-not-even-a-year)
- On 2026-07-09 OpenAI launched "ChatGPT Work", which merges ChatGPT and Codex, plus a new ChatGPT desktop app — [Gigazine](https://gigazine.net/gsc_news/en/20260710-openai-chatgpt-atlas-end/)
- The standalone Operator was merged into ChatGPT agent mode. Only a secondary source says this — [Buttondown newsletter](https://buttondown.com/verified/archive/from-operator-to-agent-mode-inside-openais-open)

### Inferences
- Codex's desktop execution layer looks like Cua Driver: AX-tree-first, with semantic actions (`set_value`, `perform_secondary_action` = AX actions) and ScreenCaptureKit window capture, so it can act on background windows. The private-framework references fit the common technique of posting events to a pid without moving the user's cursor, but this is unconfirmed.
- Reuse by dog.codes is not viable as a product dependency, for these reasons:
  - It is proprietary.
  - It auto-updates outside dog.codes's control.
  - TCC grants belong to OpenAI's signed helper.
  - The newer plugin goes through `node_repl` with caller-identity env vars.
  - OpenAI documents no third-party use.

  Technically, the legacy `SkyComputerUseClient mcp` stdio server could be launched by another MCP host on a machine where ChatGPT is installed. Doing so would be unsupported and fragile, and probably against the terms. At most, dog.codes could detect it and route to it as "use the user's ChatGPT-installed CU". Not recommended.
- Design trend: OpenAI moved from about 9 discrete MCP tools to a single JS REPL ("code mode") covering browser and desktop. Its API docs also now recommend code execution over the discrete `computer` tool. dog.codes could expose a batched or script-style tool as well as discrete tools.

### Gaps
- No official OpenAI documentation of the macOS mechanism: AX vs. pixels, which private framework, how background input is delivered. The official doc mentions only screenshots.
- Windows Codex Computer Use internals: UIA vs. SendInput. It is documented only as a foreground takeover.
- Plan gating and current region list for desktop Computer Use.
- Current API pricing per model and whether computer-use-preview has been formally shut down.

## 2. Anthropic: Computer use API tool, Claude Desktop / Claude Code computer use, Claude in Chrome

### Takeaway
The API tool is now a stable client-side toolset, `computer_toolset_20260801`: 17 member tools, zoom on by default, and automatic prompt-injection classifiers on screenshots. As with every vendor API, you execute the actions. Anthropic's own desktop implementation is a built-in MCP server named `computer-use`, shared by Claude Desktop (macOS and Windows) and the Claude Code CLI (macOS only). It enforces per-session per-app approval, fixed tiers by app category (browsers view-only, terminals/IDEs click-only), a machine-wide one-session lock, and background mode on macOS 15+. It works only with a claude.ai login inside Anthropic's clients.

### Cited Findings
**API tool**
- Versions:
  - `computer_toolset_20260801`: current, stable, no beta header. Supported on Claude API, Bedrock, Claude Platform on AWS, Google Cloud and Microsoft Foundry. Not in Claude Managed Agents.
  - `computer_20251124`: beta, `computer-use-2025-11-24`, adds zoom with `enable_zoom` default false. Opus 4.5–4.7 and Sonnet 4.6.
  - `computer_20250124`: beta, `computer-use-2025-01-24`.
  - Toolset models: Fable 5.2, Mythos 5.2, Opus 5.5, Sonnet 5.5, Haiku 5.5.
  - [Claude API docs: Computer use tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)
- Toolset members:
  - screenshot, zoom (`region [x0,y0,x1,y1]`, full-res crop, on by default)
  - left/right/middle/double/triple_click, left_click_drag, mouse_move, left_mouse_down/up
  - cursor_position, scroll, type, key (repeat up to 100), hold_key, wait
  - Calls use `toolset_name:"computer"` and no `action` field. Display size params are rejected; coordinates are in the pixel space of the screenshots you return.
  - [Claude API docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)
- Image budget: about 1,000–1,800 input tokens per screenshot. Toolset models take up to 2,576 px on the long edge (about 3.75 MP); the API does not downscale and rejects oversized images. On 5.x models, don't prune screenshots client-side because it invalidates thinking blocks — [Claude API docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)
- Security: with the toolset, "classifiers automatically scan tool results such as screenshots". On a likely injection they steer the model to check with the user. Opt-out is through support. Docs recommend a VM/container, a domain allowlist and human confirmation. ZDR-eligible; screenshots stay in your environment. Reference implementation: `anthropics/claude-quickstarts/computer-use-demo` (Xvfb/Mutter Linux container) — [Claude API docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)

**Claude Code CLI / Claude Desktop computer use**
- Computer use is "a built-in MCP server called `computer-use`", off by default and enabled via `/mcp`. CLI needs macOS 14+ and an interactive session (no `-p`). Plans: Pro/Max/Ultra, with Team/Enterprise in public beta (Claude Code v2.1.336+). Not available when using Claude via Bedrock, Google Cloud or Foundry — [Claude Code docs: computer use](https://code.claude.com/docs/en/computer-use)
- Routing: MCP server first, then Bash, then Claude in Chrome, and computer use last — [Claude Code docs](https://code.claude.com/docs/en/computer-use)
- Per-session app approval ("Allow for this session"/"Deny"). Extra warnings for terminals/IDEs ("Can run commands"), Finder and System Settings. Tiers: view-only for browsers and trading platforms, click-only for terminals/IDEs, full for most other apps — [Claude Code docs](https://code.claude.com/docs/en/computer-use); [Claude Code Desktop docs](https://code.claude.com/docs/en/desktop.md)
- One session holds a machine-wide lock from its first action until the session exits. In foreground mode, other apps are hidden and restored afterward. The terminal is excluded from screenshots so its output can't feed back. Screenshots are downscaled (e.g. 3456×2234 → ~1372×887). Global `Esc` stops a turn. "Claude checks each action and flags potential prompt injection from on-screen content" — [Claude Code docs](https://code.claude.com/docs/en/computer-use)
- Desktop: macOS and Windows. "On macOS 15 or later, computer use can run in the background, so Claude works in the apps you've approved while you keep working." Otherwise the default is foreground with hidden windows. "Denied apps" list. Dispatch retired — [Claude Code Desktop docs](https://code.claude.com/docs/en/desktop.md)
- Team/Enterprise admin:
  - Block or allow app lists by Mac bundle ID or Windows exe name/AUMID.
  - MDM `computerUseEnabled=false` (macOS profile `com.anthropic.claudefordesktop`; Windows `HKLM\SOFTWARE\Policies\Claude`).
  - A PPPC profile can pre-grant Accessibility and Screen Recording.
  - Claude Code terminal approvals expire after 2 h idle or 24 h at most.
  - "There is no sandbox between Claude and users' apps". The safety check sees the latest screenshot.
  - [Claude Help Center: Team/Enterprise setup](https://support.claude.com/en/articles/18483812-set-up-computer-use-for-team-and-enterprise-plans)
- Background computer use shipped 2026-09-02 for Cowork and Claude Code. Windows has no background mode. Trading/crypto apps are blocked by default — [AIToolsReview (secondary)](https://aitoolsreview.co.uk/insights/claude-background-computer-use). It says Pro/Max only, which conflicts with the official docs listing Team/Enterprise public beta; the official docs are newer.

### Inferences
- Anthropic's consumer layer is a first-party MCP server, like Codex's, and is not distributed for third-party hosts. Only the API toolset schema is reusable. dog.codes could adopt the toolset action vocabulary, including zoom, as its proxy's canonical schema so Claude-family agents map 1:1.
- Copy these patterns: fixed category tiers, session-scoped approvals with expiry, a global lock, excluding the host terminal from capture, a global Esc kill switch, admin allow/deny lists by bundle ID/AUMID, and MDM keys.

### Gaps
- Anthropic does not document how macOS background mode works (AX actions vs. pid-targeted events vs. virtual display) or what Windows uses.
- Claude in Chrome internals were not researched in depth beyond its role as the browser tier.

## 3. Google: Gemini Computer Use tool, Project Mariner, Antigravity

### Takeaway
The Gemini API `computer_use` tool now covers `browser`, `mobile` and `desktop` environments, and secondary reports say it reached GA on 2026-10-30. As with OpenAI and Anthropic, the model only proposes actions and the client executes them. Google ships no desktop executor. Antigravity's browser control is Chrome DevTools MCP/CDP, not OS-level computer use.

### Cited Findings
- Models: gemini-4-carbon/argon/neon/hydrogen, gemini-3.8-flash, gemini-3.5-flash-lite, gemini-3-flash-preview. Environments: `browser`, `mobile` (Android-optimized), `desktop` — [Google AI Studio docs: Computer use](https://aistudio.google.com/docs/computer-use)
- Desktop actions are the browser set minus navigate/back/forward: click variants, mouse_down/up, move, type, drag_and_drop, wait, press_key, key_down/up, hotkey, take_screenshot, scroll. Coordinates are normalized 0–999 (1000×1000 grid) — [Google docs](https://aistudio.google.com/docs/computer-use)
- Safety:
  - Built-in policy categories: FINANCIAL_TRANSACTIONS, SENSITIVE_DATA_MODIFICATION, COMMUNICATION_TOOL, ACCOUNT_CREATION, DATA_MODIFICATION, USER_CONSENT_MANAGEMENT, LEGAL_TERMS_AND_AGREEMENTS.
  - The model returns `safety_decision: require_confirmation`; the client must prompt and return `safety_acknowledgement`.
  - `enable_prompt_injection_detection` is opt-in, default false.
  - `excluded_predefined_functions` and custom functions (e.g. `yield_to_user`) are supported.
  - [Google docs](https://aistudio.google.com/docs/computer-use)
- "Your application" executes actions. Reference implementation: `github.com/google/computer-use-preview` — [Google docs](https://aistudio.google.com/docs/computer-use)
- GA across the Interactions and GenerateContent APIs, 2026-10-30. Billed as regular tokens on the paid tier, not available on the free tier — [FourWeekMBA (secondary, cites Google release notes)](https://fourweekmba.com/ai-gemini-computer-use-reaches-ga-388-days-after-first-preview/); [AICoder](https://aicoder.com/news/news-20261104-gemini-api-computer-use-ga-browser-mobile-desktop-interactions-generatecontent)
- Computer use came to Gemini 3.5 Flash as a built-in tool in a June 2026 public preview — [Google blog](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-computer-use-gemini-3-5-flash/)
- Consumer side: "auto browse" exists only inside Gemini in Chrome; there is no standalone Gemini desktop agent — [beyondthe.news (secondary)](https://beyondthe.news/dossiers/google-gemini-computer-use-ga-client-execution-safety-october-2026)
- Antigravity: the browser subagent drives a local Google Chrome through the Chrome DevTools MCP server. It is started with `/browser` (IDE v2.6.0+, VS Code extension v1.9.0+). The Antigravity Chrome extension is required for web access — [Antigravity docs: Browser use](https://www.antigravity.google/docs/browser); [Chrome Web Store](https://chromewebstore.google.com/detail/antigravity-browser-exten/eeijfnjmjelapkebgockoeaadonbchdd); [Google AI forum](https://discuss.ai.google.dev/t/can-browser-subagent-not-use-the-embedded-chrome-browser-inside-antigravity/198193)
- Project Mariner was a DeepMind research prototype; at its Dec 2024 launch it worked only on the foremost active Chrome tab. Its Companion extension was last updated 2025-10-07 — [TechCrunch 2024 (older)](https://techcrunch.com/2024/12/11/google-unveils-project-mariner-ai-Agents-to-use-the-web-for-you); [Chrome Web Store](https://chromewebstore.google.com/detail/project-mariner-companion/kadmollpgjhjcclemeliidekkajnjaih)

### Inferences
- Gemini's 0–999 normalized coordinates differ from OpenAI and Anthropic, which use screenshot pixels. A multi-agent proxy needs per-model coordinate normalization.
- Antigravity, one of dog.codes's 16 agents, already has its own browser path through CDP. dog.codes's desktop CU only needs to cover native apps for it.

### Gaps
- No primary Google release note for the GA date was fetched. Project Mariner's 2026 status (folded in or shut down) was not found.

## 4. Microsoft: Copilot Actions / agent workspace / MCP on Windows (ODR, agent connectors) / App Actions / Fara-7B; OS-level alternatives on Windows and macOS

### Takeaway
Windows is building an OS-native agent substrate: a separate agent user account and Windows session ("agent workspace"), plus MCP servers registered in the On-Device Registry (ODR) and run contained. These are still experimental or preview and off by default, and contained servers need MSIX package identity. It is the most promising long-term non-scraping base on Windows, but not production-ready. On macOS, Apple added MCP only to Xcode 27, not system-wide. App Intents/App Schemas are Siri-facing, not a general third-party automation API, so AX plus ScreenCaptureKit remains the practical base.

### Cited Findings
- Agent workspace: "a separate, contained space in Windows" where agents work in the background in a separate Windows session, lighter than a VM. Each agent has its own account. Private preview for Insiders. The "Experimental agentic features" setting is off by default and needs an admin to enable — [Microsoft Support: Experimental agentic features](https://support.microsoft.com/en-us/windows/ai/ai-features/experimental-agentic-features)
- Agent connectors = MCP servers registered in the Windows On-Device Registry. By default they run inside the agent workspace, and Windows asks permission before agents run them (build 26100.7344+). Copilot Actions (Copilot Labs) clicks, types and scrolls in apps using these features — [Microsoft Support](https://support.microsoft.com/en-us/windows/ai/ai-features/experimental-agentic-features)
- Security principles: agent actions distinguishable from the user's, tamper-evident audit logs, user supervision and approval of plans, least privilege and time-bound access. Per-agent file access: "Allow Always / Ask every time / Never allow" for known folders — [Microsoft Support](https://support.microsoft.com/en-us/windows/ai/ai-features/experimental-agentic-features)
- `odr.exe mcp add --uri …` or a manifest path; `odr.exe list`; build 26220.7262+. Apps with package identity are auto-registered — [Microsoft Learn: odr tool](https://learn.microsoft.com/en-us/windows/ai/mcp/odr-tool); [Microsoft Learn: manual registration](https://learn.microsoft.com/en-nz/windows/ai/mcp/servers/mcp-manual)
- Containment:
  - Contained servers run "in a separate Windows session using a separate agent user account".
  - No access to the user's files, settings, credentials or "apps and windows the user is using".
  - Requirements: a binary .exe with package identity via MSIX and a manifest.json with `_meta.com.microsoft.windows`.
  - MCPB bundles can't be contained.
  - File permission is granted per host, not per server.
  - "Reduce protections for agent connectors" lets unpackaged servers run in the user session.
  - [Microsoft Learn: MCP containment (preview doc, updated 2025-12-04)](https://learn.microsoft.com/en-nz/windows/ai/mcp/servers/mcp-containment)
- Fara-7B: a 7B computer-use agent model on Qwen2.5-VL. It works from screenshots and outputs coordinates, about 16 steps per task vs ~41 for UI-TARS-1.5-7B. MIT licensed on Foundry/Hugging Face, runs via Magentic-UI, web-focused, "not yet production-ready" (Nov 2025, older) — [Microsoft Research blog](https://www.microsoft.com/en-us/research/blog/fara-7B-an-efficient-agentic-model-for-computer-use/); [Hugging Face](https://huggingface.co/microsoft/Fara-7B); [arXiv 2511.19663](https://arxiv.org/pdf/2511.19663)
- Apple: Xcode 27 adds first-party MCP via plug-ins (GitHub and Figma first). Apple has not documented system-wide MCP for Siri or App Intents. WWDC26 expanded App Intents with App Schemas and on-screen awareness and deprecated SiriKit — [ChatForest (cites Apple newsroom and sessions 240/258/343)](https://chatforest.com/builders-log/macos-27-ai-builder-guide-apple-intelligence-desktop-apple-silicon/); [Omni Group](https://www.omnigroup.com/blog/omni-roadmap-2026-post-wwdc-update); [Apple WWDC26 macOS guide](https://developer.apple.com/wwdc26/guides/macos/). This is contradicted by blogs claiming system-wide MCP in iOS/macOS 27 ([fogleman.law](https://john.fogleman.law/articles/hey-siri-use-my-api-apple-takes-mcp-system-wide/)) and MCP "rails" in macOS 26.1 ([therelaymag](https://therelaymag.com/apple-quietly-lays-mcp-rails-in-ios-26-1-and-macos-26-1)). Those are unverified; the Apple-cited sources say Xcode only.

### Inferences
- On Windows, dog.codes's MCP proxy could register in ODR as an agent connector. It would then be discoverable by Copilot and other ODR-aware hosts. But containment would cut it off from the user's windows, which is the point of computer use. Containment helps tool-style MCP servers, not GUI drivers acting on the user's session. GUI work in the agent workspace would happen in a separate session or desktop, which is attractive for background operation on Windows. Every vendor, OpenAI and Anthropic included, still runs foreground-only on Windows.
- No OS-level semantic action API replaces AX/UIA scraping for arbitrary apps on either OS as of Dec 2026. App Intents and Windows App Actions cover only apps that opt in.

### Gaps
- No primary Microsoft documentation was found on "App Actions on Windows" or "Agent Launchers" status in 2026, or on whether third-party agents (not Copilot) can launch in the agent workspace. The support page does not say.
- Whether agent workspace has reached GA or is still Insider-only in Dec 2026 was not confirmed.

## 5. Other 2026 players: Manus, Perplexity Comet/Computer, ByteDance UI-TARS, Zhipu AutoGLM, Qwen, Simular

### Takeaway
Most other players are either cloud-VM agents (Manus, Simular Sai, Perplexity Computer), browser-only (Comet), or open models plus a reference desktop app (UI-TARS Desktop, Agent S3, Open-AutoGLM). None offers an embeddable, supported local desktop execution layer better than Cua Driver. The open-source projects (UI-TARS Desktop Apache-2.0, Agent S3) are sources of ideas or code, and their models could be backends.

### Cited Findings
- UI-TARS Desktop (ByteDance): an Apache-2.0 app that turns UI-TARS/Seed-VL models into a local Windows/macOS/browser controller (~38k stars) — [themenonlab (secondary)](https://themenonlab.blog/blog/ui-tars-desktop-open-source-gui-agent); [ByteDance Seed UI-TARS page](https://seed-tars.com/1/)
- Manus: cloud-sandbox agent. The desktop app "Manus Studio" (Apple Silicon Mac and Windows) adds local computer use that "works in its own workspace on your computer while you stay in yours". The "My Computer" mode runs local terminal commands, each needing approval — [spiritt.ai comparison (secondary)](https://spiritt.ai/resources/guides/best-computer-use-agents); [coworkosapp (secondary)](https://coworkosapp.com/guides/computer-use-agents/)
- Perplexity: Comet is a free Chromium agent browser. "Computer" (the cloud agent) can take full control of Comet "to access any site or logged-in app with your permission, without the need for connectors or MCPs". Agent tasks need Pro/Max. "Personal Computer" is the Mac extension — [Perplexity on Threads](https://www.threads.com/@perplexity/video/DV9DTHNjjXm/video-computer-can-now-take-full-control-of-comet-to-complete-tasks-when-youre-in); [incredible.one (secondary)](https://www.incredible.one/blog/best-ai-agents-that-can-use-your-computer)
- Simular: open Agent S3 framework drives a real GUI on Linux/macOS/Windows; its arbitrary-code option is off by default. The hosted product "Sai" runs on a cloud computer — [spiritt.ai (secondary)](https://spiritt.ai/resources/guides/best-computer-use-agents); [Simular article](https://www.simular.ai/articles/codex-computer-use)
- Zhipu AutoGLM: open-sourced Dec 2025, phone-focused (AutoGLM-Phone-9B over ADB/HDC/WebDriverAgent). ComputerRL reportedly reached 48.1% on OSWorld with a 9B model; this is unverified and from a low-quality site — [everydev](https://www.everydev.ai/tools/open-autoglm); [content.fans (low quality)](https://content.fans/news/computerrl-zhipu-ais-open-source-agents-surpass-industry-benchmarks-for-autonomous-desktop-automation)

### Inferences
- The "own workspace on your computer" pattern (Manus Studio, Windows agent workspace, Codex/Claude background mode) is where the market is going: agents should not steal the user's cursor. Cua Driver's background-first design fits this.

### Gaps
- No primary-source detail was found on Qwen/Alibaba GUI-agent products, Doubao/Volcano Engine UI-TARS-2 API pricing, or Manus Studio's local execution mechanism. Most "others" findings are secondary comparison sites.

## 6. Cross-vendor synthesis: reusability and lessons for dog.codes

### Takeaway
Every vendor API (OpenAI `computer`, Anthropic toolset, Gemini `computer_use`) is model-side only; the client always executes. Every vendor desktop executor (Codex Sky service, Claude `computer-use` MCP, Copilot Actions) is first-party, proprietary and bound to the vendor's own app, login and signature. None is offered for third-party embedding. dog.codes's architecture (own driver plus MCP proxy) is the only portable option. The useful lessons are in policy, UX and tool shape.

### Cited Findings
- Vendor APIs need a client-side executor: OpenAI ("your code executes"), Anthropic (client toolset; screenshots in your environment), Google ("Your application" executes) — [OpenAI guide](https://developers.openai.com/api/docs/guides/tools-computer-use); [Claude docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool); [Google docs](https://aistudio.google.com/docs/computer-use)
- Claude computer use is unavailable to non-claude.ai auth and non-interactive runs; Codex CU is not triggerable from `codex exec` — [Claude Code docs](https://code.claude.com/docs/en/computer-use); [Vaughan (secondary)](https://codex.danielvaughan.com/2026/04/17/codex-app-computer-use-macos-background-gui-automation/)
- Background on Windows: OpenAI is foreground-only, Anthropic is background on macOS 15+ only, and Microsoft's agent workspace is the OS route but in private preview — [OpenAI docs](https://learn.chatgpt.com/docs/computer-use); [Claude Desktop docs](https://code.claude.com/docs/en/desktop.md); [Microsoft Support](https://support.microsoft.com/en-us/windows/ai/ai-features/experimental-agentic-features)

### Inferences (lessons to adopt)
1. **Semantic AX actions over pixels**: Codex's tool set (`get_app_state`, `set_value`, `perform_secondary_action`) and its `AXEnhancedUserInterface`/`AXManualAccessibility` toggles for Electron/Chromium match the Cua Driver approach. Keep exposing AX-level actions, not just coordinate clicks.
2. **Code-mode / batched actions**: OpenAI's REPL plugin and API "code execution" recommendation, plus batched `actions[]`, cut round-trips. Consider a batch or script tool in the dog.codes proxy.
3. **Per-model schema adapters**: pixel coordinates (OpenAI/Anthropic, with Anthropic's 2,576 px cap and no server downscale) vs. Gemini's 0–999 normalized grid; zoom/crop action (Anthropic).
4. **Policy layer in the proxy, not the agent**:
   - fixed category tiers (browser view-only, terminal/IDE click-only, trading/crypto blocked)
   - hard deny of the host terminal and the dog.codes app itself
   - no admin-auth or TCC-prompt approval
   - URL blocklist that ends the session
   - session-scoped approvals with expiry (Claude 2 h idle/24 h max)
   - admin allow/deny by bundle ID/AUMID plus MDM key
   - a single machine-wide lock with the holder named in the error
   - global Esc kill switch
   - exclude the host terminal from screenshots
5. **Routing preference**: tell agents to prefer MCP/CLI/browser tools before GUI. Both Anthropic and OpenAI state this.
6. **Prompt-injection defense**: Anthropic runs classifiers on screenshots by default; Gemini has opt-in detection plus `require_confirmation`; OpenAI uses pending safety checks. dog.codes can't call vendor classifiers for all 16 agents. It could add confirmation gates for categories such as send, pay, accept-terms or account-create (cf. Gemini's 7 policy categories).
7. **Locked-Mac operation** (Codex) uses an Apple authorization plug-in. That is high-risk and probably out of scope, but it shows demand for unattended runs.
8. **Detect-and-defer**: where a user's agent has its own first-party CU (Claude Code `computer-use`, Codex plugin), dog.codes could disable its own CU MCP for that agent to avoid two drivers fighting over one app. Both vendors warn against concurrent control of the same app.

### Gaps
- No vendor publishes a benchmark of its own background mechanism's reliability. Whether Codex's private-framework use risks breaking on macOS updates is unknown.
- Any licensing or ToS text explicitly banning reuse of OpenAI's helper binary was not found; the plugin manifest says only "Proprietary".
