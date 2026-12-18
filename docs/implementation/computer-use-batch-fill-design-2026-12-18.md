# Computer use：表单批量填写评估（结论：先不做 `fill_form`）

状态：探测完成，结论已变。日期：2026-12-18。本文取代同日早先的 `fill_form` 设计草案，那份草案基于未经验证的推断。

## 起因

调研 freefall、opensky、dsh-skydive 时，dsh-skydive 的 `apply` 把"填多个字段、回读、提交、核对回执"合成一次调用，TodoMVC 清单任务的工具调用从 17 到 20 次降到 4 到 5 次。问题是 dog.codes 能不能也获得这种收益。

## 探测方法与范围

对仓库内固定版本 `cua-driver 0.76.3`（`apps/desktop/src-tauri/resources/computer-use/aarch64-apple-darwin/`）运行 `cua-driver list-tools` 和 `cua-driver describe <tool>`，读取工具的真实描述和 JSON schema，再对照 `crates/core/src/computer_use/` 的代理代码。

**没有做的：** 没有启动 daemon，没有在任何真实应用里执行 `set_value` 或 `run_steps`（daemon 未运行，且需要操作用户桌面）。所以下面关于运行时行为的结论，来源都是驱动自己的文档，不是实测。

## 发现

### 1. 驱动自带按名称定位，不需要先读树

`run_steps` 的步骤可以写成 `{"set_value": {"app":"Safari","role":"textfield","name":"Email","value":"..."}}`。参数支持 `role`、`name`（精确匹配优先于子串，不区分大小写）、`nth`、`app`、`window`。批次会现场读窗口，最多等 3 秒元素出现。多个匹配时失败并列出候选，不猜。

早先设计里的缺口 G1（agent 必须先读树、拿 `element_token` 再手写步骤）基本由驱动自己解决了。

### 2. 步骤自带回读，值不符不会走到提交

每个步骤可带 `expect`（最多 4 条），条件含 `value`、`value_contains`、`enabled`、`selected`、`gone`、`text`。不满足则该步失败，批次在此停止。把 `set_value` 后的 `expect: {value: ...}` 放在 `click(提交)` 之前，值不符时提交根本不会执行。

缺口 G3（回读与提交前停下）同样已被原生覆盖。早先"待核实 1"得到肯定答案：`expect` 支持按值回读。

### 3. `set_value` 带提交状态标记

驱动文档说明：原生应用的非安全单行文本框，会全选、键入新值并结束编辑；其他元素写 `AXValue`，浏览器或网页字段"不发送按键"。返回里的 `committed` 区分"结束了键入编辑且值已就位"和 `not_committed` / `unproven`（仅 AX 回读、未证实）。这回答了早先"待核实 2"的一半：驱动会告诉你有没有提交成功，但**哪些应用的哪些字段会落到 `unproven`，需要实测**。

### 4. 代理现在把这些能力藏起来了

`runtime.rs` 的 `compact_schema` 把 `run_steps` 的描述整体替换成一段短文本，只提到 `{tool,args}`、`{click:{...}}`、`{wait_for:{...}}`，没有提按名称定位，没有提 `expect` 的 `value` 谓词，也没提 `nth`。同时步数上限从驱动的 64 收紧到 32。

后果：agent 看不到"按名称定位"这个能力，只能走"先 `get_window_state` 再用 token"的老路，这正是多出调用次数的地方。我没有拿到 agent 的实际调用记录来证明这一点，但从描述内容看这是最可能的原因。

### 5. 仍然存在的缺口

- **步间漂移守卫（G2）。** `revision.rs` 刻意不给 `run_steps` 的步骤加 `ui_tree_revision`。按名称定位的步骤每次现读窗口，天然规避了 stale token，`expect` 也覆盖了已知条件；但"批次中途弹出了没预料到的对话框"这类情况，驱动只在失败后读取持焦点的对话框。这一点是否值得在代理里补，要看实测里是否真的出问题。
- **按名称定位的授权边界。** `app`/`window` 形式的步骤没有 `pid`，设计文档说授权清单由驱动在 bounded 模式下强制执行。我没有验证按名称的步骤是否同样被清单拦截，上线前必须用"清单外的应用"测一次。

## 结论与建议

**先不做 `fill_form`。** 它要做的事，驱动已经原生提供，新增一个合成工具既增加上下文成本，又要在代理里重复实现解析和回读逻辑，收益不确定。

按成本从低到高：

1. **恢复 `run_steps` 描述里的关键能力。** 在 `compact_schema` 的替换文本里加入：步骤可按 `role/name/nth/app/window` 定位；写入后用 `expect:{value}` 回读，再点提交；多个匹配会失败并列出候选。保持 schema 总体积在 15 KB 预算内。
2. **在 `workflow.md` 加一个表单示例**，用上面三点写成一次 `run_steps`，并说明 `committed:false/unproven` 时要单独核对。
3. **测量后再决定是否做更多。** 先做 1 和 2，在 Claude、Codex 上各跑同一组表单任务，前后对比：
   - 模型可见的工具调用数
   - 严格通过率（以夹具里保存后的真实状态为准）
   - 误报完成数
   - 整轮耗时中位数（只比较两边都严格通过的任务）

   只有在这些数字显示 agent 依旧用不好，或出现中途漂移导致的误操作时，才回头考虑代理侧的 `fill_form` 或步间守卫。

## 待办

- 实测 `set_value` 在 Notes、浏览器表单、Electron 应用的 `committed` 结果，登记哪些落到 `unproven`。
- 验证 `app`/`window` 形式的步骤会被授权清单拦截。
- 改 `compact_schema` 和 `workflow.md` 之前，先抓一份现状下 agent 的真实调用序列作基线，否则无法证明改动有效。
