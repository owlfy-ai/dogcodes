// @vitest-environment jsdom
import { approvalRecoveryMocks } from "./testFixtures/approvalRecovery";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import type { CoreClient, EventEnvelope, EventStreamMessage, TimelineSnapshot } from "@dogcodes/protocol";
import { App } from "./App";
import { DemoCoreClient } from "./demoClient";
import { StreamingTimeline } from "./streamingTimeline";
import { approvalFixture } from "./testFixtures/approval";

const historyRender = vi.hoisted(() => vi.fn());
vi.mock("./ConversationHistory", async importOriginal => {
  const actual = await importOriginal<typeof import("./ConversationHistory")>();
  return { ...actual, ConversationHistory: (props: Parameters<typeof actual.ConversationHistory>[0]) => {
    historyRender(props);
    return <actual.ConversationHistory {...props} />;
  } };
});

let root: Root, host: HTMLDivElement;
let client: DemoCoreClient & Pick<CoreClient, "timelineSnapshot">;
let notify: (event: EventStreamMessage) => void;
let snapshot: Awaited<ReturnType<CoreClient["bootstrap"]>>;
let history: TimelineSnapshot;
const event = (offset: number, type = "message.delta", text = "字"): EventEnvelope => ({
  schemaVersion: 1, sequence: snapshot.lastSequence + offset, eventId: `evt_${offset}`,
  stream: { streamType: "task", streamId: snapshot.tasks[0].taskId }, streamVersion: 10 + offset,
  eventType: type, occurredAt: "2026-09-28T00:00:00Z", recordedAt: "2026-09-28T00:00:00Z", correlationId: "cor_test",
  causationId: null, source: { kind: "driver", providerId: "codex" }, vendorExtensions: null,
  payload: { taskId: snapshot.tasks[0].taskId, turnId: "trn_stream", itemId: "answer", text },
});
const deliver = async (events: EventEnvelope[], ms = 20) => act(async () => {
  events.forEach(data => notify({ type: "event", data }));
  await vi.advanceTimersByTimeAsync(ms);
});
beforeEach(async () => {
  localStorage.clear();
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.spyOn(performance, "now").mockImplementation(() => Date.now());
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(performance.now()), 16));
  vi.stubGlobal("cancelAnimationFrame", clearTimeout);
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  HTMLElement.prototype.scrollIntoView = vi.fn();
  client = new DemoCoreClient(); localStorage.clear(); Object.assign(client, approvalRecoveryMocks()); snapshot = await client.bootstrap();
  snapshot.tasks[0].activePrimaryRun = { turnId: "trn_stream", runId: "run_stream", executor: snapshot.tasks[0].preferredExecutor, state: "running", startedAt: new Date().toISOString() };
  history = { items: await client.timeline(snapshot.tasks[0].taskId), lastSequence: snapshot.lastSequence };
  vi.spyOn(client, "bootstrap").mockImplementation(async () => structuredClone(snapshot));
  vi.spyOn(client, "pendingApprovals").mockResolvedValue([]);
  vi.spyOn(client, "cancelTurn").mockResolvedValue();
  vi.spyOn(client, "syncEvents").mockResolvedValue([]);
  vi.spyOn(client, "subscribe").mockImplementation(async (_, listener) => { notify = listener; return () => {}; });
  client.timelineSnapshot = vi.fn(async () => structuredClone(history));
  host = document.createElement("div"); document.body.append(host); root = createRoot(host);
  await act(async () => root.render(<App client={client} />));
});
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
it("renders hundreds of native text deltas without fetching global state, history or approvals", async () => {
  const flush = vi.spyOn(StreamingTimeline.prototype, "flush");
  const sidebarRenders = historyRender.mock.calls.length;
  const reads = [vi.mocked(client.bootstrap).mock.calls.length, vi.mocked(client.timelineSnapshot!).mock.calls.length, vi.mocked(client.pendingApprovals).mock.calls.length];
  await deliver(Array.from({ length: 300 }, (_, i) => event(i + 1)));
  expect(host.querySelector(".assistant-message")?.textContent).toContain("字".repeat(300));
  expect(flush).toHaveBeenCalledTimes(1);
  expect(historyRender).toHaveBeenCalledTimes(sidebarRenders);
  expect([vi.mocked(client.bootstrap).mock.calls.length, vi.mocked(client.timelineSnapshot!).mock.calls.length, vi.mocked(client.pendingApprovals).mock.calls.length]).toEqual(reads);
  await deliver([event(300)]);
  expect(host.querySelector(".assistant-message")?.textContent?.match(/字/g)).toHaveLength(300);
  await act(async () => { host.querySelector<HTMLButtonElement>('[aria-label="停止"]')!.click(); });
  expect(client.cancelTurn).toHaveBeenCalledWith(expect.objectContaining({ streamVersion: 310 }), expect.stringMatching(/^cmd_/));
});
it("updates only the live thought preview while composing a draft", async () => {
  const preview = vi.fn(async () => "第一段");
  Object.assign(client, { liveThoughtPreview: preview });
  const reads = vi.mocked(client.timelineSnapshot!).mock.calls.length;
  const thought = (sequence: number, status = "running") => {
    const update = event(sequence, "activity.updated");
    update.payload = { taskId: snapshot.tasks[0].taskId, turnId: "trn_stream", itemId: "thought-1",
      data: { type: "thought", status, sourceEventId: String(sequence), startedAt: new Date(sequence).toISOString(),
        ...(status === "completed" ? { text: "完整思考" } : {}) } };
    return update;
  };
  await deliver([thought(1)]);
  expect(preview).not.toHaveBeenCalled();
  await act(async () => host.querySelector<HTMLButtonElement>(".preferences-trigger")!.click());
  const options = document.querySelectorAll<HTMLButtonElement>('.preferences-transcript [role="menuitemradio"]');
  expect(options).toHaveLength(2);
  expect(options[0].getAttribute("aria-checked")).toBe("true");
  await act(async () => options[1].click());
  expect(options[1].getAttribute("aria-checked")).toBe("true");
  expect(document.querySelector(".preferences-popover")).not.toBeNull();
  expect(document.querySelector(".preferences-submenu")).toBeNull();
  expect(localStorage.getItem("dogcodes.ui.transcript")).toBe("detailed");
  expect(host.querySelector(".thought-marquee")?.textContent).toBe("第一段");
  const input = host.querySelector<HTMLTextAreaElement>(".composer textarea")!;
  input.focus();
  await act(async () => {
    input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, "正在输入");
    input.dispatchEvent(new InputEvent("input", { bubbles: true, isComposing: true }));
  });
  preview.mockResolvedValue("最新一段");
  for (let i = 0; i < 10; i++) {
    await deliver(Array.from({ length: 30 }, (_, j) => thought(2 + i * 30 + j)), 25);
  }
  expect(client.timelineSnapshot).toHaveBeenCalledTimes(reads);
  expect(preview).toHaveBeenCalledTimes(2);
  expect(host.querySelector(".thought-marquee")?.textContent).toBe("最新一段");
  expect(document.activeElement).toBe(input);
  expect(input.value).toBe("正在输入");
  await deliver([thought(302, "completed")]);
  await act(async () => { await vi.advanceTimersByTimeAsync(500); });
  expect(preview).toHaveBeenCalledTimes(2);
  expect(host.querySelector(".thought-marquee")).toBeNull();
  expect(host.textContent).toContain("完整思考");
});

it("uses the latest received version when cancelling before the UI batch flushes", async () => {
  await deliver([event(1)], 0);
  expect(host.querySelector(".assistant-message")?.textContent ?? "").not.toContain("字");
  await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="停止"]')!.click());
  expect(client.cancelTurn).toHaveBeenCalledWith(expect.objectContaining({ streamVersion: 11 }), expect.stringMatching(/^cmd_/));
});

it("keeps an uncertain stop quiet and lets stop be pressed again with the same request", async () => {
  vi.mocked(client.cancelTurn).mockRejectedValueOnce(new Error("connection lost"));
  await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="停止"]')!.click());
  expect(host.textContent).toContain("可以再按一次停止");
  expect(host.textContent).not.toMatch(/核实|原请求|跟踪|回执/);
  const stop = host.querySelector<HTMLButtonElement>('[aria-label="停止"]')!;
  expect(stop.disabled).toBe(false);
  await act(async () => stop.click());
  expect(client.cancelTurn).toHaveBeenCalledTimes(2);
  expect(vi.mocked(client.cancelTurn).mock.calls[1][1]).toBe(vi.mocked(client.cancelTurn).mock.calls[0][1]);
  expect(host.querySelector('.composer [aria-label="发送"]')).toBeNull();
});
it("uses the latest received version for an approval without refreshing task snapshots", async () => {
  vi.mocked(client.pendingApprovals).mockResolvedValue([{ ...approvalFixture, turnId: "trn_stream" }]);
  const respond = vi.spyOn(client, "respondApproval").mockResolvedValue();
  await deliver([event(1, "approval.requested")], 45);
  await deliver([event(2)], 0);
  await act(async () => host.querySelector<HTMLButtonElement>(".approval-primary")!.click());
  expect(respond).toHaveBeenCalledWith(expect.objectContaining({ streamVersion: 12 }), approvalFixture.approvalId, "native-once", { turnId: "trn_stream", requestedAtSequence: approvalFixture.requestedAtSequence }, undefined, expect.stringMatching(/^cmd_/));
});

it("updates a cached background conversation without rendering the selected conversation or sidebar", async () => {
  const backgroundId = "tsk_background" as const;
  snapshot.tasks.push({ ...snapshot.tasks[0], taskId: backgroundId, title: "后台会话" });
  vi.mocked(client.timelineSnapshot!).mockImplementation(async id => id === backgroundId
    ? { items: [], lastSequence: snapshot.lastSequence } : structuredClone(history));
  await act(async () => root.render(<App key="background" client={client} />));
  const select = async (title: string) => act(async () => {
    [...host.querySelectorAll<HTMLButtonElement>("button.task")].find(button => button.dataset.tooltip === title)!.click();
  });
  await select("后台会话");
  await select(snapshot.tasks[0].title);
  const reads = vi.mocked(client.timelineSnapshot!).mock.calls.length;
  const sidebarRenders = historyRender.mock.calls.length;
  const update = event(1, "message.delta", "后台追加");
  update.stream.streamId = backgroundId;
  update.payload = { ...(update.payload as object), taskId: backgroundId };
  await deliver([update]);
  expect(historyRender).toHaveBeenCalledTimes(sidebarRenders);
  expect(host.querySelector(".task-heading h1")?.textContent).toBe(snapshot.tasks[0].title);
  expect(host.textContent).not.toContain("后台追加");
  await select("后台会话");
  expect(host.querySelector(".assistant-message")?.textContent).toContain("后台追加");
  expect(client.timelineSnapshot).toHaveBeenCalledTimes(reads);
});
it("replays gap recovery events into the live message exactly once", async () => {
  vi.mocked(client.syncEvents).mockResolvedValueOnce([event(1, "message.delta", "你"), event(2, "message.delta", "好"), event(3, "message.delta", "！")]);
  await deliver([event(3, "message.delta", "！")]);
  expect(host.querySelector(".assistant-message")?.textContent).toContain("你好！");
  expect(client.syncEvents).toHaveBeenCalledWith(snapshot.lastSequence);
  expect(client.timelineSnapshot).toHaveBeenCalledTimes(1);
});
it("refreshes lifecycle changes and keeps deltas received during a slow canonical read", async () => {
  const initialBootstraps = vi.mocked(client.bootstrap).mock.calls.length;
  await deliver([event(1, "message.delta", "A")]);
  let finish!: (result: TimelineSnapshot) => void;
  vi.mocked(client.timelineSnapshot!).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  await deliver([event(2, "approval.resolved")], 45);
  await deliver([event(3, "message.delta", "B")]);
  const canonical = { ...history, lastSequence: snapshot.lastSequence + 2, items: [...history.items, {
    itemId: `message:${snapshot.tasks[0].taskId}:trn_stream:answer`, taskId: snapshot.tasks[0].taskId,
    turnId: "trn_stream" as const, kind: "assistant_message", text: "A", providerId: "codex", attachments: [],
    sequence: snapshot.lastSequence + 1, occurredAt: "2026-09-28T00:00:00Z",
  }] };
  await act(async () => finish(canonical));
  await act(async () => vi.advanceTimersByTimeAsync(32));
  expect(host.querySelector(".assistant-message")?.textContent).toContain("AB");
  expect(vi.mocked(client.bootstrap).mock.calls.length).toBeGreaterThan(initialBootstraps);
  // The conversation view and the sidebar each ask once per lifecycle change, never per delta.
  expect(client.pendingApprovals).toHaveBeenCalledTimes(4);
});
it.each(["message.delta", "activity.updated"])("reveals a %s text burst over successive frames without extra reads", async type => {
  const textEvent = (offset: number, text: string) => {
    const update = event(offset, type, text);
    if (type === "activity.updated") {
      update.source = { kind: "driver", providerId: "kimi" };
      update.payload = { taskId: snapshot.tasks[0].taskId, turnId: "trn_stream", itemId: "message:kimi-session:segment-1",
        data: { type: "message", sessionId: "kimi-session", textDelta: text } };
    }
    return update;
  };
  await deliver([textEvent(1, "前文")]);
  const reads = vi.mocked(client.timelineSnapshot!).mock.calls.length;
  await deliver([textEvent(2, "一二三四五六七八")]);
  expect(host.querySelector(".assistant-message")?.textContent).toBe("前文");
  await act(async () => vi.advanceTimersByTimeAsync(16));
  expect(host.querySelector(".assistant-message")?.textContent).toBe("前文一");
  await act(async () => vi.advanceTimersByTimeAsync(160));
  expect(host.querySelector(".assistant-message")?.textContent).toBe("前文一二三四五六七八");
  expect(host.querySelector(".conversation-working")).toBeNull();
  await deliver([], 160);
  expect(host.querySelector(".conversation-working.activity-running .activity-text")?.textContent).toBe("正在工作");
  await deliver([textEvent(3, "继续")]);
  expect(host.querySelector(".conversation-working")).toBeNull();
  await deliver([], 320);
  expect(host.querySelectorAll(".conversation-working")).toHaveLength(1);
  expect(client.timelineSnapshot).toHaveBeenCalledTimes(reads);
});
it("replaces a pause after text with thinking and tool progress, then clears it on approval", async () => {
  Object.assign(client, { liveThoughtPreview: vi.fn() });
  const activity = (sequence: number, itemId: string, data: object) => {
    const update = event(sequence, "activity.updated");
    update.payload = { taskId: snapshot.tasks[0].taskId, turnId: "trn_stream", itemId, data };
    return update;
  };
  await deliver([event(1, "message.delta", "接下来修改前端。")]);
  await deliver([activity(2, "status", { type: "status", status: "running" })], 180);
  expect(host.querySelector(".conversation-working")).toBeNull();
  await deliver([], 140);
  const slot = host.querySelector(".conversation-working");
  expect(slot?.textContent).toBe("正在工作");
  await deliver([activity(3, "thought", { type: "thought", status: "running" })]);
  expect(host.querySelector(".conversation-working")).toBe(slot);
  expect(slot?.textContent).toBe("正在思考");
  await deliver([activity(4, "tool", { type: "tool", name: "Bash", status: "running", input: { command: "pwd" } })]);
  expect(host.querySelector(".conversation-working")).toBeNull();
  expect(host.querySelector(".tool-run-toggle.activity-running")?.textContent).toBe("正在运行 pwd");
  const next = event(6, "message.delta", "准备下一步。");
  next.payload = { ...(next.payload as object), itemId: "next" };
  await deliver([activity(5, "tool", { type: "tool", status: "completed" }), next]);
  await deliver([], 320);
  expect(host.querySelector(".conversation-working")?.textContent).toBe("正在工作");
  history = { lastSequence: snapshot.lastSequence + 7, items: [...history.items, {
    itemId: `message:${snapshot.tasks[0].taskId}:trn_stream:next`, taskId: snapshot.tasks[0].taskId,
    turnId: "trn_stream", kind: "assistant_message", text: "准备下一步。", providerId: "codex", attachments: [],
    sequence: next.sequence, occurredAt: next.occurredAt,
  }] };
  vi.mocked(client.pendingApprovals).mockResolvedValue([{ ...approvalFixture, turnId: "trn_stream" }]);
  await deliver([event(7, "approval.requested")], 60);
  await deliver([], 320);
  expect(host.querySelector(".approval-primary")).not.toBeNull();
  expect(host.querySelector(".assistant-message")?.textContent).toContain("准备下一步。");
  expect(host.querySelector(".conversation-working")).toBeNull();
});
it("reconciles turn completion so the stop button and waiting state disappear", async () => {
  await deliver([event(1, "message.delta", "完成")]);
  await deliver([], 320);
  expect(host.querySelector(".conversation-working")?.textContent).toBe("正在工作");
  snapshot.tasks[0].activePrimaryRun = null;
  history = { lastSequence: snapshot.lastSequence + 2, items: [...history.items, {
    itemId: `message:${snapshot.tasks[0].taskId}:trn_stream:answer`, taskId: snapshot.tasks[0].taskId,
    turnId: "trn_stream", kind: "assistant_message", text: "完成", providerId: "codex", attachments: [],
    sequence: snapshot.lastSequence + 1, occurredAt: "2026-09-28T00:00:00Z",
    turnCompletion: { startedAt: "2026-09-28T00:00:00Z", completedAt: "2026-09-28T00:00:02Z" },
  }] };
  await deliver([event(2, "turn.completed")], 60);
  expect(host.querySelector('[aria-label="停止"]')).toBeNull();
  expect(host.querySelector('.agent-pending')).toBeNull();
  expect(host.querySelector('.conversation-working')).toBeNull();
  expect(host.querySelector('.assistant-message')?.textContent).toContain("完成");
});

it.each([true, false])("accepts a prompt while Stop remains available (native steering: %s)", async (supported) => {
  const steer = vi.fn<NonNullable<CoreClient["steerTurn"]>>();
  let acknowledge!: () => void;
  steer.mockImplementation(() => new Promise<void>(resolve => { acknowledge = resolve; }));
  Object.assign(client, { steerTurn: steer });
  expect(host.querySelector('[aria-label="补充到当前轮"]')).toBeNull();
  snapshot.tasks[0].activePrimaryRun!.supportsSteering = supported;
  await deliver([event(1, "history.native_prompt_accepted")], 60);
  const input = host.querySelector("textarea")!;
  const action = () => {
    const buttons = host.querySelectorAll<HTMLButtonElement>(".composer .composer-submit");
    expect(buttons).toHaveLength(1);
    return buttons[0];
  };
  const typeDraft = (text: string) => act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(action().type).toBe("button");
  await typeDraft("补充说明");
  expect(action().type).toBe("submit");
  expect(action().disabled).toBe(false);
  await typeDraft("   ");
  expect(action().getAttribute("aria-label")).toBe("停止");
  await typeDraft("先修复移动端");
  await act(async () => host.querySelector<HTMLButtonElement>(supported ? '[aria-label="补充到当前轮"]' : '.composer [aria-label="发送"]')!.click());
  expect(steer).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ activePrimaryRun: expect.objectContaining({ runId: "run_stream", turnId: "trn_stream" }) }), "先修复移动端", expect.stringMatching(/^cmd_/));
  const stop = host.querySelector<HTMLButtonElement>('[aria-label="停止"]')!;
  expect(stop.disabled).toBe(false);
  await act(async () => stop.click());
  expect(client.cancelTurn).toHaveBeenCalledTimes(1);
  await act(async () => acknowledge());
  expect(input.value).toBe("");
});

it.each([
  ["steer-id", "user_message", "Codex 已在本轮收到补充"],
  ["followup-id", "followup_queued", "Codex 不支持插话，结束本轮后响应"],
])("renders the originating agent on %s", async (itemId, kind, label) => {
  history = { lastSequence: snapshot.lastSequence + 1, items: [{
    itemId, taskId: snapshot.tasks[0].taskId, turnId: "trn_stream", kind, text: "补充内容",
    providerId: "codex", attachments: [], sequence: snapshot.lastSequence + 1, occurredAt: new Date().toISOString(),
  }] };
  await deliver([event(1, kind === "user_message" ? "turn.steer_accepted" : "turn.followup_queued")], 100);
  expect(host.querySelector(".user-message [role=status]")?.textContent).toBe(label);
});
