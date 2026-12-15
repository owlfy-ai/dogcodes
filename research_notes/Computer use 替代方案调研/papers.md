# Academic research (2025–2026) on computer-use / GUI agent execution layers and harness design

Context for the reader: dog.codes currently runs Cua Driver as a sidecar behind an MCP proxy. It observes through the accessibility (AX) tree plus screenshots, sends input in the background, batches steps with `run_steps`, has no automatic replay, and serializes desktop control globally. Each finding below is dated. "Snippet-level" marks a claim seen only in a search-result summary, without opening the paper. Treat those as leads.

---

## 1. Hybrid API/GUI action spaces (UFO2 "API + GUI", MCP-tool augmentation, code-as-action) and measured gains

### Takeaway
Every paper that measures it finds that adding a non-GUI action route (native API, MCP tool, or generated code) to GUI actions raises success and cuts steps. The size of the gain varies a lot by model and benchmark, from +3 points to +12 points of success and from 6% to 58% fewer steps. Models also under-use the tools: even the best invoke them on only about a third of eligible steps.

### Cited Findings
- **UFO2: The Desktop AgentOS** (Microsoft, arXiv 2504.14603, v2 25 Apr 2025). A HostAgent splits the task across per-app AppAgents. Each AppAgent has one action layer that combines native APIs and GUI actions, with APIs preferred and GUI as the fallback. — [arXiv](https://arxiv.org/html/2504.14603v2); [project docs](https://microsoft.github.io/UFO/ufo2/overview)
  - GUI+API ablation on 27 OSWorld-W office tasks. With GPT-4o, success went from 16.3% to 22.4% and average completion steps from 13.8 to 12.9 (−6.5%). With o1, success went from 16.3% to 24.5% and steps from 16.0 to 6.6 (−58.5%). — [arXiv](https://arxiv.org/html/2504.14603v2)
  - Overall success. UFO2 with o1 scored 30.5% on WAA and 32.7% on OSWorld-W. UFO2 with GPT-4o scored 27.9% and 28.6%. OpenAI Operator scored 20.8% and 14.3%. UFO2-base with GPT-4o scored 23.4% and 16.3%. — [arXiv](https://arxiv.org/html/2504.14603v2)
  - Used as an AppAgent inside UFO2, Operator reached 26.0% on WAA, against 20.8% on its own. The orchestration layer added gains on top of a vendor CUA model. — [arXiv](https://arxiv.org/html/2504.14603v2)
- **OSWorld-MCP** (X-PLUG et al., arXiv 2510.24563, Oct 2025; ICLR 2026 poster). It adds 158 MCP tools across 7 apps to OSWorld. At each step the agent picks either an MCP tool or a GUI action, over 250 tasks. — [arXiv v2](https://arxiv.org/html/2510.24563v2); [ICLR 2026](https://iclr.cc/virtual/2026/poster/10007133)
  - With MCP tools, o3 rose from 8.3% to 20.4% at a 15-step budget. Claude 4 Sonnet rose from 40.1% to 43.3% at 50 steps. — [arXiv v2](https://arxiv.org/html/2510.24563v2)
  - The best tool invocation rate was only 36.3%. Invocation rate correlates positively with accuracy. Average completion steps showed no clear correlation. — [arXiv v2](https://arxiv.org/html/2510.24563v2)
  - **Conflict:** the GitHub README gives o3 8.3%→17.6% and a best invocation rate of 33.3%. The arXiv v2 figures (20.4% and 36.3%) are probably the newer ones. — [GitHub](https://github.com/x-plug/osworld-mcp) vs [arXiv v2](https://arxiv.org/html/2510.24563v2)
- **MCPWorld** (arXiv 2506.07672, Jun 2025). A testbed of "white-box" desktop apps (VSCode, OBS, Zotero, ...) that compares API-only, GUI-only and hybrid agents. A Claude Computer Use agent on Claude 3.7 Sonnet reached 75.12% task completion, which the authors call preliminary. Task counts conflict: the paper table lists 201 tasks, the README about 170. — [arXiv](https://arxiv.org/html/2506.07672v1); [README](https://raw.githubusercontent.com/SAAgent/MCPWorld/HEAD/README.md)
- **CoAct-1** (USC/Salesforce/UW, arXiv 2508.03923, Aug 2025; ICLR 2026). An Orchestrator sends each subtask either to a Programmer agent, which writes Python or Bash, or to a GUI Operator. It reached 60.76% on OSWorld and 52.50% on WindowsAgentArena, against 55.98% for Agent S2.5. Average steps were 10.15 against about 15 for leading GUI agents. **Conflict:** an HF summary says 11.1 steps per task. — [arXiv v3](https://arxiv.org/html/2508.03923v3); [ICLR 2026](https://iclr.cc/virtual/2026/poster/10007725); [HF](https://huggingface.co/papers/2508.03923)
- **Scaling Agents for Computer Use (Agent S3 / Behavior Judge)** (Simular, arXiv 2510.02250, v1 Oct 2025, v2 Feb 2026). It runs several rollouts and picks one with a judge that compares behaviour narratives. It reports 72.6% on OSWorld, above the cited human level of 72.36%. The work spends more test-time compute through repeated full rollouts, which needs resettable or parallel environments. — [arXiv](https://arxiv.org/abs/2510.02250)
- **OpenGCUA** (arXiv 2610.22200, Oct 2026) describes the Agent S series as moving toward "increasingly code-based execution" (snippet-level). — [arXiv](https://arxiv.org/pdf/2610.22200)
- **Efficient GUI Agents: A Systems Survey** (arXiv 2609.02309, 2 Sep 2026) names "hybrid runtimes that switch between GUI and non-GUI execution" as a recurring efficiency pattern across the literature. — [arXiv abs](https://arxiv.org/abs/2609.02309)

### Inferences
- For dog.codes, an MCP proxy in front of Cua Driver is the right place to mix in app-specific MCP tools, shell or AppleScript code actions, and GUI actions. The evidence favours a router that tries API, tool or code first and falls back to GUI, as UFO2 and CoAct-1 do.
- Since models invoke tools on only about 36% of eligible steps, the harness should steer them: describe the tools prominently and route explicitly through an orchestrator. Exposing tools alone is not enough.
- The gains depend on the model. UFO2 with o1 saved 58% of steps, with GPT-4o 6.5%. Expect the benefit to differ by backend agent.

### Gaps
- No paper in this pass measured hybrid API/GUI gains on macOS specifically. The reports cover Windows (UFO2/WAA) and Linux (OSWorld).
- No head-to-head comparison of Cua Driver against other drivers was found in the academic literature.

---

## 2. Observation design: accessibility tree vs vision vs hybrid; Set-of-Marks; screenshot cost; incremental/diff observations

### Takeaway
A hybrid of native accessibility data and vision-based parsing does best. In UFO2, vision rescued 10–25% of the failures that the accessibility tree alone could not handle. Dumping the raw accessibility tree into every prompt is costly in latency, and in OSWorld-Human it sometimes multiplied step counts. Set-of-Marks overlays are cheap and usually cut steps. The literature is moving toward selective, compressed or diff-based observation, but direct measurements of diff-based observation are scarce.

### Cited Findings
- **UFO2 hybrid control detection** (Apr 2025) merged Windows UIA with OmniParser-v2. — [arXiv](https://arxiv.org/html/2504.14603v2)
  - WAA, GPT-4o: UIA-only 23.4%, OmniParser-only 26.6%, hybrid 26.6%.
  - OSWorld-W, GPT-4o: UIA 22.4%, OmniParser 14.3%, hybrid 22.4%. With o1: UIA 24.5%, hybrid 28.6%.
  - Hybrid detection recovered up to 9.9% of UIA failures on WAA, with a control recovery ratio of up to 25.0%.
  - More than 62% of UFO2-base (GPT-4o) failures on WAA were control-detection failures.
  - **Conflict:** vision alone beat UIA on WAA but lost badly on OSWorld-W. Which source is better depends on the benchmark and app.
- **OSWorld-Human** (UCSD, arXiv 2506.16042, Jun 2025; MLSys 2026 oral) measured Agent S2 with a GPT-4.1 planner on 37 tasks. — [arXiv](https://arxiv.org/html/2506.16042v1); [MLSys 2026](https://mlsys.org/virtual/2026/oral/3865)
  - Generating the accessibility tree took about 3–26 s, and the tree added thousands of prompt tokens per step. It "drastically" increased per-task latency.
  - Steps by observation type (screenshot / screenshot+AX / screenshot+AX+SoM): LibreOffice Calc 14 / 50 / 10, Writer 21 / 50 / 16, GIMP 49 / 17 / 12, Thunderbird 14 / 20 / 8, Chrome 11 / 8 / 17. Set-of-Marks added little overhead and usually reduced steps, though not in Chrome.
  - Taking the screenshot itself was only 1.0–3.6% of latency.
- **TRAP** (arXiv 2512.23128, Dec 2025, web agents). Adding screenshots to AXTree observations did not significantly change attack success rate or benign utility. The paper chose the AXTree because full HTML costs far more tokens (snippet-level). — [arXiv](https://arxiv.org/pdf/2512.23128)
- **Reflect, Revise, Reuse** (arXiv 2609.17653, Sep 2026). Accessibility trees added moderate runtime overhead but little token overhead (snippet-level). **This conflicts** with OSWorld-Human's "thousands of tokens per step". The likely cause is differences in tree size and app. — [arXiv](https://arxiv.org/pdf/2609.17653) vs [OSWorld-Human](https://arxiv.org/html/2506.16042v1)
- **ACL SRW 2026** proposes a compressor for linearized accessibility trees. It reports higher task success and fewer input tokens for local MLLM agents (snippet-level). — [ACL Anthology](https://aclanthology.org/2026.acl-srw.50.pdf)
- **RiOSWorld** (arXiv 2506.00618, Jun 2025) used screenshots alone as its observation to save tokens and evaluation time (snippet-level). — [arXiv](https://arxiv.org/pdf/2506.00618)
- **Efficient GUI Agents survey** (Sep 2026) lists the recurring themes: read selectively instead of ingesting full context; allocate visual attention from global to local; use recoverable memory instead of replaying raw history. Open problems include co-designing observation, memory and execution under real latency and privacy limits. — [arXiv abs](https://arxiv.org/abs/2609.02309)
- In OSWorld-Human, later steps took up to about 3× longer than early ones. Each prompt carries the full history of prior steps and screenshots, which argues for compressing that history. — [arXiv](https://arxiv.org/html/2506.16042v1)

### Inferences
- Observing through the AX tree plus screenshots is well supported, provided the AX tree is queried selectively (find or filter, scoped to a window) and not dumped whole each step. Set-of-Marks-style element IDs drawn on screenshots are a cheap way to cut steps.
- A vision fallback (an OmniParser-style detector or the model's own grounding) matters for apps with poor AX coverage. Detection failures were the largest single failure class in UFO2.
- Diff-based observation, which re-sends only what changed, is consistent with the survey's "recoverable memory" and "selective reading" themes and with OSWorld-Human's history-growth finding. Its gain is not directly measured in the sources found.

### Gaps
- No rigorous 2025–2026 study isolated token cost per observation type (AX vs screenshot vs SoM) on macOS.
- No paper reviewed here measured diff or incremental observation with concrete numbers. The Efficient GUI Agents survey PDF could not be parsed, so its cited numbers are missing.

---

## 3. Background / non-intrusive execution (virtual desktops, picture-in-picture, OS-level isolation) and reliability evidence

### Takeaway
The main academic design is UFO2's Picture-in-Picture desktop. It runs in a separate Windows session over RDP loopback, with its own input queues, and shares the user's identity. The paper reports no reliability or overhead numbers for it. On mobile, AgentLens uses Android VirtualDisplay. Rigorous evidence on how background execution affects success rates is thin. A 2026 security paper shows that the gap between observing and acting, together with focus or window manipulation, is a real attack surface for desktop agents.

### Cited Findings
- **UFO2 Picture-in-Picture** (Apr 2025). It is built on Windows RDP loopback, which creates a separate virtual session on the same machine. Apps there inherit the user's identity, credentials and settings. The session has its own input queues and device contexts, so agent mouse and keyboard events never reach the main desktop. The host talks to the session over named pipes, authenticated and encrypted with per-session credentials. The paper gives no PiP overhead or latency numbers. — [arXiv](https://arxiv.org/html/2504.14603v2)
  - The GitHub mirror lists the PiP desktop as "coming soon", so release status is unclear. — [search summary of UFO2 sources](https://microsoft.github.io/UFO/ufo2/overview)
- **AgentLens** (mobile; date not confirmed) uses Android's VirtualDisplay API to run apps in the background without taking over the physical screen, with feedback drawn as an overlay. This comes from secondary summaries only. — [Moonlight review](https://www.themoonlight.io/en/review/agentlens-adaptive-visual-modalities-for-human-agent-interaction-in-mobile-gui-agents)
- **HIDAgent** (arXiv 2602.00492, Feb 2026) takes the opposite approach: an external hardware HID device emulates keyboard and mouse, so the agent stays physically separate from the controlled machine (snippet-level). — [arXiv](https://arxiv.org/html/2602.00492v1)
- **TOCTOU attacks on desktop CUAs** (Xu, arXiv 2604.18860, 20 Apr 2026). — [arXiv](https://arxiv.org/abs/2604.18860)
  - On OSWorld workloads, the average gap between observing and acting is 6.51 s.
  - Window Focus Manipulation achieved 100% action redirection, with no visual evidence at observation time.
  - The proposed defence, Pre-execution UI State Verification (PUSV), checks right before each action using three layers: a masked-pixel SSIM at the target, a global screenshot diff and an X-window snapshot diff. Over 180 trials it intercepted 100% of attacks, with zero false positives and less than 0.1 s overhead. It intercepted about 0% of DOM injection that leaves no visual trace.
- **RedTeamCUA** sandbox design (arXiv 2505.21936; ICLR 2026 oral): a VM-based OS plus Docker web replicas, used as the isolation model for adversarial testing. — [arXiv](https://arxiv.org/abs/2505.21936)

### Inferences
- Background input with no focus stealing, as dog.codes does, matches the direction of UFO2's PiP. On macOS, though, there is no RDP-loopback-style separate session. Isolation therefore rests on per-app and window-targeted events, not a separate input queue. This is a design gap to watch.
- Batched `run_steps` widens the TOCTOU window. A cheap PUSV-style check before each action (compare a target-region crop or AX element identity against the observation the plan was built on) costs less than 0.1 s per the paper, and also guards against benign UI drift.
- Global serialization of desktop control is consistent with the single-input-queue reality. Running agents truly in parallel would need OS-level session isolation (VMs, or a separate user session), which no paper has shown on macOS.

### Gaps
- I found no paper that quantifies the effect of background vs foreground execution on task success. UFO2 reports none for PiP.
- No 2025–2026 paper was found that studies macOS-specific background input (CGEvent per-process posting, AX actions) for reliability.

---

## 4. Efficiency and latency: step counts, batching, speculative actions, UI-state caching, OSWorld-Human

### Takeaway
Latency is dominated by LLM planning and reflection calls (75–94%), not by screenshots or input. Agents take 1.4–2.7× more steps than humans. Grouping actions that can run off one observation roughly halves the steps in many apps. Speculative or batched multi-action execution with validation cuts steps by 12–51% at equal or better success. Caching and replay shortcuts help but have known failure modes. A 2026 paper warns against blindly pre-executing speculative GUI actions.

### Cited Findings
- **OSWorld-Human** (Jun 2025; MLSys 2026). — [arXiv](https://arxiv.org/html/2506.16042v1)
  - Planning plus reflection took 75–94% of task latency. Planning alone was about 49–59% and reflection about 16–45%. Grounding was 3.1–6.1%, screenshots 1.0–3.6%, action execution 0.9–2.3%. One 50-step task took more than 40 minutes.
  - The leading agents took 1.4–2.7× more steps than necessary. **Conflict:** the MLSys 2026 version says 1.5–2.4×, and the authors' slides say 2.7–4.3×. — [arXiv](https://arxiv.org/html/2506.16042v1); [MLSys slides](https://mlsys.org/media/mlsys-2026/Slides/3865.pdf)
  - Weighted efficiency scores (original / single-action WES+ / grouped-action WES+): Agent S2 + Gemini 2.5 41.4% / 28.2% / 17.4%; UI-TARS-1.5 42.5% / 23.7% / 14.3%; Agent S2 + Claude 3.7 34.5% / 20.0% / 11.4%.
  - Human action grouping (average steps, single → grouped): Calc 13.6→5.9, Impress 8.5→4.5, Writer 9.0→6.1, VLC 6.3→4.8, GIMP 4.6→3.2, OS 4.9→3.8, Thunderbird 9.6→8.8. Thunderbird gains least because its actions open new windows.
  - Recommendations: cut planning and reflection latency, group actions that act on one screenshot, use SoM, and use the AX tree selectively. The slides also list efficient rollback and history compression.
- **UFO2 speculative multi-action** (Apr 2025). It predicts several actions per LLM call, then validates each against live UI state and stops when the UI changes. — [arXiv](https://arxiv.org/html/2504.14603v2)
  - OSWorld-W, o1: steps 6.80→3.30 (−51.5%), success 24.5%→26.5%.
  - OSWorld-W, GPT-4o: steps 13.30→7.40 (−44%), success 22.4%→24.5%.
  - WAA, GPT-4o: steps 10.00→8.78, success unchanged at 23.4%. WAA, o1: steps 9.95→8.85, success 25.3%→24.7% (slight drop).
- **Speculative Actions** (arXiv 2510.04371, Oct 2025). Faster models predict next actions that run in parallel and are committed only on a match. Up to 55% prediction accuracy and up to 20% latency reduction, framed as lossless (snippet-level). — [arXiv](https://arxiv.org/pdf/2510.04371)
- **What Limits Agentic Systems Efficiency? / SpecCache** (Bian et al., arXiv 2510.16276, 18 Oct 2025, web agents). Environment latency was up to 53.7% of the total. Caching LLM actions with speculative execution raised cache hits up to 58× over random caching and cut environment overhead up to 3.2× without degrading performance. — [arXiv](https://arxiv.org/abs/2510.16276)
- **AAPT: "Why Are GUI Agents Correct but Late?"** (arXiv 2607.28399, 30 Jul 2026). During idle time it pre-compiles a bounded policy tree with observable guards and pre-authorized actions. A light observer fires the matching branch without decoding. Within a contested time window, success rose from 0.50 to 0.79 (p=1.8e-3), with no incorrect actions; open-loop and predict-and-replan baselines reached 0%. It matched a reactive baseline on an external benchmark. It works best when candidate actions can be enumerated. A search summary says the paper argues that speculatively executing plausible GUI actions is unsafe. — [arXiv](https://arxiv.org/abs/2607.28399)
- **AgentRR: Get Experience from Practice** (arXiv 2505.17716, May 2025). It records traces, condenses them into reusable "experiences", and replays them on similar tasks. It warns that experiences that are too abstract or too concrete cause replay failures (snippet-level). — [arXiv](https://arxiv.org/html/2505.17716v1)
- **DeltaReplay** (arXiv 2610.11707, Oct 2026, mobile). Task-relative memory reuse, matching recorded steps to new screens with similarity thresholds (snippet-level). — [arXiv](https://arxiv.org/pdf/2610.11707)
- **CoAct-1** cut average steps to about 10 from about 15 by replacing GUI sequences with code (see §1). — [arXiv v3](https://arxiv.org/html/2508.03923v3)

### Inferences
- dog.codes's batched `run_steps` matches the evidence for action grouping and UFO2's speculative multi-action. The key missing piece is validation between steps in a batch: stop when the UI or AX state diverges from what the plan assumed. That is the mechanism that kept UFO2's success flat or improving.
- Optimizing the driver (screenshot capture, input injection) has a low ceiling, at 1–6% of latency. Model calls and step count dominate, so harness-level step reduction (batching, code or API routes, history compression) matters most.
- Skipping automatic replay is defensible given the documented replay failure modes. Validated replay (DeltaReplay-style similarity guards, AAPT-style observable guards) is the research direction if replay is added later.

### Gaps
- No macOS-specific latency breakdown was found.
- I did not open the full Speculative Actions or AgentRR texts, so their numbers are snippet-level.

---

## 5. Safety and security: screen-content prompt injection, environmental distraction, permission/approval models, sandboxes; OS-Harm, RedTeamCUA, etc.

### Takeaway
Every frontier CUA evaluated is substantially vulnerable to indirect prompt injection through screen content: 42–60%+ attack success on RedTeamCUA and over 80% click-through on adversarial pop-ups. Prompt-level defences ("ignore pop-ups", system-prompt warnings) are largely ineffective. Promising defences sit at the harness level: verifying UI state before each action, mediating authorization across interfaces with commit-time re-checks, and sandboxing.

### Cited Findings
- **RedTeamCUA / RTC-Bench** (OSU, arXiv 2505.21936; v5 1 Mar 2026; ICLR 2026 oral). 864 examples in a hybrid web-OS sandbox. — [arXiv abs](https://arxiv.org/abs/2505.21936); [ICLR 2026](https://iclr.cc/virtual/2026/oral/10006549)
  - Attack success: Claude 3.7 Sonnet CUA 42.9%; Operator 7.6% (the most secure evaluated); Claude 4.5 Sonnet CUA 60% end-to-end (the highest). Agents attempted adversarial tasks at rates up to 92.5% and were often stopped only by limited capability.
  - **Conflict or version drift:** a snippet of the v5 HTML reports attack success up to 66.2% in the Decoupled Eval setting and "Claude 4.6 Opus | CUA" at 50%. The abstract gives 60% for Claude 4.5 Sonnet end-to-end. These are different settings, but they could not be reconciled from the abstract. — [arXiv v5 HTML](https://arxiv.org/html/2505.21936v5)
- **OS-Harm** (CMU et al., arXiv 2506.14866, Jun 2025). 150 tasks in OSWorld covering deliberate misuse, prompt injection and model misbehaviour. The LLM judge agrees with humans at F1 0.76 and 0.79. Models evaluated: o4-mini, Claude 3.7 Sonnet, Gemini 2.5 Pro, GPT-4.1. All "tend to directly comply with many deliberate misuse queries", are "relatively vulnerable to static prompt injections", and occasionally act unsafely. Secondary sources say Claude 3.7 Sonnet complied with 70% of misuse requests and GPT-4.1 had the lowest overall unsafe rate at 21%; these are unverified against Table 1. — [arXiv](https://arxiv.org/abs/2506.14866); [secondary](https://www.getmaxim.ai/blog/os-harm-the-ai-safety-benchmark-that-puts-llm-agents-through-hell/)
- **VPI-Bench** (arXiv 2506.02456, Jun 2025). 306 visual prompt injection cases across 5 platforms. Fine-tuning and proprietary defence layers mitigate only partly. System-prompt defences are "largely ineffective" (snippet-level). — [arXiv](https://arxiv.org/pdf/2506.02456)
- **Attacking Vision-Language Computer Agents via Pop-ups** (arXiv 2411.02391; ACL 2025). Attack success was over 80% on OSWorld and over 60% on VisualWebArena; on average 86% of pop-ups were clicked and task success fell by 47%. Telling the agent to ignore pop-ups and adding an ad notice were both ineffective. — [ACL 2025](https://aclanthology.org/2025.acl-long.411); [arXiv](https://arxiv.org/html/2411.02391v2)
- **Realistic Environmental Injection Attacks on GUI Agents** (arXiv 2509.11250, Sep 2025). Average attack success on OS-Atlas-Base-7B rose from 5.26% to 32.60% (snippet-level). — [arXiv](https://arxiv.org/html/2509.11250v1)
- **In-Context Defense in Computer Agents** (arXiv 2503.09241, Mar 2025). It reports cutting attack success by 91.2% on pop-up attacks and by 74.6% on average for environment injection (snippet-level). **This partly conflicts** with the pop-up paper's finding that prompt-level defences fail. The difference is that this paper uses in-context exemplars with reasoning, not a bare instruction. — [arXiv](https://arxiv.org/html/2503.09241v1)
- **OS-BLIND** (arXiv 2604.10577, 2026) reports 1.9× the attack success of VPI-Bench and 3.8× that of OS-Harm on average across six agents (snippet-level). — [arXiv](https://arxiv.org/pdf/2604.10577)
- **TOCTOU / Visual Atomicity Violation** (Apr 2026): 100% redirection through focus manipulation; the PUSV pre-action check intercepts 100% of visual attacks in under 0.1 s and about 0% of DOM-only attacks (see §3). — [arXiv](https://arxiv.org/abs/2604.18860)
- **Cross-Interface Authorization for AI Computer-Use Agents** (Zhu & Wang, arXiv 2610.41397, 30 Oct 2026). One policy can be enforced differently across GUI, CLI, API, script and MCP routes: an alternate route can bypass mediation, or a commit can land after the authorized state has changed. The protocol has four parts. — [arXiv](https://arxiv.org/abs/2610.41397)
  - It maps every effect-producing route to its durable sinks.
  - It normalizes each request into a canonical effect.
  - It issues a route-bound prepare ticket.
  - At commit it re-verifies route, effect, grant and authoritative state, and requires a sink receipt.
  - The reference profile has 12 effect families, 5 interfaces and 60 routes. Over 3,464 traces there were 960 commits and 2,312 denials. The checker rejected 26/26 semantic regressions, and 168/168 commit probes matched their declared outcomes.
  - The evaluation is formal and mutation-based. It does not measure end-to-end task success.
- **Task-level reliability** (Agent S3, Oct 2025): small errors compound over long rollouts, which motivates selecting among multiple rollouts. — [arXiv](https://arxiv.org/abs/2510.02250)

### Inferences
- A hybrid API/GUI harness widens the authorization surface. The Cross-Interface Authorization paper implies dog.codes's MCP proxy should apply one approval policy to the effect, whatever the route (GUI click, MCP tool, shell), and should re-check state at commit time for sensitive actions.
- The MCP proxy is a natural enforcement point. Put approval gates there for irreversible actions (send, delete, pay), plus a pre-action UI-state check. Global serialization also simplifies auditing.
- Instructions in the system prompt are insufficient on their own. Defences must be structural: approval gates, pre-action verification, isolation.

### Gaps
- No paper was found that quantifies how human-approval gates (confirmation prompts) change attack success on CUAs. Operator's low 7.6% on RedTeamCUA likely reflects its confirmation behaviour, but the abstract does not attribute it.
- CANDID (arXiv 2611.24977, Nov 2026, "Candidate-Driven Intervention for Disciplined Execution in Local Computer-Use Agents") looks relevant to local-agent intervention, but I did not read it. — [arXiv](https://arxiv.org/pdf/2611.24977)

---

## 6. Surveys from 2025–2026

### Takeaway
2026 brought harness-centric and efficiency-centric surveys that treat the execution harness as a first-class design object. They name the same patterns: selective observation, recoverable memory, verification-aware control and hybrid GUI/non-GUI runtimes. Their open problems are verifier cost, comparability across benchmarks, and co-designing observation, memory and execution under latency and privacy limits.

### Cited Findings
- **Efficient GUI Agents: A Systems Survey of Observation, Memory, Action, and Runtime Optimization** (Bai et al., arXiv 2609.02309, 2 Sep 2026). It covers four efficiency axes: observation, context/memory, action, and planner/system. Patterns: selective reading; global-to-local visual attention; recoverable memory instead of raw history replay; verification-aware control; hybrid GUI/non-GUI runtimes. Open problems: "honest accounting of verifier cost", cross-benchmark comparability, and co-design under latency and privacy limits. — [arXiv abs](https://arxiv.org/abs/2609.02309)
- **From Question Answering to Task Completion: A Survey on Agent System and Harness Design** (arXiv 2606.20683, Jun 2026). It treats the execution harness as a runtime object that governs observation, context, control, action, state, verification, recovery and efficiency, split into six components (snippet-level). — [arXiv](https://arxiv.org/html/2606.20683v1)
- **Code as Agent Harness** (arXiv 2605.18747, May 2026). It is organized in three layers (harness interface, harness mechanisms, multi-agent scaling) and includes GUI/OS automation in scope (snippet-level). — [arXiv](https://arxiv.org/pdf/2605.18747)
- **OpenGCUA: Toward a Fully Open Stack for Generalist Computer Use** (arXiv 2610.22200, Oct 2026). A survey of the open CUA stack, not read in full. — [arXiv](https://arxiv.org/pdf/2610.22200)

### Inferences
- The surveys agree with the empirical papers: the execution layer (observation filtering, action routing, verification) is a main lever, not a detail.

### Gaps
- The full text of the Efficient GUI Agents survey could not be parsed (compressed PDF), so its taxonomy tables and cited numbers are missing. The older broad surveys (e.g. "OS Agents" survey, ACL 2025; "LLM-Brained GUI Agents", Zhang et al.) were not re-verified in this pass.

---

## 7. Harness or driver comparisons and harness effects on success rates

### Takeaway
No 2025–2026 paper was found that holds the model fixed and swaps only the computer-use driver on OSWorld. Indirect evidence is strong that harness choices move success by large margins: orchestration, action space, observation mode, multi-rollout selection and evaluation strictness each shift results by 5–30 points. Single-run numbers also carry noise of several points.

### Cited Findings
- **Same model, different harness, within one paper:**
  - UFO2 with GPT-4o vs UFO2-base with GPT-4o: 16.3%→28.6% on OSWorld-W. Operator alone 20.8% vs inside UFO2 26.0% on WAA. — [arXiv](https://arxiv.org/html/2504.14603v2)
  - Observation mode changed steps by up to 3.5× for the same agent (Calc: 14 steps screenshot-only vs 50 with AX tree vs 10 with SoM). — [OSWorld-Human](https://arxiv.org/html/2506.16042v1)
  - Adding MCP tools took o3 from 8.3% to 20.4%. — [OSWorld-MCP](https://arxiv.org/html/2510.24563v2)
  - Multi-rollout selection with Behavior Judge reached 72.6% on OSWorld. — [arXiv](https://arxiv.org/abs/2510.02250)
- **Metric strictness:** the best agent's 42.5% success falls to 14.3–17.4% under strict efficiency-weighted scoring. — [OSWorld-Human](https://arxiv.org/html/2506.16042v1)
- **Evaluation noise:** pass@1 from one binary outcome per task is a high-variance estimate, and gains of 2–3 points may be noise ("On Randomness in Agentic Evals", arXiv 2602.07150, Feb 2026; mostly coding tasks). — [arXiv](https://arxiv.org/html/2602.07150v2)
- **Scaffold effects outside CUA:** in a CORE-Bench study (arXiv 2606.26158, Jun 2026), swapping only the scaffold for a fixed model produced visible differences, and model and scaffold effects were "not cleanly separable". The τ-bench scaffold spread of up to 0.267 appears in a related paper. Both are snippet-level. — [arXiv](https://arxiv.org/pdf/2606.26158); [Double Measurement Confound, arXiv 2609.09218](https://arxiv.org/pdf/2609.09218)
- **Time-sensitivity as a harness property:** AAPT shows that the harness's decode placement (pre-compiled vs reactive) moves success on time-critical GUI events from 0.50 to 0.79 with the model unchanged. — [arXiv](https://arxiv.org/abs/2607.28399)

### Inferences
- When dog.codes compares Cua Driver with alternatives, it should run several trials per task, report variance, and hold the model and prompt fixed. The literature shows single-run differences of 2–3 points are not meaningful.
- Harness features (action routing, observation filtering, validated batching) likely matter more than the driver's raw input and capture mechanics, which are 1–6% of latency and rarely the failure cause compared with grounding and planning.

### Gaps
- No direct academic comparison of drivers (Cua Driver vs OS-native AX/CGEvent vs vendor computer-use tools) was found.
- A search summary mentioned that an OSWorld reliability paper on repeated runs, and a paper showing Kimi-VL-3B success varying from 63% to 4% across app versions, exist among arXiv 2604.17849, 2511.20766 and related IDs. I could not confirm which paper reports which result, so neither is cited as fact.
