# 保留 Cua Driver，把功夫花在 harness 上

截至 2026 年 12 月，**没有一个可嵌入、许可友好、三平台齐备的执行层明显优于 Cua Driver**，不值得替换。真正的落差在两处：一是 dog.codes 固定的 v0.38.0 已落后上游约 38 个小版本；二是 driver 之上的 harness 设计（观察压缩、动作路由、批内校验、安全闸门）。这部分的收益已有论文量化，幅度相当于一代模型升级。在执行层，唯一同量级的竞争者是 Vercel Labs 的 agent-desktop（Rust，Apache-2.0）。它的快照/引用模型与 Cua 几乎同构，但在唯一一次换 driver、固定模型的对比测试里，后台不打扰用户这一项明显落后。OpenAI、Anthropic、Google、Microsoft 的桌面执行器全部绑定各自的应用、登录和签名，不对第三方开放；它们的 API 只负责出动作，执行仍要由客户端完成。模型层方面，前沿闭源模型在 OSWorld-Verified 上已到 85–86%，超过人类基线 72.36%，失败主因从“点不准”转成了“规划和验证出错”，所以单独加 grounder 或 planner 的边际价值低于改进 harness。建议如下：保留 Cua Driver，分阶段升级到新的固定版本，并重新验证 macOS 嵌入契约；同时在 MCP 代理层补上批内状态校验、观察压缩、混合路由和效果级审批；agent-desktop 作为备用后端接入代理抽象层。

## 只有三个开源 driver 同时满足 dog.codes 的硬约束

把条件限定为“积极维护、宽松许可、Windows UIA / macOS AX / Linux AT-SPI 三平台、MCP stdio、单一原生二进制”后，候选只剩 **Cua Driver、agent-desktop 和 open-computer-use** 三个。其中 open-computer-use 自己把 Windows（Go 加每次调用一个 PowerShell UIA 桥）和 Linux 运行时标为 experimental ([GitHub](https://github.com/iFurySt/open-computer-use); [ARCHITECTURE.md](https://github.com/iFurySt/open-computer-use/blob/main/docs/ARCHITECTURE.md))。dog.codes 在 2026-10-31 的设计里已经因为同样原因只把它当参考。其余项目要么局限单一平台：Windows-MCP 只支持 Windows、用 Python、以前台为主，自报动作间隔 0.2–0.5 s ([Windows-MCP](https://github.com/CursorTouch/Windows-MCP))；Peekaboo 只支持 macOS 15+ ([Peekaboo](https://github.com/openclaw/Peekaboo))；computer-use-linux 只做 AT-SPI ([GitHub](https://github.com/agent-sh/computer-use-linux))。要么是完整 agent 而非 driver：UFO²/UFO³ 是框架 ([UFO](https://github.com/microsoft/UFO))，Agent S 已转成终端用户桌面应用 ([Agent-S](https://github.com/simular-ai/Agent-S))。还有几个曾经显眼的选项已经退场：**UI-TARS-desktop 已归档** ([GitHub](https://github.com/bytedance/UI-TARS-desktop))，browser-use/macOS-use 已归档 ([GitHub](https://github.com/browser-use/macOS-use))，terminator 自 2026-04 起停更，公司转向商业 IDE ([GitHub](https://github.com/mediar-ai/terminator))。

| 维度 | Cua Driver | agent-desktop | open-computer-use |
|---|---|---|---|
| 平台 | Win UIA / macOS AX / Linux AT-SPI（Wayland 按合成器分级） | 三平台，单一 `PlatformAdapter` | macOS 成熟；Win/Linux experimental |
| 元素模型 | `snapshot_id` + `element_token` | `@snap:eN` 引用，`STALE_REF` / `AMBIGUOUS_TARGET` | 每快照 `element_index` |
| 嵌入形态 | 守护进程 + UniFFI SDK + `EmbeddedCuaDriverHost` | CLI + C 库 | CLI/MCP 二进制 |
| 许可 | MIT（perception 扩展 AGPL，Bench 为 FSL） | Apache-2.0 | MIT |
| 发布包大小 | 29–69 MB | 2–5 MB | 1–10 MB |
| 2026 年发布节奏 | 每周数次 | 每月 2–3 次 | 约每周 |

资料来源：[Cua README](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)、[Cua 平台支持](https://cua.ai/docs/cua-driver/concepts/platform-support)、[v0.76.3 资产](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3)、[agent-desktop README](https://github.com/vercel-labs/agent-desktop)、[agent-desktop v1.4.1 资产](https://github.com/vercel-labs/agent-desktop/releases/tag/v1.4.1)、[OCU v1.1.7](https://github.com/iFurySt/open-computer-use/releases/tag/v1.1.7)。

唯一一个固定模型（Claude Sonnet 5.5）、只换 driver 的对比是 **Cua Driver Bench**（Cua 与 Scale AI，2026-11-06），被测的恰好就是 dog.codes 固定的 cua-driver 0.38.0。“完全通过”要求三项同时满足：任务完成，只用 GUI，没有触发 8 项打扰判据。macOS 后台场景下，**cua-driver 通过 23/40（58%），Codex Computer Use 13/40（33%），agent-desktop 8/40（20%）**。差距主要来自打扰：agent-desktop 在 macOS 后台完成了 21 个任务，cua-driver 完成 25 个，但前者打扰用户 13 次，后者只有 2 次；“抢走键盘焦点”一项上 cua-driver 为 0 次，agent-desktop 为 14 次 ([Cua Driver Bench](https://cua.ai/blog/cua-driver-bench))。Windows 和 Linux 的结果很难看：Windows 后台最好的是 cua-driver，只有 28%，agent-desktop 和 Codex 都是 0/40；Linux XFCE 上两者并列 13%，cua-driver 在 Scale 的运行中有 37/40 次拒绝后台投递；后台悬停（hover）一项所有 driver 都是 0/20 ([Cua Driver Bench](https://cua.ai/blog/cua-driver-bench))。这份评测的局限必须说清：任务和 harness 由 Cua 自己编写，两家运行环境“并非严格同条件”，没有延迟数据，agent-desktop 用的是 1.2.0，此后已迭代到 1.4.1 ([Cua Driver Bench](https://cua.ai/blog/cua-driver-bench); [agent-desktop releases](https://github.com/vercel-labs/agent-desktop/releases))。即便打折看，结论也很清楚：**后台不抢焦点目前只在 macOS 上真正可用，而这恰恰是 Cua 领先最多的地方。** 在 Windows 上，提权进程受 UIPI 限制，所有被调研的 driver 都没有给出解法 ([Cua 平台支持](https://cua.ai/docs/cua-driver/concepts/platform-support))。

供应风险方面，Cua Cloud 和 Fleets 已于 2026-10-18 关停，但官方把 Cua Driver 定位为存活的 MIT 独立产品，并推荐旧包用户迁移过来 ([Cua docs](https://cua.ai/docs/cua-sdk/guides/cua-cloud-ended))。公司的商业重心转向了 FSL 许可的 Cua Spaces，README 承诺 “The MIT parts never depend on the FSL parts” ([trycua/cua](https://github.com/trycua/cua))。由此带来两个需要盯住的风险：路线图可能向 Spaces 倾斜；可选的 `cua-perception`（OmniParser 图标检测）是 AGPL-3.0，并已冻结。MIT 许可保证了必要时可以分叉。

## 厂商执行器全部是围墙花园，能借鉴的只有策略和工具形态

三家模型 API 都只负责“出动作”。OpenAI 的 Responses API `computer` 工具支持在一个 `actions` 数组里批量下发动作，但由开发者代码执行；对 GPT-6 Astra，官方甚至改为推荐让模型写 PyAutoGUI/Playwright 代码来执行 ([OpenAI 指南](https://developers.openai.com/api/docs/guides/tools-computer-use))。Anthropic 的 `computer_toolset_20260801` 已稳定，共 17 个成员工具，默认开启 zoom，对截图自动运行提示注入分类器，单张截图长边上限 2,576 px ([Claude API 文档](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool))。Gemini `computer_use` 覆盖 browser/mobile/desktop，坐标归一化到 0–999，并在模型侧返回 `require_confirmation` ([Google 文档](https://aistudio.google.com/docs/computer-use))。也就是说，**任何一家模型都需要一个像 Cua Driver 这样的客户端执行层**，dog.codes 的“自有 driver + 代理”架构是唯一能跨 16 个 agent 移植的方案。

各家的桌面执行器都不可复用。Codex 的 Computer Use 在 macOS 上走一个单独签名的辅助进程，用 AX 树加 ScreenCaptureKit 在后台操作，在 Windows 上则直接接管前台；它不能被 `codex exec` 触发，OpenAI 也没有文档化任何第三方用法 ([OpenAI Computer Use 文档](https://learn.chatgpt.com/docs/computer-use))。Anthropic 的 `computer-use` 是内置 MCP 服务器，只能在 claude.ai 登录的交互式会话中使用，后台模式要求 macOS 15+，Windows 没有后台模式 ([Claude Code 文档](https://code.claude.com/docs/en/computer-use); [Claude Desktop 文档](https://code.claude.com/docs/en/desktop.md))。Windows 的 agent workspace 和 On-Device Registry 方向最有长期价值：它在独立的 Windows 会话里用独立的 agent 账户运行。但它目前仍是 Insider 私有预览，默认关闭；受容器约束的 MCP 服务器需要 MSIX 包身份，而且按设计**看不到用户正在使用的应用和窗口** ([Microsoft Support](https://support.microsoft.com/en-us/windows/ai/ai-features/experimental-agentic-features); [MCP containment](https://learn.microsoft.com/en-nz/windows/ai/mcp/servers/mcp-containment))。这一点与“操作用户桌面”的目标直接冲突。Apple 只在 Xcode 27 里加入了 MCP，没有面向系统的语义自动化 API ([Apple WWDC26 macOS 指南](https://developer.apple.com/wwdc26/guides/macos/))。

值得照搬的是厂商的策略层。可以照搬的有：按应用类别固定的权限分层（浏览器只读、终端/IDE 只能点击、交易类应用禁用）；会话级审批及过期机制（Claude Code 闲置 2 h 或最长 24 h 失效）；机器级单会话锁；截图中排除宿主终端；全局 Esc 终止；按 bundle ID/AUMID 的管理员允许/拒绝列表 ([Claude Code 文档](https://code.claude.com/docs/en/computer-use); [Claude Help Center](https://support.claude.com/en/articles/18483812-set-up-computer-use-for-team-and-enterprise-plans))。另外是 OpenAI 的工具形态变化：从 9 个离散工具收敛成单一 JS REPL（“code mode”）。这与 dog.codes 的 `run_steps` 方向一致。还有一点很实际：dog.codes 2026-10-31 的 PoC 已经观察到，Codex 会优先调用它自带的 `unified-computer-use` 插件。所以代理需要能**检测到并主动让位给厂商自带的 CU**，避免两个 driver 争抢同一个应用。两家厂商都警告不要并发控制同一应用 ([OpenAI 文档](https://learn.chatgpt.com/docs/computer-use))。

## 模型层的瓶颈已从定位转向规划与验证

OSWorld-Verified 已接近饱和。官方榜首是一个 agent 框架，得分 90.19%（2026-07-25）；Claude Fable 5 为 85.96%，Claude Opus 5 为 83.39%，都高于人类基线 72.36% ([Presenc.ai 汇总](https://presenc.ai/research/osworld-computer-use-leaderboard-2026); [OSWorld](http://osworld-v1.xlang.ai/))。Qwen3.8 Max 自报 86.1%，但与官方榜排序不一致 ([BenchLM](https://benchlm.ai/benchmarks/osworld-verified))。能拉开差距的已经是长程的 OSWorld 2.0：在 v2.1 上，Claude Opus 5.5 的部分得分为 81.8%，但二元完成率只有 48.7% 左右 ([Presenc.ai](https://presenc.ai/research/osworld-computer-use-leaderboard-2026))。按 OSWorld 2.0 论文的分析，失败“主要不是基础 GUI 控制或编码问题”，而是丢失约束、跳过验证、不问就猜 ([arXiv 2606.29537](https://arxiv.org/abs/2606.29537))。一项对失败轨迹的审计也发现，验证/反馈和规划类错误多于执行/定位类错误 ([arXiv 2607.28367](https://arxiv.org/abs/2607.28367))。

开源权重方面，**Holo3-35B-A3B（Apache-2.0）在 OSWorld-Verified 上自报 77.8%**，只比闭源前沿低几个点 ([H Company](https://hcompany.ai/holo3))。Holo3.1 提供 GGUF/NVFP4 量化，面向 Mac 和 Windows 本地运行，单步耗时从 6.8 s 降到 3.3 s，但博客没有写明许可 ([HF 博客](https://huggingface.co/blog/hcompany/holo31))。微软的 Mage-VL-Cowork-4B（Apache-2.0）用 GUI 加终端的混合策略达到 66.0%，其中纯 GUI 的 SFT 只有 45.56% ([Mage-VL-Cowork](https://microsoft.github.io/Mage/cowork/))。这说明**动作空间设计比参数量更值钱**。专用 grounder 在 ScreenSpot-Pro 上已到高 70 分段：Holo2-235B 用 3 步 zoom 得 78.5，单次推理得 70.6 ([Vectoringai](https://vectoringai.com/posts/benchmark/ScreenSpot-Pro.html))。不过，“前沿 LLM 加专用 grounder”对比“同一 LLM 自带定位”的 2026 年同条件实验并不存在。

这些对 dog.codes 的含义很直接。16 个 agent 各自带着自己的模型，模型层不是 dog.codes 能替换的部分，也不是 Cua Driver 的替代品。模型层组件只在两个场景有价值：一是 AX 稀缺的界面（画布、游戏、自绘 UI、远程桌面），可以用视觉 grounder 兜底；二是隐私或离线场景，可以用本地开源权重模型。在 UFO2 的实验里，视觉检测挽回了最多 9.9% 的 UIA 失败；但只用视觉时，在 OSWorld-W 上从 22.4% 跌到 14.3% ([UFO2](https://arxiv.org/html/2504.14603v2))。所以视觉应当做后备，不能做主通道。

## 同一模型换 harness，成绩差 3–13 个点

2026 年最直接的证据来自 HCU 论文（arXiv 2610.41432，2026-10-30）。它把 **CUA Driver 当作主要基线**，固定模型、只换接口层。在 OSWorld 1.0 上：GPT-5.4 从 62.30% 升到 65.59%，步数少 30%，成本少 55%；Claude Opus 5.5 从 68.68% 升到 71.62%；Gemini 3.8 Flash 从 54.67% 升到 67.57%（+12.9 pp）；Grok 4.7 从 67.90% 升到 74.71% ([HCU 表 3](https://arxiv.org/html/2610.41432))。发布版 HCU 对比 CUA Driver（GPT-5.4，360 任务）：70.13% 对 62.47%，平均 24.92 步对 40.58 步，296 s 对 499 s，每任务 $0.402 对 $0.983 ([HCU 表 4](https://arxiv.org/html/2610.41432))。在 WindowsAgentArena 的 111 任务子集上为 80.86% 对 71.89%，在 WeaveBench 上为 53.25% 对 46.37% ([HCU 表 5、7](https://arxiv.org/html/2610.41432))。它的消融实验同样重要：去掉 GUI 通道后成绩不降反升（66.08%），去掉 AX 通道后降到 62.79%，去掉“通道选择技能”后降到 64.00% ([HCU 表 2](https://arxiv.org/html/2610.41432))。需要提醒的是，HCU 作者本身是竞争接口的作者，CUA Driver 基线的数据没有被独立复现，论文也没有写明所用的 Cua 版本。但方向与其他研究一致：**AX 优先、通道选择引导和更少的步数，是 driver 之上最大的杠杆。**

延迟拆解也指向同一结论。OSWorld-Human 测得规划加反思占任务延迟的 75–94%，截图只占 1.0–3.6%，动作执行只占 0.9–2.3%；agent 的步数是人类的 1.4–2.7 倍 ([OSWorld-Human](https://arxiv.org/html/2506.16042v1))。优化 driver 的原始输入和截图性能，天花板很低；减少步数才是关键。UFO2 的推测式多动作在每一步执行前对照实时 UI 校验，界面一变就停：在 OSWorld-W 上，o1 的步数下降 51.5%，成功率还从 24.5% 升到 26.5% ([UFO2](https://arxiv.org/html/2504.14603v2))。dog.codes 的 `run_steps` 已经支持批量执行，也支持 `wait_for`/`expect` 检查，但**批内缺少默认的、自动的状态漂移检测**，而 UFO2 正是靠这一点让成功率保持持平或上升。混合动作路由的收益同样可观：给 OSWorld 加上 MCP 工具后，o3 从 8.3% 升到 20.4%；但最好的模型也只在 36.3% 的可用步骤里调用了工具 ([OSWorld-MCP](https://arxiv.org/html/2510.24563v2))。光把工具暴露出来不够，harness 还得明确引导模型去用。

安全方面，批量执行和后台操作都会放大风险。TOCTOU 研究测得 OSWorld 负载下从观察到执行平均间隔 6.51 s，通过窗口焦点操纵可以 100% 重定向动作。它提出的执行前 UI 状态校验（PUSV）在 180 次试验中拦截了全部视觉类攻击，零误报，开销低于 0.1 s，但对不留视觉痕迹的 DOM 注入几乎无效 ([arXiv 2604.18860](https://arxiv.org/abs/2604.18860))。屏幕内容注入对所有前沿 CUA 都有效：在 RedTeamCUA 上，Claude 4.5 Sonnet CUA 端到端攻击成功率为 60% ([arXiv 2505.21936](https://arxiv.org/abs/2505.21936))；对抗性弹窗的点击率平均 86%，而“忽略弹窗”这类提示词防御无效 ([ACL 2025](https://aclanthology.org/2025.acl-long.411))。跨接口授权研究还指出，混合了 GUI、CLI 和 MCP 的 harness 可能被换一条路径绕过审批，所以应当按“效果”而不是按“工具”来授权，并在提交时复核状态 ([arXiv 2610.41397](https://arxiv.org/abs/2610.41397))。dog.codes 的代理本来就是集中的授权点，最适合承担这些检查。

## 建议：不替换，升级并补强代理层

**结论：不值得替换 Cua Driver。** 在“三平台、后台不抢焦点、AX 树加截图、可嵌入、MIT”这组约束下，它仍是唯一经过第三方论文反复用作基线、并在唯一一次换 driver 的对比中领先的选项。替换的成本是重写 16 个 agent 依赖的工具语义、重新做三平台验收；收益最多是更小的二进制和 Apache-2.0 许可。下表按优先级列出应补充的组件和设计改进。

| 优先级 | 改进 | 依据与做法 |
|---|---|---|
| P0 | 升级到新的固定版本，并重新验证嵌入契约 | 见下文升级考虑 |
| P0 | `run_steps` 批内自动状态校验 | 每步执行前比对目标元素的 AX 身份或目标区域裁剪，以及窗口焦点和前台窗口是否与规划时的快照一致，漂移即停止并返回差异。对应 UFO2 的校验式多动作和 PUSV，开销低于 0.1 s ([UFO2](https://arxiv.org/html/2504.14603v2); [arXiv 2604.18860](https://arxiv.org/abs/2604.18860)) |
| P0 | 代理层效果级审批闸门 | 对发送、删除、支付、接受条款、创建账户等不可逆效果，不论来自 GUI 点击还是其他路由，都在提交时复核并请求确认。参考 Gemini 的 7 类策略和跨接口授权协议 ([Google 文档](https://aistudio.google.com/docs/computer-use); [arXiv 2610.41397](https://arxiv.org/abs/2610.41397)) |
| P1 | 观察压缩与增量观察 | AX 按窗口或子树选择性查询，不整树倾倒；动作后返回 AX diff；在截图上叠加 Set-of-Marks 编号。OSWorld-Human 中整树 AX 让 Calc 步数从 14 增至 50，加 SoM 后降到 10 ([OSWorld-Human](https://arxiv.org/html/2506.16042v1)) |
| P1 | 通道选择引导与混合路由 | 在工具描述和系统提示中明确优先级：MCP/CLI/脚本优先，GUI 兜底，与 Anthropic、OpenAI 的路由建议一致。HCU 去掉通道选择技能后降 1.6 pp ([HCU](https://arxiv.org/html/2610.41432); [Claude Code 文档](https://code.claude.com/docs/en/computer-use)) |
| P1 | 检测并让位给厂商自带 CU | 当 agent 启用了 Codex `unified-computer-use` 或 Claude `computer-use` 时，自动停用或隔离 dog.codes 的 CU 服务器，防止双 driver 冲突 |
| P1 | 策略分层 | 按类别固定权限（浏览器只读、终端/IDE 只能点击、交易类禁用），硬性拒绝操作宿主终端和 dog.codes 自身，截图排除宿主窗口，全局急停 ([Claude Code 文档](https://code.claude.com/docs/en/computer-use)) |
| P2 | driver 无关的代理抽象 + agent-desktop 备用后端 | 两者的快照引用模型同构，agent-desktop 二进制只有 2–5 MB，并提供 C FFI ([agent-desktop](https://github.com/vercel-labs/agent-desktop))。备用后端用于 Cua 不可用或回归时降级，同时作为谈判筹码和持续对照组 |
| P2 | 自建回归评测 | 用 Cua Driver Bench 的开放 runner，固定模型和提示，每任务多次试验并报告置信区间；不要把 2–3 pp 的单次差异当真 ([Cua Driver Bench](https://cua.ai/blog/cua-driver-bench); [arXiv 2602.07150](https://arxiv.org/html/2602.07150v2)) |
| P2 | 按模型适配坐标与图像 | Gemini 用 0–999 归一化坐标，Anthropic 要求长边 ≤2,576 px 且 API 不做缩放，还需支持 zoom 裁剪 ([Google 文档](https://aistudio.google.com/docs/computer-use); [Claude API 文档](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)) |
| P3 | 视觉 grounder 兜底 | 只在 AX 稀缺的界面启用，优先考虑 Apache-2.0 的本地模型；避开 AGPL 的 OmniParser 图标模型和 cua-perception |
| P3 | 跟踪 OS 级隔离 | 跟进 Windows agent workspace 和 ODR 的正式发布；KDE 上可参考 kwin-mcp 的隔离虚拟会话 ([kwin-mcp](https://pypi.org/project/kwin-mcp/0.4.0/))；macOS 目前没有类似 RDP 回环的独立会话方案 |

### 升级当前固定版本的考虑

v0.38.0 发布于 2026-10-21，最新的 `cua-driver-rs-v0.76.3` 发布于 2026-12-15，上游发版频率是每周数次 ([v0.38.0](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.38.0); [v0.76.3](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3))。上游没有汇总的破坏性变更清单，所以升级要按“重新验收”来对待，不能当作简单的补丁。需要重点核对五件事。第一是 **macOS 嵌入契约**。当前 README 明确规定，在 `CuaDriver.app` 之外直接拉起裸守护进程不受支持，宿主应用应通过 `EmbeddedCuaDriverHost` 拉起私有守护进程，网关或辅助进程不得代为拉起 ([Cua README](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md))。dog.codes 目前在 `crates/core/src/computer_use/runtime.rs` 中以 `mcp --direct` 启动，并传入 `CUA_DRIVER_EMBEDDED=1` 和宿主 bundle ID，需要确认这一路径在新版本中仍被认可，并且 TCC 授权确实归属 dog.codes。第二是 **ID 与传输契约**：`snapshot_id`、`element_token` 的语义，以及守护进程重启后要求重新读取状态的规则 ([Cua README](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md))。第三是**工具清单**：PoC 时有 63 个工具、212 KB schema，新版本的工具增减会直接影响代理的精简逻辑和 `run_steps` 的动作枚举。第四是 **macOS 最低版本**：README 写 14+，而 wheel 标注 13.0；dog.codes 的 `apps/desktop/src-tauri/src/computer_use.rs` 按 13.0 判断 ([Cua 平台支持](https://cua.ai/docs/cua-driver/concepts/platform-support))，需要以新二进制的 `LC_BUILD_VERSION` 和实测为准。第五是**许可边界**：只打包 MIT 的 driver，不要带上 AGPL 的 perception 扩展，也不要分发 FSL 的 Bench。此外，新版本资产带有 Sigstore 签名，`prepare-computer-use.mjs` 除了校验摘要，可以再加一步签名校验 ([v0.76.3 说明](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3))。节奏上，不建议追最新版。建议选一个已发布一到两周、没有同日热修的版本，用现有的 `scripts/computer-use-acceptance.ps1` 和矩阵脚本在三平台做完验收后固定下来，之后按季度复评。还要注意，Cua Driver Bench 的成绩是在 0.38.0 上测的，0.76.x 没有公开结果，升级后应自行复跑。

## Conclusion

这次调研改变了问题的提法。“有没有更好的 driver”在 2026 年底已经不是主要矛盾：执行层的输入注入和截图只占任务延迟的几个百分点，各家 driver 在 Windows 和 Linux 的后台能力上都受操作系统机制限制，谁也没有突破。真正决定成绩和成本的是 driver 与模型之间那一层，也就是给模型看什么、允许它一次做多少、做之前怎么确认世界没变、做什么需要人点头。dog.codes 自有的 MCP 代理正好位于这一层。这意味着最有价值的投资不在更换底层，而在把代理从“透传加授权”升级成一个有校验、有压缩、有路由的 harness。

还有两个不确定性会影响中期判断。其一，Cua 的商业重心已转向 FSL 的 Spaces，MIT driver 的路线图可能逐渐向自家产品倾斜。正因如此，把代理做成与 driver 无关、并让 agent-desktop 作为常备对照组，是比立即替换更便宜的保险。其二，Windows agent workspace 如果正式发布并允许第三方 agent 进入，会是 Windows 上第一个真正的“后台独立会话”；届时 Windows 侧的执行层格局可能改写，值得在它脱离预览时重新评估。
