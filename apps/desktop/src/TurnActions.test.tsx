// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { CoreClient, TimelineItem, TurnReviewRequest, TurnReviewRun } from "@dogcodes/protocol";
import { AgentQuotaContext } from "./AgentQuotaRing";
import { ConversationPages } from "./ConversationPages";
import { TurnActions } from "./TurnActions";
import { frozenDiff, editPatch } from "./conversationDiff";
import type { QuotaSnapshotView } from "@dogcodes/protocol";

let root: Root, container: HTMLDivElement;
const date = "2026-09-19T10:00:00Z";
const item = (kind: string, text: string): TimelineItem => ({attachments: [],  itemId: kind, taskId: "tsk_source", turnId: "trn_old", kind, text, sequence: 2, occurredAt: date, providerId: "codex" });
const metadata = { artifactId: "art_old", payloadSha256: "a".repeat(64), byteLength: 10, createdAt: date };
const items = [item("assistant_message", "本轮最后的回复"), item("turn_files", JSON.stringify(metadata))];
const completed = (request: TurnReviewRun["request"]): TurnReviewRun => ({ workspaceReview: true, request, status: "completed", createdAt: date, finishedAt: date, nativeSessionId: "separate-session", sourceSequence: 42, sourceArtifact: null, inputSha256: "hash", coverage: "仅检查本轮历史材料", result: "发现一个边界问题", error: null });
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  localStorage.clear();
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.unstubAllGlobals(); });
const textButton = (text: string) => [...container.querySelectorAll<HTMLButtonElement>("button")].find(node => node.textContent === text)!;
const button = (label: string) => container.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!;
async function click(target: HTMLElement) { await act(async () => target.click()); }
async function configure(label: string) {
  await click(button("AI 审查"));
  await click(textButton(label));
}
async function startReview(label: string) {
  await configure(label);
  await click(textButton("开始审查"));
}
async function mount(client: CoreClient, values = items, hasChanges = true) {
  await act(async () => root.render(<TurnActions client={client} hasChanges={hasChanges} items={values} turnId="trn_old" startedAt={date} completedAt={date}/>));
}
function fixture() {
  let runs: TurnReviewRun[] = [];
  const client = {
    bootstrap: vi.fn(async () => ({installations: [
      {providerId:"codex",installationId:"a",status:"ready",version:"1.0",executable:"/bin/codex"},
      {providerId:"claude-code",installationId:"b",status:"ready",version:"1.0",executable:"/bin/claude"},
    ]})),
    reviewExecutors: vi.fn(async () => [{ providerId: "codex", installationId: "a" }, { providerId: "claude-code", installationId: "b" }]),
    turnReviews: vi.fn(async () => runs),
    startTurnReview: vi.fn(async (request: TurnReviewRequest) => { const run = completed(request); runs = [...runs, run]; return run; }),
    cancelTurnReview: vi.fn(async (_task: string, id: string) => { runs = runs.map(run => run.request.runId === id ? { ...run, status: "cancelled" } : run); }),
    readArtifact: vi.fn(async () => { throw new Error("missing historical snapshot"); }),
    readWorkspaceFile: vi.fn(),
  };
  return { client, core: client as unknown as CoreClient, setRuns: (value: TurnReviewRun[]) => { runs = value; } };
}
it("uses the chosen reviewer and retries the original run without changing the main Agent", async () => {
  const f = fixture(); await mount(f.core);
  expect(button("选择审查 Agent")).toBeNull();
  await configure("审查代码");
  expect(f.client.startTurnReview).not.toHaveBeenCalled();
  await click(button("选择审查 Agent"));
  const claude = container.querySelector<HTMLButtonElement>('.composer-model-rail button[aria-label="Claude Code"]')!;
  await click(claude); await click(textButton("开始审查"));
  const request = f.client.startTurnReview.mock.calls[0][0];
  expect(request).toMatchObject({ taskId: "tsk_source", turnId: "trn_old", kind: "code", executor: { providerId: "claude-code" }, retryOf: null });
  expect(localStorage.getItem("dogcodes.review.executor")).toBe("claude-code:b");
  expect(container.textContent).not.toContain("发现一个边界问题");
  const execution = container.querySelector<HTMLDetailsElement>(".review-execution")!;
  expect(execution.open).toBe(false);
  await act(async () => { execution.open = true; execution.dispatchEvent(new Event("toggle", { bubbles: true })); });
  expect(execution.textContent).toContain("发现一个边界问题");
  await click(container.querySelector<HTMLButtonElement>(".turn-review-result footer button")!);
  await click(textButton("开始审查"));
  const retry = f.client.startTurnReview.mock.calls[1][0];
  expect(retry.retryOf).toBe(request.runId); expect(retry.runId).not.toBe(request.runId);
});
it("cancels only the selected review and recovers persisted results", async () => {
  const f = fixture();
  f.setRuns([{ ...completed({ taskId: "tsk_source", turnId: "trn_old", runId: "run_saved", kind: "tests", executor: { providerId: "codex", installationId: "a" }, retryOf: null }), status: "running", result: "" }]);
  await mount(f.core); expect(container.textContent).toContain("检查中");
  await click(container.querySelector<HTMLButtonElement>(".turn-review-result footer button")!);
  expect(f.client.cancelTurnReview).toHaveBeenCalledWith("tsk_source", "run_saved");
  expect(container.textContent).toContain("已取消");
});
it("reuses the request id after an uncertain response", async () => {
  const f = fixture(); f.client.startTurnReview.mockRejectedValueOnce(new Error("connection lost"));
  await mount(f.core);
  await startReview("审查代码");
  // The kept request is retried once on its own, with the same ID.
  expect(f.client.startTurnReview).toHaveBeenCalledTimes(2);
  expect(f.client.startTurnReview.mock.calls[0][0]).toEqual(f.client.startTurnReview.mock.calls[1][0]);
  expect(button("从此轮分叉")).toBeNull();
  expect(button("复制本轮回复")).not.toBeNull();
});
it("hides review and empty failures on a turn without changes but keeps copy and Fork", async () => {
  const f = fixture();
  f.setRuns([{ ...completed({ taskId: "tsk_source", turnId: "trn_old", runId: "run_empty", kind: "code",
    executor: { providerId: "codex", installationId: "a" }, retryOf: null }), status: "failed", result: "", error: "incomplete" }]);
  await mount(f.core, items, false);
  expect(button("AI 审查")).toBeNull();
  expect(container.querySelector(".turn-review-result")).toBeNull();
  expect(button("复制本轮回复")).not.toBeNull();
  expect(button("从此处 Fork 对话")).not.toBeNull();
  await mount(f.core, [items[0]], false);
  expect(button("AI 审查")).toBeNull();
});

it("offers the three review kinds for a changed turn", async () => {
  const f = fixture();
  await mount(f.core);
  await click(button("AI 审查"));
  expect([...container.querySelectorAll('[role="menuitem"]:enabled')].map(node => node.textContent)).toEqual(["审查代码", "安全检查", "性能分析"]);
});
it("keeps distinct root paths when combining saved patches and marks binary snapshots unavailable", () => {
  const diff = frozenDiff({ roots: ["/root/one", "/root/two"].map(workspacePath => ({ workspacePath, changes: { patch: editPatch("a.ts", "before\n", "after\n") } })), files: [{ path: "/root/one/a.ts" }, { path: "/root/two/a.ts" }, { path: "binary", before: { hex: "00" }, after: { hex: "01" } }] });
  expect(diff.kind).toBe("structured");
  if (diff.kind === "structured") {
    expect(diff.diff.files.map(f => f.newPath)).toEqual(["/root/one/a.ts", "/root/two/a.ts", "binary"]);
    expect(diff.diff.files[2].unavailableReason).toBeTruthy();
  }
});

it("shows the backend-selected Agent and dispatches Kimi", async () => {
  const f = fixture();
  const entries = [
    {providerId:"codex",installationId:"new",status:"ready",version:"2.0",executable:"/bin/new"},
    {providerId:"kimi",installationId:"kimi",status:"ready",version:"1.0",executable:"/bin/kimi"},
  ];
  f.client.bootstrap.mockResolvedValue({installations: entries});
  f.client.reviewExecutors.mockResolvedValue(entries.map(i => ({providerId:i.providerId, installationId:i.installationId})));
  localStorage.setItem("dogcodes.review.executor", "codex:old");
  await mount(f.core); await startReview("审查代码");
  expect(f.client.startTurnReview.mock.calls[0][0].executor.installationId).toBe("new");
  await configure("安全检查");
  await click(button("选择审查 Agent"));
  const choices = [...container.querySelectorAll<HTMLButtonElement>(".composer-model-body .composer-model-rail button[aria-pressed]")];
  expect(choices.map(b => b.getAttribute("aria-label"))).toEqual(["Codex", "Kimi"]);
  await click(choices[1]); await click(textButton("开始审查"));
  expect(f.client.startTurnReview.mock.calls[1][0].executor.providerId).toBe("kimi");
});

it("shares live quota readings with cached conversations and closes without a Close menu item", async () => {
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const f = fixture();
  const views = (usedPercent: number): QuotaSnapshotView[] => [{ providerId:"codex",installationId:"a",diagnostic:null,quota:{windows:[{id:"five-hour",windowMinutes:300,usedPercent,resetsAtUnix:null,scope:null}],context:null,collectedAtUnixMs:Date.now(),staleAfterUnixMs:Date.now()+60_000,planType:null,source:"native",confidence:"provider_reported",parserVersion:"test"} }];
  const revision = {};
  const render = async (used: number) => act(async () => root.render(<AgentQuotaContext.Provider value={views(used)}><ConversationPages taskId="tsk_source" revision={revision}><TurnActions client={f.core} hasChanges items={items} turnId="trn_old" startedAt={date} completedAt={date}/></ConversationPages></AgentQuotaContext.Provider>));
  await render(25); await configure("审查代码"); await click(button("选择审查 Agent"));
  expect(container.querySelector('.composer-model-menu .model-quota-value')?.textContent).toBe("75%");
  expect(container.querySelector('.composer-model-menu .model-quota-summary')?.textContent).toContain("5 小时");
  expect(container.querySelector('.composer-model-menu')?.textContent).not.toContain("关闭");
  await render(40);
  expect(container.querySelector('.composer-model-menu .model-quota-value')?.textContent).toBe("60%");
  const rings = container.querySelectorAll('.composer-model-menu .agent-picker-option');
  expect(rings[1].getAttribute('aria-description')).toContain("额度暂无读数");
  await act(async () => document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true})));
  expect(container.querySelector('.composer-model-menu')).toBeNull();
  expect(document.activeElement).toBe(button("选择审查 Agent"));
  await click(button("选择审查 Agent"));
  await act(async () => document.body.dispatchEvent(new Event('pointerdown',{bubbles:true})));
  expect(container.querySelector('.composer-model-menu')).toBeNull();
});

it("offers only the three supported checks and keeps retired results readable without retry", async () => {
  const f = fixture();
  f.setRuns((["tests", "requirements", "impact"] as const).map(kind => completed({ taskId: "tsk_source", turnId: "trn_old", runId: `run_${kind}`, kind, executor: { providerId: "codex", installationId: "a" }, retryOf: null })));
  await mount(f.core);
  for (const label of ["检查测试", "对照要求", "评估影响"]) expect(button(label)).toBeNull();
  expect(container.querySelector('[aria-label="更多检查"]')).toBeNull();
  expect(container.querySelectorAll(".turn-review-result")).toHaveLength(3);
  expect(container.querySelector(".turn-review-result footer button")).toBeNull();
  for (const label of ["审查代码", "安全检查", "性能分析"]) await startReview(label);
  expect(f.client.startTurnReview.mock.calls.map(([request]) => request.kind)).toEqual(["code", "security", "performance"]);
});

it("restores a pending turn review after remount without generating another run id", async () => {
  const f = fixture(); f.client.startTurnReview.mockRejectedValueOnce(new Error("offline")).mockRejectedValueOnce(new Error("offline"));
  await mount(f.core); await startReview("审查代码");
  const original = f.client.startTurnReview.mock.calls[0][0];
  expect(f.client.startTurnReview).toHaveBeenCalledTimes(2);
  expect(button("AI 审查").disabled).toBe(true);
  await act(async () => root.render(null)); await mount(f.core);
  expect(f.client.startTurnReview).toHaveBeenCalledTimes(3);
  expect(f.client.startTurnReview.mock.calls[2][0]).toEqual(original);
});

it("clears the stale status banner once polling recovers", async () => {
  vi.useFakeTimers();
  const f = fixture(); f.client.turnReviews.mockRejectedValueOnce(new Error("backend offline"));
  await mount(f.core);
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
  expect(container.textContent).toContain("无法读取审查状态");
  f.client.turnReviews.mockResolvedValue([]);
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(container.textContent).not.toContain("无法读取审查状态");
  vi.useRealTimers();
});

it("keeps the review menu before Fork, handles keyboard navigation and dismisses a draft without starting", async () => {
  const f = fixture();
  await mount(f.core);
  const trigger = button("AI 审查");
  expect(trigger.parentElement?.nextElementSibling?.classList.contains("turn-fork")).toBe(true);
  await click(trigger);
  const key = async (value: string) => act(async () => {
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: value, bubbles: true }));
  });
  expect(document.activeElement).toBe(textButton("审查代码"));
  await key("ArrowUp");
  expect(document.activeElement).toBe(textButton("性能分析"));
  await key("Escape");
  expect(document.activeElement).toBe(trigger);
  await configure("安全检查");
  expect(button("选择审查 Agent").textContent).toContain("Codex · 默认");
  await key("Escape");
  expect(document.activeElement).toBe(trigger);
  expect(container.querySelector(".turn-review-draft")).toBeNull();
  expect(f.client.startTurnReview).not.toHaveBeenCalled();
});

it("can refresh an empty reviewer list without leaving the draft", async () => {
  const f = fixture();
  f.client.bootstrap.mockResolvedValueOnce({ installations: [] });
  await mount(f.core);
  await configure("性能分析");
  expect(textButton("开始审查").disabled).toBe(true);
  await click(button("重试"));
  expect(textButton("开始审查").disabled).toBe(false);
});

it("prevents duplicate running checks and treats cancellation as a normal state", async () => {
  const f = fixture();
  const run = completed({ taskId: "tsk_source", turnId: "trn_old", runId: "run_active", kind: "code",
    executor: { providerId: "codex", installationId: "a" }, retryOf: null });
  f.setRuns([{ ...run, status: "running", result: "", error: null }]);
  await mount(f.core);
  await click(button("AI 审查"));
  expect(container.querySelector<HTMLButtonElement>('[role="menuitem"]')?.disabled).toBe(true);
  await click(button("AI 审查"));
  f.client.cancelTurnReview.mockImplementationOnce(async () => {
    f.setRuns([{ ...run, status: "cancelled", error: "审查已取消", result: "" }]);
  });
  expect(button("取消审查").getAttribute("data-tooltip")).toBe("取消审查");
  expect(button("取消审查").querySelector("svg")).not.toBeNull();
  await click(button("取消审查"));
  expect(container.textContent).toContain("已取消");
  expect(container.querySelector(".review-failure")).toBeNull();
  expect(button("重新检查").getAttribute("data-tooltip")).toBe("重新检查");
  expect(button("重新检查").querySelector("svg")).not.toBeNull();
  await click(button("重新检查"));
  expect(button("选择审查 Agent")).not.toBeNull();
  expect(f.client.startTurnReview).not.toHaveBeenCalled();
});
