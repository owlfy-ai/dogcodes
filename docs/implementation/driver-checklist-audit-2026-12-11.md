# Driver 适配层核对（2026-12-11）

对照 t3code `docs/internals/03_providers.md` 中跨 provider 的陷阱清单，核对 codex、claude、acp（10 个 ACP agent）、pi、zcode、antigravity 六个 driver。核对方式是读代码路径，不是实机运行；“通过”表示代码中有对应处理，并不代表各厂商 CLI 的行为都经过真实验证。

| 条目 | 结论 | 依据 |
| --- | --- | --- |
| 不按名字分支，按能力声明 | 通过 | driver-api 的 `supports_*`、`resume_capability`；ACP 的恢复能力来自 initialize 探测 |
| 不冒充权限模式 | 通过 | 各 driver 只暴露原生模式（Pi 只有 `native`）。Antigravity 的桌面审批走原生 PreToolUse hook，失败时拒绝 |
| “Default”只是占位值 | 通过 | 模型选择用 `Option`，`"default"` 只出现在原生权限模式 id 中 |
| 早停 | 通过 | Codex 的 actor 在 `turn/start` 返回后才处理停止，ACP 的 `session/cancel` 排在已发出的 `session/prompt` 之后 |
| 所有终止路径收尾 | 审批：通过；工具调用：未核对 | turn 一旦进入 `turn.completed`、`turn.failed`（中断、额度耗尽也记为它）或 `turn.connection_lost`，store 就会关闭这个 turn 的全部待审批。driver 自己会发 `ApprovalClosed`/`QuestionClosed` 的只有 claude、codex、pi、antigravity，以及 ACP 里 CodeBuddy 的提问路径。只有 `tool.started`、没有 `tool.completed` 的工具调用在 turn 结束后怎么展示，没有核对 |
| 额度耗尽单独分类 | 通过 | 六个 driver 都用 `QuotaExhausted`/`TurnQuotaExhausted`，判断靠 `explicitly_reports_quota_exhaustion` |
| 软链接工作区 | 通过 | 读取厂商本地历史时先 canonicalize（Grok、CodeBuddy、ZCode）；其余比较的两端都来自应用自身 |
| 不剥离环境中的凭据 | 通过 | `agent_runtime` 用 `env_clear` 加白名单 |
| 健康检查保持被动 | **已修一处，另有一项待决定** | 见下文 |
| 存储的选项被厂商下架时跳过而非报错 | **按设计不同** | 见下文 |

## 已修：ACP 就绪探测会话不关闭

启动时 `connect_ready` 会为每个 ACP agent 发一次 `session/new`，探测完成后保留这条连接，供第一个任务复用；探测会话却从未关闭。现在只要 agent 声明支持 `sessionCapabilities.close`，探测结束后就会尽力关闭它（`crates/acp-driver/src/lib.rs` 的 `ProbeReady`）。原有的探测测试加了一条断言，去掉这处修复后测试会失败。

## 待决定：ACP 启动探测会创建真实会话

ACP 只有在 `session/new` 之后才会公布模型和权限模式，所以启动探测、目录读取（`Catalog`、`PermissionCatalog`、`CatalogWithAllEfforts`）都要开真实会话。`mcpServers: []` 只排除了应用自己注入的 MCP。agent 读取用户自己的 MCP 配置、执行 SessionStart 一类 hook、把会话写入原生历史，这些都可能发生，取决于各厂商的实现，目前没有实测。t3code 的做法是：后台检查只做 initialize，开会话的探测只在用户显式刷新或首次配置时做。要不要改，取决于是否接受启动时目录为空、等到首次使用时再加载。

## 按设计不同：下架的思考强度直接报错

已存储的思考强度不在新目录里时，ACP 的 `models::select` 会返回 `CapabilityUnavailable`，界面显示“此模型不支持所选思考强度”（输入框标为“已保存的强度”）。t3code 的规则是跳过下架的选项。权限模式在前端已经会回退到默认值，思考强度目前没有。

## 后续

真实 CLI 的行为改由 `crates/agent-tape` 录制回放来固定，用法见该 crate 的 README。ZCode 和 Antigravity 尚未接入录制场景。
