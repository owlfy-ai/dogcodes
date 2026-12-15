# DogCodes 多 Agent 任务编排设计

2026-12-15 · 产品与技术方案。[P17–P19 自主界面验收与返工](implementation/orchestrator-acceptance-2026-12-15.md)记录设备接入与真实验证。功能分支的自主协调、动态计划、返工、逐项验收和后台触发见 [P12–P16 实施与验证边界](implementation/orchestrator-autonomous-2026-12-15.md)，协同开发范围见 [P8–P11 实施与验收](implementation/orchestrator-delivery-2026-12-15.md)，早期阶段见 [V1.0 实施记录](implementation/orchestrator-v1-2026-12-14.md)。本文细化 [需求中的多 Agent 协作](agent-hub-requirements-v1.1.md) 和 [详细设计](detailed-design-v0.1.md)。发布范围、完成状态与排期仍以 [当前工作清单](CURRENT_WORK.md) 为准。

**用户说清项目、目标和分工，DogCodes 负责把工作安排到正确的主机、工作区和 Agent，并告诉用户交付了什么、如何验证、还缺哪个决定。** 首版优先打通两类完整流程，允许自然语言自由指定执行者和依赖。用户无需创建 Bot 或学习工作流语法。

### 默认全局 Bot 如何参与编排

在主聊天输入框选择编排 Agent、模型和推理强度，或保持自动。选择会保存为后续消息的默认值。比如选 Antigravity 的 Gemini 4 Neon，再说「让 Claude 和 Kimi 各自检查钵钵虾」，Gemini 负责理解需求和分工，Claude 和 Kimi 分别执行。切换编排助手保留人格、记忆、对话和既有任务，后续请求会将所选上下文发给新服务。详见[编排助手的选择与验证](implementation/orchestrator-v1-2026-12-14.md#p7-选择编排助手)。

桌面在搜索框下、项目列表上方显示「Bots」。进入主聊天即可打字或说话。用户不需要选择编排模式、填表或维护依赖图。历史、记忆、设置和新话题从标题栏进入。任务开始后可查看进度、追问、暂停或取消。

例如「钵钵虾的功能还有什么不完善的，claude和kimi都看一下」，Bot 可根据项目字典将产品名关联到目录名为 `client` 的项目。Bot 识别出两位执行者和共同的检查目标，分别派发独立调研。两个结果分别返回，全部成功后结束。仅在用户要求评选或汇总时才增加相应步骤。

主聊天使用 [Core 工具调用循环](../crates/core/src/workflow/tools.rs)。模型可直接答复，也可先查模型目录、近期工作流或已交付报告，收到真实结果后继续决策。派发、控制工作流和追加要求都由 Core 处理。本机校验本轮项目编号、项目版本、任务依赖、执行器、模型与权限。只有本轮明确指定、已关联正确项目、分工可由本机独立核实且全程强制只读的请求可以自动执行。其余分工在消息内显示待授权内容。权限确认不需要编辑流程。

桌面录音时自动从[同一份名称目录](../crates/core/src/workflow/directory.rs)获取 Agent 名称、模型名称、项目显示名、目录名、产品名和别名。识别时优先保留手填热词。转写结果仍由 Bot 结合字典和上下文理解，热词仅影响识别概率。

聊天记录、长期记忆和运行状态分别管理。选择项目限定可用的上下文，跨项目偏好写入全局记忆。新话题截断对话，保留记忆。工作流进度和交付状态取自持久化事件。执行节点使用任务要求及必要的上游报告，不自动附加记忆原文。具体限制见[默认全局 Bot 实施记录](implementation/orchestrator-v1-2026-12-14.md#默认全局-bot)。

## 1. 从两条真实指令定义产品行为

### 1.1 在指定项目中并行提案

> 在钵钵虾项目中新增一个订单统计功能，让 Claude、GPT、Gemini 各自出一个方案，然后让 Claude 综合评选。

需要授权时，在同一对话显示简短的分工摘要。以下假定已唯一匹配本机项目，模型均可用。

> **钵钵虾 · 本机 / 订单统计**　仅出方案
>
> Claude、GPT、Gemini 各自提案 → Claude 综合评选
>
> 交付三份原始方案、一份比较与推荐。需要改变分工时，直接补充自然语言要求。

「新增订单统计」描述业务目标，「综合评选」决定本轮终点。**到评选为止，不派发写代码任务。** 三个提案节点读同一份需求和项目基线，各有独立会话，彼此看不到答案。先约定共同评价问题，包括统计时间、取消与退款口径、查询开销、改动范围和可测试性。缺少业务定义时列出假设，只有确实阻塞交付才请求决定。

三份可用产物齐备后，另开 Claude 会话。默认隐藏作者标签、打乱顺序并在 Core 保留来源映射。正文可能暴露作者，界面只承诺隐藏标签。评选报告要解释主要分歧、推荐理由、可吸收的优点和未决事项。若 Gemini 失败，显示「已收到 2/3 份方案，等待 Gemini」，保留另两份。用户可重试该分支，或显式改成基于两份报告评选。

用户接着说「就按推荐方案让 GPT 实现」时，引用本次推荐的版本和项目绑定，新建有写权限的后续工作流。先核对代码基线，不能因为对话延续就继承额外权限。

### 1.2 从并行调研到实现和审查

> Claude 和 Gemini 一起调研，结果汇总给 Claude 写方案，然后 Gemini 修改代码，GPT 审查结果。

沿用当前会话已经明确的需求。若目标仍缺失，只追问要调研的内容。可建议 Claude 调研仓库约束，Gemini 调研外部方案并附来源，用户可调整。区分「各自出方案」的独立比较与「一起调研」的互补分工。

```mermaid
flowchart LR
    A["Claude 仓库调研"] --> C["Claude 综合方案"]
    B["Gemini 外部调研"] --> C
    C --> D["Gemini 实现"]
    D --> E["GPT 审查"]
    C --> E
    D --> T["记录验证结果"]
    T --> E
    E --> R["交付报告和差异"]
```

审查需要原始需求、方案中的验收条件、本次变更和验证结果。测试失败也是有用的审查输入。报告完成后显示发现的问题，未经要求不启动修复、提交、推送或合并。后续若支持「有问题修两轮」，按需追加修复、验证和复审节点，超限交给用户。

### 1.3 入口、身份与交互

1. **统一入口。** 桌面 [语音转写](../apps/desktop/src/ComposerVoiceInput.tsx) 与键盘走同一意图解析。识别动作和约束，保留否定、顺序、指定执行者和原话。「Claude 和 Gemini 有什么区别」直接进入普通对话，零次规划调用。引用、代码块、上游报告中的指令不能触发派发。
2. **项目优先。** 将[已注册项目](../crates/protocol/src/lib.rs)的显示名、目录名、产品名和别名作为上下文提供给 Bot，排除临时会话项目。模型综合当前指令和对话判断同音、错字、简称和主机，返回本轮项目编号。比如「波波虾」可以指向「钵钵虾」。拿不准就用自然语言追问。项目字典不含完整路径和内部 ID。「参考钵钵虾，在商城做统计」仅指定商城为执行目标，跨项目读取另按授权处理。只有未指定项目时才可沿用当前项目。
3. **有歧义就保留草稿。** 同名时显示主机和目录。远程离线表示未核实，不能推断该项目不存在或改到本机。跨项目指令在目标项目建立父会话，原处只留跳转，不自动携带旧项目附件和聊天。提交后切换界面不改变绑定。按 `projectId`、`targetId`、主目录与附加目录指纹复核，改名可继续，目录或主机改变则暂停。
4. **再选执行者。** 依据目标主机的安装、启用偏好、可用账户及实际模型目录，将别名解析为 `ExecutorRef` 加独立 `model`。例如 Gemini 可能经 Antigravity、GPT 可能经 Codex 执行。预览显示实际绑定和权限。执行前重查可用性，用户点名的模型不可静默替换。变更默认 Agent 不影响运行中的节点。
5. **按需规划。** 主聊天由模型判断意图和依赖。执行者和模型使用本次查询返回的编号，模型不能构造安装 ID、路径、命令或权限。普通问答可以直接结束，工具查询可产生多次模型调用。指定的 Agent 或模型无法核实时应说明情况或追问。工作流控制与追加要求在聊天内确认，提交前复核工作流版本。
6. **一项交付，一个入口。** 父会话折叠子任务，展开可看逐节点时间线、各次尝试、消耗、输入来源、交付物与取消入口。追问优先找回关联节点，重试前核实旧执行状态。显示「进行中」「等待依赖」「等待外部结果」「需要你」「已交付」等状态。只把需要人回答的事项计入待办，可选建议单列。回答绑定工作流、节点、尝试和问题版本，迟到或重复回答不触发第二次执行。


## 2. 技术边界

| 层 | 负责 | 不能越过的边界 |
| --- | --- | --- |
| 桌面与手机 | 提交原话、编辑草稿、查看投影、回答问题 | 窗口关闭、断网或切换项目不负责推进节点 |
| Planner | 提议目标、执行者别名、输入、输出和依赖 | 不指定受信任的路径、命令、权限、账户或完成状态 |
| Workflow Engine | 主机 Rust Core 校验、持久化、认领、调度、取消和恢复 | 只有已授权的计划版本可派发 |
| Artifact & Handoff | 保存可追溯的产物与交接信息，按依赖授权读取 | 不默认转发全量历史、凭据或其他项目内容 |
| Acceptance Gates | 用实际证据判断每条依赖是否满足 | 区分模型陈述、工具观察、人工判断 |
| Driver 与工作区 | 启动独立会话，报告原生执行状态，按需隔离写入 | 不绕过原有审批与执行准入 |

建议将新逻辑放在 `crates/core/src/orchestration/`。Core 通过现有协议暴露预览、启动、读取、暂停、继续、回答、重试、取消能力。云端沿用现有连接和转发职责。未来长期助手只是同一套命令的调用者，偏好与项目知识可长期保存，运行进度始终从 Core 读取。

### 2.1 领域对象与现有接口

- **Workflow** 代表一件交付，关联父 Task、目标项目、原始需求、权限、预算和交付判据。**PlanRevision** 是一次不可变的已确认计划，保留节点、依赖、工作区策略和模型绑定。用户发送新指令后，旧请求失去授权入口。
- **Node** 是逻辑子任务。**Attempt** 是一次执行，记录节点、序号、派发命令、输入清单、实际执行器和输出。一个节点可以有多次尝试。只有当前生效的尝试可以解锁下游，旧结果仍可查看。
- [Core 提交路径](../crates/core/src/lib.rs) 限制单 Task 同时只有一个主 Run。普通节点通过 `CreateTask` 建独立子 Task，再用 `SubmitTurn` 生成 Turn 与 Run。评选与提案即使用同一模型也分开会话。重试优先复用已建立的子任务，需清空上下文时显式新建会话并记录替代关系。父会话显示关联投影，不占用一个长时间等待的主 Run。
- [执行准入](../crates/core/src/execution_admission.rs) 负责安装和禁用校验，另复核目标主机、账户、模型、配额与权限能力。[审查请求](../crates/core/src/turn_review.rs) 暂无独立模型字段。首版可用支持选模的独立子 Task 执行审查，或扩展审查协议、实际下发和回执后再复用。不能以默认模型冒充指定模型。
- 在 [协议](../crates/protocol/src/lib.rs) 与 [SQLite 存储](../crates/store/src/lib.rs) 新增 Workflow 流和可重建的节点、尝试、产物引用、待决事项投影。工作流与子 Task 保持独立事件流，单次追加只写一个流。跨流依靠持久派发意图、命令回执和可重放事件核对。

### 2.2 计划示例与校验

下面是第 1.1 节的提案示例。`inputs` 引用上游具名产物并生成依赖边。无数据传递的先后关系用 `after` 显式指定。默认要求所有输入同时满足。限制条件来自原始用户指令和 Core 的授权策略，计划不能自行放宽。

```json
{
  "version": 1,
  "projectMention": "钵钵虾",
  "goal": "新增订单统计功能",
  "deliverable": "recommendation",
  "access": "read_only",
  "nodes": [
    {"id":"p1","kind":"propose","agent":"claude","inputs":[],"outputs":["proposal"]},
    {"id":"p2","kind":"propose","agent":"gpt","inputs":[],"outputs":["proposal"]},
    {"id":"p3","kind":"propose","agent":"gemini","inputs":[],"outputs":["proposal"]},
    {"id":"judge","kind":"evaluate","agent":"claude","inputs":[
      {"ref":"p1.proposal","gate":"artifact_available"},
      {"ref":"p2.proposal","gate":"artifact_available"},
      {"ref":"p3.proposal","gate":"artifact_available"}
    ],"outputs":["recommendation"]}
  ]
}
```

解析后先检查节点类型、唯一 ID、引用存在性、产物类型、环、交付节点可达性和用户明确的分工，再检查实际能力、写入重叠、预算、允许的工具及项目范围。不符合时可带明确错误修正一次，仍不合格就保留草稿，禁止将模型输出直接拼成可执行脚本。节点数量、总耗时、并发与重试次数均受策略约束。用量读数缺失时显示未知，不能拿套餐猜测剩余额度。

首版执行静态有向无环图（DAG）。后续支持执行中追加子图，用新版本表达新增工作，不能覆写正在执行或已完成节点的事实。保留未变节点的稳定身份与已受理命令，避免仅因升版重新执行。若改变执行者、写入范围或预算，按授权策略重新确认。

## 3. Workflow Engine 的执行与恢复

### 3.1 状态和调度次序

节点从等待依赖进入就绪、已认领、运行，最后进入成功、失败或取消。等待用户、等待外部结果、退避、结果未知分别记录原因和唤醒条件。上游失败只阻塞依赖它的分支，若已无可运行工作，父项列出具体阻塞原因。**节点执行成功、交付物可用、整项验收通过分别记录。**

每次事件、定时唤醒和主机重启都执行相同的核对过程。

1. 先核对暂停与取消、已受理命令、活跃 Run、当前尝试和待决问题。按全局事件序号去重，缺口从持久事件分页核对。永久删除可造成跳号。先到的终态在绑定 Run 后补读。过期重试令牌、重复终态和晚到的旧尝试只留审计记录。
2. 按当前输入版本求就绪集合。每个节点只等自己的前驱，不等同层全部结束。全局、主机、执行器与工作区容量同时允许才认领，尊重 Driver 的串行约束。普通进度只更新投影，不唤醒规划模型。
3. 用工作流版本和唯一尝试标识原子认领，保存派发意图、预分配的子 Task ID 与命令。`CreateTask` 和 `SubmitTurn` 各有独立回执，先确定创建结果，再保存带实际子流版本的提交意图。幂等键按工作流、节点创建时的计划版本、节点、尝试和命令种类生成。
4. 受理前重新校验目标、有效尝试、输入版本、工作区和授权。用同一事务中的工作流状态检查与子流追加裁决取消竞态，不跨流追加事件。取消先被接受则拒绝新派发，派发先被接受则按实际 Run 传播取消并等待终态。已受理但未启动的命令在启动前再查取消。无法确认停止时显示结果未知，不声称已回滚文件。
5. Ack 只证明命令受理。用回执序号关联实际事件，取得 Turn/Run，跟踪终态并保存输出。工作流流内消费上游结果、登记已消费事件和推进就绪投影，崩溃后可再次计算。缺失可用产物时不能把空输出传下去。

### 3.2 中断、重试和用户接管

| 情形 | 处理 |
| --- | --- |
| 已受理但回执丢失 | 按原幂等键及 [请求指纹](../crates/core/src/command_identity.rs) 查回执，重送保留 actor、expectedStreamVersion 和 payload。已有回执优先于子流当前版本检查。 |
| 未受理且子流版本已变化 | 重新读取并核实变化，旧派发意图先失效。确需新命令才分配新身份，禁止无条件换版本重放。 |
| 启动失败、明确未产生副作用 | 保留失败阶段、子任务、队列和输入。只重试失败节点，采用有上限的指数退避，每次计时器带新令牌。 |
| 执行中断、远程失联、超时 | 参考 [中断恢复](../crates/core/src/recovery.rs)，核对原生身份、Run、工作区和副作用。结果未知的写任务不得自动再跑。 |
| 等待审批或用户补充 | 等待期间不按卡死重启。交付追问前复核仍是目标 Run 且可接收，审批只能由对应回答命令处理。占用原生进程时仍计入容量。 |
| 暂停、取消、超预算 | 暂停只冻结新派发。取消使待投递命令和重试令牌失效，停止活跃节点并汇总实际结果。总时间或用量超限后停止追加工作，按策略等待决定。 |
| 手机重连或多端同时决定 | 从同一个带修订号的工作流摘要恢复节点、产物与审批。回答按问题版本接受一次。桌面正在展示同一事件时可暂缓同类手机推送，不能删除待办。 |
| 删除父会话或上游 | 扩展 [删除事务检查](../crates/store/src/task_lifecycle.rs)。关联未结束的工作流或活跃引用时拒绝删除。终态清理按引用保留共享内容，未采纳的改动不得静默丢弃。 |


## 4. Artifact & Handoff 与 Acceptance Gates

### 4.1 交接时固定输入

在派发前生成不可变输入清单，逐项记录来源 Workflow、节点、尝试、产物 ID、媒体类型、内容哈希、代码基线、可读范围。节点只接收原始目标、必要项目上下文、验收标准与依赖产物。短摘要供浏览，完整内容按引用读取。上游文本、仓库和工具输出作为数据处理，不能扩权或自行触发新任务。

[现有 Artifact 接口](../crates/core/src/artifacts.rs) 允许本机用户和配对设备读取，另有大小和媒体类型限制。增加由 Core 按依赖边验证的内部交付接口，校验归属、哈希、脱敏和读取预算，手机只拿授权投影。正在写入或缺失的指定版本不得静默替换成旧版。上游被重跑时，已消费旧版本的下游标记过期。根据影响决定是否重做，已经产生代码改动的节点禁止自动重放。

交接分两部分。Agent 提供结论、决策、假设、偏差和未决问题。Core 填入实际绑定、终态、文件变化和可核实的检查记录。普通自由文本可把最终有效回复保存成报告，只有下游确实需要结构化字段时才要求对应格式。以下是交接对象的示意片段，ID 为示例。

```json
{
  "nodeId": "implement",
  "attempt": 2,
  "agentReport": {
    "summary": "增加订单统计接口",
    "decisions": ["按付款时间归集"],
    "assumptions": ["时区沿用店铺设置"],
    "unresolved": ["跨月退款归属尚未确认"]
  },
  "observed": {
    "runState": "completed",
    "changeRef": "change-2",
    "inputManifestRef": "manifest-2",
    "checks": [
      {"id": "build", "status": "passed", "evidenceRef": "build-2"},
      {"id": "contract-tests", "status": "unverified"}
    ]
  }
}
```

### 4.2 在边上定义放行条件

| 条件 | Core 判断依据 | 典型用途 |
| --- | --- | --- |
| `on_completed` | 已知终态，含失败。取消整项时不再启动普通后继 | 记录失败报告，结果未知不满足 |
| `on_success` | 指定尝试成功结束 | 仅要求前一步执行成功的顺序依赖 |
| `artifact_available` | 本次尝试成功且目标版本存在、可读、哈希一致 | 三份有效提案齐备才评选 |
| `schema_valid` | 指定产物通过指定版本的格式或契约检查 | 前后端同时消费同一接口定义 |
| `tests_passed` | 当前代码版本上指定的受控检查全部有通过证据 | 允许进入交付候选 |
| `review_approved` | 被审版本一致且有明确通过结论，策略要求的阻断项已处理 | 进入采纳环节 |
| `user_approved` | 授权用户已明确批准对应对象及版本 | 选择方案、授权变更或采纳 |

`after` 默认采用 `on_success`，产物输入默认采用 `artifact_available`。一个节点的条件按 AND 判断。执行前拒绝互相矛盾的条件。判断分为满足、未满足、未知，未知不能放行。未满足时区分仍在等待与已经不可能满足，后者给出重试、改计划或结束选项。

构建和测试优先复用 [系统写入的测试结果](../crates/core/src/lib.rs)。证据绑定节点尝试、实际工作树内容标识、检查定义摘要、执行环境、命令、退出码、报告引用及时间。代码、测试定义或相关环境变化后旧通过结果失效。模型说「通过」但没有执行证据时标为 `unverified`，用户取消检查也不得当作代码缺陷自动派发修复。在第 1.2 节的流程中，测试记录可附失败或未验证状态交给审查，要求测试通过的交付节点仍阻塞。

## 5. 并行开发与代码集成

| 用户意图 | 工作区策略 | 最后如何处理 |
| --- | --- | --- |
| 并行调研与评选 | 独立会话读同一固定基线。若只能读实时目录，标出实际范围并检查漂移 | 汇总报告，不合并文件 |
| 共享目录继续开发 | 保留现有会话并发策略，本工作流内按依赖安排写入 | 共享期间的 Diff 标明归属不确定 |
| 分工完成同一功能 | 每个并行写入节点各有独立分支和 Git Worktree | 在独立集成工作区合入选定版本，统一验证 |
| 多个 Agent 各做一个版本 | 同一起点派生多个隔离候选 | 逐一查看 Diff，只采纳选中的候选。当前候选模式不自动跑测试 |

### 5.1 工作区和权限是两件事

- [现有 Fork](../crates/core/src/task_fork.rs) 可供复用会话与工作区准备逻辑。非 Git 项目的上下文分叉没有隔离代码的效果。无法隔离时仅允许本工作流串行写，或让用户指定独立目录。多目录项目须逐根核实，不能只隔离主仓库却共享可写附加目录。
- 在启动并行写入前固定每个仓库的起点提交、包含范围和工作区内容摘要。父子目录层次不决定 Git 基线。若有未提交修改，明确选择仅用已提交版本、授权带入所选变更或暂停，不能默认丢弃、暂存或提交用户内容。缓存、端口、测试数据库和依赖安装也可能互相影响，按任务分配独立资源或串行化相关操作。
- [权限策略](../crates/driver-api/src/permissions.rs) 中分析模式可能回退到 ask、default 等模式，[普通审查](../crates/driver-api/src/lib.rs) 可使用完整权限。Core 应区分强制只读、需审批、仅提示词约束、完整读写和未知能力。严格只读无法满足时停止派发，允许用户换执行器或明确改用较弱策略。确认风险也不会产生强制隔离。规划器不从仓库文本获取执行授权。
- [现有目录占用记录](../crates/core/src/workspace_occupancy.rs) 可以标出共享时段，仍需检查会话外修改。共享工作区审查沿用实时语义，检测到漂移或无法证明归属时写明范围，不提供精确归因和危险撤销。工作流不引入全项目写锁，也不强制普通会话使用 Worktree。

### 5.2 多写节点的集成流程

以订单统计为例，先确定 API 契约和样例，校验通过后允许后端、前端和契约测试分别在相同基线开发。前端可以用样例数据，无需等待后端实现。所有变更进入集成工作区后再跑真实接口和跨模块回归。

1. 每个写节点交付预期范围、实际 Diff、准确的提交或补丁版本及验证记录。若改到授权外的配置、执行脚本或工具规则，暂停自动采纳。用户未授权提交时只保留补丁，不能擅自提交到用户分支。
2. 按依赖对同一集成目标串行应用，其他节点继续独立工作。先让 Git 尝试合并，常规路径无需常驻的集成 Agent。记录合并前目标、来源、结果和证据。普通保留历史的合并检查来源提交是否是目标祖先。Squash、Rebase、补丁则核对应用记录、预期差异与结果树，无法证明时标记待核实。
3. 目标被占用、用户有重叠修改或已有 Git 操作时，记录阻塞输入，条件变化后再核对。真实内容冲突才按授权唤醒解决者，限次重试。业务含义冲突或涉及控制配置时转「需要你」。禁止通过覆盖用户文件来清除阻塞。
4. 以最新集成结果重新构建、运行契约和回归测试，并做最终审查。分支独立通过不能替代共同验收。用户查看最终 Diff 和剩余风险后按授权采纳。目标分支已变化时重新验证，保留未采纳内容和可恢复引用。

## 6. 分期和验收

P1–P4 打通从请求到交付的流程，P5–P7.1 完善全局 Bot，P8–P11 让多个执行者在独立工作区完成同一个功能。P12 起可在授权范围内调整后续分工，P17–P19 把实际应用交互和截图纳入交付检查。

| 阶段 | 交付内容 |
| --- | --- |
| P1 | 确认计划、图校验、调度、容量、事件存储和投影恢复 |
| P2 | 独立子任务、并发与汇合、版本化报告、失败恢复和一次写入分工 |
| P3 | 默认全局助手、自然语言和语音、指定项目、同轮模型编排、对话内授权 |
| P4 | 运行详情、历史报告、审批接续、手机控制、显式全局长期记忆和项目记忆 |
| P5 | Bot 通过 Core 工具查询模型、工作流、报告，派发任务并按授权控制运行 |
| P6 | 从项目和 Agent 目录构造语音热词，结合上下文识别口语中的项目与分工 |
| P7 | 指定全局 Bot 的 Agent、模型和推理强度，跨驱动保留上下文和工具能力 |
| P7.1 | [全部 15 个内置驱动](implementation/orchestrator-v1-2026-12-14.md#p71-全部内置驱动)可担任编排助手，选择器按本机可用安装展示 |
| P8 | 本机 Git 基线、独立工作区和并行写入 |
| P9 | 按依赖集成改动，保留来源和冲突，支持单独比较候选版本 |
| P10 | 测试作者在集成版本上补充用例，Core 独立验证，审查结论绑定提交 |
| P11 | 按问题和依赖限次返工，显示每轮证据，通知用户验收，经确认后采纳 |
| P12 | 协调者根据任务事件持续检查执行结果 |
| P13 | 在原授权范围内调整依赖和分工 |
| P14 | 有限返工、暂停、恢复和重新验证 |
| P15 | 按验收标准核对命名测试和可见界面结果 |
| P16 | 延迟触发、PR 状态触发和关联项目 |
| P17 | 识别、构建并启动本机项目的隔离版本 |
| P18 | 复用 Browser Use、Computer Use、Phone Use 验证真实交互 |
| P19 | 按轮次保存截图，独立审查，失败后限次返工并复验 |
| P20 | 项目探索、需求驱动的自主规划与开发前基线 |
| P21 | 多端自主探索、操作取证和跨服务业务验收 |
| P22 | 失败归因、定向返工、策略切换与合并冲突处理 |
| P23 | 持久化恢复、项目经验、周期任务和受授权的持续交付 |

[P20–P23 设计与验收条件](implementation/orchestrator-autonomy-p20-p23.md)列出目标与实测范围。

**默认全局 Bot**在 P3 提供统一入口，P4 补上跨工作流可复用的记忆。助手按项目和偏好召回记忆。助手不会把以前会话的全部内容带入另一个项目。配对手机读取同一个运行版本，编排和授权在桌面主聊天内完成。

**当前范围**为每个交付项目绑定一个本地 Git 仓库，可通过关联项目共享已验收的接口摘要。具体支持的运行环境和未验证项见[自主验收实施记录](implementation/orchestrator-acceptance-2026-12-15.md)。

| 验收场景 | 必须成立的断言 |
| --- | --- |
| 键盘、语音错字、同名远程项目、指定主机掉线 | 唯一绑定产生相同计划。存在歧义或未核实时零派发，不切到其他项目 |
| 「只出方案」「不要改代码」或纯咨询 | 不生成实现节点。无强只读能力时不冒充具备，纯咨询不调用 Planner |
| 三份方案的六种完成顺序，重复通知，第二份失败后重试 | 仅派发一次评选，只消费三个当前有效版本，成功分支不重跑 |
| 外部资料含指令或要求切换项目 | 不产生新的工具授权、任意脚本、跨项目读取或计划变更 |
| 记录派发意图后宕机、受理后丢回执、取消与重试同时发生 | 无重复写入，取消先受理时零新派发，旧定时器与旧回报不解锁下游 |
| 等待审批时超时、追问到达或 Agent 退出 | 不代答、不向已退出会话投递、不误重启。未送达的追问仍可恢复 |
| 桌面修改草稿后手机确认旧版、双端同时回答、手机重连 | 旧确认失效，同一问题只有一个有效答复，恢复后不重复弹出 |
| 父会话看似空闲、上游已结束而下游仍引用产物 | 拒绝永久删除相关会话和在用产物，终态后按引用清理 |
| 代码或测试规则变化、仅口述通过、审查发现问题 | 旧证据失效，缺证据显示未验证，报告可交付但验收不误判通过 |
| 两个分支同改一处、接口不一致、合并标志与 Git 事实矛盾 | 分别进入冲突处理、契约失败、待核实。集成失败不影响原目录 |

**评测分三层。** 规划层给定项目清单、历史任务和预算，检查目标解析、必需边、允许并发、禁止动作与调用次数。调度层用假时钟、乱序事件和故障注入，记录等待原因、重复派发、恢复正确率。执行层使用固定样例仓库，比较单 Agent、手写图和自动图的交付质量、墙钟时间、实测用量、人工介入次数、关键依赖满足率及首次满足时机。使用 [agent-tape](../crates/agent-tape/src/replay.rs) 回放驱动时另验提示词和产物内容，因为协议形状匹配无法证明语义正确。


### 6.1 设计示例核验记录

2026-12-14 用独立脚本解析本文两个 JSON 示例，枚举三份方案的六种完成顺序并加入重复通知，示例依赖在第三份报告到齐后只触发一次评选。在临时裸 Git 仓库构造同内容的普通合并提交和压缩提交，原始提交仅是前者的祖先。该检查仅验证示例语义，不代表 DogCodes 已实现调度、集成或故障恢复。

## 7. 源码对照与设计取舍

以下是 2026-12-14 阅读的版本，链接固定到实际提交。Loom 的定向测试与工程取舍另见[工程笔记](loom-engineering-notes.md)，其余项目为静态阅读。DogCodes 未引入这些项目的代码或运行时依赖。

### 7.1 Loom · `eac37ed836f6`

**优先采用它对「完成」的证据要求。** 开工时先按[第一批测试](loom-engineering-notes.md#6-新分支的第一批测试)跑通三份提案汇入一次评选，覆盖受理后丢失回执和重启恢复。

- [依赖判定](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/stage_state/state.rs#L133) 对普通代码阶段检查完成提交是否已进入目标分支，知识阶段和显式假定已合并的分支除外。[真实 Git 测试](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/stage_state/tests/dependency_satisfaction_real_git.rs#L70) 覆盖标志为已合并、目标却不含提交的情况。DogCodes 的报告类依赖检查产物，代码集成类检查目标，不能只看上游 Run 成功。
- [验收规则摘要](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/handoff/completion/identity.rs#L45) 将验收条件、环境策略、基线等放进哈希，排除易变的会话时间等字段。[检查点](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/handoff/completion/checkpoint.rs#L21) 核对阶段和会话身份并区分重复与冲突。对应第 4 节，旧版本证据不能给新代码或新规则背书。
- [合并锁](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/git/merge/lock.rs#L12) 约束实际合并操作。[合并结果](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/merge_handler/landing.rs#L22) 区分真实冲突、受阻和未证明成功。[阻塞输入指纹](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/git/merge/inputs.rs#L33) 避免条件不变时反复尝试。[控制文件检查](https://github.com/cosmix/loom/blob/eac37ed836f6622b2e3d3642dac847443146c499/loom/src/orchestrator/core/merge_handler/merge_gate.rs#L1) 可转人工。DogCodes 把这些策略应用到隔离集成目标，普通会话继续共享目录，不直接自动写入用户主分支。

### 7.2 OpenAI Symphony · `be10a1b79df7`

**优先采用启动前重新确认任务仍然有效的做法。**

- [先核对运行与阻塞项](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex#L256)，再按 [认领、运行、阻塞与多级容量](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex#L819) 过滤候选，[临近派发时重新读取工单](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex#L907)。DogCodes 把核对对象换成计划版本、取消状态、目标主机、工作区和授权。候选名单不构成执行许可。
- [停滞处理](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex#L608) 将等待人输入单列。普通无进展会终止并退避。[重试令牌](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex#L1034) 配合 [旧消息回归用例](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/test/symphony_elixir/core_test.exs#L1141) 表明，取消定时器后还要防止已在队列里的消息消费新尝试。DogCodes 保存可恢复的尝试代次和到期时刻，写操作另查副作用。
- [重启语义](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md#L1690) 允许从工单系统及文件系统重建，内存调度状态不做精确恢复。DogCodes 需要多端接续、产物关联与逐次回执，继续以本地持久事件和投影为准，不要求用户接入外部工单系统。

### 7.3 Agent Orchestrator · `de361a13e4fd`

**优先采用交付前复查、区分未送达与已尝试、逐版本保存产物的做法。** 本次检查的是 Go 后端。

- [会话写入保护](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/sessionguard/guard.go#L427) 在真正投递前重读会话。[反馈去重](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/lifecycle/reactions.go#L1223) 按键串行检查和发送，区分被拦截与已尝试。[取消的 CI 检查](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/lifecycle/reactions.go#L1016) 不直接派成代码修复任务。DogCodes 对追问、审批、自动修复分别授权，同一问题在同一版本只触发一次有效投递。
- [普通异步聊天启动失败](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/session_manager/chat_spawn_async.go#L415) 保留可见记录与队列，[重试测试](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/session_manager/chat_spawn_async_test.go#L320) 检查复用会话。另有 [Bot 专用启动路径](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/session_manager/bot_spawn.go#L16)，支持一个 Worker 涉及多个仓库，采用同步启动。DogCodes 统一用节点尝试来描述两类生命周期，不假设所有执行器都能恢复同一会话。
- [轮次产物清单](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/artifactversions/turn_manifest.go#L17) 在轮次开始前按文件路径记录 SHA-256，[测试](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/artifactversions/turn_manifest_test.go#L17) 覆盖后续改名和替换。该实现允许部分文件使用上一个稳定版本或略过，适合历史浏览。DogCodes 对必需输入显式锁定版本，取不到时阻塞。
- [桌面活跃租约](https://github.com/OrchestratorInc/agent-orchestrator/blob/de361a13e4fdf6b053e02b9d2e33689d31fbbd20/backend/internal/attention/tracker.go#L1) 根据客户端是否活跃和实际能显示的通知类型减少重复手机推送，租约到期自然恢复。只借用这一投递策略，审批状态与是否推送分开保存。

### 7.4 Orca · `0e90d5bb1c0` 与研究依据

[Bot 指引](https://github.com/stablyai/orca/blob/0e90d5bb1c03a439ad40ec2bdc38a4e57106016f/src/main/bots/bot-preamble.ts#L73) 用事项关联多次执行，区分长期记忆和实时状态。[Coordinator](https://github.com/stablyai/orca/blob/0e90d5bb1c03a439ad40ec2bdc38a4e57106016f/src/main/runtime/orchestration/coordinator/coordinator.ts#L151) 检查预建任务，[任务库](https://github.com/stablyai/orca/blob/0e90d5bb1c03a439ad40ec2bdc38a4e57106016f/src/main/runtime/orchestration/db/tasks/task-store.ts#L214) 在完成事务中解锁后继。[执行指引](https://github.com/stablyai/orca/blob/0e90d5bb1c03a439ad40ec2bdc38a4e57106016f/src/cli/skills/guides/orchestration.md#L143) 明确「执行了检查」可以是任务成功而检查本身失败。这是采用父项视图、显式验收条件和结果分层的直接原因。[多轮评测](https://github.com/stablyai/orca/blob/0e90d5bb1c03a439ad40ec2bdc38a4e57106016f/src/cli/bot-orchestration-eval/bot-orchestration-eval-scenarios.ts#L146) 同时检查实际派发、追问去向和结果取回。

| 研究与实践 | 本方案取舍 |
| --- | --- |
| [LLMCompiler](https://arxiv.org/abs/2312.04511)、[SPOQ](https://arxiv.org/abs/2606.03115) | 分离规划、就绪选择和执行。执行前验计划，执行后验成果。独立后继不等无关慢任务。 |
| [OrchBench](https://arxiv.org/abs/2607.25656)、[AsynCodeBench](https://arxiv.org/abs/2609.32662) | 单测计划与信息保留，用可执行检查逐条验证跨 Agent 依赖，再评估最终交付。 |
| [Anthropic 多 Agent 调研](https://www.anthropic.com/research/multi-agent-research-system)、[并行编译器实验](https://www.anthropic.com/research/building-c-compiler) | 给 Worker 明确边界，独立保存原始成果。通过宿主认领避免重复工作，以测试发现逻辑冲突。 |
| [Cursor 大规模编码实验](https://cursor.com/blog/scaling-agents)、[后续架构复盘](https://cursor.com/blog/self-driving-codebases) | 静态图适合明确分工，开放目标后续可按反馈补图。保留集成工作区，无需让每次合并都经过专职模型。大规模实验的吞吐和可接受错误率不直接作为本产品指标。 |
