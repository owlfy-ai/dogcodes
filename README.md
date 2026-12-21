<div align="center">

<a href="https://dog.codes/"><img src="website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# One goal. Many agents.

Describe what you want to build. dog.codes brings your coding agents together to plan, write, test and review code across your computers.

[Website](https://dog.codes) · [Download](https://github.com/owlfy-ai/dogcodes/releases/latest) · [See it in action](https://dog.codes/#workflow) · [Features](#features) · [Phone remote](#phone) · [Get started](#getting-started)

<strong>English</strong> · <a href=".github/i18n/README.zh-CN.md">简体中文</a> · <a href=".github/i18n/README.zh-TW.md">繁體中文</a> · <a href=".github/i18n/README.ja.md">日本語</a> · <a href=".github/i18n/README.ko.md">한국어</a> · <a href=".github/i18n/README.es.md">Español</a> · <a href=".github/i18n/README.fr.md">Français</a> · <a href=".github/i18n/README.de.md">Deutsch</a> · <a href=".github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## From a prompt to a tested change

Tell the Bot what you need by voice or text. It finds the project, assigns independent tasks in parallel and passes each result to the next agent.

> Add CSV export to Orders. Include only filtered rows, then test the download and review the code.

[![Implement export → Test the download + Review the diff → Apply filters → Retest export](.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code implements the export. While Kimi reviews the diff, Codex finds extra rows in the CSV. The Bot sends that failing case back to Claude Code, then Codex checks the corrected file against the filtered list.

**[Preview on main · Build from source](#getting-started)**

| Workflow | dog.codes |
| --- | --- |
| **Work across machines** | Pair trusted computers on your network. Mention a machine, project or agent with @ and get the answer in this chat. Share SSH projects individually. |
| **Test the running app** | Check a website in a browser, a desktop app on screen or a mobile app in a simulator. Supported agents can use the results to fix failures and try again. |
| **Stay in control** | Follow parallel tasks in Task Center. Pause or resume a run, see why a step repeated and let an authorized agent take over when quota runs out. |

## Supported agents

Connect the agents you already use. The 15 integrations below are implemented. Available models, approvals, usage data, and recovery behavior vary by agent and installed version. Install and sign in to your chosen agent through its own tools first.

<p align="center">
  <a href="https://developers.openai.com/codex/"><img src=".github/images/readme/agents/codex.png" alt="Codex" height="36" /></a>
  <a href="https://code.claude.com/docs/en/overview"><img src=".github/images/readme/agents/claude-code.png" alt="Claude Code" height="36" /></a>
  <a href="https://www.kimi.com/"><img src=".github/images/readme/agents/kimi.png" alt="Kimi Code" height="36" /></a>
  <a href="https://grok.com/"><img src=".github/images/readme/agents/grok.png" alt="Grok Build" height="36" /></a>
  <a href="https://z.ai/"><img src=".github/images/readme/agents/zcode.png" alt="ZCode" height="36" /></a>
  <br />
  <a href="https://antigravity.google/"><img src=".github/images/readme/agents/antigravity.png" alt="Antigravity" height="36" /></a>
  <a href="https://www.codebuddy.ai/"><img src=".github/images/readme/agents/codebuddy.png" alt="CodeBuddy" height="36" /></a>
  <a href="https://www.workbuddy.cn/"><img src=".github/images/readme/agents/workbuddy.png" alt="WorkBuddy" height="36" /></a>
  <a href="https://pi.dev/"><img src=".github/images/readme/agents/pi.png" alt="Pi" height="36" /></a>
  <a href="https://opencode.ai/"><img src=".github/images/readme/agents/opencode.png" alt="OpenCode" height="36" /></a>
  <br />
  <a href="https://github.com/deepseek-ai/deepseek-harness"><img src=".github/images/readme/agents/deepseek-harness.png" alt="DeepSeek Harness" height="36" /></a>
  <a href="https://kiro.dev/"><img src=".github/images/readme/agents/kiro.png" alt="Kiro" height="36" /></a>
  <a href="https://code.minimax.cn/"><img src=".github/images/readme/agents/minimax-code.png" alt="MiniMax Code" height="36" /></a>
  <a href="https://dev.meta.ai/docs/muse-code"><img src=".github/images/readme/agents/muse.png" alt="Muse Code" height="36" /></a>
  <a href="https://qoder.com/"><img src=".github/images/readme/agents/qoder.png" alt="Qoder" height="36" /></a>
</p>

<a id="features"></a>

## Features

![One place to work — desktop first, phone where available](.github/images/readme/en/overview.png)

<details>
<summary><strong>Hand off work between agents seamlessly</strong></summary>

**Switch the agent running the same conversation at any time; context is handed over automatically.**

- Give each task to the agent best suited for it — one designs the architecture, another fills in the details.
- When one agent runs out of quota, another picks up the work without you restating the requirements.
- The previous conversation travels with the handoff, and the new agent can look up earlier turns through built-in history tools — it truly continues instead of starting over.

![Hand off work between agents seamlessly — desktop](.github/images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>Know your quota and usage at a glance</strong></summary>

**Track quotas, usage, reset times, and versions for all 15 supported coding agents in one place.**

- See every agent's remaining quota and reset time, plan your work around them, and make every token count.
- Manage agent versions in one place and upgrade with a single click.
- Installed agents are discovered automatically, along with their sign-in status.
- **Multiple accounts per agent.** Open Agent management in the desktop app to add accounts for Codex, Claude Code, or Grok Build. Choose an account in the conversation's Agent picker. Each account keeps its own sign-in, sessions, and quota.

![Know your quota and usage at a glance — desktop](.github/images/readme/en/usage.png)

</details>

<details>
<summary><strong>Cross-agent code review and repair</strong></summary>

**Ask a different agent to review the code that was just changed, catching bugs and design flaws, or to run a security or performance analysis.**

- Different agents and models review each other's work from a fresh context, avoiding the blind spots of a single agent in one conversation.
- Findings are ranked high, medium, and low; select the ones you want and start the repair with one click.
- The repair goes back to the main agent together with the review report and selected findings, keeping the context intact.

![Cross-agent code review and repair — desktop](.github/images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>Fork across agents and compare approaches</strong></summary>

**Fork a new conversation from any turn and let another agent try a different idea, leaving the original untouched.**

- With worktrees, the code changes of each approach stay isolated from one another.
- Let different agents each produce a version of the same task, then keep the best one.

![Fork across agents and compare approaches — desktop](.github/images/readme/en/fork.png)

</details>

<details>
<summary><strong>Git management that feels familiar</strong></summary>

**Git operations modeled closely on VS Code, so you manage the Diff in the sidebar the way you already do.**

- Stage, unstage, discard, ignore, Commit, and Commit & Push, with tree and list views.
- Have any agent write the commit message with one click, in the language you choose.

![Git management that feels familiar — desktop](.github/images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>Discover how to run a project, then run it in one click</strong></summary>

**dog.codes analyzes how a project is run and debugged and turns those commands and scripts into clickable launch entries.**

- No more remembering each project's start command or opening a terminal just to launch it — one click runs it.
- Output is collected in one place so you can check it any time.

![Discover how to run a project — desktop](.github/images/readme/en/run-project.png)

</details>

<details>
<summary><strong>Multi-folder projects</strong></summary>

**Frontend, backend, and docs in separate folders? Hand them all to the agent in a single conversation.**

- Even agents without native multi-folder support can work on multi-folder projects through dog.codes.

![Multi-folder projects — desktop](.github/images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>Per-turn usage, crystal clear</strong></summary>

**See the token usage, context occupancy, cache hits, and cache usage of every turn.**

- Understand exactly what the current conversation and each turn consumed, and where your tokens went.

![Per-turn usage, crystal clear — desktop](.github/images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>Run agents on your remote hosts</strong></summary>

**Keep your code and agents on your own servers. Connect over SSH and manage remote development from the same dog.codes workspace.**

- Install supported agent CLIs on the host in one click, then manage installed versions, updates, remaining quotas and reset times in the UI.
- Browse directories on the host visually and open a folder as a project, without copying the repository to your computer.
- Choose an agent running on that host, assign tasks, and follow streamed responses, permission requests and questions in the familiar conversation UI.
- Work with remote files, Git changes, code reviews, terminals and project run commands from the desktop.

![Install agents and manage their quotas and versions on a remote host](.github/images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

Check a website in a browser, a desktop app on screen or a mobile app in a simulator. Supported agents can use the results to fix failures and try again.

- Let the agent observe your desktop, open apps, and click, type, and scroll in real interfaces.
- Close the development loop: run the project, reproduce a problem in the UI, fix the code, then return to the app to verify the result.
- Control the capability with one global switch. Computer actions appear in the conversation; press Esc to interrupt the current foreground operation.

Requires a compatible CLI and system permissions. On Mac, Computer Use requires macOS 13 or later. Local Pi requires 0.99.0 or later.

</details>

<a id="phone"></a>

## Command your agents from your phone

**Leave the laptop at home. Your agents keep working on your computer while your phone keeps command.**

Pair a phone once and run everything below from anywhere. Your code and your agents stay on your computer.

![Command your agents from your phone — desktop first, phone where available](.github/images/readme/en/phone-remote.png)

<details>
<summary><strong>Phone remote</strong></summary>

- **Continue or start conversations.** Pick up any conversation from your computer, or start a new one — choose the agent, model and thinking effort, watch the output stream in live, and search, pin, archive or fork sessions.

  ![Hand off work between agents seamlessly — desktop first, phone where available](.github/images/readme/en/switch-agent-phone.png)

- **Approve and answer.** Permission requests and agent questions reach your phone with push notifications; one tap and the agent carries on. Every approval is checked against the original run on your computer.

  ![Approve permissions and answer questions — desktop first, phone where available](.github/images/readme/en/permissions.png)

- **Review and commit.** See the changes in every project folder, stage files, have an agent write the commit message, then commit, push, pull or sync. Browse commit history and compare branches read-only.

  ![Git management that feels familiar — desktop first, phone where available](.github/images/readme/en/git-changes-phone.png)

- **Add projects from your PC.** Browse the folders on your computer and add one as a project without sitting back down at your desk.

  ![Add projects from your computer — desktop first, phone where available](.github/images/readme/en/add-project.png)

- **Run commands in your PC’s terminal.** Open terminals in any project folder and work in the real shell of your computer.

  ![Run commands in your PC terminal — desktop first, phone where available](.github/images/readme/en/terminal.png)

- **Run the project, see it on your phone.** Start the launch entries on your computer and open the running web app right on the phone.

  ![Discover how to run a project — desktop first, phone where available](.github/images/readme/en/run-project-phone.png)

- **Remote desktop when you need it.** View your computer’s screen and tap, drag, scroll, pinch, type, or paste text and images — with quality that adapts to the network.

![Remote desktop when you need it — desktop first, phone where available](.github/images/readme/en/remote-desktop.png)

### How it connects

- Scan a QR code once; no account is needed. The link is end-to-end encrypted. Pair several computers, see which are online, and revoke a phone at any time from the desktop app.
- The phone connects directly when it can and falls back to the dog.codes relay service, which only forwards encrypted traffic.
- Your computer stays on with dog.codes open or minimized. While work or a remote session is active, dog.codes can keep the computer from sleeping automatically; you can turn this off.
- Remote desktop works with macOS and Windows computers (Linux X11 and Wayland support is awaiting real-machine testing); your operating system asks for the screen and input permissions it requires.

</details>

<a id="getting-started"></a>

## Get started

The macOS app requires **macOS 12.3 or later** for ScreenCaptureKit.

Download the installer for macOS (Apple silicon / Intel) or Windows x64 from [Releases](https://github.com/owlfy-ai/dogcodes/releases). The Linux app is awaiting real-machine testing; on Linux, or to build it yourself, run from source. Install **Rust 1.97.1**, **Node.js 22+**, **pnpm 11**, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Clone or download this repository, then run these commands from its root:

```bash
pnpm install
pnpm desktop:dev
```

1. Install and authenticate at least one supported agent using its official setup.
2. Open dog.codes, connect an available agent, and add your project folders.
3. Start a conversation, choose an agent and model, and describe the work.
4. Open the Run panel to discover project commands, or inspect changes and request a review.
5. To command your agents from a phone, open **Connect phone** in the desktop app and scan the pairing code with the phone app.

Agent conversations, project analysis, reviews, and commit-message generation use the selected agent’s account and may consume its quota.

<details>
<summary>For contributors</summary>

```bash
pnpm test:local
pnpm typecheck
pnpm build
```

Tests run locally and before local packaging; GitHub Actions runs build and static
checks only. The local suite requires Python 3 in addition to Node, pnpm and Rust.

`pnpm dev` opens a browser-only UI demo with a fake adapter. Use `pnpm desktop:dev` for real agents and project commands.

On macOS, `pnpm desktop:dev` uses `APPLE_SIGNING_IDENTITY` from the environment or Git-ignored `release/.env.local`, falling back to `bundle.macOS.signingIdentity` in `release/tauri.signing.local.json`. Use an installed certificate's full identity, such as `Developer ID Application: Name (TEAMID)`. Each build and Rust hot reload is signed before launch with the same identity and the DogCodes application identifier, preserving Keychain authorization across rebuilds. The first launch after switching from ad-hoc signing may need **Always Allow** once for the remote identity. Without a configured certificate, development uses the default ad-hoc signature. Run `pnpm test:desktop-dev` to check the launcher; set `DOGCODES_TEST_SIGNING_IDENTITY` to an installed identity to include the isolated macOS signing integration test.

Core is a child process owned by the desktop, started from the same installed build. **Restart background now** in the bottom-left preferences menu restarts it after confirmation.

</details>

## Project details

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, and report security issues privately as described in [SECURITY.md](SECURITY.md).

### Agent integration

dog.codes connects to each agent through its local process interface. ACP means Agent Client Protocol; agents with another native interface use a dedicated driver.

| Agent | Integration | Supported installation |
| --- | --- | --- |
| Codex | Native `app-server` (JSON-RPC) | Desktop client + CLI |
| Claude Code | Native `stream-json` | Desktop client + CLI |
| Kimi Code | ACP (`kimi acp`) | CLI |
| Grok Build | ACP (`grok agent stdio`) | CLI |
| ZCode | Native `app-server` (bundled `zcode.cjs`) | Desktop client (bundled CLI) |
| Antigravity | Native headless `stream-json` (`agy`) | CLI |
| CodeBuddy | ACP (`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, with its own sign-in) | CLI (CodeBuddy's) |
| Pi | Native RPC (`pi --mode rpc`) | CLI |
| OpenCode | ACP (`opencode acp`) | Desktop client + CLI |
| DeepSeek Harness | ACP (`dsh --profile acp`) | Desktop client + CLI |
| Kiro | ACP (`kiro-cli acp`) | CLI |
| MiniMax Code | ACP (`mcode acp`) | CLI |
| Muse Code | ACP (`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP (`qodercli --acp` / `qoderclicn --acp`) | Desktop client + CLI |

“Desktop client” means reusing the CLI or headless runtime shipped or installed by that client, rather than automating its graphical interface. Client support requires that runtime to be present; discovery paths and availability vary by operating system and installed version. OpenCode desktop-runtime discovery is currently implemented on Windows.

### Acknowledgments

Computer use builds on [Cua Driver](https://github.com/trycua/cua), licensed under MIT, for window inspection, screenshots, and mouse/keyboard interaction. Thanks to the Cua team and contributors for their open-source desktop automation work. The bundled driver integration currently supports Windows x64 and macOS; Linux is awaiting real-machine testing.

Agent icons reuse the assets already included in this repository; see [icon provenance and notices](apps/desktop/src/assets/licenses/README.md). Product names and marks belong to their respective owners.
