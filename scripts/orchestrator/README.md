# Orchestrator 验收

[Bot 连续会话、Worker 回传与按需编排设计](continuous-bot.md)

[主 Agent 持续编排、Bot 独立目录与验证记录](agent-led.md)

日常回归执行 `node scripts/orchestrator/replay.mjs`。使用离线驱动、临时 Git 仓库与回环端口，不请求在线模型。结果保存在 `target/orchestrator/replay-*.json`。

## P40 真实 Agent 联测

联测使用已登录的 Codex 和 Claude Code，会消耗模型额度，运行项目代码，并将公开样例、合成数据及测试截图提供给参与的模型。需要 Node 22.13+、Rust、Git、tar、本地已有的公开提交 `b7aa70498cbd08d7663461cbfb3c6c81fff39d48` 和 DogCodes 的 `origin/main`。运行前确认该引用指向公开官网版本。只使用临时目录，不向原项目采纳、不推送。完整运行还需要本机 Browser Use 已安装的 CEF。

```sh
# macOS 示例。也可指向已安装运行时的开发版 browser-profiles 目录。
export DOGCODES_TEST_CEF_PROFILES="$HOME/Library/Application Support/codes.dog.desktop/browser-profiles"
node scripts/orchestrator/live.mjs --run
```

也可运行 `pnpm test:orchestrator:live --run`。追加下表中的单个参数即可只跑该组。未指定 `--run` 不会启动模型。只有 review 组需要 CEF。命令行逐组输出进度，失败即停，不自动重跑付费任务。

| 参数 | 验证内容 | 通过条件 |
| --- | --- | --- |
| worker | 单人调研与追问 | 在新任务中复用原执行者的交付，检查任务关联与回传 |
| lead | 主 Agent 根据交付继续调查 | 通过 MCP 读取专属技能。首份报告到达后新增一次检查，最终答复包含两份证据，Worker 报告不包含私有标记 |
| concurrent | 全局 Bot 自主选择项目，两个 Agent 并行调研后交叉核对 | 汇总节点的两份输入逐一匹配上游报告、任务和尝试次数 |
| concurrent | 同时运行另一项目的独立任务 | 记录三个节点同时执行的快照，报告包含各自项目文件里的随机批次号，不能混入另一项目的批次号 |
| development | 从自然语言需求到交付 | 探索官网下载模块，自动分配实现和独立测试，编写代码，运行 Node、验收和审查，核对批准的提交 |
| review | 官网交互与自动返工 | 预设测试流程在第一轮故意遗漏平台名，CEF 点击后必须捕获缺陷，协调者安排修复，同一断言复验通过，核对截图摘要 |
| review | 已批准版本的代码行批注 | 通过桌面端使用的本地 API 提交真实差异行号，拒绝重复旧批注，清除旧批准，校验新版本、指定修改和复验结果 |
| linked | 客户端与服务端交接 | 在两个独立 Git 仓库中扩展官网下载模块。先验收服务端，客户端收到指定提交的验收摘要后才可执行。最后将两份已批准模块放在一起运行接口断言 |

开发、调研和联动使用 Bot 生成的计划，测试程序检查项目、权限和分工后确认原计划。界面缺陷注入使用固定计划，便于复现。联动检查覆盖两个 JavaScript 模块间的数据契约，不覆盖线上 HTTP 或生产部署。并发测试的批次号用于发现串线，不构成文件系统隔离证明。

每组保留独立的临时证据目录，路径见终端的 `evidence` 行和 `target/orchestrator/p40-*.json`。目录包括工作区、计划、报告和执行快照，请勿公开上传。只对自己生成且可信的 linked 证据，可用下列命令重新核对两份交付版本和原仓库状态，并运行模块联调，不重复调用模型。

```sh
cargo run --locked --target-dir target/orchestrator -p agent-store --example live_p40 -- --verify-linked "$EVIDENCE_DIR"
```

## P41–P45 开发与验收

### P41 用 DogCodes 验证开发流程

以下四组需要主动指定，默认 P40 联测不会额外启动它们。每组使用独立的临时仓库。执行前确认 Codex 与 Claude Code 能正常使用。

| 命令 | 覆盖范围 |
| --- | --- |
| `node scripts/orchestrator/live.mjs --run routing` | 不指定 Agent 名称。验证实现和测试均自动从至少两个可用执行者中分配，且实际提供方不同。只生成计划，不启动子任务，不计入完成率。 |
| `node scripts/orchestrator/live.mjs --run center` | 以任务中心搜索函数的旧版本为起点。Bot 探索、拆分后由 Codex 实现、Claude Code 补测试、Codex 审查。通过后单独提取已批准版本，用独立断言检查跨字段、全角、特殊空格和希腊字母。此组只向模型提供两个样例文件。 |
| `node scripts/orchestrator/live.mjs --run conflict` | 两个 Agent 并行改同一行，检查已合入的贡献保留、冲突方基于新提交返工、两种行为都通过。 |
| `node scripts/orchestrator/live.mjs --run continuity` | 两个公开模块、独立进程、同一份 SQLite。恢复时重放确认，校验六个任务和联动契约。以本机临时裸仓库验证断线和重放，最后输出两张已完成的手机监控卡片。 |

桌面与手机共用本机生成的 `monitor.json`。在独立的 dogcodes-app 副本用下列命令将监控响应传给 Flutter 集成测试。文件仅限上述临时项目。测试验证任务、步骤、验收版本和断线控制逻辑，未覆盖真机网络传输。

```sh
flutter test -d "$SIMULATOR_ID" --dart-define="DOGCODES_MONITOR_FIXTURE=$(base64 -i "$EVIDENCE_DIR/monitor.json")" integration_test/workflow_panel_test.dart
```

### P42 可靠性

桌面本地 Metrics 接口提供本次工作流的验证结果、返工、工作区恢复、执行者切换、协调者切换、额度失败和未确认指令计数。独立候选及纯报告的 verified 为 null。retriesAfterStopIncludingManual 包含手动重试，不能直接用来认定自动重启。主动停止、防串线、不可伪造交付、工作区恢复分别由离线回归断言验证。

`node scripts/orchestrator/quality.mjs target/orchestrator/p40-*.json` 只汇总 development 和 center。每次启动即记一份，包含失败和中断。保留报告和原始证据目录。首轮通过要求计划获得启动、实现和测试分属两个提供方且没有结构或格式纠错。完成要求当前版本、轮次、测试、验收、批准和节点终态一致，且独立检查通过。额外干预按联测中未获处理的审批和需要用户处理的状态计数，初次确认、限定文件的模拟授权不计入。该数据仅表示测试场景。

- 首轮目标 95%，完成目标 85%，单任务额外干预最多 1 次。最低样本量暂定为 20 次，仅用于回归筛查。
- 退出码 0 表示这组样本达标，1 表示未达标或证据矛盾，2 表示样本不足或干预数据缺失。重复工作流 ID、重复任务 ID 及虚假完成不能通过。旧版报告缺字段时不可按零补齐。

### P43 任务中心

搜索支持项目、任务、执行者、步骤类型与状态组合。回车打开首项，下方向键聚焦首项，Esc 先清空关键词再关闭。运行中可选「补充要求」将对话绑定到目标任务，确认内容后自行发送。有未发送草稿时隐藏快捷操作，避免误发。任务卡片继续显示当前实际执行者及并行数量。

### P44 验收与撤销

当前轮次与版本的检查结果显示在验收记录摘要。确认采纳和撤销时都可展开指定版本的差异。撤销只作用于一个本地项目，不会改变其他项目或撤回远端发布。仅桌面本地用户可以发起。校验版本、项目、原始提交及相关文件内容，拒绝覆盖后续编辑。Git 项目涉及已暂存文件时请先核对。写入回执失败时尝试恢复已应用的文件，冲突时保留现场。候选版本仍保留，可重新采纳。

### P45 发布前回归

`node scripts/orchestrator/soak.mjs 3` 连续运行三轮离线验收。轮数可设为 1–500。每轮有独立 JSON，汇总文件为 `target/orchestrator/soak-*.json`。进程中断时保留未通过标记。记录同一个 Git HEAD、平台、架构和耗时。离线回放每轮都创建新进程，长时间驻留、签名安装和升级需另外验证。

手动运行 GitHub Actions 的 Orchestrator regression 可在 macOS、Windows 和 Linux 分别执行桌面组件、类型和离线回归测试。只上传离线报告，不运行付费模型，不发布安装包。发布评审还需核对真实 Agent 样本、模拟器结果和各平台的实际运行记录。

## P46–P51 编排工具与动态计划

### P46 驱动

桌面应用和守护进程把当前可执行文件作为本机 stdio 桥。每个编排会话使用独立的回环端口和随机凭据，仅在当前请求处理时提供工具。协调者切换账号时重新建立连接。普通对话、提交摘要和执行任务不会因此获得编排工具。编排操作只接受 MCP 调用。桥程序缺失、无法监听或驱动未接入时返回 `mcp_unavailable`，不会派发任务。普通答复直接使用 Markdown。即使答复中包含完整的 JSON 计划，也只作为文字显示。

| 驱动 | 规划会话的接入点 |
| --- | --- |
| Codex | 临时线程配置 |
| Claude Code | 严格 MCP 配置和限定工具名 |
| Grok | 会话独立的 GROK_HOME、受限 MCP 和原生会话恢复 |
| ZCode | 会话级服务器和工具白名单 |
| Pi 0.99 及以上 | 临时扩展注册服务器，限制工具前缀 |
| Muse | 空预设，禁用 shell 和写入，信任范围限于本次临时目录，使用 ACP 注入 |
| CodeBuddy、WorkBuddy | 同一严格配置分支和 ACP 接口，账号独立 |
| Qoder 国内版、国际版 | 同一严格配置分支和 ACP 接口，账号独立 |
| Antigravity、Kimi、Kiro、OpenCode、DeepSeek Harness、MiniMax Code | 各自的隔离启动配置及 ACP 会话 |

### P47–P48 计划与恢复

`dogcodes_orchestrator` 暴露项目、Agent、模型和工作流查询。项目检查、模型查询和报告读取提交给 Core，在下一轮推理带回结果。模型可以依次调用 `create_plan`、`add_tasks`、`update_task`、`validate_plan` 和 `submit_plan`。最多 8 个节点，输入只能引用已添加的节点，批量添加失败时保留上一版。可选 revision 用于检测过期修改。提交只封存一个提案，不能直接启动执行。重复提交不会生成第二个工作流。

本地草案写入 bot.plan 事件。桌面收件箱只接收请求号、版本、节点 ID、类型和依赖。上一次推理中断或出错后，本机用户立即重发相同需求时，只有 Bot 配置版本、所选项目和工作流、项目目录及版本、执行者映射仍匹配才提供该草案。不会恢复审批、自动启动或重放上一轮动作。新对话、正常完成、手机和局域网请求不复用本机草案。恢复只查最近 128 条相关事件。

### P49–P50 执行与展示

协调者在收到执行信号后可查询验收证据、追加辅助任务、调整未开始任务的输入和说明、要求相关执行者返工，或提交综合决策。Core 检查当前票据、预算、角色、设备权限、执行状态和依赖。验收要求对应版本的证据。规划期间对话中只显示最新草案的阶段与并行关系，提交后由实际工作流图接管。节点显示新增或调整标记，悬停查看决策原因。

### P51 可复查的验证

离线回归需要本机 Python 3 和回环网络。Unix 上的模拟 CLI 检查真实驱动启动参数、配置和 MCP 请求。Pi、ZCode 另有会话测试。工具清单、协议握手和真实模型调用分别记录。

```sh
RUST_MIN_STACK=16777216 cargo test --locked --target-dir target/orchestrator \
  -p agent-core -p agent-store -p acp-driver -p codex-driver -p claude-driver \
  -p antigravity-driver -p zcode-driver -p pi-driver --lib -- workflow orchestrator planner mcp
```

单独运行需要真实模型的 Rust 单元测试时，先构建 `live_autonomous_goal` 示例，并将 `DOGCODES_TEST_MCP_BIN` 设为该示例可执行文件的绝对路径。测试进程本身不提供 stdio 桥。示例程序使用自己的桥，无需这个环境变量。

本机安装 Pi 和 Muse 后可执行 `python3 scripts/orchestrator/planner_probe.py`。脚本使用临时 HOME，Pi 只读取 RPC 状态，Muse 使用 echo。它检查 initialize 和 tools/list，不需要账号，也不能证明付费模型会调用工具。可在命令末尾单独指定 pi 或 muse。

以下两项需要已登录的 Codex 和 Claude Code，会消费额度。第一项仅规划，要求观察到创建、追加和提交。第二项在官网下载模块的隔离副本上执行开发、测试和审查。检查 evidence 目录下 reply.json 的 planningTools 与 tools，分别表示 MCP 调用轨迹和 Core 处理的请求。执行是否成功以最终提交对应的测试和验收记录为准。

```sh
DOGCODES_PROBE_CLAUDE_MCP=1 cargo run --locked --target-dir target/orchestrator \
  -p agent-store --example live_autonomous_goal -- --run --routing
cargo run --locked --target-dir target/orchestrator \
  -p agent-store --example live_autonomous_goal -- --run
```
