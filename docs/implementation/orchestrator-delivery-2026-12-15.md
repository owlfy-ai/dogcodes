# 多 Agent 协同开发与验收

2026-12-15 · 接续 [P1–P7.1](orchestrator-v1-2026-12-14.md)。本文按[设计中的并行开发与验收目标](../agent-orchestration.md#5-并行开发与代码集成)划分 P8–P11。

## 从主聊天发起

> 帮我在钵钵虾中实现会员积分系统，Claude 负责后端，Gemini 负责前端，GPT 负责测试，Kimi 负责审查。你自行协调他们，发现问题就安排返工，直到功能开发完成、测试通过，再通知我验收。

用户只需在全局 Bot 输入目标和分工。助手从已登记项目和可用 Agent 目录选择实际安装，提出依赖关系、接口约定、验收条件与返工预算。桌面任务卡片展示项目、执行者、写入权限、基线、检查命令和返工上限。确认授权后开始工作。执行者原生权限仍然有效，可能需要单独审批。临时目录和工作分支由 Core 分配。

| 步骤 | 谁来做 | 放行条件 |
| --- | --- | --- |
| 1. 并行开发 | Claude Code 编写后端，Antigravity 执行 Gemini 前端任务 | 各自独立交付，Core 收集和核对文件变更 |
| 2. 集成 | Core 按计划顺序合入改动 | 结果包含两个来源，冲突已解决 |
| 3. 补充测试 | Codex 根据需求和集成代码编写用例 | 仅允许交付测试范围内的修改 |
| 4. 独立验证 | Core 在集成版本运行项目检查 | 所有命令通过，测试命令有实际通过的用例 |
| 5. 审查 | Kimi 查看累计差异、上游报告和本轮测试结果 | 对当前提交明确通过，或附上问题和责任节点 |
| 6. 验收 | Core 在卡片展示结果并发出通知 | 用户查看差异后可主动采纳 |

步骤 4 失败或步骤 5 要求修改时，在预算内重新执行有关节点及其下游。未请求审查的计划不额外派发审查者。仅请求提案或普通报告仍走原有流程。

## P8 · 任务隔离

[Bot 工具](../../crates/core/src/workflow/tools.rs)在 dispatch 中提供 delivery 字段。上例的分工可以表示为以下参数。项目和 Agent 键只在本次工具调用中有效，用户无需输入这些参数。

~~~json
{
  "projectKey": "p1",
  "goal": "实现会员积分系统",
  "delivery": { "maxReworks": 2, "candidates": false },
  "nodes": [
    { "id": "api", "agent": "a1", "kind": "implement", "instruction": "实现积分查询与入账接口，重复订单只计一次", "inputs": [] },
    { "id": "ui", "agent": "a2", "kind": "implement", "instruction": "对接约定接口，展示积分和异常状态", "inputs": [] },
    { "id": "tests", "agent": "a3", "kind": "test", "instruction": "覆盖重复入账、余额显示与失败场景", "inputs": ["api", "ui"] },
    { "id": "audit", "agent": "a4", "kind": "review", "instruction": "审查需求、改动和测试证据", "inputs": ["tests"] }
  ]
}
~~~

- [绑定和校验](../../crates/core/src/workflow/orchestrate.rs)由 Core 完成。多个写入节点或测试作者自动进入隔离交付。旧的单写计划仍可使用普通工作流。并行实现的接口约定由助手写进分工。Core 校验图和访问权限，业务语义由 Agent 与验收者核对。
- 要求单一本地 Git 根目录、有效提交、干净的索引和工作区。远程项目、额外目录、子模块，以及进行中的合并和变基均不进入此模式。忽略文件、开发机的依赖目录和未提交改动不会复制过去。
- [工作区](../../crates/core/src/workflow/delivery/git.rs)使用应用管理的私有 Git 对象库。每次尝试都有自己的工作树和固定基线。写入、审查和验证互相隔离。工作树防止正常操作互相覆盖，无法代替系统沙箱。只授权可信项目，项目测试会在本机执行代码，安装依赖可能访问网络。

## P9 · 集成和候选

Core 把私有工作树中的差异保存成可追溯的提交，按计划顺序集成。每次记录节点、尝试、起点、来源、合并前后版本和文件列表。Git 校验来源和原集成提交都在结果历史中。变更涉及受保护配置、锁文件、部分脚本、密钥、符号链接等时转人工核对。发生内容冲突时保留来源，让冲突节点以最新集成版本重新实现，计入返工预算。

要求“各做一个独立版本”时使用 candidates 模式。保留共同基线和各自差异，不互相合并，不自动验证或返工。卡片标为“待选方案”，可比较并选择其中一个版本。采纳前应另行验证。

## P10 · 什么算通过

[检查器](../../crates/core/src/workflow/delivery/verify.rs)从原项目选择固定命令，模型无权提供 shell 命令。支持 Node、常见包管理器的 test 脚本、Cargo、Go、pytest 和 unittest。带 npm 或 pnpm 锁文件的项目先按锁文件安装依赖并禁用安装脚本。没有通用 test 脚本但包含 tsconfig.electron.json 和 tests 目录的 Node 项目先编译 Electron，再运行 tests/*.test.mjs。

每条检查限时 15 分钟。卡片保留轮次、提交、命令、环境摘要、时间、退出码和脱敏输出末尾。证据摘要绑定命令、环境标记和提交。安装和编译只算准备步骤。测试退出码必须为零且输出中有受支持的通过计数。没有可用命令、零用例、未知格式、超时或进程中断时停止交付。通过计数不能证明覆盖了所有业务要求，项目脚本和测试内容仍需审查。

[审查指令](../../crates/core/src/workflow/handoff.rs)要求在报告末行返回单行 JSON。通过时返回 `{"verdict":"approved","head":"完整提交号"}`。需要返工时返回 `{"verdict":"changes_requested","head":"完整提交号","owners":["ui"],"findings":"积分单位错误，应显示积分"}`。无结论、旧版本、无效责任节点或已修改的审查工作区都会阻止交付。

## P11 · 有限返工与人工验收

- [交付状态机](../../crates/core/src/workflow/delivery.rs)把普通测试失败及输出交给实现节点，重新执行受影响的下游。审查意见只重派指定责任节点及其下游。复用未受影响的成果，每轮在新版本重新验证。依赖安装失败单独提示。助手建议自主协作默认允许 2 次返工，可授权 0–3 次。每节点总尝试数还受计划上限约束。
- 未确认的执行结果不会当作成功。恢复时按持久化事件重建轮次、尝试和证据。进程丢失的验证标记中断。预算耗尽、工作区异常、项目变动等情况保留成果并提示用户处理。暂停冻结后续调度，停止不会回滚已经产生的文件。
- [任务卡片](../../apps/desktop/src/workflow/DeliveryPanel.tsx)内可查看贡献、测试输出、返工原因、集成差异和保存目录。开启桌面通知后，验收就绪或阻塞时按工作流提示，点击通知回到任务。原生审批和失败仍可能提前提醒。
- 只有本机用户可采纳。Core 再次核对版本、原项目状态和差异可应用性，成功后在原项目留下未暂存变更，用户自行决定提交或推送。已采纳回执可重放。私有工作区保留以便核对，可能占用磁盘。

## 如何复现

[离线端到端回归](../../crates/store/src/workflow_tests/delivery.rs)使用脚本模拟 Bot 和四个执行者，实际执行 Git、SQLite 投影重建和 Node 测试。会员积分示例第一轮测试失败，第二轮验证通过但审查要求前端返工，第三轮通过，生成一条验收事件。另覆盖合并冲突、控制文件、独立候选、空测试、过期审查、预算耗尽、原目录变化和重复采纳。

~~~sh
cargo test --locked -p agent-store --lib workflow_tests::delivery
cargo test --locked -p agent-core --lib workflow::
cargo test --locked -p agent-core --lib isolated_electron_install -- --ignored
pnpm --filter @dogcodes/desktop exec vitest run --maxWorkers=4
pnpm --filter @dogcodes/desktop build
~~~

第三条命令需要 Node 22 以上和可安装的 TypeScript 5.9.2。用临时项目验证安装、编译和执行测试。以上回归不修改钵钵虾项目。

[真实 CLI 联调入口](../../crates/store/examples/live_delivery.rs)默认只探测驱动版本。运行 `cargo run --locked -p agent-store --example live_delivery` 可检查本机环境。显式追加 `-- --plan` 会调用实际编排模型，追加 `-- --run` 会尝试在临时项目中执行四方联调，两者均可能消耗账户额度。遇到原生权限审批时联调程序停止，不替用户授权。离线测试与版本探测不证明四家真实账户已经联合完成开发。
