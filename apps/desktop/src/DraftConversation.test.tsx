// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import { setAgentEnabled } from "./agentPreferences";
import { App } from "./App";
import { DemoCoreClient } from "./demoClient";
import { SCRATCH_PROJECT_NAME, UNTITLED_TASK_TITLE } from "./displayNames";
import { createHash, webcrypto } from "node:crypto";
import type { ArtifactChunk, ArtifactMetadata, CoreClient, TimelineItem } from "@dogcodes/protocol";
import { loadTurnArtifact } from "./turnArtifactCache";

let root: Root, element: HTMLDivElement, client: DemoCoreClient;
const button = (label: string) => [...element.querySelectorAll("button")].find(b => b.textContent?.includes(label) || b.getAttribute("aria-label") === label)!;
const click = async (target: Element) => act(async () => { (target as HTMLElement).click(); });
const typePrompt = async (text: string) => act(async () => {
  const input = element.querySelector("textarea")!;
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, text);
  input.dispatchEvent(new Event("input", { bubbles: true }));
});
const send = async () => act(async () => { element.querySelector("form.composer")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
beforeEach(async () => {
  localStorage.clear();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0));
  vi.stubGlobal("cancelAnimationFrame", clearTimeout);
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  HTMLElement.prototype.scrollIntoView = vi.fn();
  client = new DemoCoreClient();
  vi.spyOn(client, "createTask");
  vi.spyOn(client, "submitTurn");
  vi.spyOn(client, "timeline");
  element = document.createElement("div"); document.body.append(element); root = createRoot(element);
  await act(async () => root.render(<App client={client} />));
});
afterEach(async () => { await act(async () => root.unmount()); element.remove(); vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

const pressShortcut = async (key: string, modifiers: KeyboardEventInit) => {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...modifiers });
  await act(async () => { (element.querySelector("textarea") ?? window).dispatchEvent(event); });
  return event;
};

it.each(["MacIntel", "Win32"])("opens quota and a new draft with the %s shortcuts", async platform => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  await act(async () => root.render(<App client={client} />));
  const mac = platform === "MacIntel";
  const modifiers = mac ? { metaKey: true } : { ctrlKey: true };
  expect(button("新建对话").querySelector("kbd")?.textContent).toBe(mac ? "⌘N" : "Ctrl+N");
  expect(button("新建对话").getAttribute("aria-keyshortcuts")).toBe(mac ? "Meta+N" : "Control+N");
  expect(button("Agent 管理").getAttribute("data-tooltip")).toBe(`Agent 管理 ${mac ? "⌘U" : "Ctrl+U"}`);
  expect((await pressShortcut("u", modifiers)).defaultPrevented).toBe(true);
  expect(element.textContent).toContain("拖拽调整顺序");
  expect((await pressShortcut("n", modifiers)).defaultPrevented).toBe(true);
  expect(element.querySelector(".welcome-stage")).not.toBeNull();
  expect(element.querySelector("textarea")?.value).toBe("");
  expect(client.createTask).not.toHaveBeenCalled();
});

it("ignores other modifiers, composition, repeats, dialogs and disabled actions", async () => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("Win32");
  await click(button("新建对话"));
  await typePrompt("保留正在输入的草稿");
  for (const modifiers of [
    {}, { metaKey: true }, { ctrlKey: true, shiftKey: true },
    { ctrlKey: true, altKey: true }, { ctrlKey: true, isComposing: true },
    { ctrlKey: true, repeat: true },
  ]) await pressShortcut("n", modifiers);
  expect(element.querySelector("textarea")?.value).toBe("保留正在输入的草稿");
  const dialog = document.createElement("dialog"); dialog.setAttribute("open", ""); document.body.append(dialog);
  try {
    await pressShortcut("n", { ctrlKey: true });
    await pressShortcut("u", { ctrlKey: true });
    expect(element.querySelector("textarea")?.value).toBe("保留正在输入的草稿");
    expect(button("Agent 管理").classList.contains("active")).toBe(false);
  } finally { dialog.remove(); }
  let reject!: (error: Error) => void;
  vi.mocked(client.createTask).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await send();
  // The button is locked while the first message creates the conversation,
  // but keeps its label.
  expect(button("新建对话").disabled).toBe(true);
  expect(button("正在创建")).toBeUndefined();
  await pressShortcut("n", { ctrlKey: true });
  await act(async () => reject(new Error("测试创建失败")));
  expect(element.querySelector("textarea")?.value).toBe("保留正在输入的草稿");
});

it("keeps repeated new conversations and project choices local until the first message", async () => {
  const original = (await client.bootstrap()).tasks.length;
  await click(button("新建对话")); await click(button("新建对话"));
  expect(client.createTask).not.toHaveBeenCalled();
  expect(client.timeline).not.toHaveBeenCalledWith("tsk_draft");
  await click(element.querySelector('[aria-label="选择项目目录"]')!);
  const project = (await client.bootstrap()).projects.find(p => p.displayName === "dogcodes")!;
  await click(element.querySelector(".project-picker-list button")!);
  expect(client.createTask).not.toHaveBeenCalled();
  expect((await client.bootstrap()).tasks).toHaveLength(original);
  await typePrompt("开始项目任务"); await send();
  expect(client.createTask).toHaveBeenCalledExactlyOnceWith(project.projectId, UNTITLED_TASK_TITLE, expect.any(Object), expect.objectContaining({ operationId: expect.any(String), taskId: expect.any(String) }));
  expect(client.submitTurn).toHaveBeenCalledWith(expect.objectContaining({ projectId: project.projectId }), "开始项目任务", null, null, null, [], expect.any(String));
  expect((await client.bootstrap()).tasks).toHaveLength(original + 1);
});

it("creates an unassigned conversation only on send and retries a failed send in that conversation", async () => {
  const scratch = (await client.bootstrap()).projects.find(p => p.displayName === SCRATCH_PROJECT_NAME)!;
  vi.mocked(client.submitTurn).mockRejectedValueOnce(new Error("发送失败测试"));
  // A new conversation starts in the open conversation's project; the welcome picker moves it out.
  await click(button("新建对话"));
  expect(element.querySelector(".welcome-project-bar .project-picker-trigger")?.textContent).not.toContain("无项目");
  await click(element.querySelector(".welcome-project-bar .project-picker-trigger")!);
  await click([...element.querySelectorAll(".project-picker-actions button")].find(node => node.textContent?.includes("不在项目中工作"))!);
  await typePrompt("无项目消息"); await send();
  expect(client.createTask).toHaveBeenCalledExactlyOnceWith(scratch.projectId, UNTITLED_TASK_TITLE, expect.any(Object), expect.objectContaining({ operationId: expect.any(String), taskId: expect.any(String) }));
  expect(element.querySelector("textarea")?.value).toBe("无项目消息");
  expect(element.querySelector("form.composer [role=alert]")?.textContent).toContain("发送失败测试");
  expect(element.textContent).not.toContain("核实发送结果");
  await send();
  expect(client.createTask).toHaveBeenCalledTimes(1);
  expect(client.submitTurn).toHaveBeenCalledTimes(2);
  expect(element.querySelector("textarea")?.value).toBe("");
});

it("shows a blank conversation area instead of the welcome page while history loads", async () => {
  const snapshot = await client.bootstrap();
  const task = snapshot.tasks[0];
  const items = await client.timeline(task.taskId);
  let finish!: (result: typeof items) => void;
  vi.mocked(client.timeline).mockImplementation(() => new Promise(resolve => { finish = resolve; }));
  await act(async () => root.unmount());
  root = createRoot(element);
  await act(async () => root.render(<App client={client} />));
  expect(element.querySelector(".conversation-loading")).not.toBeNull();
  expect(element.querySelector(".welcome-stage")).toBeNull();
  expect(element.querySelector(".composer")).toBeNull();
  await act(async () => finish(items));
  expect(element.querySelector(".conversation-loading")).toBeNull();
  expect(element.querySelector(".composer")).not.toBeNull();
});

it("accepts pasted files and workspace drops, removes cards, and preserves attachments on send failure", async () => {
  await click(button("新建对话"));
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", { value: { files: [new File(["document"], "report.docx")], getData: () => "" } });
  await act(async () => { element.querySelector("textarea")!.dispatchEvent(paste); });
  expect(paste.defaultPrevented).toBe(true);
  expect(element.querySelector(".attachment-details")?.textContent).toBe("report.docxDOCX");
  expect(element.querySelector<HTMLButtonElement>('[aria-label="发送"]')!.disabled).toBe(false);
  await send();
  expect(element.textContent).toContain("请在桌面应用中发送附件");
  expect(element.querySelectorAll(".attachment-card")).toHaveLength(1);
  expect(client.submitTurn).not.toHaveBeenCalled();
  await click(element.querySelector('[aria-label="移除附件 report.docx"]')!);
  expect(element.querySelectorAll(".attachment-card")).toHaveLength(0);
  const drop = new Event("drop", { bubbles: true, cancelable: true });
  Object.defineProperty(drop, "dataTransfer", { value: { files: [new File(["hello"], "notes.txt")] } });
  await act(async () => { element.querySelector(".welcome-stage")!.dispatchEvent(drop); });
  expect(drop.defaultPrevented).toBe(true);
  expect(element.querySelector(".attachment-details")?.textContent).toBe("notes.txtTXT");
  const textPaste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(textPaste, "clipboardData", { value: { files: [], getData: () => "ordinary text" } });
  element.querySelector("textarea")!.dispatchEvent(textPaste);
  expect(textPaste.defaultPrevented).toBe(false);
});

it("restores an already loaded conversation without requesting its timeline again", async () => {
  const timeline = element.querySelector(".timeline");
  vi.mocked(client.timeline).mockClear();
  await click(button("新建对话"));
  await click(element.querySelector(".history-row .task")!);
  expect(client.timeline).not.toHaveBeenCalled();
  expect(element.querySelector(".conversation-loading")).toBeNull();
  expect(element.querySelector(".timeline")).toBe(timeline);
});

it.each([false, true])("shows selected history before a slow file read settles (failure=%s)", async failure => {
  await act(async () => root.unmount());
  const snapshot = await client.bootstrap();
  const original = snapshot.tasks[0];
  const task = { ...original, taskId: "tsk_slow_history" as const, title: "慢速历史会话" };
  vi.spyOn(client, "bootstrap").mockResolvedValue({ ...snapshot, tasks: [original, task] });
  const bytes = new TextEncoder().encode(JSON.stringify({ files: [{ path: "history.ts", status: "M" }] }));
  const metadata: ArtifactMetadata = {
    artifactId: "art_slow_history", byteLength: bytes.length,
    payloadSha256: createHash("sha256").update(bytes).digest("hex"), mediaType: "application/json",
    createdAt: "2026-09-26T00:00:00Z", redactionRulesetVersion: 1, redactionCount: 0,
  };
  const message: TimelineItem = { taskId: task.taskId, itemId: "history-answer", turnId: "trn_history",
    kind: "assistant_message", text: "历史正文立即可读", providerId: "codex", attachments: [], sequence: 1, occurredAt: metadata.createdAt };
  const originalItems = await client.timeline(original.taskId);
  vi.mocked(client.timeline).mockImplementation(async id => id === task.taskId
    ? [message, { ...message, itemId: "history-files", kind: "turn_files", text: JSON.stringify(metadata), sequence: 2 }]
    : originalItems);
  vi.stubGlobal("crypto", webcrypto);
  let finish!: (chunk: ArtifactChunk) => void, fail!: (error: Error) => void;
  const read = vi.spyOn(client, "readArtifact").mockImplementation(() => new Promise((resolve, reject) => { finish = resolve; fail = reject; }));
  root = createRoot(element);
  await act(async () => root.render(<App client={client} />));
  await click(button(task.title));
  expect(read).toHaveBeenCalledTimes(1);
  expect(element.querySelector(".conversation-loading")).toBeNull();
  const visibleTimeline = [...element.querySelectorAll(".timeline")].find(node => !node.closest("[hidden]"));
  expect(visibleTimeline?.textContent).toContain("历史正文立即可读");
  expect(element.querySelector(".composer")).not.toBeNull();
  await act(async () => {
    const pending = loadTurnArtifact(client, task.taskId, metadata).catch(() => {});
    if (failure) fail(new Error("slow read failed"));
    else finish({ metadata, bytes: [...bytes], offset: 0, nextOffset: null });
    await pending;
  });
  expect(element.textContent).toContain(failure ? "本轮变更加载失败" : "1 个文件已更改");
  expect(element.textContent).toContain("历史正文立即可读");
  expect(element.querySelector(".conversation-loading")).toBeNull();
  await click(button(original.title));
  expect(element.querySelector('.history-row.active .task')?.textContent).toContain(original.title);
  expect(element.querySelector(".conversation-loading")).toBeNull();
});

it("shows an agent loading indicator immediately while submit is pending and clears it on failure", async () => {
  let reject!: (error: Error) => void;
  vi.mocked(client.submitTurn).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await typePrompt("等待首个回复");
  await send();
  expect(element.querySelector('.timeline .agent-pending [role="img"]')).not.toBeNull();
  expect(element.querySelector('.agent-pending')?.textContent).toBe("正在连接Codex");
  await act(async () => reject(new Error("测试发送失败")));
  expect(element.querySelector('.agent-pending')).toBeNull();
  expect(element.querySelector('textarea')?.value).toBe("等待首个回复");
});

it("shows the selected agent even before a new conversation has been created", async () => {
  let reject!: (error: Error) => void;
  vi.mocked(client.createTask).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await click(button("新建对话"));
  await typePrompt("首次消息");
  await send();
  expect(element.querySelector('.workspace.has-history .timeline .agent-pending [role="img"]')).not.toBeNull();
  expect(element.querySelector('.composer-dock textarea')).not.toBeNull();
  expect(element.querySelector('.welcome-stage')).toBeNull();
  expect(element.querySelector('.welcome-stage h2')).toBeNull();
  await act(async () => reject(new Error("测试创建失败")));
  expect(element.querySelector('.agent-pending')).toBeNull();
});

it("refreshes installed Agents, their model catalogs, and quotas from Agent management", async () => {
  const refreshed = new Set<string>();
  const availableModels = vi.fn<NonNullable<CoreClient["availableModels"]>>(async (executor, _model, _task, force) => {
    if (force) refreshed.add(executor.providerId);
    const fresh = refreshed.has(executor.providerId);
    return { defaultModel: null, models: [
      { id: fresh ? "new" : "old", label: fresh ? "Refreshed model" : "Previous model", thinkingOptions: [], defaultThinking: null },
    ] };
  });
  const checkAgentUpdate = vi.fn<NonNullable<CoreClient["checkAgentUpdate"]>>(async installationId => ({
    installationId, status: "up_to_date", currentVersion: "1", latestVersion: "1", source: "", message: null, canUpgrade: false, checkedAt: 1,
  }));
  Object.assign(client, { availableModels, checkAgentUpdate });
  await act(async () => root.render(<App key="agent-refresh" client={client} />));
  await click(button("Agent 管理"));
  const installations = (await client.bootstrap()).installations.filter(i => i.providerId !== "fake");
  const scan = vi.spyOn(client, "scanAgent");
  const views = await client.quotaSnapshots();
  let finish!: (value: typeof views) => void;
  const pending = new Promise<typeof views>(resolve => { finish = resolve; });
  const read = vi.spyOn(client, "quotaSnapshots").mockReturnValue(pending);
  await click(button("刷新状态"));
  expect(button("正在刷新").disabled).toBe(true);
  expect(element.querySelector('[role="status"]')?.textContent).toContain("正在刷新");
  const count = installations.length;
  expect(scan.mock.calls).toEqual(installations.map(installation => [installation.providerId]));
  expect(checkAgentUpdate.mock.calls.filter(call => call[1] === true).map(([id]) => id))
    .toEqual(installations.map(installation => installation.installationId));
  expect(availableModels.mock.calls.filter(call => call[3] === true).map(([executor]) => executor.installationId))
    .toEqual(installations.filter(installation => installation.status === "ready").map(installation => installation.installationId));
  expect(read).toHaveBeenCalledTimes(count);
  expect(read.mock.calls.every(call => (call as unknown[])[2] === true)).toBe(true);
  await click(button("正在刷新"));
  expect(read).toHaveBeenCalledTimes(count);
  await act(async () => finish(views));
  expect(button("刷新状态").querySelector(':scope.page-button > svg[aria-hidden="true"]')).not.toBeNull();
  expect(button("刷新状态").disabled).toBe(false);
  expect(element.querySelector('.quota-refresh-status')?.textContent).toMatch(/已刷新|已完成刷新/);
  await click(button("新建对话"));
  await click(element.querySelector('[aria-label="选择 Agent、模型和思考强度"]')!);
  expect(element.querySelector(".composer-model-list")?.textContent).toContain("Refreshed model");
});

const visible = (selector: string) => [...element.querySelectorAll(selector)].filter(node => !node.closest("[hidden]"));
const expectSubmittedLayout = (prompt: string) => {
  expect(element.querySelector(".workspace.has-history")).not.toBeNull();
  expect(element.querySelector(".welcome-stage")).toBeNull();
  expect(element.querySelector(".conversation-loading")).toBeNull();
  expect(element.querySelector(".composer-dock textarea")).not.toBeNull();
  expect(visible(".user-message").filter(node => node.textContent === prompt)).toHaveLength(1);
};

it("keeps the sent conversation visible while the accepted task waits for a slow bootstrap refresh", async () => {
  vi.useFakeTimers();
  await click(button("新建对话"));
  const bootstrap = client.bootstrap.bind(client);
  const start = client.submissionStart.bind(client);
  let finishRefresh!: () => void;
  let acceptedTaskId!: string;
  vi.spyOn(client, "submissionStart").mockImplementationOnce(async request => {
    const result = await start(request);
    expect(result.state).toBe("closed");
    if (result.state === "closed") acceptedTaskId = result.resolution.taskId;
    const wait = new Promise<void>(resolve => { finishRefresh = resolve; });
    vi.spyOn(client, "bootstrap").mockImplementation(async () => { await wait; return bootstrap(); });
    return result;
  });
  await typePrompt("平滑发送新任务");
  await send();
  await act(async () => { await vi.advanceTimersByTimeAsync(800); });
  expect(acceptedTaskId).toBeTruthy();
  expectSubmittedLayout("平滑发送新任务");
  const composer = element.querySelector(".composer-dock textarea");
  await act(async () => { await vi.advanceTimersByTimeAsync(500); });
  expectSubmittedLayout("平滑发送新任务");
  expect(element.querySelector(".composer-dock textarea")).toBe(composer);
  await act(async () => finishRefresh());
  expectSubmittedLayout("平滑发送新任务");
  expect(element.querySelector(".composer-dock textarea")).toBe(composer);
  expect(element.querySelector(".history-row.active .task")?.closest(".history-row")?.textContent).toContain("平滑发送新任务");
  // A later draft must not inherit the previous draft's accepted prompt.
  await click(button("新建对话"));
  expect(element.querySelector(".welcome-stage")).not.toBeNull();
  expect(visible(".user-message")).toHaveLength(0);
});

it("keeps the sent layout through task creation, empty history, acknowledgement and delayed canonical history", async () => {
  vi.useFakeTimers();
  await click(button("新建对话"));
  const createTask = client.createTask.bind(client);
  let finishCreation!: () => void, finishSubmit!: () => void;
  vi.mocked(client.createTask).mockImplementationOnce(async (...args) => {
    await new Promise<void>(resolve => { finishCreation = resolve; });
    return createTask(...args);
  });
  let finishHistory!: (items: TimelineItem[]) => void;
  vi.mocked(client.timeline).mockImplementation(() => new Promise(resolve => { finishHistory = resolve; }));
  vi.mocked(client.submitTurn).mockImplementationOnce(async (...args) => {
    await new Promise<void>(resolve => { finishSubmit = resolve; });
    await DemoCoreClient.prototype.submitTurn.apply(client, args);
  });
  await typePrompt("立即进入对话布局"); await send();
  expectSubmittedLayout("立即进入对话布局");
  expect(element.querySelector("textarea")?.value).toBe("");
  expect(visible(".agent-pending")).toHaveLength(1);
  expect(element.querySelector(".agent-pending-label")?.textContent).toMatch(/^正在连接.+/);
  await act(async () => finishCreation());
  expectSubmittedLayout("立即进入对话布局");
  // The service creates the conversation and sends in one call; the new
  // conversation is selected once that call returns.
  await act(async () => { finishSubmit(); await vi.advanceTimersByTimeAsync(0); });
  expectSubmittedLayout("立即进入对话布局");
  await act(async () => finishHistory([]));
  expectSubmittedLayout("立即进入对话布局");
  expect(visible(".agent-pending")).toHaveLength(1);
  const task = vi.mocked(client.submitTurn).mock.calls[0][0];
  const canonical = (await DemoCoreClient.prototype.timeline.call(client, task.taskId)).find(item => item.kind === "user_message")!;
  const message: TimelineItem = { taskId: task.taskId, itemId: "canonical-prompt", turnId: canonical.turnId,
    kind: "user_message", text: "立即进入对话布局", providerId: null, attachments: [], sequence: canonical.sequence, occurredAt: new Date().toISOString() };
  // The demo acknowledges immediately. Its first streamed chunk triggers the next read.
  await act(async () => { await vi.advanceTimersByTimeAsync(320); });
  await act(async () => finishHistory([message, { ...message, itemId: "first-reply", kind: "assistant_message", text: "正在检查项目", sequence: 101 }]));
  expectSubmittedLayout("立即进入对话布局");
  expect(visible(".agent-pending")).toHaveLength(0);
  expect(visible(".assistant-message")[0]?.textContent).toContain("正在检查项目");
});

it("removes the optimistic prompt and retains the original send after task creation becomes uncertain", async () => {
  await click(button("新建对话"));
  let reject!: (error: Error) => void;
  vi.mocked(client.createTask).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await typePrompt("失败时保留消息"); await send();
  expectSubmittedLayout("失败时保留消息");
  await act(async () => reject(new Error("创建失败")));
  expect(visible(".user-message")).toHaveLength(0);
  expect(visible(".agent-pending")).toHaveLength(0);
  expect(element.querySelector(".welcome-stage textarea")).not.toBeNull();
  expect(element.querySelector("textarea")?.value).toBe("失败时保留消息");
  expect(element.querySelector('[role="alert"]')?.textContent).toContain("创建失败");
});
it("starts an empty draft in the project selected by the sidebar plus button", async () => {
  await typePrompt("旧会话的输入");
  const project = (await client.bootstrap()).projects.find(project => project.displayName !== SCRATCH_PROJECT_NAME)!;
  await click(element.querySelector(`[aria-label="在 ${project.displayName} 中新建会话"]`)!);
  expect(element.querySelector("textarea")?.value).toBe("");
  expect(client.createTask).not.toHaveBeenCalled();
  await typePrompt("项目的新会话");
  await send();
  expect(client.createTask).toHaveBeenCalledExactlyOnceWith(project.projectId, UNTITLED_TASK_TITLE, expect.any(Object), expect.objectContaining({ operationId: expect.any(String), taskId: expect.any(String) }));
});

it("blocks new submissions when every installed Agent is disabled", async () => {
  const snapshot = await client.bootstrap();
  const providers = snapshot.installations.map(item => item.providerId);
  try {
    await act(async () => providers.forEach(id => setAgentEnabled(id, false)));
    await click(button("新建对话"));
    await typePrompt("不应发送给已禁用的 Agent");
    expect(element.querySelector<HTMLButtonElement>('button[aria-label="发送"]')!.disabled).toBe(true);
    await send();
    expect(client.createTask).not.toHaveBeenCalled();
    expect(client.submitTurn).not.toHaveBeenCalled();
    expect(element.querySelectorAll('.agent-picker-option')).toHaveLength(0);
  } finally { await act(async () => providers.forEach(id => setAgentEnabled(id, true))); }
});

it("does not overwrite a newer draft when an older creation fails", async () => {
  await click(button("新建对话"));
  let reject!: (cause: Error) => void;
  vi.mocked(client.createTask).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await typePrompt("original request"); await send();
  await typePrompt("newer draft");
  await act(async () => reject(new Error("lost response")));
  expect(element.querySelector("textarea")?.value).toBe("newer draft");
});

it("blocks the conversation while a failed send can't be stopped and returns its text once it is", async () => {
  vi.mocked(client.submitTurn).mockRejectedValueOnce(new Error("offline"));
  vi.spyOn(client, "submissionRetire").mockRejectedValueOnce(new Error("service busy"));
  await typePrompt("recover after reopen"); await send();
  const calls = vi.mocked(client.submitTurn).mock.calls.length;
  expect(element.querySelector("textarea")?.value).toBe("");
  await act(async () => root.unmount()); root = createRoot(element);
  await act(async () => root.render(<App client={client}/>));
  expect(client.submitTurn).toHaveBeenCalledTimes(calls);
  await typePrompt("another message"); await send();
  expect(client.submitTurn).toHaveBeenCalledTimes(calls);
  expect(element.querySelector<HTMLButtonElement>('[aria-label="发送"]')?.disabled).toBe(true);
  const now = Date.now();
  vi.spyOn(Date, "now").mockReturnValue(now + 3 * 60_000);
  await act(async () => root.unmount()); root = createRoot(element);
  await act(async () => root.render(<App client={client}/>));
  await vi.waitFor(async () => {
    await act(async () => {});
    expect(element.querySelector("textarea")?.value).toBe("recover after reopen");
  });
  expect(client.submitTurn).toHaveBeenCalledTimes(calls);
});

it("does not mistake another command's identical message for the pending submission", async () => {
  vi.useFakeTimers();
  const task = (await client.bootstrap()).tasks[0];
  let reject!: (cause: Error) => void;
  vi.mocked(client.submitTurn).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await typePrompt("identical message"); await send();
  await act(async () => {
    const external = DemoCoreClient.prototype.submitTurn.call(client, task, "identical message", null, null, null, [], "cmd_other_window");
    await vi.advanceTimersByTimeAsync(850); await external;
  });
  expect(visible(".user-message").filter(node => node.textContent === "identical message")).toHaveLength(2);
  await act(async () => reject(new Error("version changed")));
  expect(visible(".user-message").filter(node => node.textContent === "identical message")).toHaveLength(1);
  expect(element.querySelector("textarea")?.value).toBe("identical message");
});

it("does not restore a failed old send into a different selected conversation", async () => {
  await click(button("新建对话"));
  let reject!: (cause: Error) => void;
  vi.mocked(client.createTask).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail; }));
  await typePrompt("old conversation request"); await send();
  await click(element.querySelector(".history-row .task")!);
  await typePrompt("draft for selected conversation");
  await act(async () => reject(new Error("old creation failed")));
  expect(element.querySelector("textarea")?.value).toBe("draft for selected conversation");
  expect(element.querySelector("form.composer [role=alert]")).toBeNull();
});

it("blocks a fresh send while the outcome is unknown and returns the text once the service never received it", async () => {
  vi.useFakeTimers();
  const start = vi.spyOn(client, "submissionStart").mockRejectedValueOnce(new Error("reply lost"));
  const lookup = vi.spyOn(client, "submissionIntentGet").mockRejectedValue(new Error("offline"));
  await typePrompt("结果未知的消息"); await send();
  expect(element.querySelector("textarea")?.value).toBe("");
  await typePrompt("另一条消息"); await send();
  expect(start).toHaveBeenCalledTimes(1);
  expect(element.querySelector<HTMLButtonElement>('[aria-label="发送"]')?.disabled).toBe(true);
  lookup.mockResolvedValue(null);
  await act(async () => { await vi.advanceTimersByTimeAsync(16_000); });
  expect(element.querySelector("textarea")?.value).toBe("结果未知的消息\n\n另一条消息");
  expect(localStorage.getItem("dogcodes:unconfirmed-send:" + start.mock.calls[0][0].operationId)).toBeNull();
});


it("keeps the selected Agent's quota ring in a new conversation and updates it when switching Agent", async () => {
  const snapshot = await client.bootstrap();
  const codex = snapshot.installations.find(i => i.providerId === "codex")!;
  const grok = { ...codex, providerId: "grok", installationId: "ins_grok" as const };
  snapshot.installations = [codex, grok];
  vi.spyOn(client, "bootstrap").mockImplementation(async () => structuredClone(snapshot));
  const readings = await client.quotaSnapshots();
  vi.spyOn(client, "quotaSnapshots").mockResolvedValue([...readings, {
    providerId: "grok", installationId: grok.installationId,
    quota: { ...readings[0].quota!, context: null, windows: [{ id: "grok-5h", windowMinutes: 300, usedPercent: 20 }] },
  }]);
  await act(async () => root.render(<App key="draft-quota" client={client} />));
  // The selected agent's quota is the highlighted item of the strip under the message box: its tightest window.
  const ring = () => element.querySelector('.composer-quota-item[data-selected] .composer-quota-value');
  expect(ring()?.textContent).toBe("37%");
  await click(button("新建对话"));
  expect(element.querySelector(".welcome-stage")).not.toBeNull();
  expect(ring()?.textContent).toBe("37%");
  await click(element.querySelector('[aria-label="选择 Agent、模型和思考强度"]')!);
  await click(element.querySelector('.agent-picker-option[aria-label="Grok Build"]')!);
  expect(ring()?.textContent).toBe("80%");
  expect(client.createTask).not.toHaveBeenCalled();
});

it("starts a draft from the sidebar project picker without adding or filtering projects", async () => {
  const project = (await client.bootstrap()).projects.find(item => item.displayName !== SCRATCH_PROJECT_NAME)!;
  await click(button("选择项目新建对话"));
  const menu = element.querySelector(".sidebar-project-popover")!;
  expect(menu.textContent).not.toContain("全部项目");
  expect(menu.querySelector(".sidebar-project-add")).toBeNull();
  await click([...menu.querySelectorAll("button")].find(row => row.textContent?.includes(project.displayName))!);
  expect(element.querySelector(".sidebar-project-popover")).toBeNull();
  expect(localStorage.getItem("dogcodes.ui.projectFilter")).toBeNull();
  expect(client.createTask).not.toHaveBeenCalled();
  await typePrompt("开始对话");
  await send();
  expect(client.createTask).toHaveBeenCalledExactlyOnceWith(project.projectId, UNTITLED_TASK_TITLE, expect.any(Object), expect.any(Object));
});

it("collapses and restores the conversation area without losing the draft or history", async () => {
  await typePrompt("保留草稿");
  const history = element.querySelector<HTMLElement>(".conversation-list")!;
  await click(button("收起对话和项目"));
  expect(history.hidden).toBe(true);
  const count = (await client.bootstrap()).projects.filter(project => project.displayName !== SCRATCH_PROJECT_NAME).length;
  expect(element.querySelector(".sidebar-project-total")?.textContent).toBe(`共 ${count} 个项目`);
  expect(button("展开对话和项目").querySelector(".workspace-folder")).toBeNull();
  expect(button("展开对话和项目").getAttribute("aria-expanded")).toBe("false");
  await click(button("展开对话和项目"));
  expect(element.querySelector(".conversation-list")).toBe(history);
  expect(history.hidden).toBe(false);
  expect(element.querySelector("textarea")?.value).toBe("保留草稿");
});
