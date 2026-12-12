# DogCodes Phone Use 交接 · 2026-12-12

## 从这里接手

三个高优先级任务的代码都已落在本机。**先打开下面两个已有工作树。GitHub 上的两个草稿 PR 仍指向上一轮提交，本轮实现含未跟踪的新文件。** 如果只从远端重新克隆，会漏掉本轮工作。

| 仓库 | 已有工作树 | 分支和远端进度 |
| --- | --- | --- |
| 桌面、Rust Core、Agent 驱动 | `/Users/macbookpro/.codex/worktrees/phone-use/DogCodes` | `codex/phone-use`，`d81058d`，[草稿 PR #4](https://github.com/owlfy-ai/dogcodes/pull/4) |
| Flutter 手机端 | `/Users/macbookpro/.codex/worktrees/phone-use/dogcodes-mobile` | `codex/phone-use`，`188d416`，[草稿 PR #1](https://github.com/owlfy-ai/dogcodes-mobile/pull/1) |

接手时在两边运行 `git status -sb` 和 `git ls-files --others --exclude-standard`。桌面端新增了 `apps/desktop/src-tauri/src/phone_preview.rs`、`crates/pi-driver/src/mcp.rs`、`crates/agent-tape/tests/fixtures/phone_mcp.py` 及本交接文档。桌面主目录 `/Users/macbookpro/Workspace/opensource/DogCodes` 当前位于 `main`。T3 的参考实现在 `/Users/macbookpro/Workspace/study/t3code`，产品行为可从 `docs/user/devices.md` 开始读。

## 续做进展（同日，Claude）

- **回归**：未提交的改动合并后，`cargo fmt`、workspace clippy、各驱动库测试、agent-tape 测试、`tsc`、vitest 1477 项、Flutter analyze 和 test 均通过。唯一失败是 `elements.rs` 的 `ios_tree_lists_named_and_control_nodes`。原因是改动后的 Builder 会保留与标签相同的 `id`。已改为：数据中保留该 `id`，供 `device_find` 按标识匹配；`summary()` 中不再重复输出。
- **iOS 填充与等待**：已完成。`ios_automation_roundtrip` 在专用模拟器上通过：打开 Settings 根页，按元素引用填入搜索框，等待并读回精确值 `Wallpaper`。等待进行中由用户接管，或撤销 Agent 权限，都会立即以 `Device control changed.` 结束；接管期间新的等待直接被拒。实现方式是 `query()` 订阅设备控制变化。权限撤销原本就有处理。
- **Cursor**：原因不在驱动。用独立 ACP 脚本按 DogCodes 的启动参数实测：`session/new` 后 Cursor 确实向测试 MCP 请求了 `tools/list`，即会话 MCP 已加载。但回合的回复是 “Add a payment method to continue”，没有任何工具调用，也没有审批请求。这是本机 Cursor 账号需要绑定付费方式，属于账号状态。账号可用后用同一验收命令重跑。
- **性能**：新增 `live_checks::preview_timings`，数据写入 `phone-use.md` 的 Verification 一节。发现两点。第一，Android 的 H.264 原始流在下一帧开始前无法确定当前帧结束，静止画面上 ffmpeg 一帧也不输出，预览因此退回截图。第二，同一会话的输入执行期间，该会话的预览读帧会排队等待。
- **服务访问分类**：桌面 crate 测试 `every_called_method_is_classified` 失败。原因是自 `65f4579` 起，`phone_use` 服务方法一直没有访问分类，而服务会直接拒绝未分类的方法，经后台服务转发的设备面板调用因此会被拒。已按 `browser_use` 的做法归为 HostOnly。配对手机通过 workspace API 单独访问，不受影响。
- **Windows 连接 SSH 主机**：本机是 Mac，无法实测，仍待在 Windows 机器上验收。

## 三项任务的落点

| 任务 | 已实现并验证 | 待收尾 |
| --- | --- | --- |
| Agent 统一使用设备工具 | Pi 0.99+ 在会话启动时用临时扩展注册 `dogcodes_phone`。本机 Pi 1.9.1 已实际调用。Codex 的应用自有 Phone MCP 复用会话授权，修复了工具已发现但调用被拒的问题，修后单独复测通过。 | 15 个供应商入口中，11 个实际调用通过。Cursor、Kiro、Qoder 国内版和国际版的状态见下表。 |
| 可重复的设备自动化 | 新增 `device_find`、`device_wait` 和 `fill`、`longPress`、`pinch`。支持按文本、标识、角色组合查找。动作使用带版本的元素引用，设备变化后须重新读取。Android 测试输入法可填入和追加中文。 | Android 完整操作链已通过。iOS 已验证 Settings 应用内查找、长按和缩放，还要补输入框填充与等待回读。最后一批改动需要合并回归。 |
| 桌面和手机远程预览 | 桌面侧栏使用 Tauri Channel，配对手机使用 `phone_watch`。只推变化帧，慢消费者可丢帧，旧主机仍可轮询。Android SSH 编码管线在执行主机内完成。 | 已验证安卓真机直连、中继回退、Home 操作，以及独立的真实 SSH 预览。缺 Windows 客户端连接 SSH 主机的实机验收，以及可量化的延迟、帧率数据。 |

**真机角色**　已连接的 BRE-AL80 运行 DogCodes 手机客户端，目标是 Mac 上的 Android 模拟器。手机在真实 WebRTC 直连、主动关闭 DataChannel 后的已认证中继上，分别订阅画面、解码图像并发送 Home。设备发现仍面向 Android 模拟器与 iOS Simulator。此次结果不能用于声称 Agent 已能操控 USB 真机本身。

## Agent 验收矩阵

验收入口是 `crates/agent-tape/tests/real_agents.rs` 的 `native_phone_tool_discovery`。开启 `DOGCODES_TEST_AGENT_TURN=1` 会运行原生 CLI 和实际模型轮次。独立的测试 MCP 在收到 `tools/call(device_snapshot)` 时落标记。这样能证明 Agent 会调用工具。设备动作本身由另一组真实模拟器测试验收。

| 结果 | Agent | 接手续查 |
| --- | --- | --- |
| 收到实际工具调用 | Claude Code、Codex、Pi、OpenCode、Antigravity、Kimi、ZCode、DeepSeek Harness、MiniMax Code、Grok、CodeBuddy | Codex 以修复后的独立日志为准。MiniMax 在真实轮次通过，仅启动会话时未必发现工具。 |
| 建会话成功，未收到工具调用 | Cursor | 本机 CLI 已登录。独立 ACP 探针也成功完成 `session/new`，随后 `session/prompt` 返回 `end_turn`，测试 MCP 未收到调用。先查 Cursor 的会话 MCP 加载、审批或账号配额，再决定改驱动。T3 的 Cursor 适配器使用 SDK，本项目使用 ACP。 |
| 登录前无法创建会话 | Kiro、Qoder 国内版 | 在对应 CLI 已登录的测试环境重跑。 |
| 本次未找到可用的独立 CLI | Qoder 国际版 | 已看到 Qoder IDE 安装。先验证 DogCodes 实际发现的 bundled runtime 或提供已登录的独立 CLI 路径，再重跑。 |

## 建议接手顺序

1. **优先查 Cursor。** 对照 `crates/acp-driver/src/lib.rs` 的 `session/new`、原生 ACP 探针与 T3 的 `packages/provider-cursor/src/server`。用下方实测命令验收，以测试 MCP 收到调用为准。对于需要登录的项目保留明确状态。
2. **完成 iOS 填充与等待。** 在专用模拟器选择有可编辑输入框的界面，按元素引用填入文本，再等待、读回精确值。补一次权限撤销或人工接管时等待被取消的回归。保留字段被截断、元素被省略或树不完整时禁止判定“元素已消失”的行为。
3. **完成 Windows、性能与交付。** 用 Windows 桌面连接有模拟器的 SSH 主机，实测设备选择、首帧、输入和断线恢复。记录首帧时间、动作到画面变化耗时和持续帧率。目前 JPEG 的约 12 fps 是调度上限。随后更新已有产品文档 `docs/implementation/phone-use.md`，在最终工作树跑回归，分别提交并推送到现有两个 PR。

## 实现入口

- Agent 注册和授权在 `crates/core/src/lib.rs`、`crates/driver-api/src/lib.rs`、`crates/pi-driver/src/{lib,mcp,transport}.rs`。Pi 扩展跟随进程清理，SSH 项目在目标主机暂存。Codex 只对应用自有 Phone MCP 设置工具授权，服务端每次调用仍检查本轮设备权限。
- 查找、等待、动作、快照完整性和引用失效在 `crates/core/src/phone_use/{mcp,mod,elements,access}.rs`。iOS 读取器和 Android 测试输入法在 `ios.rs`。每台设备有自己的 helper 状态目录，最后一个会话关闭时清理。Android 实测后系统原输入法已恢复。
- 视频采集在 `crates/core/src/phone_use/stream.rs`。预览调度在 `apps/desktop/src-tauri/src/phone_preview.rs`，桌面和手机订阅入口分别在 `apps/desktop/src-tauri/src/lib.rs` 和 `daemon/remote/workspace.rs`。客户端在 `apps/desktop/src/PhonePanel.tsx` 与手机仓库的 `lib/features/tools/device_page.dart`。
- 手机真机验收在 `integration_test/p2p_test.dart`、`tool/p2p_acceptance.py`。该脚本支持 USB 端口反向转发，用隔离数据库和临时配对，不需要读取用户已有项目。

## 可复现命令

以下命令在对应工作树执行。桌面仓库可复用本机已有的 Cargo 编译缓存。

```sh
export CARGO_TARGET_DIR=/Users/macbookpro/Workspace/opensource/DogCodes/target
cargo fmt --all -- --check
cargo clippy --workspace --lib --bins --locked -- -D warnings
cargo test --locked -p agent-core --lib phone_use::
cargo test --locked -p pi-driver -p codex-driver -p claude-driver -p acp-driver -p antigravity-driver -p zcode-driver --lib
pnpm --filter @dogcodes/desktop typecheck
pnpm --filter @dogcodes/desktop exec vitest run src/PhonePanel.test.tsx
cargo check --locked --target x86_64-pc-windows-gnu -p agent-core -p pi-driver
```

单个 Agent 的实际工具调用示例。切换 Agent 时同时更新 manifest ID 和绝对可执行路径。实际轮次会用对应账号的额度。

```sh
DOGCODES_TEST_AGENT=cursor DOGCODES_TEST_AGENT_CLI="$(command -v cursor-agent)" \
DOGCODES_TEST_AGENT_TURN=1 cargo test --locked -p agent-tape --test real_agents \
  native_phone_tool_discovery -- --ignored
```

Android 验收使用英文 Settings 根页面。交接时 `adb devices` 只有实体手机，需先启动一次性模拟器。可用 AVD 是 `Medium_Phone_API_37.0`。此前用 `-read-only -no-snapshot -no-window -no-audio -port 5580` 启动。若重跑时还停在搜索结果页，可在**测试模拟器**上 force-stop `com.google.android.settings.intelligence` 和 `com.android.settings`，再打开 Settings。iOS 专用模拟器 `DogCodes-PhoneUse-Acceptance` 在交接核对时已启动。

```sh
export ANDROID_HOME="$HOME/Library/Android/sdk"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
export DOGCODES_TEST_ANDROID_SERIAL=emulator-5580
export DOGCODES_TEST_IOS_UDID=53F097FD-9299-4B6A-AEE1-52F0EEF06B7B
# 本机已核实的 agent-device 0.21.41 临时安装。若目录已清理，换成已安装的相同版本入口。
export DOGCODES_PHONE_IOS_READER_PATH=/tmp/dogcodes-reader.XSHIlk/package/bin/agent-device.mjs
export DOGCODES_PHONE_IOS_READER_STATE="$(mktemp -d)"
cargo test --locked -p agent-core --lib android_automation_roundtrip -- --ignored
cargo test --locked -p agent-core --lib ios_automation_roundtrip -- --ignored
cargo build --locked -p target-shim -p target-link --examples --bins
cargo test --locked -p target-link --test local_sshd phone_preview_from_an_ssh_execution_host -- --ignored
cargo build --locked -p desktop --features remote-acceptance --bin remote-acceptance
```

手机仓库验收。将 `USB_SERIAL` 设为 `adb devices -l` 中**实体手机**的序列号。命令同时需要上面已启动的测试模拟器。

```sh
export PATH="$HOME/.local/share/dogcodes-toolchains/flutter/bin:$HOME/Library/Android/sdk/platform-tools:$PATH"
export DOGCODES_ENDPOINT_LIBRARY=/Users/macbookpro/Workspace/opensource/dogcodes-app/native/endpoint/target/debug/libdogcodes_endpoint.dylib
export NO_PROXY=localhost,127.0.0.1,::1 no_proxy=localhost,127.0.0.1,::1
flutter analyze --no-pub
flutter test --no-pub
python3 tool/p2p_acceptance.py --android-usb --device "${USB_SERIAL:?set the connected phone serial}" \
  --phone-use-emulator emulator-5580 \
  --desktop /Users/macbookpro/Workspace/opensource/DogCodes/target/debug/remote-acceptance \
  --server /Users/macbookpro/Workspace/opensource/dogcodes-server/target/debug/dogcodes-server
```

## 本机验收凭据

| 检查 | 最近记录 |
| --- | --- |
| 原生 Agent 真实轮次 | `/tmp/dogcodes-phone-native-turns.log`；Codex 修复后以 `/tmp/dogcodes-phone-codex-final.log` 为准。汇总脚本把成功标为 `discovered`，本批已打开真实轮次开关。 |
| Android 和 iOS 模拟器专项 | `/tmp/dogcodes-android-final.log`、`/tmp/dogcodes-phone-ios-live.log`，各通过 1 项。 |
| 真机直连与中继回退、真实 SSH | `/tmp/dogcodes-usb-accept2.log`、`/tmp/dogcodes-phone-ssh.log`。SSH 测试在 Mac 启动私有 sshd，验证了从目标端返回 JPEG。 |
| 手机静态检查及完整测试 | `/tmp/dogcodes-phone-analyze.log`、`/tmp/dogcodes-phone-mobile-all.log`，分析通过，542 项测试通过。 |
| 桌面与 Rust | `/tmp/dogcodes-phone-desk-tests.log` 有 3 项面板测试通过。阶段性的 Clippy、驱动测试及 Windows 交叉检查分别见 `/tmp/dogcodes-phone-pr-clippy.log`、`/tmp/dogcodes-phone-drivers.log`、`/tmp/dogcodes-phone-cross.log`。它们早于部分最终改动，提交前重跑。 |

临时日志只在本机，系统清理后可用上面的命令重新生成。交接时两个 PR 均为草稿。
