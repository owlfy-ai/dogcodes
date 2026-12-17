# P17–P19 · 自主界面验收与返工

用户只需描述目标。例如「给项目首页加一个支持平台的折叠区，展开后能看到 macOS 和 Windows。完成后验证交互，有问题就修复」。[全局 Bot](../../crates/core/src/workflow/tools.rs) 负责把可观察行为写进 UI 标准，分配实现、测试和审查。用户在对话卡片确认项目、执行者、构建命令、设备类型和截图去向。无需设置流程模板或预先写脚本。

## P17 · 在哪一版代码上启动什么应用

[运行环境识别](../../crates/core/src/workflow/delivery/runtime.rs)依据本地 Git 项目的文件及依赖。已确认的计划固定基线、检查列表、运行类型和返工上限。执行前重新核对候选版本的运行类型。旧计划没有 `uiRuntime`，沿用原静态检查，不会默默扩大授权。

| 项目 | 构建、启动和限制 |
| --- | --- |
| 静态站点、Vite、Next.js、Node | 有 build 脚本时执行 npm run build。静态产物使用回环预览，无构建脚本的 Vite 由项目内 CLI 启动，Next.js 使用 next start。Node 支持 start 为 node 加单个仓内 JS 入口，应用应监听 HOST 和 PORT，并使首页返回成功或重定向。驱动等待服务就绪，退出时回收进程组。 |
| Electron 和 Rust/Tauri 前端 | 优先在内置 CEF 中验收独立的前端预览。支持常见构建目录，包括 `dist/renderer` 和 `out/renderer`。浏览器验收失败时不自动改用真实桌面。 |
| 未识别出可独立预览入口的 Electron 项目 | 运行项目检查。从项目内依赖定位 Electron，必要时运行其发行包安装器。新建临时用户目录，只处理新进程的单个窗口。实测环境为 macOS，要求本机 Computer Use 驱动、辅助功能和屏幕录制权限。 |
| Flutter、Android、iOS | 在验收工作区以外从 Git 索引导出临时副本。Flutter 离线解析依赖，有 test 目录或混合标准时也跑 flutter test，按 JSON 事件排除隐藏和跳过的用例。双端 Flutter 优先 Android，只有 iOS 时使用 Runner。原生入口限标准 Android app 模块或单一同名 scheme 的 iOS 工程。依赖 Android SDK 和系统镜像，或 Xcode、模拟器运行时和 Phone Use 检查组件。 |

只对可信项目授权。Git 工作区和临时配置隔离项目文件及应用状态，不能阻止任意构建代码访问主机或网络。不要把生产凭据或真实交易写入验收操作。此范围没有任意多服务部署、通用原生桌面应用、真机或远程主机保证。

## P18 · 用已有设备能力执行真实操作

[校验器](../../crates/core/src/workflow/delivery/acceptance.rs)检查测试负责人实际交付的 `tests/dogcodes-ui.json`，每个 UI 标准有唯一编号，必须执行交互并以可见结果结束。用例不能指定启动脚本、应用路径、外部网址或设备。下面是测试 Agent 可以生成的三种独立示例。

| 执行器 | steps 示例 |
| --- | --- |
| [Browser Use](../../crates/core/src/browser_use/acceptance.rs) | `[{"action":"click","selector":"#platforms summary"},{"action":"expect","selector":"#platforms p","text":"macOS and Windows"}]` |
| [Computer Use](../../crates/core/src/computer_use/acceptance.rs) | `[{"action":"fill","text":"手机号","value":"00000000000"},{"action":"expect","text":"手机号格式不对，请检查"}]` |
| [Phone Use](../../crates/core/src/phone_use/acceptance.rs) | `[{"action":"tap","text":"Preferences"},{"action":"expect","text":"Appearance"}]` |

Web 使用 Browser Use 的独立页面和现有全局、项目开关，本机桌面端使用内置 CEF，缺失或启动失败时暂停该项验收。桌面操作检查进程、窗口、可访问元素和人工接管。移动端新建专属模拟器，核对应用身份，操作完成后清理。独立验收与 Agent 主动操作设备共用容量限制，授权给宿主的检查不会给普通子任务增加通用设备权限。

## P19 · 怎样判定通过

1. 绑定本轮集成提交，独立运行原有测试、构建和各项验收。无法启动设备或权限不足时保留诊断，等待恢复后复验。UI 缺陷、测试失败或可重现的构建错误进入返工。设备命令超时不自动重放点击和输入。
2. 截取最终状态，尽可能也保留失败现场。[证据存储](../../crates/core/src/workflow/delivery/evidence.rs)限制尺寸、检测空白、重新编码并按 SHA-256 保存。对话卡片按工作流、提交、轮次和标准编号延迟读取。配对端不能通过截图接口读取文件。截图可能包含敏感信息，保留在本地交付目录。
3. 通过检查后，当前轮的截图随独立审查任务发送给审查 Agent。批准必须包含同一提交和每项截图的具体观察。没有图像能力的模型无法可靠完成此环节。截图存在、格式正确和模型描述均不能保证审美或所有布局都正确。
4. 失败时协调者收到失败步骤、断言及诊断，选择责任人并重跑下游节点。代码实现者不能改 UI 用例，已有截图的轮次不得删改预期文本，可修正选择器。达到返工上限、结论不明确或证据损坏时停止自动通过。采纳前复核提交、工作区和截图完整性。合并到用户目录仍需用户确认。

## 真实验证记录

- DogCodes 官网使用 `25619c72:website` 的临时 Git 副本，增加 Node 测试入口。真实 Codex 0.177.4 和 Claude Code 2.1.333 按预设分工进入实际调度器。第一轮故意漏掉 Windows，第二轮修正。实测工作流 `wfl_01M9VZTJ2XJ5A8QNV2RBRBYMH1` 完成 7 次协调决策，最终状态为 Completed。此实验固定角色及故障条件，未测语音转写或自然语言项目选择。
- 钵钵虾 `6f4b04c` 在 macOS 使用 Electron 45.2.3 清洁副本，验证无效手机号的错误提示。未使用真实账号，未发送验证码。独立跑原项目回归时 600 项有 1 项失败，`tests/page-health.test.mjs:30` 仍用已下线的淘宝入口，未改动或跳过该测试。该基线不满足整项目交付条件。
- DogCodes App `c9e5811` 的隔离副本通过 Flutter 测试，Android 和仅保留 iOS 入口的副本分别用独立模拟器打开 Preferences，验证 Appearance。Android 的负向用例在第 3 步查找不存在的文本，正确失败并保留截图。原生 Gradle、Xcode 入口未单独实测。
- 桌面和移动实测覆盖真实构建和设备执行器。多 Agent 跨轮返工使用官网项目，不将设备单项验证计为各端完整联合验收。

### 官网两轮对照

| 轮次 | 临时集成提交 | Node | 内置 CEF | 处置 |
| --- | --- | --- | --- | --- |
| 1 | `6967018e` | 通过 | 展开后只有 macOS，DC01 第 2 步失败 | 协调者要求实现者返工 |
| 2 | `9de9557b` | 通过 | 展开后显示 macOS and Windows | 独立只读 Codex 会话核对截图后批准，协调者验收完成 |

两次的 UI 用例和 Node 测试分别逐字节相同，修复差异只有一行 HTML。两轮均验证本机可读取相应 JPEG，错误提交号和配对设备访问被拒。原站点目录保持不变。另一次负向联测中，文字断言虽然通过，审查者因折叠区位置错误要求返工，预算用尽后流程转为 NeedsAttention。

### 复现

下列真实用例需要已安装的工具链。官网联测显式加 `--run` 才会调用已登录 CLI 并消耗额度。示例保留临时工作区便于核查。移动测试使用专门的临时 Git 副本，准备空的 `.dogcodes-evidence` 目录。桌面用例需先构建临时副本并传入驱动路径、项目目录和用例 JSON。

```sh
cargo test --locked -p agent-core -p agent-store -p agent-protocol --lib
DOGCODES_TEST_CEF_PROFILES="$profiles" cargo test --locked -p agent-core --lib browser_use::acceptance:: -- --include-ignored
DOGCODES_TEST_CEF_PROFILES="$profiles" cargo run --locked -p agent-store --example live_project_acceptance -- --run
DOGCODES_TEST_PROJECT="$repository" cargo test --locked -p agent-core --lib real_ui_project_prerequisites -- --ignored --nocapture
DOGCODES_TEST_MOBILE_CHECKOUT="$checkout" cargo test --locked -p agent-core --lib dogcodes_app_navigation -- --ignored
DOGCODES_TEST_CUA_DRIVER="$driver" DOGCODES_TEST_ELECTRON_ROOT="$checkout" DOGCODES_TEST_ELECTRON_CASES="$cases" cargo test --locked -p agent-core --lib real_electron_case -- --ignored
```
