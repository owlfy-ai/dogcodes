# Computer-use model/agent layer and benchmarks (state as of 2026-12-15)

Scope note: every score below carries the date it was reported. "Self-reported" means a vendor or paper reported it, not the official board. Several aggregator pages (benchlm.ai, llm-stats, sophon, presenc.ai) were used where the official OSWorld board could not be fetched (os-world.github.io now 301-redirects to osworld-v1.xlang.ai, and its leaderboard loads by JavaScript, so its rows did not come through). Treat aggregator rows as secondary.

## 1. Latest leaderboards, top scores, human baselines

### Takeaway
OSWorld-Verified (v1) is near saturation. The top official entry is an agent framework at 90.19% (2026-07-25), and frontier general models self-report about 85-86%, all above the 72.36% human baseline. The field's attention moved in mid-2026 to OSWorld 2.0, a long-horizon benchmark where the best binary completion is still only about 32-49% (Sep 2026). AndroidWorld is saturated (>90%). WindowsAgentArena and macOSWorld have no single current leaderboard, and their best published numbers come from harness/interface papers rather than model cards. On ScreenSpot-Pro (grounding), the top published results are in the high 70s.

### Cited Findings
**OSWorld / OSWorld-Verified (369 tasks, Ubuntu VM)**
- Human baseline 72.36%. The original 2024 best model scored 12.24%. OSWorld-Verified launched 2025-07-28 with fixed community-reported tasks, AWS parallel evaluation (under 1 hour), and re-run results. Eight Google Drive tasks may fail at setup, so submissions may use either all 369 tasks or 361 tasks with those excluded, and both are accepted. Leaderboard categories are "general model", "specialized model" and "agentic framework" — [OSWorld site](http://osworld-v1.xlang.ai/)
- OSWorld-Verified top 5 at a 100-step limit, per a secondary compilation dated 2026-10-01: (1) Intelligence-Indeed Agent 90.19% (2026-07-25); (2) Claude Fable 5 85.96% (2026-08-01); (3) Pointer Agent with Opus 4.7 83.64% (2026-05-21); (4) Claude Opus 5 83.39% (2026-08-01); (5) Coasty CUA v1 82.81% (2026-07-01) — [Presenc.ai compilation](https://presenc.ai/research/osworld-computer-use-leaderboard-2026)
- Conflict: BenchLM (page dated December 2026) puts Qwen3.8 Max first at 86.1% (Alibaba self-reported), with Claude Fable 5 and Claude Mythos 5 both at 85% (Anthropic-reported). LLM Stats also lists Qwen3.8 Max at 0.861. Sophon lists Fable 5 at 85.0%. These are self-reported figures and do not match the official-board ordering — [BenchLM](https://benchlm.ai/benchmarks/osworld-verified); [LLM Stats](https://llm-stats.com/benchmarks/osworld-verified); [Sophon](https://sophon.at/evals/osworld-verified)
- Earlier 2026 frontier reference points: GPT-5.5 78.7% and Claude Opus 4.7 78.0% on OSWorld-Verified, as cited in the Mage-VL-Cowork report (2026-10-29) — [Mage-VL-Cowork](https://microsoft.github.io/Mage/cowork/)
- Holo3-122B-A10B reached 78.85% and Holo3-35B-A3B 77.8% on OSWorld-Verified (self-reported 2026-03-31, billed as "new state of the art" at launch) — [H Company](https://hcompany.ai/holo3). An aggregator later lists 82.6% for the 35B model after the Holo3.1 update and notes it has not been independently audited — [search summary citing awesomeagents.ai](https://awesomeagents.ai/models/holo3-35b-a3b/)
- Agent S3 + Behavior Best-of-N (Simular): 72.6% on OSWorld, slightly above the 72.36% human baseline (late 2025). Agent S3 alone scored 69.9% — [Agent S README](https://raw.githubusercontent.com/simular-ai/Agent-S/main/README.md); [Scaling Agents for Computer Use, arXiv 2510.02250](https://arxiv.org/html/2510.02250v2)

**OSWorld 2.0 (successor, long-horizon)**
- 108 long-horizon workflows. The primary metric is binary completion at 500 steps, with a partial score as secondary. Humans take a median of about 1.6 hours per task, and no human success rate is reported. At launch (v1 2026-06-28), the best result was Claude Opus 4.8 (max thinking, batched tool calls) at 20.6% binary and 54.8% partial, and GPT-5.5 "plateaus near 13%". Agents average 318 tool calls per task, against about 30 on OSWorld 1.0 — [arXiv 2606.29537](https://arxiv.org/abs/2606.29537)
- Release v2.1 (Sep 2026), ranked by partial score: Claude Opus 5.5 81.8% partial and 48.7% binary (Anthropic, 2026-09-22; the binary figure is from system-card coverage); Claude Fable 5 80.7% partial (Anthropic, 2026-09-22); Claude Opus 5 (max effort) 77.67% partial and 44.33% binary (official board, updated 2026-09-17). On the earlier v2026.08.08 release, Opus 5 scored 68.31% / 31.43% and GPT-5.6 Sol 62.72% / 27.34%. OpenAI's GPT-6 Astra reported 72.6% on an offline subset (2026-09-03, unranked) — [Presenc.ai compilation](https://presenc.ai/research/osworld-computer-use-leaderboard-2026)
- Other OSWorld 2.0 (v0808-era) rows: Muse Spark 1.3 66.90% partial and 32.00% binary; Gemini 3.8 Flash 59.00% partial; Kimi K3 58.30% partial — [HCU paper Table 1, arXiv 2610.41432](https://arxiv.org/html/2610.41432)

**WindowsAgentArena (Windows 11, about 154 tasks; human 74.5%)**
- Original human baseline 74.5% — [WAA paper](https://microsoft.github.io/WindowsAgentArena/static/files/windows_agent_arena.pdf)
- Agent S3 scores 50.2%, rising to 56.6% with best-of-3 rollout selection (late 2025) — [Agent S repo](https://github.com/simular-ai/Agent-S); VLAA-GUI reports 61.0% at 100 steps with Gemini 3 Flash ([ACL 2026 proceedings](https://aclanthology.org/2026.acl-long.278.pdf), via search summary). UI-TARS-2 scores 50.6% (2025-09) — [UI-TARS-2 report, arXiv 2509.02544](https://arxiv.org/pdf/2509.02544v2.pdf)
- Highest number found: on a 111-task WAA set, GPT-5.4 scored 80.86% with the HCU interface and 71.89% with the CUA Driver baseline (2026-10-30). That exceeds the human baseline, but on a different task subset — [HCU paper Table 7](https://arxiv.org/html/2610.41432)
- No dedicated successor to WAA was found.

**macOSWorld (202 multilingual tasks, 30 apps)**
- Original paper (2025-06, revised 2025-10): proprietary CUAs score above 30% success and open-source lightweight models below 5% — [macOSWorld, arXiv 2506.04135](https://arxiv.org/html/2506.04135v4)
- Tactile (2026-07): on macOSWorld-style tasks, Codex's Success@100 rises from 41.1% to 50.0%, and from 45.2% to 55.3% on accessibility-adapted tasks — [Tactile, arXiv 2607.14443](https://arxiv.org/abs/2607.14443)
- MacAgentBench UI subset (28 tasks): HCU completes 25 of 28 tasks and CUA Driver 24 of 28 (GPT-5.4, 2026-10) — [HCU paper Table 6](https://arxiv.org/html/2610.41432)

**AndroidWorld**
- Considered saturated, with top agent frameworks above 90%. MobileWorld was proposed as a harder successor — [MobileWorld, arXiv 2512.19432](https://arxiv.org/pdf/2512.19432)
- UI-TARS-2 scores 73.3% (2025-09) — [arXiv 2509.02544](https://arxiv.org/pdf/2509.02544v2.pdf). Holo3.1-35B-A3B scores 79.3%, up from 67% (2026-06-02) — [Holo3.1 blog](https://huggingface.co/blog/hcompany/holo31)

**ScreenSpot-Pro / ScreenSpot-v2 (grounding only, no task execution)**
- At the original 2025 release, the best model (OS-Atlas-7B) scored 18.9% — [ScreenSpot-Pro, arXiv 2504.07981](https://arxiv.org/html/2504.07981v1)
- Board snapshot (mid-2026): Holo2-235B-A22B (agentic, 3-step zoom) 78.5, Holo2-30B-A3B (agentic) 75.2, Holo2-8B (agentic) 71.4. Single-pass Holo2-235B scores 70.6 — [Papers with Code](https://paperswithcode.co/benchmark/screenspot-pro?eval=5370); [Vectoringai](https://vectoringai.com/posts/benchmark/ScreenSpot-Pro.html)
- UI-Venus-1.5: 30B-A3B 69.6%, 8B 68.4% (2026-02) — [UI-Venus-1.5 report, arXiv 2602.09082](https://arxiv.org/pdf/2602.09082). A secondary page cites 74.8% with ZoomIn — [perea.ai](https://www.perea.ai/research/gui-grounding-models-2026). UI-Venus-Ground-72B 61.9% — [HF card](https://huggingface.co/inclusionAI/UI-Venus-Ground-72B)
- GTA1: 7B 50.1%, 32B 63.6% (2025-07). The README's 95.2% figure is probably ScreenSpot-v2, not Pro — [GTA1](https://www.alphaxiv.org/abs/2507.05791); [GTA1 GitHub](https://github.com/Yan98/GTA1)
- Phi-Ground: about 55% on ScreenSpot-Pro — [Microsoft Research](https://www.microsoft.com/en-us/research/articles/phi-ground-improving-how-ai-agents-navigate-screen-interface/)
- Mage-VL-Cowork-4B: ScreenSpot-v2 87.2%, OSWorld-G 56.9% — [Mage-VL-Cowork](https://microsoft.github.io/Mage/cowork/)

**Other 2026 benchmarks**
- WeaveBench (arXiv 2606.09426): 114 long-horizon tasks across 8 work domains that mix GUI, CLI and code. Scores (GPT-5.4): OpenClaw 43.84%, CUA Driver 46.37%, HCU 53.25% — [WeaveBench](https://arxiv.org/pdf/2606.09426); [HCU Table 5](https://arxiv.org/html/2610.41432)
- OS-Marathon (arXiv 2601.20650): "vast-horizon" repetitive tasks, where the horizon scales with the number of data instances. Agents struggle on it — [OS-Marathon](https://arxiv.org/pdf/2601.20650)
- Desktop-Delta Bench (arXiv 2607.26041): tests whether models understand GUI state transitions. The full scope was not verified — [arXiv](https://arxiv.org/pdf/2607.26041)
- UI-CUBE (2025-11): enterprise CUA benchmark that measures operational reliability beyond accuracy — [arXiv 2511.17131](https://arxiv.org/html/2511.17131v1)
- H Corporate Benchmarks: H Company's own 486-task suite (e-commerce, business software, collaboration, multi-app). Vendor-internal — [H Company](https://hcompany.ai/holo3)

### Inferences
- For product decisions, OSWorld-Verified v1 no longer separates frontier systems: the top 5 sit between 82.8% and 90.2%, above the human baseline. OSWorld 2.0 (binary) and WeaveBench are now the discriminating desktop benchmarks.
- No independent leaderboard covers Windows or macOS with frontier-model coverage comparable to OSWorld. Windows and macOS evidence comes mainly from interface/harness papers (HCU, Tactile).

### Gaps
- The live official OSWorld-Verified rows could not be read directly (JS-loaded page). Rankings come from aggregators dated 2026-10-01 and 2026-12.
- No current official WindowsAgentArena or macOSWorld leaderboard was found. OSUniverse: no 2026 results found.
- No verified human baseline exists for OSWorld 2.0, WeaveBench or ScreenSpot-Pro beyond the original papers.
- Several aggregator pages carried dates after today, and those were discounted.

## 2. Which agents/models lead, and which are open-weight (licenses)

### Takeaway
Closed frontier general models now lead: Anthropic's Claude Fable 5 / Opus 5 / Opus 5.5, OpenAI's GPT-6 Astra / GPT-5.6 Sol, Alibaba's Qwen3.8 Max (self-reported), plus framework wrappers around them (Intelligence-Indeed, Pointer, Coasty). Among open-weight models, Holo3-35B-A3B (Apache-2.0, about 78-83% OSWorld-Verified, self-reported) leads by a wide margin. Next come small hybrid GUI+code models in the mid-60s: ScaleCUA-Qwen3.5-9B, Mage-VL-Cowork-4B (Apache-2.0) and EvoCUA-1.5. Earlier 2025 open models (OpenCUA-72B, UI-TARS-1.5-7B, GTA1) sit at 45-57%.

### Cited Findings
- Closed general models: Claude Fable 5 85.96% and Claude Opus 5 83.39% on OSWorld-Verified (2026-08-01). On OSWorld 2.0 v2.1, Claude Opus 5.5 leads at 81.8% partial (2026-09-22). GPT-6 Astra scores 72.6% on the offline subset, and GPT-6.1 Sol 70.5% (2026-09-29, via third-party trackers) — [Presenc.ai](https://presenc.ai/research/osworld-computer-use-leaderboard-2026). Qwen3.8 Max self-reports 86.1% on OSWorld-Verified — [BenchLM](https://benchlm.ai/benchmarks/osworld-verified)
- Frameworks on the official board: Intelligence-Indeed Agent 90.19%, Pointer Agent (with Opus 4.7) 83.64%, Coasty CUA v1 82.81% — [Presenc.ai](https://presenc.ai/research/osworld-computer-use-leaderboard-2026). Their licenses and open-source status are not stated.
- Holo3 (H Company, 2026-03-31): 122B-A10B is API-only, and 35B-A3B is open weights under Apache-2.0. They score 78.85% and 77.8% on OSWorld-Verified. Output pricing is about $3 per million tokens (122B) and about $1.8 (35B) — [H Company](https://hcompany.ai/holo3); [HF card](https://huggingface.co/Hcompany/Holo3-35B-A3B)
- Holo3.1 (2026-06-02): sizes 0.8B, 4B, 9B and 35B-A3B, with FP8, Q4 GGUF and NVFP4 quantizations for local Mac or Windows use. Step time falls from 6.8 s to 3.3 s with NVFP4 plus harness optimizations. The blog does not state a license — [HF blog](https://huggingface.co/blog/hcompany/holo31)
- Mage-VL-Cowork (Microsoft, 2026-10-29): 4B, Apache-2.0, a hybrid GUI-plus-terminal policy at 66.0% on OSWorld-Verified (50 steps, 361 tasks). The same report lists ScaleCUA-Qwen3.5-9B 68.7%, Muse Glimmer-30B 65.9%, Qwen3.6-27B 63.9%, EvoCUA-32B 56.7%, OpenCUA-72B 44.9% and Fara1.5-4B 13.9%. In its training ablation, GUI-only SFT scores 45.56%, hybrid SFT 55.84% and hybrid RL 66.0% — [Mage-VL-Cowork](https://microsoft.github.io/Mage/cowork/)
- EvoCUA (Meituan): EvoCUA-32B-20260105 scores 56.7% on OSWorld, with code under Apache-2.0. EvoCUA-1.5 reports 63.2% on OSWorld-Verified, but the paper header shows CC BY-NC-SA 4.0. The weight license is unclear, so check the HF card — [EvoCUA GitHub](https://github.com/meituan/EvoCUA); [EvoCUA-1.5, arXiv 2607.09773](https://arxiv.org/html/2607.09773)
- OpenCUA (XLANG): 72B scores 45.0% on OSWorld-Verified. Weights are reported as MIT (community table) — [OpenCUA](https://opencua.xlang.ai/); [HF OpenCUA-7B](https://huggingface.co/xlangai/OpenCUA-7B)
- UI-TARS (ByteDance): UI-TARS-1.5-7B weights and UI-TARS Desktop are Apache-2.0. The full UI-TARS-1.5 has research access only, and no open weights were found for UI-TARS-2. UI-TARS-2 scores 47.5% on OSWorld, 50.6% on WAA, 73.3% on AndroidWorld and 88.2% on Online-Mind2Web (2025-09) — [search summary](https://github.com/baney75/local-studio/issues/109); [arXiv 2509.02544](https://arxiv.org/pdf/2509.02544v2.pdf)
- UI-Venus (Ant/inclusionAI): Venus-1.5 30B-A3B and 8B are grounding/navigation models (ScreenSpot-Pro 69.6 and 68.4) — [arXiv 2602.09082](https://arxiv.org/pdf/2602.09082)
- Agent S3 (Simular): open framework (Apache-2.0 repo) at 72.6% on OSWorld with bBoN — [Agent S](https://github.com/simular-ai/Agent-S)
- Gemini 2.5 Computer Use (2025-10) is optimized for browsers and mobile, and Google said it was "not yet optimized for desktop OS-level control" — [Google blog](https://blog.google/technology/google-deepmind/gemini-computer-use-model/). In 2026, Gemini 3.8 Flash scores 54.67% on OSWorld 1.0 with CUA Driver and 67.57% with HCU — [HCU Table 3](https://arxiv.org/html/2610.41432)

### Inferences
- The open-weight frontier (Holo3/3.1 at about 78-83%, self-reported) trails the closed frontier (about 85-86%) by only a few points on OSWorld-Verified. That makes a local or self-hosted model layer viable for privacy-sensitive or offline deployments. Holo3.1's GGUF and Apple Silicon targeting fits a local macOS driver.
- Small hybrid models (4-9B, mid-60s) show that action-space design (GUI plus code) is worth more than parameter count.

### Gaps
- No 2026 OSWorld scores were found for Fara-7B (only Fara1.5-4B at 13.9%), AutoGLM/GLM GUI agents, Qwen-VL GUI variants, or Agent S successors after S3.
- The Holo3.1 license, the EvoCUA-1.5 weight license, and the licenses of the framework entries (Intelligence-Indeed, Pointer, Coasty) are unconfirmed.
- OpenAI vendor pages could not be fetched, so OpenAI numbers are second-hand.

## 3. Accessibility tree vs screenshot vs hybrid, and grounders as add-ons

### Takeaway
2026 evidence favors hybrid observation and action: accessibility (AX) semantics, programmatic/CLI channels and visual GUI together. The gains are measured both in success and in efficiency (steps, tokens, time, cost). The AX channel carries more weight than the pure-GUI channel. Specialist grounders such as Holo2, UI-Venus and GTA1 are strong on ScreenSpot-Pro. Plain Agent S-style planner-plus-grounder pairings (72.6%) are now outscored by frontier end-to-end models (83-86%) and by interface improvements on the same model.

### Cited Findings
- HCU ablation (GPT-5.4, OSWorld 1.0): full HCU 65.59%; without the GUI channel 66.08% (no loss); without the AX channel 62.79%; without the channel-selection skill 64.00%; CUA Driver baseline 62.30%, with 40.74 steps against 28.60 and $5.65 against $2.52 — [HCU paper Table 2](https://arxiv.org/html/2610.41432)
- Tactile: adding an accessibility-first layer (AX plus OCR plus visual fallback) raises Codex's macOSWorld-style Success@100 from 41.1% to 50.0%. Gains are larger on AX-adapted tasks than on "Limited AX" tasks that need OCR or visual fallback — [arXiv 2607.14443](https://arxiv.org/abs/2607.14443)
- Mage-VL-Cowork training: GUI-only SFT 45.56%, hybrid GUI+terminal SFT 55.84% and RL 66.0% on OSWorld-Verified — [Mage-VL-Cowork](https://microsoft.github.io/Mage/cowork/)
- The OSWorld site offers screenshot, a11y tree, screenshot+a11y and Set-of-Mark observation settings, and notes that higher screenshot resolution generally improves performance — [OSWorld](http://osworld-v1.xlang.ai/)
- ScreenSeekeR (agentic search over OS-Atlas-7B, no retraining) raised ScreenSpot-Pro accuracy from 18.9% to 48.1%. Multi-step search and zoom around a grounder is a large lever — [ScreenSpot-Pro paper](https://arxiv.org/html/2504.07981v1). Holo2's agentic 3-step mode scores 78.5 against 70.6 single-pass — [Vectoringai](https://vectoringai.com/posts/benchmark/ScreenSpot-Pro.html)
- An audit of failure trajectories found that verification/feedback and planning failures outnumber execution/grounding errors — [arXiv 2607.28367](https://arxiv.org/abs/2607.28367). OSWorld 2.0 likewise says its failures are "not mainly due to basic GUI control or coding": the agents lose track of constraints, skip verification and guess instead of asking — [arXiv 2606.29537](https://arxiv.org/abs/2606.29537)

### Inferences
- For a driver like Cua Driver, the largest model-agnostic gains come from interface design: AX-first compact observations, batched actions, AX diffs, and safeguards against stale state when switching channels. A separate grounder model adds less. A grounder add-on helps most on screens with limited AX: canvas, games, custom-drawn UIs, remote desktops.
- Since frontier failures are now mostly planning and verification failures, a separate "planner" component helps less than a verification/feedback step (checking post-action state) and clarification prompts.

### Gaps
- No 2026 head-to-head was found pairing a frontier LLM with a specialist grounder (e.g., Opus 5 + Holo or UI-Venus) against the same LLM's native grounding on OSWorld-Verified or 2.0.
- HCU reports no OSWorld 2.0 breakdown by channel (GUI-only vs AX-only).

## 4. Known criticisms of benchmarks

### Takeaway
Scores depend heavily on benchmark version, step budget, effort/thinking setting, partial versus binary metric, subset (full vs offline, 369 vs 361 tasks), and verifier quality. Vendors usually quote the most favorable configuration. Cost and latency are rarely part of the official ranking.

### Cited Findings
- Verifier errors: about 15.3% of FAIL verdicts in 150 audited trajectories from 5 benchmarks were wrong. 10.7% were evaluator false negatives that rejected valid solutions, and 4.7% were broken tasks. Brittle scripted oracles are the cause. The false-positive rate was not audited — [arXiv 2607.28367](https://arxiv.org/abs/2607.28367)
- OSWorld-Verified itself exists because of community-reported broken tasks (2025-07-28). The Google Drive tasks may be excluded (361 vs 369) — [OSWorld](http://osworld-v1.xlang.ai/)
- OSWorld 2.0 release drift: Opus 5 (max) rose from 31.43% to 44.33% binary between v2026.08.08 and v2.1 with no model change. At low effort it scores only 18.81% binary. Vendors usually quote partial scores, which run far higher than binary. Offline-subset numbers run a few points higher. Anthropic's own Opus 5 partial (74.0%) is 3.7 points below the official board's figure for the same model — [Presenc.ai](https://presenc.ai/research/osworld-computer-use-leaderboard-2026)
- Step budgets differ (15, 50 or 100 steps), and many numbers are vendor-reported, so cross-model comparisons are rough — [Simular comparison](https://platform.simular.ai/compare/open-source-computer-use-agents) (via search summary)
- Best-of-N and rollout selection inflate success, e.g., Agent S3 rises from 69.9% to 72.6% with bBoN, and on WAA from 50.2% to 56.6% — [Agent S](https://github.com/simular-ai/Agent-S)
- Saturation: AndroidWorld is above 90% and no longer separates frontier agents — [MobileWorld](https://arxiv.org/pdf/2512.19432)
- Cost and steps: OSWorld 2.0 tasks average 318 tool calls. GPT-5.5 is described as "far more token-efficient" than Claude while scoring lower — [arXiv 2606.29537](https://arxiv.org/abs/2606.29537). Cost per task ranges from $10 (GPT-6 Astra) to $28 (Opus 5) on OSWorld 2.0, per HCU Table 1, which is not a leaderboard column — [HCU](https://arxiv.org/html/2610.41432)

### Inferences
- When the team sees a vendor number, they should check four things: benchmark release, binary vs partial, step budget/effort, and full vs subset. Otherwise differences of 10 points or more can be artifacts of configuration.

### Gaps
- No public contamination study specific to OSWorld or ScreenSpot-Pro was found in this pass.

## 5. Do benchmarks evaluate the harness/driver?

### Takeaway
Official leaderboards do not control for the harness. OSWorld lumps frameworks and models into categories and does not record the driver. The strongest 2026 evidence on harness effects is the HCU paper (Microsoft, 2026-10-30), which uses Cua's CUA Driver as its main baseline. Holding the model fixed, interface changes alone moved OSWorld scores by +2.9 to +12.9 points and cut cost by up to 55%. The harness/driver is therefore a first-order variable, comparable to a model generation.

### Cited Findings
- HCU vs CUA Driver on OSWorld 1.0, same model: GPT-5.4 62.30→65.59 (+3.29pp; −30% steps, −55% cost); Claude Opus 5.5 68.68→71.62 (+2.94pp); Gemini 3.8 Flash 54.67→67.57 (+12.90pp); Grok 4.7 67.90→74.71 (+6.81pp) — [HCU Table 3](https://arxiv.org/html/2610.41432)
- The released HCU (GPT-5.4, 360 tasks) scores 70.13% against 62.47% for CUA Driver, with 24.92 vs 40.58 steps, 296 vs 499 s, and $0.402 vs $0.983 per task — [HCU Table 4](https://arxiv.org/html/2610.41432)
- On OSWorld 2.0 with GPT-6 Astra (Codex harness), CUA Driver scores 68.82% partial and 31.5% binary, against 72.37% and 32.4% for HCU. Mean time is 48.4 vs 38.3 min, and cost is the same ($10.05 vs $10.03) — [HCU Table 9](https://arxiv.org/html/2610.41432)
- On WindowsAgentArena (111 tasks, GPT-5.4), CUA Driver scores 71.89% and HCU 80.86%. On WeaveBench, CUA Driver scores 46.37%, HCU 53.25% and OpenClaw 43.84% — [HCU Tables 5, 7](https://arxiv.org/html/2610.41432)
- The paper calls CUA Driver an open-source computer-use interface from Cua that supports all three channels but favors background AX-based interaction. Each model ran inside its own vendor harness (Codex, Claude Code, Gemini CLI, Grok Build), with auxiliary harness features turned off for the comparisons. HCU adds no planner or loop and can attach to any harness — [HCU](https://arxiv.org/html/2610.41432)
- Tactile tested a 96-task cross-agent subset (Codex, Claude Code, OpenCode, Goose), so the same interface layer was evaluated across different harnesses — [arXiv 2607.14443](https://arxiv.org/abs/2607.14443)
- The Holo3.1 blog reports a gain of more than 25% on H's "Holotab" harness, and roughly 2× end-to-end speedup from harness optimization plus quantization. Harness work is part of vendor scores — [HF blog](https://huggingface.co/blog/hcompany/holo31)
- The OSWorld leaderboard separates "agentic framework" from "general model" but does not record the driver/interface used — [OSWorld](http://osworld-v1.xlang.ai/)

### Inferences
- For Cua Driver specifically: third-party 2026 results already exist on OSWorld 1.0, OSWorld 2.0, WAA, WeaveBench and MacAgentBench, and Cua Driver is the baseline that HCU beats. The gap (about 3-13pp, plus large step and cost overheads) suggests that driver-level improvements matter as much as adding model-layer components: compact AX observations, AX diffs, action batching, programmatic and CLI channels, and channel-selection guidance.
- On model-layer add-ons: frontier general models paired with a strong hybrid driver already reach about 70-80% on OSWorld 1.0. A specialist grounder is most useful as a fallback for AX-poor surfaces. An open-weight model such as Holo3.1 or Mage-VL-Cowork is most useful for local, private or low-cost operation, not for peak accuracy.

### Gaps
- No official benchmark controls for or reports the driver. The HCU paper is by the authors of a competing interface, so its CUA Driver baseline numbers are not independently replicated.
- No data was found on how a specific Cua Driver version or configuration affected these results.
