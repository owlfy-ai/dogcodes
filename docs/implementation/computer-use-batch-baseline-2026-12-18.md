# Computer use：批量调用基线（改动前，2026-12-18）

用途：与 `run_steps` 描述和 `workflow.md` 表单指引（同日改动）之后的数据对比。配套评估见 `computer-use-batch-fill-design-2026-12-18.md`。

## 数据来源与范围

本机 `app-v5.db` 的 `computer_use.action` 事件，2026-11-14 至 2026-12-11，共 754 条。取数时复制了数据库到临时目录，只统计工具名、轮次、供应商、是否出错和耗时，用完已删除副本。

事件字段只有 `tool / elapsedMs / imageCount / isError / effect / mode / turnId / providerId` 等，**不含调用参数**。因此这份基线**无法回答 agent 是否用了按名称定位**，也看不到 `set_value` 的 `committed` 状态。要回答这两点，改动后需要另外记录参数形态（只记键名，不记值）。

**代表性很差，不能当作 Claude 或 Codex 的基线：**

| 供应商 | 轮次 | 调用数 |
|---|---:|---:|
| kimi | 24 | 574 |
| zcode | 9 | 67 |
| antigravity | 2 | 52 |
| claude-code | 1 | 35 |
| opencode | 2 | 15 |
| codex | 2 | 10 |
| grok | 1 | 1 |

76% 的调用来自 kimi，Claude 只有 1 轮，Codex 只有 2 轮。以下数字只说明现状的大致形态。

## 现状数字

**每轮调用数：** kimi 23.9，zcode 7.4，antigravity 26.0，claude-code 35.0，codex 5.0，opencode 7.5。

**工具分布：** `get_window_state` 263，`click` 147，`run_steps` 120，`list_windows` 107，`hotkey` 38，`press_key` 33，其余各不足 12。

**出错率与耗时：**

| 工具 | 次数 | 出错 | 平均耗时 |
|---|---:|---:|---:|
| run_steps | 120 | 26（21.7%） | 3135 ms |
| get_window_state | 263 | 2 | 895 ms |
| click | 147 | 3 | 882 ms |
| hotkey | 38 | 4 | 995 ms |
| press_key | 33 | 1 | 736 ms |

`run_steps` 的出错率明显高于单步工具。出错不等于批次无效：驱动在首个失败处停下并返回部分结果，`expect` 不满足也记为出错，这正是想要的行为。所以这个数字不能单独解读为"agent 用得差"，只能和改动后同口径对比。

**调用后接读的模式：** 每次调用与它的下一次调用组成一对，统计如下。

| 模式 | 次数 |
|---|---:|
| 单步输入之后紧接 `get_window_state` | 145 |
| `get_window_state` 之后紧接单步输入 | 138 |
| `get_window_state` 之后紧接 `run_steps` | 55 |
| `get_window_state` 之后紧接 `get_window_state` | 26 |
| `run_steps` 之后紧接 `get_window_state` | 18 |

"单步输入后紧接独立读取"145 次，是 `run_steps` 加 `observe:{}` 本应替代的形态，也是多出调用的主要来源。这是方案成败的主指标。

## 改动后的对比口径

- 同一批夹具表单任务，Claude、Codex 各至少 3 次重复。
- 对比：每轮调用数、"单步输入后紧接读取"占比、`run_steps` 出错率、严格通过率（以保存后的真实状态为准）、误报完成数、整轮耗时中位数（只比两边都严格通过的任务）。
- 需要补一项记录：`run_steps` 步骤里是否出现 `role/name/nth/app/window` 和 `expect`，只记键名。
- 事件里的用量字段对部分供应商是 partial 或 unknown，不要用于比较 token 成本。

## 本次改动

- `crates/core/src/computer_use/runtime.rs`：`compact_schema` 中 `run_steps` 的描述补上按名称定位、`set_value` 后 `expect:[{name,value}]` 回读再提交、`not_committed` / `unproven` 需单独核对。新增两个单元测试，固定这些关键词和一个按名称的表单批次通过校验。
- `crates/core/src/computer_use/workflow.md`：补一段表单批量填写的指引和示例。
- 步数上限仍是 32，没有改。

一点更正：我之前说代理"把按名称定位藏起来了"，说重了。`compact_schema` 只替换了 `run_steps` 的顶层描述；步骤 `args` 和 `expect` 的字段说明各约 170 到 190 字符，不超过 240 的截断线，原样保留，里面已经提到 `role/name/nth/app/window`。所以此前 agent 能看到一部分提示，只是顶层描述没有串起来讲"表单怎么写"。改动是补全，不是从零暴露。
