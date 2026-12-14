# 从 Loom 到 DogCodes 的编排工程笔记

2026-12-14 · [主设计](agent-orchestration.md) 的实现补充 · DogCodes 基线 `35ae08793d35` · [Loom 源码快照](https://github.com/cosmix/loom/tree/eac37ed836f6622b2e3d3642dac847443146c499/loom) `eac37ed836f6`

**第一条可运行路径选「钵钵虾订单统计，三份独立提案，Claude 综合评选」。** 用主设计第 2.2 节的固定计划、假执行器和真实 SQLite。先证明进程在任意两步之间退出，重启后仍能说明每份提案来自哪次执行、评选拿到了什么、为什么还能或不能继续。下文的 DogCodes 接口、事件名和测试均为建议，完成状态见 [CURRENT_WORK](CURRENT_WORK.md)。

| 开工顺序 | 采用 Loom 的做法 | 在 DogCodes 中落到哪里 |
| --- | --- | --- |
| 第一批 | 候选与启动分开、旧执行者失效、失败可重投 | Core 的纯决策函数、Workflow 单流认领、可重放的消费记录 |
| 接真实执行器前 | 启动前留身份、启动后核实归属、明确阻塞原因 | 两条独立子命令、既有 Run 控制、权限复查、重启核对 |
| 接写代码前 | 执行前固定验收约定，结果应用时再验版本 | 绑定实际工作区内容和检查定义，区分基础设施问题与代码缺陷 |
| 开放隔离多写前 | 预警文件重叠、计算合并候选、校验目标指针 | 独立集成目标、保留用户现场、重新验证合成结果 |

## 1. 调度器每轮究竟做什么

Loom 的 [start_ready_stages](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/stage_executor.rs#L108) 从快照取候选，记录排队开始时间、容量和每个阶段的阻塞原因。快照完成后，单个候选启动出错不会中断其他候选。注意[加载快照](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/lifecycle_snapshot.rs#L40)本身仍可能因一份坏记录而失败。DogCodes 应按工作流隔离计划解析错误，避免一个损坏的计划阻塞其他项目。到 [start_stage](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/stage_executor.rs#L178) 才在准入锁内重读阶段、检查暂停与依赖、尝试接管存活会话，最后排除仍占用的旧执行者。离开就绪集合时会清掉这次排队的时间。

建议在 `crates/core/src/workflow/` 新增纯函数 `decide(snapshot, now) -> Vec<Decision>`。快照由已确认计划、当前尝试、可验证产物、待执行命令、停用与容量信息构成。函数不读数据库、不开进程、不调用模型。给相同快照和时钟必须输出相同顺序的决定。

- 先处理已受理命令、旧回报和取消，再沿依赖边计算候选。按就绪时间和稳定节点 ID 排序。区分 `wait_input`、`capacity`、`paused`、`ownership_unknown`、`permission_missing`。只在原因变化时发用户可见更新。
- 一轮内按剩余容量选取，已认领但尚未启动的节点也占位。跨工作流最后一个名额由同一 Store 写事务裁决。普通聊天延用原准入规则，工作流配额不代替 Driver 自身限制。
- 用预期 Workflow 流版本提交认领，版本冲突后重读再算。可整批追加同一工作流的认领事件，也可逐个重算。不要用同一旧版本分别提交三个兄弟节点。
- 评选的等待原因可显示为「已收到 2/3，Gemini 等待可用账户」。点开能看到上次尝试与下一步。即使第三份刚好写入，用户的暂停仍可能先于子命令受理生效。

**首个测试让两个调度循环读到相同版本**，可用容量为 2。断言只有两条有效认领，第三个节点等待。释放一个名额时第三个马上启动，另一个慢节点无需结束。对应 [Loom 单轮调度测试](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/stage_executor_pass_tests.rs#L23)。

## 2. 派发时要防住的三个断点

Loom [预写会话并关联阶段](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/stage_spawn.rs#L120)，在同一次锁内更新中设置 Executing 和会话 ID。准备工作区期间发生的暂停还能拦住首次启动。若外部进程已活着但 Running 记录没写成，[恢复逻辑](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/recovery_sessions.rs#L101) 先判断存活性，[补齐启动记录](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/launch_completion.rs#L38) 失败仍保留跟踪。过新的无身份记录延后判断，探测错误保留原归属。

DogCodes 已有不同的进程边界。[Core 受理路径](../crates/core/src/lib.rs#L1715) 先持久化 `turn.queued` 和回执，再建立内存归属、发布事件、启动异步工作。去重命中不会重新启动。Ack 与外部启动之间存在真实空隙。下面以 `p3` 的首次尝试为例。

| 断点 | 持久事实 | 恢复时的动作 |
| --- | --- | --- |
| A · 已认领，创建子任务的响应丢失 | Workflow 已保存预分配的子 Task ID、创建意图和完整命令身份 | 先用 [command_receipt](../crates/core/src/lib.rs#L1047) 查原命令。命中则从回执范围核对子任务创建事件。未命中且仍获准才交回原幂等入口，不换 ID |
| B · 已创建，提交前被取消 | 创建已受理，提交尚无有效回执 | 保留空子任务关联。子流追加前在写事务内检查当前尝试和取消状态，拒绝过期提交。不能拿建任务的 Ack 当提交的 Ack |
| C · 已入队，启动状态不明 | 提交回执及 `turn.queued` 给出实际 Turn / Run，外部执行可能已开始 | 绑定原 Run，核对后续事件。沿用 [启动恢复](../crates/core/src/recovery.rs#L271) 的 `turn.connection_lost` 与 `unknown` 语义。禁止自动补发原提示词或假设工作区已回滚 |

[命令指纹](../crates/core/src/command_identity.rs#L23) 覆盖 schemaVersion、actor、expectedStreamVersion 和 payload。投递时间和 commandId 可以变化。`CreateTask` 和 `SubmitTurn` 各自保留独立键及可重建原请求的受保护引用。提交意图须等子流实际版本确定后才生成。不得根据当前默认模型或刚更新的模板重新拼装旧请求。

### 2.1 实现时容易遗漏的边界

1. [Store.append](../crates/store/src/lib.rs#L340) 已在事务内先查去重，再校验单流与版本。建议为内部追加请求增加受信任的派发条件，在新写入之前读取 Workflow 投影，核对节点归属、当前尝试、子 Task、命令指纹、有效输入与授权。子命令只写子流。取消和受理按提交顺序裁决。兄弟节点的进度不能让本次合法提交无故失效。
2. [ActorRef](../crates/protocol/src/lib.rs#L73) 目前只有本机用户、恢复系统和配对设备。原发起人、确认授权与调度器执行身份应分别保存。入口从已确认计划派生受限授权，外部请求不能自填内部身份或跳过校验。手机解绑或权限收紧后重新核准新派发，已受理回执仍能核对。
3. 子流先受理时，取消须从已受理记录找回 Run，即使 Workflow 还没收到绑定事件。把启动前的最终复核与 [Run 控制](../crates/core/src/run_control.rs#L163) 的停止顺序接通，覆盖 `begin_dispatch` 前后的竞态。SQLite 事务内不等待 Driver。只有 Driver 明确支持可靠重连且身份一致时才考虑接管，单靠 PID 或目录相同不够。

## 3. 终态晚到、重复和丢失

Loom [崩溃处理](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/crash_handler.rs#L281) 在更新时再次核对会话归属，在同一写入中记录失败、累计时长、增加重试计数并转入 Blocked。写入失败保留事件供重投。它的 [契约阶段预算](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/contract_budget.rs#L1) 让在线处理与重启恢复使用同一计数入口。[验证结果应用](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/host_verify/apply.rs#L7) 先写阶段和检查点，最后写 applied 标记，崩溃时可以补完。

DogCodes 可以利用已有 SQLite 事务减少中间状态。**消息允许重复到达，只有当前尝试能改变依赖、预算和交付状态。**

| 建议投影 | 唯一性或约束 | 负责解决的问题 |
| --- | --- | --- |
| `workflow_attempts` | `(workflow_id, node_id, attempt_no)` 唯一，记录创建修订、子任务、Turn、Run 和冻结输入。节点只指向一个当前尝试 | Claude 的提案与评选互不覆盖，重试保留历史 |
| `workflow_dispatches` | 每个命令键唯一，绑定尝试、命令种类和请求指纹 | 响应丢失后找回原命令，区分建立会话与派发 |
| `workflow_consumed` | `(workflow_id, source_sequence)` 唯一，一次消费处理该事件影响的全部边 | 在线推送与重放重叠时只记一次。相同结果若以两个不同序号上报，再由尝试终态保护 |
| `workflow_inputs` | 每个消费尝试的每个输入槽只绑定一个生产尝试、产物版本及哈希 | 评选可复现，重跑一份提案能定位所有受影响结果 |

以上投影都从事件重建。关键转移在一个 Workflow 追加中保存来源序号、归属判断、计费和状态变化，投影同事务更新。不要先写「已消费」再另起事务做业务更新。回放仅更新投影，不能调用执行器。

### 3.1 事件消费的两个边界条件

- [sync_events](../crates/store/src/lib.rs#L704) 按 `sequence > cursor` 分页，[永久删除](../crates/store/src/task_lifecycle.rs#L135) 会删除旧事件。全局序号可以跳号。用持久分页核对到已扫描的位置，不能因为在线先看到 105 就把扫描游标从 100 改成 105，也不能永远等待已删除的 101。先接 live 再补读，忽略自身无关事件，不为每个无关事件再写一条推进游标的事件。
- 终态有可能比 Workflow 的 Run 绑定更早到达。未绑定时不能把相关子事件当成无关事件永久跳过。按预分配的子 Task 暂存待核对项，或在绑定时从 Ack 起始序号补读至当前高水位。用 Task、Turn、Run 和当前尝试联合匹配。缺失关键事实时保留待核对状态。

[删除代码](../crates/store/src/task_lifecycle.rs#L89) 还会扫描留存事件里的文本引用以保留产物。必须覆盖活动引用拒删和终态释放引用两条路径。若 Workflow 历史永久保存裸产物 ID，单删投影不会释放内容。建议先定义父交付删除时的事件清理与共享引用保留，再开放永久删除。按[现有数据库策略](implementation/database-initialization.md)验证空库初始化及投影重建。

## 4. 给评选者什么，给重试者什么

Loom 将这两种输入分开处理。

- **跨节点交接**。[Dependency Findings](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/signals/generate/findings.rs#L29) 从已接受的直接依赖中挑选相关、尚未处理的记录，结合文件模式和上下文路径过滤。整段上限 1600 字节。[测试](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/tests/dependency_findings_contracts.rs#L184) 覆盖伪标题、超长扇入、路径规范化与恢复。该机制对知识阶段有例外，只适合做补充提示。
- **同一节点续跑**。[交接查找](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/handoff/generator/lookup.rs#L54) 已知上一会话时只在该会话内选取，未指定时可回退到阶段最新文件。[启动入口](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/stage_handoff.rs#L14) 区分没有交接与读取出错。DogCodes 对必需输入采用更严格的规则，缺少生产尝试 ID 直接等待核实。
- **来源身份**。[离线队列](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/spool_drain.rs#L14) 根据队列所在工作树归属写入内容。DogCodes 允许共享目录，因此身份必须来自 Core 已绑定的任务和执行通道。报告正文、文件名、模型自报的 ID 均无权替换来源。

在「钵钵虾」里，三个 proposal 是**必需交付物**。给 Claude 新会话的清单固定原需求、评分维度、三份提案的可读版本和一次生成的匿名顺序。按直接边授予读取权限，摘要按份分配预算，正文超出预算时可分段读取。读不全须明确标识并阻止完整评选。不要沿用 Loom 的字节常量裁掉第三份提案。排序映射和作者身份只留在 Core，恢复时沿用原映射。

例如 Gemini 第一次尝试超时，用户明确同意重试。`p3#2` 成为当前尝试后，迟到的 `p3#1` 只能写入历史。若评选已消费第一版，沿引用将评选标为过期。第二版准备好后生成新清单，保留另外两份原始提案。评选进行中收到上游失效通知时，回报应用处还要再查一次清单。

[现有产物读取](../crates/core/src/artifacts.rs#L82) 已校验任务归属、大小、媒体类型、元数据和原始内容哈希，入口允许本机用户和配对设备。建议抽取共用的内容校验，另加按输入槽授权的内部读取接口。禁止让模型提交任意路径或任意产物 ID 直接读取。伪造的 Markdown 标题只能影响显示文本，不能增删计划节点或授权工具。

## 5. 写代码的工作流如何避免自己给自己放行

### 5.1 将验收规则与实现分开

Loom 的 [契约阶段交接](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/event_handler/contract_phase.rs#L1) 在同一个 Executing 阶段里从契约编写会话交给实现会话。[Freeze 作业](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/host_verify/freeze.rs#L98) 绑定 HEAD、工作树摘要、契约文件和定义，执行前后核对，应用时再检查。[完成校验](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/host_verify/apply_binding.rs#L79) 对已提交内容核对被请求版本、实际版本和检查策略，晚到的绿色结果可能被拒绝。

DogCodes 首版先冻结验收约定，不额外启动一个 Agent。以订单统计为例，Claude 输出的方案列出「按付款还是下单时间、退款记在哪天、店铺时区如何处理」，把已确认口径、样例、允许执行的检查及版本一起交给 Gemini。仍有分歧的地方显示为假设，不自动当作已获授权的业务定义。GPT 审查读取相同约定与实际改动。若用户明确要求某个 Agent 写测试，单列节点，保留独立的失败、取消与用量记录。

| 采样时点 | Core 应保存或复核的内容 |
| --- | --- |
| 派发检查前 | 受信任的检查定义与版本、实际命令和环境摘要、目标主机、工作区身份、提交及纳入范围的未提交内容摘要 |
| 检查结束时 | 是否观察到并发改动、退出状态、结果与报告哈希。共享目录只凭前后哈希相等无法排除中途修改再还原，严格验证应使用隔离快照 |
| 结果用于放行时 | 尝试、输入、代码和规则仍然一致，证据可读且来自受信执行通道。无法证明时显示未验证，保留历史报告 |

[RecordTestResult](../crates/core/src/lib.rs#L1595) 限制系统身份，仍需补内容与规则绑定。Agent 可以建议检查，实际执行只能来自获准策略。借鉴 [失败指纹](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/host_verify/run_fingerprint.rs#L16)，按检查项排序并去除耗时噪声，识别重复失败。只把它用于提示「同一问题反复出现」和限制自动修复次数。完整性校验仍使用原始内容摘要。基础设施中断、用户取消、代码检查不通过分别处理。

### 5.2 隔离多写阶段的集成

Loom 的 [文件重叠检查](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/plan/schema/structural_checks.rs#L95) 只对互无传递依赖的阶段比较声明的路径模式，按前缀估计重叠并告警。适合给预览页提示「前后端都声明会改接口定义」。未声明的锁文件、生成物和共享资源仍可能冲突。DogCodes 保留[普通会话共享写入](HANDOFF.md#当前产品与实现约束)，首版工作流仍至多一个写节点。

隔离多写时参考 [合并计算](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/git/merge/tree.rs#L184) 和 [目标推进](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/git/merge/tree.rs#L280)。Loom 先算树，目标没有被检出时才带预期旧值更新引用，在主目录检出时走受保护快进，在其他工作树检出时阻塞。**DogCodes 应只推进用户授权的独立集成目标。**

1. 固定集成目标旧值 `T0` 和来源 `S`。计算候选，记录 `(T0, S, candidate, policy)`。目标已有检出目录时不得绕过它直接移动引用。补丁模式保留补丁哈希和应用后结果树。
2. 候选上跑共同验收。期间若目标前移到 `T1`，旧验收保留作历史，重新计算并验证。串行化范围限于同一集成目标的推进。
3. 若推进后崩溃，先核对引用、来源和结果树。已符合预期则补记成功，无法证明则待核实。禁止盲目再合一次。真实冲突交给解决者，目标占用或重叠的本地改动交给用户，输入未变化不重复唤醒 Agent。
4. 启动失败、取消、合并受阻均保留现场。清理动作验证归属并检查分支提交、暂存区、未暂存及未跟踪文件。参考 [启动失败保留现场](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/spawn_publication_tests.rs#L87) 与 [主目录有本地改动时的合并测试](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/tests/merge_off_checkout.rs#L114)。

## 6. 新分支的第一批测试

下面按依赖顺序拆分，建议每一步都能独立跑通。首个演示只需前两步和模拟的派发、回报，不依赖账号、语音、桌面 UI 或真实 Git 写入。

| 次序 | 修改范围建议 | 通过条件 |
| --- | --- | --- |
| 1 | Core 的计划校验、纯决策函数、假时钟与假执行器 | 主设计的四节点图可执行。三份提案的六种到达顺序均只评选一次。重复节点 ID、环、缺失引用、只读计划带写节点均在派发前拒绝 |
| 2 | Protocol 的 Workflow 流、Core 仓储接口、Store 事件和投影 | 真实临时 SQLite 文件关闭重开、重建投影，决定与未中断时一致。双调度器争抢同一名额只认领一次。重复回报只记一次失败 |
| 3 | Core 派发适配、Store 事务条件、Run 控制、删除保护 | 在第 2 节 A/B/C 三处模拟宿主退出，覆盖取消先到与后到、终态先于绑定、删除导致序号跳跃、父任务和在用产物拒删、终态清理后引用释放 |
| 4 | 内部交接接口、真实只读能力与实际模型核对 | 篡改任一报告阻断评选。旧 Gemini 尝试迟到不覆盖新版本。恢复后匿名顺序一致。无法兑现只读或指定模型时明确停下 |
| 5 | 接入自然语言和项目解析，再接单写与审查 | 同名项目或主机不明时零派发。单写流程验证规则变更、外部修改、基础设施中断与过期审查。隔离多写另行验收 |

**演示时，在前两份提案完成、第三份失败后关闭宿主并重开。**界面或测试投影应能给出「2/3，等待 Gemini 重试」。重试成功后先模拟评选已经受理但回执丢失，再恢复。最终有三份当前报告、一份推荐、一个评选 Run，另有一条历史失败记录，全程零代码写入。

## 7. 核验记录

2026-12-14，在文首固定的 Loom 提交上用 Cargo 1.97.1 和独立的临时构建目录运行。默认功能下 **65 个库测试通过，三个集成测试目标分别通过 5、3、4 项**。集成目标有两个各自包含同一个 Git 测试辅助用例。下列命令合并了两批库测试的筛选条件，可在 Loom 仓库的 `loom/` 子目录复核。

```sh
export CARGO_TARGET_DIR="$(mktemp -d)"
export CARGO_PROFILE_TEST_DEBUG=0
cargo test --locked --lib -j 5 -- \
  crash_handler_identity_tests crash_redelivery_tests \
  tests_apply_recovery tests_freeze_refusal tests_digest_pinned \
  spawn_publication_contract_tests spawn_publication_tests \
  session_adoption_tests stage_executor_tests::pass_tests \
  generate::dependency_findings_tests overlapping_globs
cargo test --locked -j 5 --test dependency_findings_contracts \
  --test dependency_inputs_contracts --test merge_off_checkout
```

本次先尝试的 `--no-default-features` 构建在 `src/verify/impact_tests/reach/vouch.rs:10` 引用了被 `source-graph` 功能开关排除的 Rust 模块，编译未通过。保留默认功能后上述定向测试通过。未改动 Loom 源码，未运行全套测试或真实供应商会话。结果仅验证 Loom 样例行为，DogCodes 第 6 节仍待开发和验收。
