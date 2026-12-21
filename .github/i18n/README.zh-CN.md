<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# 一个需求，多个 Agent 协作

告诉 dog.codes 你想做什么。它会协调不同电脑上的 Agent，分工写代码、跑测试、审查改动。

[官网](https://dog.codes) · [下载](https://github.com/owlfy-ai/dogcodes/releases/latest) · [观看演示](https://dog.codes/#workflow) · [功能](#features) · [开始使用](#getting-started)

<a href="../../README.md">English</a> · <strong>简体中文</strong> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## 说出需求，Agent 团队自动协作

Agent 各展所长，并行调研、分头开发、交叉评审，最后一起验证三端能否配合。

> 让学员能在官网、电脑和手机上接着看课。手机重新联网也别丢进度。测好后等我确认，再推送代码、发布官网。

[![并行调研 → 汇总方案 → 分头开发 → 交叉评审 → 三端验收 → 修复复测 → 确认发布](../../.github/images/readme/workflow-zh.png)](https://dog.codes/#workflow)

Codex 汇总三份调研，定下统一的进度同步规则。Antigravity 负责官网交互，Claude Code 对接桌面播放器，OpenCode 处理手机离线同步。三端同时开发，再换人评审。

联合验收时，手机一联网，播放进度就从 **12:30 退回了 08:00**。Claude Code 把复现步骤交给 OpenCode 修复。三端复测通过后，由你确认推送代码，审核合并后再由项目的部署流程发布官网。

| 让不同的 Agent 接力开发 | dog.codes |
| --- | --- |
| **额度用完，换个 Agent 接着做** | 切换前看清剩余额度和重置时间。把当前对话和历史记录一起交给下一位 Agent，省去重复交代需求。 |
| **同一需求，并行试两种实现** | 从同一轮对话分叉，让两个 Agent 在独立的 Git 工作区写代码。对比改动，再选用更好的方案。 |
| **让 Agent 打开应用验收** | 让支持设备操作的 Agent 在浏览器、桌面应用或手机模拟器里走一遍真实流程。验收失败，带着问题返工再测。 |
| **在自己的电脑和服务器上分工** | 用 @ 指定已配对的电脑，或通过 SSH 打开远程项目。在那台机器上构建，在当前对话里看结果。 |

## 支持的 Agent

连接你已经在用的编程助手。以下 15 种 Agent 均已有接入；可用模型、审批、用量数据及恢复能力因 Agent 和安装版本而异。请先通过各 Agent 的官方工具完成安装与登录。

<p align="center">
  <a href="https://developers.openai.com/codex/"><img src="../../.github/images/readme/agents/codex.png" alt="Codex" height="36" /></a>
  <a href="https://code.claude.com/docs/en/overview"><img src="../../.github/images/readme/agents/claude-code.png" alt="Claude Code" height="36" /></a>
  <a href="https://www.kimi.com/"><img src="../../.github/images/readme/agents/kimi.png" alt="Kimi Code" height="36" /></a>
  <a href="https://grok.com/"><img src="../../.github/images/readme/agents/grok.png" alt="Grok Build" height="36" /></a>
  <a href="https://z.ai/"><img src="../../.github/images/readme/agents/zcode.png" alt="ZCode" height="36" /></a>
  <br />
  <a href="https://antigravity.google/"><img src="../../.github/images/readme/agents/antigravity.png" alt="Antigravity" height="36" /></a>
  <a href="https://www.codebuddy.ai/"><img src="../../.github/images/readme/agents/codebuddy.png" alt="CodeBuddy" height="36" /></a>
  <a href="https://www.workbuddy.cn/"><img src="../../.github/images/readme/agents/workbuddy.png" alt="WorkBuddy" height="36" /></a>
  <a href="https://pi.dev/"><img src="../../.github/images/readme/agents/pi.png" alt="Pi" height="36" /></a>
  <a href="https://opencode.ai/"><img src="../../.github/images/readme/agents/opencode.png" alt="OpenCode" height="36" /></a>
  <br />
  <a href="https://github.com/deepseek-ai/deepseek-harness"><img src="../../.github/images/readme/agents/deepseek-harness.png" alt="DeepSeek Harness" height="36" /></a>
  <a href="https://kiro.dev/"><img src="../../.github/images/readme/agents/kiro.png" alt="Kiro" height="36" /></a>
  <a href="https://code.minimax.cn/"><img src="../../.github/images/readme/agents/minimax-code.png" alt="MiniMax Code" height="36" /></a>
  <a href="https://dev.meta.ai/docs/muse-code"><img src="../../.github/images/readme/agents/muse.png" alt="Muse Code" height="36" /></a>
  <a href="https://qoder.com/"><img src="../../.github/images/readme/agents/qoder.png" alt="Qoder" height="36" /></a>
</p>

<a id="features"></a>

## 功能

<details>
<summary><strong>多 Agent 无缝接续任务</strong></summary>

**同一个对话中可随时更换执行的 Agent，自动交接上下文。**

- 随时把工作交给最适合的 Agent：擅长架构的负责设计，擅长细节的负责实现。
- 某个 Agent 额度用尽，换另一个 Agent 接着做，无需重新说明需求。
- 交接时会带上之前的对话内容，接手的 Agent 也能通过内置历史工具查阅过往记录，是真正接着做，而不是重新开始。

![多 Agent 无缝接续任务](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>随时掌握额度与用量</strong></summary>

**集中管理 15 种 Coding Agent 的额度、用量、重置时间与版本。**

- 每个 Agent 的剩余额度和重置时间一目了然，方便安排工作，把每一份 token 都用足。
- 统一管理各 Agent 的版本，一键升级。
- 自动发现本机已安装的 Agent，并检测登录状态。
- **同一个 Agent，多个账号。** 在桌面端的 Agent 管理中为 Codex、Claude Code 或 Grok Build 添加账号，然后在对话的 Agent 选择菜单中选用。各账号的登录、会话和额度相互独立。

![随时掌握额度与用量](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>多 Agent 代码审查并修复</strong></summary>

**指定另一个 Agent 审查刚修改的代码，减少潜在 bug 与设计缺陷，也可进行安全与性能分析。**

- 不同 Agent、不同模型交叉评审，跳出原有上下文换个视角，避免单一 Agent 在同一上下文中的盲点。
- 评审结果分为高、中、低优先级，选中问题后一键「开始修复」。
- 修复交回主 Agent 执行，并附上审查报告与选中的问题，上下文连贯，改得更准。

![多 Agent 代码审查并修复](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>跨 Agent 分叉，并行比较方案</strong></summary>

**从任意一轮分叉出新对话，交给另一个 Agent 尝试不同思路，原对话不受影响。**

- 配合 worktree，不同方案的代码改动彼此隔离。
- 让不同 Agent 对同一问题各出一版，比较后择优采用。

![跨 Agent 分叉，并行比较方案](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>符合使用习惯的 Git 管理</strong></summary>

**高度贴近 VS Code 的 Git 操作逻辑，在侧边栏用熟悉的方式管理 Diff。**

- 暂存、取消暂存、丢弃、忽略，Commit 及 Commit & Push，树状与列表视图自由切换。
- 可指定任一 Agent 一键生成 Commit Message，并可指定语言。

![符合使用习惯的 Git 管理](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>自动分析项目运行方式，一键执行</strong></summary>

**自动分析项目的运行、调试命令或脚本，转成可点击的快速启动项。**

- 不用再记不同项目各自的启动命令，也不必专门打开终端，点一下就能执行。
- 运行输出集中显示，随时查看。

![自动分析项目运行方式，一键执行](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>多目录项目支持</strong></summary>

**前端、后端、文档分散在不同目录？一个会话全部交给 Agent。**

- 原本不支持多目录的 Agent，经 dog.codes 管理后也能进行多目录项目开发。

![多目录项目支持](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>每一轮的用量明细一目了然</strong></summary>

**每一轮的 token 消耗、上下文占用、缓存命中与缓存用量清清楚楚。**

- 详细掌握当前会话及每一轮对话的消耗，知道 token 花在了哪里。

![每一轮的用量明细一目了然](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>在远程主机上运行和管理 Agent</strong></summary>

**代码和 Agent 留在你自己的服务器上，通过 SSH 接入，在同一个 dog.codes 工作区里完成远程开发。**

- 在图形界面中一键安装受支持的 Agent CLI，集中查看已安装版本、剩余额度和重置时间，并直接升级。
- 直接浏览远程主机上的目录，选择文件夹创建项目，无需把仓库复制到本机。
- 选择那台主机上运行的 Agent 下达任务，沿用熟悉的对话界面查看流式回复、批准权限请求和回答问题。
- 远程文件、Git 变更、代码审查、终端和项目运行命令，都可以在桌面端直接操作。

![在远程主机上一键安装 Agent，管理额度和版本](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

在浏览器中检查网页，在桌面操作客户端，或在模拟器中验证手机应用。支持这些工具的 Agent 可以根据失败结果返工并复测。

- Agent 能观察桌面、打开应用，在真实界面中点击、输入和滚动。
- 打通开发验证闭环：运行项目，在界面中复现问题，修改代码后回到软件验证结果。
- 通过全局开关统一控制；电脑操作记录直接显示在对话中，按 Esc 可中断当前前台操作。

需要兼容的 CLI 和系统授权。Mac 上的电脑操作需要 macOS 13 或更高版本，本机 Pi 需要 0.99.0 或更高版本。

</details>

<a id="getting-started"></a>

## 开始使用

从 [Releases](https://github.com/owlfy-ai/dogcodes/releases) 下载 macOS（Apple 芯片 / Intel）或 Windows x64 安装包。Linux 版待实机测试；在 Linux 上或需要自行构建时，可通过源码运行：先安装 **Rust 1.97.1**、**Node.js 22+**、**pnpm 11**，并准备好 [Tauri 平台依赖](https://v2.tauri.app/start/prerequisites/)。克隆或下载本仓库后，在根目录执行：

```bash
pnpm install
pnpm desktop:dev
```

1. 通过官方方式安装至少一个支持的 Agent，并完成登录。
2. 打开 dog.codes，连接可用 Agent，添加项目目录。
3. 新建对话，选择 Agent 和模型，描述要完成的工作。
4. 打开「运行」面板分析项目命令，或查看变更并发起审查。

Agent 对话、项目分析、审查和提交说明生成会使用所选 Agent 的账号，可能消耗对应额度。

<details>
<summary>参与开发</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` 启动使用模拟数据的浏览器界面。连接真实 Agent 和运行项目命令请使用 `pnpm desktop:dev`。

</details>

## 更多信息

提交 Pull Request 前请阅读 [CONTRIBUTING.md](../../CONTRIBUTING.md)；安全问题请按 [SECURITY.md](../../SECURITY.md) 私下报告。

### Agent 接入方式

dog.codes 通过本地进程接口连接各个 Agent。ACP 指 Agent Client Protocol；采用其他原生接口的 Agent 由专用驱动接入。

| Agent | 接入方式 | 支持的安装来源 |
| --- | --- | --- |
| Codex | 原生 `app-server`（JSON-RPC） | 客户端 + CLI |
| Claude Code | 原生 `stream-json` | 客户端 + CLI |
| Kimi Code | ACP（`kimi acp`） | CLI |
| Grok Build | ACP（`grok agent stdio`） | CLI |
| ZCode | 原生 `app-server`（内置 `zcode.cjs`） | 客户端（内置 CLI） |
| Antigravity | 原生无界面 `stream-json`（`agy`） | CLI |
| CodeBuddy | ACP（`codebuddy --acp`） | CLI |
| WorkBuddy | ACP（`codebuddy --acp`，独立登录） | CLI（CodeBuddy 的） |
| Pi | 原生 RPC（`pi --mode rpc`） | CLI |
| OpenCode | ACP（`opencode acp`） | 客户端 + CLI |
| DeepSeek Harness | ACP（`dsh --profile acp`） | 客户端 + CLI |
| Kiro | ACP（`kiro-cli acp`） | CLI |
| MiniMax Code | ACP（`mcode acp`） | CLI |
| Muse Code | ACP（`muse acp`） | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP（`qodercli --acp` / `qoderclicn --acp`） | 客户端 + CLI |

“客户端”指复用客户端附带或安装的 CLI／无界面运行时，并非操控原客户端的图形界面。客户端支持以实际安装了对应运行时为前提，发现路径和可用性随操作系统与版本而异。OpenCode 客户端内置运行时目前已接入 Windows 自动发现。

### 鸣谢

Computer use 使用 MIT 协议的 [Cua Driver](https://github.com/trycua/cua)，提供窗口读取、截图和键盘鼠标交互。感谢 Cua 团队及贡献者开源桌面自动化能力。目前随应用集成的驱动支持 Windows x64 和 macOS，Linux 待实机测试。

Agent 图标复用本仓库已有素材，来源与声明见[图标说明](../../apps/desktop/src/assets/licenses/README.md)。产品名称及商标归各自所有者。
