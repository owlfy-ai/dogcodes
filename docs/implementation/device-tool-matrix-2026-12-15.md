# Agent 设备工具接入与实测

2026-12-15 · macOS Apple Silicon · 本机 Agent

## 实测范围

本次验证普通对话和已确认的单节点工作流两条路径。每个回合都要通过真实 Agent 的原生进程调用 Browser Use 的 `browser_status`、Computer Use 的 `list_apps` 和 Phone Use 的 `device_list`。表中 3/3 表示三项均收到成功的 MCP 响应，且该回合正常结束。仅启动进程、发现目录、模型回复成功或工作流生成报告都不计为通过。表中记录经过修正及复测后的结果，不能据此推断一次成功率。

| Agent | 本机版本 | 普通对话 | 工作流子任务 | 备注 |
| --- | --- | --- | --- | --- |
| Codex | 0.177.4 | 3/3 | 3/3 | |
| Claude Code | 2.1.333 | 3/3 | 3/3 | |
| Antigravity | 1.5.30、1.5.31 | 3/3 | 3/3 | 普通任务 Gemini 4 Neon 和 Claude Sonnet 5.5 均通过，工作流使用 Claude Sonnet 5.5。Gemini 组复测遇到额度限制 |
| Kimi | 2.10.0 | 3/3 | 3/3 | |
| Grok Build | 2.0.15 | 3/3 | 3/3 | |
| CodeBuddy | 2.191.0 | 3/3 | 3/3 | |
| ZCode | 0.18.4 | 3/3 | 3/3 | |
| OpenCode | 2.5.1 | 3/3 | 3/3 | |
| DeepSeek Harness | 0.2.2-rc.5 | 3/3 | 3/3 | DeepSeek Flash |
| MiniMax Code | 0.8.8 | 3/3 | 3/3 | 创建会话后空等 25 秒未见工具目录，发送第一轮任务后完成加载和调用 |
| Kiro | 3.10.3 | 3/3 | 3/3 | |
| Pi | 1.10.0 | 3/3 | 3/3 | kimi-coding/kimi-for-coding，工作流使用 inspect |
| Qoder 国内版 | 1.1.99 | 3/3 | 3/3 | gfmodel |
| Qoder 国际版 | 1.1.112 | 排除 | 排除 | 已登录，发现三个工具目录。模型请求返回 403，按用户要求不再实测 |
| Muse Code | — | 排除 | 排除 | 缺少订阅或密钥。仅运行权限、额度解析和原生离线 echo 会话隔离测试 |

这些调用验证工具可达性。浏览器状态不会打开业务网页，应用列表不验证窗口点击或辅助功能权限，设备列表也可能为空。没有验证登录、输入、截图、真实手机或远程主机。任务结果仍需提供与需求对应的操作证据。自动交付独立使用三种设备能力，真实交互、截图与返工的验证范围见 [P17–P19 实施记录](orchestrator-acceptance-2026-12-15.md)。

## 运行边界

- 普通对话通过现有驱动注入工具，受安装版本、设备开关、项目策略、系统权限和手动接管约束。Computer Use 仅用于本机执行器。Pi 0.99 起支持设备扩展，历史查询能力保持独立。
- 全局 Bot 的规划会话只收到各执行器支持的设备类型。模型在需要操作界面的节点声明 `devices`，可选值为 `browser`、`computer`、`phone`。缺省为空。控制器不能靠复制模板转移设备权限。
- 本机用户在任务卡片确认项目、节点与设备。文件只读仍允许操作单独授权的界面。启动时复核执行器和目标，实际注入前再次检查对应端点。授权的工具不可用时该节点停止派发，不静默降级成静态审查。工具调用本身失败时，应由执行者报告未验证项。
- 同一 Core 中，工作流子任务对桌面、移动设备分别互斥。手机由 Agent 在列出设备后选择，因此目前所有移动节点共用一把锁。浏览器按任务隔离，最多四个工作流浏览器名额，同时受原有页面容量限制。普通对话仍沿用各自的控制权机制。
- Pi 1.10.0 及以上本地版本可使用 inspect 模式。只启用文件读取、搜索和本次注入的设备工具，禁用自动扩展加载与项目本地配置。该模式限制工具集合，不提供操作系统沙箱。普通对话保留原来的 native 默认权限。
- 原生审批只对当前节点授权、当前端点发布且身份匹配的设备工具选择单次允许。Kiro 仅提供限定名和空参数时，只自动确认上述三项只读探针。其他需要确认的操作保留正常审批。

## 复测

从仓库根目录运行。脚本会调用已登录的原生 CLI 并消耗模型额度。测试创建临时项目和内存数据库，使用仓库内的本机 CUA 驱动。测试代理仅转发三种无参数查询，向模型返回成功或失败标记，隐藏设备、应用和浏览器清单。原生 CLI 仍可能自行保留会话。请在可信环境中运行。

```sh
cargo build --locked -p agent-store --example live_device_tools
export DOGCODES_TEST_MODEL_PI=kimi-coding/kimi-for-coding
export DOGCODES_TEST_MODEL_QODER_CN=gfmodel
export DOGCODES_TEST_MODEL_ANTIGRAVITY=claude-sonnet-5-5
driver=apps/desktop/src-tauri/resources/computer-use/aarch64-apple-darwin/cua-driver
python3 scripts/device-tool-matrix.py --live --driver "$driver" --skip muse --skip qoder
python3 scripts/device-tool-matrix.py --live --driver "$driver" --skip muse --skip qoder --workflow
```

末尾可追加单个或多个 provider ID，例如 `pi minimax-code`。脚本从内置清单发现安装，默认使用各 CLI 的可用默认模型，DeepSeek Harness 使用 Flash。通过 `DOGCODES_TEST_MODEL_<大写且连字符换成下划线的 ID>` 指定具体模型。脚本逐行输出 JSON，未安装、超时、回合失败或缺少成功回执均返回非零退出码。显式排除的项标为 skipped。

- [原生测试入口](../../crates/store/examples/live_device_tools.rs) 与 [只读代理](../../crates/store/examples/support/device_probe.rs)
- [矩阵脚本](../../scripts/device-tool-matrix.py) 与 [设备授权及并发控制](../../crates/core/src/workflow/devices.rs)
