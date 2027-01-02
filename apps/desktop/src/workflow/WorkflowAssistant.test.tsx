// @vitest-environment jsdom
import { act, StrictMode, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { webcrypto } from "node:crypto";
import type { AttachmentUploadRequest, CoreClient, ProjectSummary } from "@dogcodes/protocol";
import { setAgentEnabled } from "../agentPreferences";
import { AgentQuotaContext } from "../AgentQuotaRing";
import { AgentAccountsContext } from "../agentPickerOptions";
import { BotSettings, ManageAgentsContext } from "./BotSettings";
import { BotPermissionPicker } from "./BotPermissionPicker";
import { BotEntry } from "./BotNavigation";
import { ContextMenuHost } from "../ContextMenu";
import { WorkflowAssistant } from "./WorkflowAssistant";
import { DeliveryPanel } from "./DeliveryPanel";
import { MemoryPanel } from "./MemoryPanel";
import { analyzeWorkflow } from "./workflowGraph";
import { WorkflowDetail } from "./WorkflowDetail";
import type { Plan, Workflow, WorkflowRequest } from "./types";

let host: HTMLDivElement;
let root: Root;
const projects = ["one", "two"].map((projectId, i) => ({
  projectId,
  displayName: "钵钵虾",
  path: "/" + projectId,
  targetId: i ? "remote" : null,
  streamVersion: i + 1,
})) as ProjectSummary[];
const mockProfile = {
  version: 0,
  profile: {
    name: "DogCodes",
    persona: "",
    systemPrompt: "",
    executor: null,
    model: null,
    learn: true,
    recall: true,
  },
};
const executor = { providerId: "antigravity", installationId: "test" };
const spec = { id: "proposal", kind: "propose", instruction: "出方案", agent: "gemini", inputs: [] };
function state(plan: Plan): Workflow {
  return { id: "draft", version: 1, status: "active", actor: { kind: "local" }, attempts: {}, updatedAt: 1, plan };
}
const click = async (el: HTMLElement) => act(async () => el.click());
const change = async (el: HTMLButtonElement, value: string) => {
  await click(el);
  await click(el.parentElement!.querySelector<HTMLElement>(`[role=option][data-value="${value}"]`)!);
};
let menuHost: HTMLElement, menuRoot: Root;
beforeEach(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  Object.assign(HTMLDialogElement.prototype, { showModal: vi.fn(), close: vi.fn() });
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  menuHost = document.createElement("div");
  menuRoot = createRoot(menuHost);
  await act(async () => menuRoot.render(<ContextMenuHost />));
});
const rightClick = (selector: string) => act(async () => {
  document.querySelector(selector)!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
});
afterEach(async () => {
  await act(async () => { root.unmount(); menuRoot.unmount(); });
  host.remove();
  vi.unstubAllGlobals();
});

it("invalidates a pending retry on a newer version and enforces the cap", async () => {
  const w = state({
    goal: "统计",
    deliverable: "proposal",
    nodes: [{ ...spec, after: [], executor }],
    maxAttempts: 2,
    maxParallel: 1,
  } as unknown as Plan);
  w.status = "needs_attention";
  w.attempts.proposal = [
    {
      number: 1,
      taskId: "task",
      inputs: [],
      createFingerprint: "fp",
      binding: null,
      terminalSequence: null,
      phase: { state: "unknown", reason: "interrupted" },
    },
  ];
  const control = vi.fn();
  const render = async () =>
    act(async () =>
      root.render(
        <WorkflowDetail workflow={{ ...w }} onControl={control} onOpenTask={vi.fn()} readReport={vi.fn()} />
      )
    );
  const retry = () => Array.from(host.querySelectorAll("button")).find((b) => b.textContent?.includes("重试"));
  await render();
  await click(retry()!);
  expect(control).not.toHaveBeenCalled();
  expect(document.body.textContent).toContain("旧进程");
  w.version++;
  w.plan.maxAttempts = 1;
  await render();
  expect(document.body.textContent).not.toContain("旧进程");
  expect(retry()).toBeUndefined();
  w.attempts.proposal[0].phase = { state: "failed", reason: "executor_unavailable", retryAt: null };
  w.version++;
  await render();
  expect(retry()).toBeDefined();
});

it("presents only an approval for the currently bound run", async () => {
  const workflow = state({
    goal: "统计",
    deliverable: "proposal",
    nodes: [{ ...spec, after: [], executor }],
    maxAttempts: 2,
    maxParallel: 1,
  } as unknown as Plan);
  workflow.attempts.proposal = [
    {
      number: 1,
      taskId: "child",
      inputs: [],
      createFingerprint: "fp",
      binding: { runId: "live", turnId: "turn", queuedSequence: 9 },
      terminalSequence: null,
      phase: { state: "running" },
    },
  ];
  const open = vi.fn();
  const render = async (runId: string) =>
    act(async () =>
      root.render(
        <WorkflowDetail
          workflow={workflow}
          onOpenTask={open}
          onControl={vi.fn()}
          readReport={vi.fn()}
          tasks={
            [
              { taskId: "child", activePrimaryRun: { runId, turnId: "turn", state: "waiting_for_approval" } },
            ] as unknown as import("@dogcodes/protocol").TaskSummary[]
          }
        />
      )
    );
  await render("old");
  expect(host.textContent).not.toContain("处理审批");
  await render("live");
  await click(host.querySelector(".wf-problems button")!);
  expect(open).toHaveBeenCalledWith("child");
});
const enterText = async (value: string, selector = ".bot-composer textarea") =>
  act(async () => {
    const field = document.querySelector(selector)!;
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value")!.set!.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
const buttonNamed = (text: string) =>
  Array.from(document.querySelectorAll("button")).find(
    (b) => b.textContent?.trim() === text || b.getAttribute("aria-label") === text
  )!;

function homeClient(response: Record<string, unknown> = { text: "正在执行" }) {
  let settings = mockProfile;
  const flow = state({
    goal: "订单统计",
    projectId: "one",
    deliverable: "proposal",
    maxAttempts: 3,
    nodes: [{ ...spec, executor }],
  } as unknown as Plan);
  const items: unknown[] = [];
  const workflow = vi.fn(async (call: Record<string, unknown>): Promise<unknown> => {
    if (call.type === "changes") return { cursor: 1, rows: [flow], more: false };
    if (call.type === "control") return { ...flow, version: 2, status: (call.control as { action: string }).action === "continue" ? "active" : "paused" };
    if (call.type !== "bot") return [];
    const req = call.request as { action: string; profile: typeof settings.profile; text: string; requestId: string };
    switch (req.action) {
      case "library":
        return {skills:["review"], limited:false};
      case "runtimes":
        return { automatic: executor, choices: [executor, { providerId: "codex", installationId: "second" }] };
      case "profile":
        return settings;
      case "inbox":
        return { items, more: false, pending: false, cursor: items.length };
      case "send":
        items.push(
          { sequence: 1, at: 10, event: "bot.user", data: { text: req.text, projectId: "one" } },
          {
            sequence: 2,
            at: 11,
            event: "bot.reply",
            data: { name: "DogCodes", requestId: req.requestId, projectId: "one", response },
          },
          {
            sequence: 3,
            at: 12,
            event: "workflow.settled",
            data: { workflowId: "draft", node: "proposal", result: "succeeded", excerpt: "取消工作流" },
          }
        );
        break;
      case "save":
        settings = { version: 1, profile: req.profile };
        return settings;
      case "instruct":
        return { ...flow, version: 2 };
    }
  });
  return { workflow, flow, items, client: { workflow } as unknown as CoreClient };
}

it("keeps cancelled attempts in history while the continued step awaits a worker", () => {
  const { flow } = homeClient();
  const first = {
    number: 1, taskId: "old", inputs: [], createFingerprint: "old",
    phase: { state: "cancelled" as const }, binding: null, terminalSequence: 1,
  };
  flow.attempts.proposal = [first];
  expect(analyzeWorkflow(flow)[0].state).toBe("cancelled");
  flow.continuedAfter = { proposal: 1 };
  expect(analyzeWorkflow(flow)[0].state).toBe("waiting");
  flow.attempts.proposal.push({ ...first, number: 2, taskId: "new", phase: { state: "running" }, terminalSequence: null });
  expect(analyzeWorkflow(flow)[0].state).toBe("running");
  expect(flow.attempts.proposal[0]).toEqual(first);
});

it("continues the same cancelled run without consuming the current draft", async () => {
  const { client, workflow, flow, items } = homeClient();
  flow.status = "cancelled";
  items.push(
    { sequence: 1, at: 10, event: "bot.user", data: { requestId: "old", text: "统计近七天订单" } },
    { sequence: 2, at: 11, event: "bot.reply", data: { requestId: "old", response: { started: flow.id } } }
  );
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("尚未发送的消息");
  const button = buttonNamed("继续执行");
  expect(button.closest(".br-bar")?.textContent).toContain("已取消");
  await act(async () => { button.click(); button.click(); });
  expect(workflow.mock.calls.filter(([c]) => c.type === "control")).toEqual([
    [{ type: "control", id: flow.id, version: 1, control: { action: "continue" } }],
  ]);
  expect(workflow.mock.calls.some(([c]) => (c.request as any)?.action === "send")).toBe(false);
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("尚未发送的消息");
});

it("continues the original task from the task center when the chat is not loaded", async () => {
  const { client, workflow, flow } = homeClient();
  flow.status = "cancelled";
  const tools = document.createElement("div");
  document.body.append(tools);
  try {
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} tools={tools} onOpenTask={vi.fn()} />));
    await click(buttonNamed("任务中心"));
    await click(host.querySelector("[data-group=cancelled] .bot-center-row")!);
    await click(buttonNamed("继续执行"));
    expect(host.querySelector(".workflow-detail")).not.toBeNull();
    expect(workflow).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 1, control: { action: "continue" } });
    expect(workflow.mock.calls.some(([c]) => (c.request as any)?.action === "send")).toBe(false);
  } finally { tools.remove(); }
});

it("shows the disk wait in the chat card without offering a cancelled-run action", async () => {
  const { client, flow, items } = homeClient();
  flow.recovery = { reason: "low_disk", retryAt: 1000, count: 0 };
  items.push({ sequence: 1, at: 11, event: "bot.reply", data: { response: { started: flow.id } } });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  expect(host.querySelector(".br-bar")?.textContent).toContain("等待磁盘空间释放");
  expect(host.querySelector(".br-rerun")).toBeNull();
});

it("renders an invited Bot in the host chat and returns the next ordinary turn to the host", async () => {
  const home = homeClient();
  const guest = vi.fn();
  const workflow = async (input: any) => {
    if (input.type === "bots") return [{ id: null, name: "DogCodes" }, { id: "guest", name: "Keyvox" }];
    if (input.type !== "as_bot") return home.workflow(input);
    expect(input.botId).toBe("guest");
    const req = input.call.request;
    if (req.action === "profile") return mockProfile;
    if (req.action === "send") return guest(req);
    if (req.action === "mention_result") {
      expect(req.requestId).toBe(guest.mock.calls[0][0].requestId);
      return { question: "进度？", sequence: 10, thread: 2, pending: false, response: { text: "报告已提交" } };
    }
    throw Error(req.action);
  };
  vi.useFakeTimers();
  try {
    await act(async () => root.render(<WorkflowAssistant client={{ workflow } as CoreClient} projects={projects} onOpenTask={vi.fn()} />));
    await enterText("进度？ @Keyvox");
    await act(async () => vi.advanceTimersByTimeAsync(180));
    await click(document.querySelector(".composer-suggestions [role=option]")!);
    await click(host.querySelector(".bot-composer .composer-submit")!);
    expect(guest).toHaveBeenCalledWith(expect.objectContaining({text:"进度？"}));
    expect(host.querySelector(".bot-log .bot-exchange")?.textContent).toContain("报告已提交");
    expect(host.querySelector(".bot-empty, .composer-results")).toBeNull();
    expect(home.workflow.mock.calls.some(([c]) => (c.request as any)?.action === "send")).toBe(false);
    await enterText("继续分析");
    await click(host.querySelector(".bot-composer .composer-submit")!);
    expect(home.workflow).toHaveBeenCalledWith({type:"bot",request:expect.objectContaining({
      action:"send", text:expect.stringMatching(/^继续分析[\s\S]*报告已提交/),
    })});
    expect(guest).toHaveBeenCalledOnce();
    expect(host.querySelector(".bot-log article")?.textContent).toContain("@Keyvox");
  } finally {
    localStorage.removeItem("dogcodes.lan-mentions.bot:default:0:");
    vi.useRealTimers();
  }
});

it("starts globally, asks about a linked workflow, and renders a report without executing its text", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const project = host.querySelector(".bot-selects .project-picker-trigger")!;
  const topic = host.querySelector<HTMLButtonElement>(".bot-selects [role=combobox]");
  expect(project.textContent).toContain("由助手识别项目");
  expect(host.querySelector('.bot-composer [aria-label="上下文与记忆"]')).toBeNull();
  await change(topic!, "draft");
  expect(project.getAttribute("data-tooltip")).toBe("/one");
  await enterText("现在进度怎么样？");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({
      action: "send",
      version: 0,
      projectId: "one",
      workflowId: "draft",
      text: "现在进度怎么样？",
    }),
  });
  expect(host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")?.value).toBe("");
  expect(project.textContent).toContain("由助手识别项目");
  expect(host.querySelector(".bot-reply")?.textContent).toContain("正在执行");
  expect(host.querySelector(".bot-event")?.textContent).toContain("取消工作流");
  expect(document.querySelector("dialog")).toBeNull();
  expect(workflow.mock.calls.some(([c]) => c.type === "control")).toBe(false);
});

it.each([
  "波波虾的功能还有什么不完善的？让ChatGPT看一下。",
  "在钵钵虾项目中，订单统计在哪里？",
  "顺便看看钵钵虾项目，找两个人分头查查退货流程",
  "看看 client 哪儿没做完",
])("passes the original message to the Bot without local project matching: %s", async (text) => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText(text);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", text, projectId: null, workflowId: null }),
  });
  expect(
    workflow.mock.calls.some(([c]) => ["resolve_project", "preview", "propose", "start"].includes(String(c.type)))
  ).toBe(false);
  expect(host.querySelector(".wf-new, .wf-compose, .bot-examples")).toBeNull();
});

it("keeps permission approval in chat and starts both independent reports with one user action", async () => {
  const plan = {
    projectId: "one",
    goal: "检查功能缺口",
    deliverable: "r2",
    additionalDeliverables: ["r1"],
    nodes: ["claude-code", "kimi"].map((providerId, i) => ({
      id: "r" + (i + 1),
      executor: { providerId, installationId: providerId },
      kind: "research",
      instruction: "独立核查",
      devices: i === 0 ? ["browser", "computer"] : ["phone"],
      access: "supervised",
      inputs: [],
    })),
  } as unknown as Plan;
  const dispatch = { id: "pair", plan };
  const workflow = vi.fn(async (call: Record<string, unknown>) => {
    if (call.type === "changes") return { rows: [], cursor: 0, more: false };
    if (call.type === "start") return { ...state(plan), id: "pair" };
    if ((call.request as { action: string }).action === "profile") return mockProfile;
    return {
      items: [
        {
          sequence: 1,
          at: 0,
          event: "bot.reply",
          data: { name: "DogCodes", projectId: "two", response: { dispatch } },
        },
      ],
      cursor: 1,
      pending: false,
      more: false,
    };
  });
  await act(async () =>
    root.render(
      <WorkflowAssistant
        client={{ workflow } as unknown as CoreClient}
        projects={[projects[0]!, { ...projects[1]!, displayName: "日历" }]}
        onOpenTask={vi.fn()}
      />
    )
  );
  expect(host.querySelector(".bot-reply > small")?.textContent).toContain("钵钵虾");
  expect(host.querySelectorAll(".br-chip")).toHaveLength(2);
  expect(host.querySelector('[data-chip="r2"]')?.getAttribute("aria-label")).toContain("Kimi");
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
  const grants = host.querySelector(".br-device-grants")?.textContent;
  expect(grants).toContain("Claude Code 可以查看并操作浏览器、本机桌面");
  expect(grants).toContain("Kimi 可以查看并操作移动模拟器");
  await click(buttonNamed("允许执行"));
  expect(workflow).toHaveBeenCalledWith({ type: "start", ...dispatch });
  expect(host.querySelector(".bot-dispatch .wf-primary")).toBeNull();
});

it("confirms a natural language amendment against the exact step and workflow version", async () => {
  const { client, workflow } = homeClient({
    decision: {
      id: "draft",
      version: 1,
      control: { action: "instruct", nodeId: "proposal", text: "核对退款口径", requestId: "cmd-test" },
    },
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await change(host.querySelectorAll<HTMLButtonElement>(".bot-selects [role=combobox]")[0]!, "draft");
  await enterText("给做方案的同学捎句话，退款口径也核对下");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const payload = {
    type: "bot",
    request: expect.objectContaining({
      action: "instruct",
      version: 1,
      id: "draft",
      nodeId: "proposal",
      text: "核对退款口径",
    }),
  };
  expect(workflow).not.toHaveBeenCalledWith(payload);
  expect(document.querySelector("dialog")?.textContent).toContain("核对退款口径");
  await click(buttonNamed("确认"));
  expect(workflow).toHaveBeenCalledWith(payload);
});

it("shows tool activity and refuses a stale or replayed control proposal", async () => {
  const { client, workflow } = homeClient({
    tools: ["list_workflows", "read_report", "read_report", "control_workflow"],
    decision: { id: "draft", version: 0, control: { action: "cancel" } },
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("停掉上次那单");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(host.querySelector(".bot-reply")?.textContent).toContain("查询任务 · 读取报告");
  expect(host.querySelector<HTMLButtonElement>(".bot-reply button")?.disabled).toBe(true);
  expect(document.querySelector("dialog")).toBeNull();
  expect(workflow.mock.calls.some(([c]) => c.type === "control")).toBe(false);
});

it("saves Bot identity, instructions and a single memory preference", async () => {
  const onName = vi.fn();
  const { client, workflow } = homeClient();
  await act(async () =>
    root.render(<WorkflowAssistant onName={onName} client={client} projects={projects} onOpenTask={vi.fn()} />)
  );
  await rightClick(".bot-menu");
  await click(buttonNamed("Bot 设置"));
  await enterText("Milo", "[name=bot-name]");
  await enterText("Use Chinese", "[name=bot-instructions]");
  await click(document.querySelector("input[name=bot-memory]")!);
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: {
      action: "save",
      version: 0,
      profile: expect.objectContaining({
        name: "Milo",
        systemPrompt: "Use Chinese",
        learn: false,
        recall: false,
      }),
    },
  });
  expect(onName).toHaveBeenLastCalledWith("Milo");
});

it("keeps sharing project memory opt-in and dependent on memory", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await rightClick(".bot-menu");
  await click(buttonNamed("Bot 设置"));
  const share = () => document.querySelector<HTMLInputElement>("[name=bot-share-memory]");
  expect(share()!.checked).toBe(false);
  await click(document.querySelector("[name=bot-memory]")!);
  expect(share()).toBeNull();
  await click(document.querySelector("[name=bot-memory]")!);
  await click(share()!);
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ profile: expect.objectContaining({ shareProjectMemory: true }) }),
  });
});

it("shows which task received an ordinary message without asking for a mode", async () => {
  const { client, workflow } = homeClient({
    routed: { action: "instruct", workflowId: "draft", nodeId: "proposal", requestId: "note", queued: true },
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("订单统计里也要算退款");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const receipt = host.querySelector(".bot-routed");
  expect(receipt?.textContent).toContain("订单统计");
  expect(receipt?.textContent).toContain("已排队，等待接收");
  expect(receipt?.textContent).toContain("Antigravity");
  expect(workflow).not.toHaveBeenCalledWith(expect.objectContaining({ type: "control" }));
});

it("confirms pause for the linked workflow and returns to global scope on a new topic", async () => {
  const { client, workflow } = homeClient({ decision: { id: "draft", version: 1, control: { action: "pause" } } });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const project = host.querySelector(".bot-selects .project-picker-trigger")!;
  const topic = host.querySelector<HTMLButtonElement>(".bot-selects [role=combobox]");
  await change(topic!, "draft");
  await enterText("先让他们歇会儿，等我说继续");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const expected = { type: "control", id: "draft", version: 1, control: { action: "pause" } };
  expect(workflow).not.toHaveBeenCalledWith(expected);
  await click(buttonNamed("确认"));
  expect(workflow).toHaveBeenCalledWith(expected);
  await click(buttonNamed("新对话"));
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: expect.objectContaining({ action: "reset" }) });
  expect(project.textContent).toContain("由助手识别项目");
  expect(topic!.value).toBe("");
});

it("keeps chat scope in the memory view and treats an explicit memory as local even when it mentions agents", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await click(host.querySelector(".bot-selects .project-picker-trigger")!);
  await click(host.querySelector(".project-picker-list button")!);
  await enterText("记住：我喜欢让 Claude 和 Gemini 各自出方案");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", projectId: "one" }),
  });
  expect(workflow.mock.calls.some(([c]) => c.type === "preview")).toBe(false);
  await rightClick(".bot-menu");
  await click(buttonNamed("记忆"));
  expect(workflow).toHaveBeenCalledWith({ type: "memories", projectId: "one" });
  await click(host.querySelector(".wf-back")!);
  expect(host.querySelector(".bot-selects .project-picker-trigger")?.getAttribute("data-tooltip")).toBe("/one");
});

it("only saves the chosen Bot model and effort, preserves the draft and sends with the new profile version", async () => {
  const { client, workflow } = homeClient();
  client.availableModels = vi.fn(async () => ({
    defaultModel: "one",
    models: [
      { id: "one", label: "Model One", thinkingOptions: [{ id: "low", label: "Low" }], defaultThinking: "low" },
      {
        id: "locked",
        label: "Locked",
        unavailableReason: "access_denied",
        thinkingOptions: [],
        defaultThinking: null,
      },
    ],
  }));
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("Claude 和 Kimi 各自出方案");
  const pick = (selector: string) => click(document.querySelector<HTMLButtonElement>(selector)!);
  await pick(".bot-composer .composer-model-trigger");
  await pick('.composer-model-rail button[aria-label="Codex"]');
  await act(async () => {
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  });
  expect(workflow.mock.calls.some(([c]) => (c.request as { action?: string })?.action === "save")).toBe(false);
  await pick(".bot-composer .composer-model-trigger");
  expect(
    document.querySelector('.composer-model-rail button[aria-label="Antigravity"]')?.getAttribute("aria-pressed")
  ).toBe("true");
  await pick('.composer-model-rail button[aria-label="Codex"]');
  expect(document.querySelector<HTMLButtonElement>(".composer-model-option.unavailable")?.disabled).toBe(true);
  await pick(".composer-model-efforts button");
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: {
      action: "save",
      version: 0,
      profile: {
        ...mockProfile.profile,
        executor: { providerId: "codex", installationId: "second" },
        model: "one",
        thinking: "low",
      },
    },
  });
  expect(host.querySelector(".bot-composer .composer-model-trigger")?.textContent).toContain("Model One");
  await pick(".bot-composer .composer-submit");
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", version: 1, text: "Claude 和 Kimi 各自出方案" }),
  });
});

it("creates a named bot with defaults and a persisted portrait in one dialog", async () => {
  const {client, workflow} = homeClient();
  const onClose = vi.fn();
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!} onClose={onClose} />));
  const submit = document.querySelector<HTMLButtonElement>("dialog button[type=submit]")!;
  expect(submit.disabled).toBe(true);
  expect(document.activeElement).toBe(document.querySelector("[name=bot-name]"));
  // Permissions, takeover and memory keep their defaults until the bot's settings are opened.
  expect(document.querySelectorAll(".bot-settings :is(select, [role=switch])")).toHaveLength(0);
  expect(document.querySelectorAll(".bot-settings .composer-model-trigger")).toHaveLength(1);
  expect(document.querySelector(".bot-settings")?.textContent).not.toContain("默认自主执行并开启记忆");
  await enterText("   ", "[name=bot-name]");
  expect(submit.disabled).toBe(true);
  await enterText("  Atlas  ", "[name=bot-name]");
  expect(submit.disabled).toBe(false);
  await click(buttonNamed("更换头像"));
  const portraits = Array.from(document.querySelectorAll('dialog [role="group"][aria-label="更换头像"] button'));
  const labels = portraits.map(button => button.getAttribute("aria-label"));
  expect(labels).toHaveLength(16);
  expect(new Set(labels).size).toBe(labels.length);
  expect(labels.slice(0, 6)).toEqual(["DogCodes", "边牧", "德牧", "古牧", "澳大利亚牧羊犬", "苏格兰牧羊犬"]);
  expect(buttonNamed("柯基").getAttribute("aria-pressed")).toBe("true");
  for (const button of portraits) {
    expect(button.getAttribute("data-tooltip")).toBe(button.getAttribute("aria-label"));
  }
  await click(buttonNamed("金毛"));
  await click(submit);
  expect(onClose).toHaveBeenCalledOnce();
  expect(workflow).toHaveBeenCalledWith({type:"bot", request:{action:"save",version:0,profile:{
    ...mockProfile.profile, name:"Atlas", avatar:3, executor,
  }}});
});

it("reopens an existing sheepdog portrait and saves a different breed when editing a bot", async () => {
  const { client, workflow } = homeClient();
  const profile = { ...mockProfile.profile, avatar: 7 };
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={{ version: 3, profile }} onClose={vi.fn()} />));
  const trigger = buttonNamed("更换头像");
  await click(trigger);
  expect(buttonNamed("古牧").getAttribute("aria-pressed")).toBe("true");
  await click(buttonNamed("德牧"));
  expect(document.activeElement).toBe(trigger);
  await click(trigger);
  expect(buttonNamed("德牧").getAttribute("aria-pressed")).toBe("true");
  await click(buttonNamed("腊肠犬"));
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({ type: "bot", request: {
    action: "save", version: 3, profile: { ...profile, avatar: 15, executor },
  }});
});

it("retains the draft when the automatic coordinator is disabled", async () => {
  const { client, workflow } = homeClient();
  setAgentEnabled(executor.providerId, false);
  try {
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
    await enterText("检查代码");
    await click(host.querySelector(".composer-submit")!);
    expect(host.textContent).toContain("请指定主助手");
    expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("检查代码");
    expect(workflow).not.toHaveBeenCalledWith(expect.objectContaining({ request: expect.objectContaining({ action: "send" }) }));
  } finally {
    await act(async () => setAgentEnabled(executor.providerId, true));
  }
});

it("asks for a primary account if automatic routing is ambiguous", async () => {
  const { client, workflow } = homeClient();
  const choices = [executor, { ...executor, accountId: "acc_123" }];
  const accounts = { revision: 1, accounts: [{ ...choices[1], accountId: "acc_123", label: "工作账号", signedIn: true,
    ready: true, email: "team@example.org", plan: null, organization: null }] };
  workflow.mockResolvedValueOnce({ choices, automatic: null });
  await act(async () => root.render(<AgentAccountsContext.Provider value={accounts}>
    <BotSettings client={client} request={client.workflow!} onClose={vi.fn()} />
  </AgentAccountsContext.Provider>));
  await enterText("Atlas", "[name=bot-name]");
  const submit = document.querySelector<HTMLButtonElement>("dialog button[type=submit]")!;
  expect(submit.disabled).toBe(true);
  const trigger = document.querySelector<HTMLButtonElement>(".bot-settings .composer-model-trigger")!;
  expect(trigger.closest(".be-field")?.querySelector(".be-warn")).toBeTruthy();
  await click(trigger);
  expect(buttonNamed("Antigravity · 默认账号")).toBeTruthy();
  await click(buttonNamed("Antigravity · 工作账号"));
  expect(submit.disabled).toBe(true);
  await click(document.querySelector(".composer-model-list .composer-model-option")!);
  expect(trigger.closest(".be-field")?.querySelector(".be-warn")).toBeNull();
  expect(document.querySelector(".bot-settings")?.innerHTML).not.toContain("acc_123");
  expect(submit.disabled).toBe(false);
  await click(submit);
  expect(workflow).toHaveBeenLastCalledWith({type: "bot", request: {
    action: "save", version: 0, profile: expect.objectContaining({ executor: choices[1] }),
  }});
});

it("keeps one primary model picker and does not submit a picker search", async () => {
  const { client, workflow } = homeClient();
  const views = [{ providerId: "codex", installationId: "second", diagnostic: null, quota: {
    windows: [{ id: "five-hour", windowMinutes: 300, usedPercent: 25, resetsAtUnix: null, scope: null }],
    context: null, collectedAtUnixMs: Date.now(), staleAfterUnixMs: Date.now() + 60_000,
    planType: null, source: "native", confidence: "provider_reported", parserVersion: "test",
  } }] satisfies import("@dogcodes/protocol").QuotaSnapshotView[];
  await act(async () => root.render(<AgentQuotaContext.Provider value={views}>
    <BotSettings initial={mockProfile} client={client} request={client.workflow!} onClose={vi.fn()} />
  </AgentQuotaContext.Provider>));
  await enterText("Atlas", "[name=bot-name]");
  await click(document.querySelector(".bot-settings .composer-model-trigger")!);
  await enterText("missing", ".composer-model-search input");
  const enter = new KeyboardEvent("keydown", { key: "Enter", cancelable: true, bubbles: true });
  await act(async () => { document.querySelector(".composer-model-search input")!.dispatchEvent(enter); });
  expect(enter.defaultPrevented).toBe(true);
  const escape = new KeyboardEvent("keydown", { key: "Escape", cancelable: true, bubbles: true });
  await act(async () => { document.dispatchEvent(escape); });
  expect(escape.defaultPrevented).toBe(true);
  expect(document.querySelector("dialog .composer-model-menu")).toBeNull();
  expect(document.querySelectorAll(".bot-settings .composer-model-trigger")).toHaveLength(1);
  expect(document.querySelector("dialog")?.textContent).not.toContain("备用助手");
  const takeover = document.querySelector<HTMLButtonElement>("[name=bot-takeover]")!;
  expect(takeover.value).toBe("same_provider");
  expect(document.querySelector(".bot-settings")?.textContent).not.toContain("会交给接手的助手");
  await change(takeover, "enabled");
  // Sharing with another provider is spelled out before it is saved.
  expect(document.querySelector(".bot-settings")?.textContent).toContain("会交给接手的助手");
  expect(workflow).toHaveBeenCalledWith({type: "bot", request: {action: "library"}});
  expect(workflow).toHaveBeenCalledWith({type: "bot", request: {action: "runtimes"}});
  expect(workflow).toHaveBeenCalledTimes(2);
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({type: "bot", request: {
    action: "save", version: 0, profile: expect.objectContaining({ takeover: "enabled" }),
  }});
});

it("keeps overlapping skill refreshes separate from actual Bot save errors", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  let reads = 0;
  let failOld!: (e: unknown) => void;
  workflow.mockImplementation(async call => {
    const action = (call.request as {action: string}).action;
    if (action === "library") {
      reads++;
      if (reads === 1) return new Promise((_, reject) => { failOld = reject; });
      if (reads === 3) throw new Error("unavailable");
    }
    if (action === "save") throw new Error("bot replying");
    return api(call);
  });
  await act(async () => root.render(<StrictMode>
    <BotSettings initial={mockProfile} client={client} request={client.workflow!} onClose={vi.fn()} />
  </StrictMode>));
  expect(reads).toBe(1);
  const focus = () => act(async () => { window.dispatchEvent(new Event("focus")); });
  await focus();
  await act(async () => failOld(new Error("bot busy")));
  expect(document.querySelector("dialog [role=alert]")).toBeNull();
  expect(document.querySelector(".be-warn")).toBeNull();
  expect(document.querySelector(".be-template")?.textContent).toContain("review");
  await click(document.querySelector("dialog button[type=submit]")!);
  const saveMessage = () => document.querySelector("dialog [role=alert]")?.textContent;
  expect(saveMessage()).toBe("Bot 正在回复，请在回复结束后保存。");
  await focus();
  expect(document.querySelector(".be-warn")?.textContent).toContain("技能列表");
  await focus();
  expect(document.querySelector(".be-warn")).toBeNull();
  expect(saveMessage()).toBe("Bot 正在回复，请在回复结束后保存。");
});

it("withdraws cross-provider consent when switching agents is turned off", async () => {
  const { client, workflow } = homeClient();
  const initial = { ...mockProfile, profile: { ...mockProfile.profile, takeover: "enabled" as const } };
  await act(async () => root.render(
    <BotSettings initial={initial} client={client} request={client.workflow!} onClose={vi.fn()} />
  ));
  const takeover = document.querySelector<HTMLButtonElement>("[name=bot-takeover]")!;
  expect(takeover.value).toBe("enabled");
  await change(takeover, "off");
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({ type: "bot", request: {
    action: "save", version: 0, profile: expect.objectContaining({ takeover: "off" }),
  }});
});

it("keeps a failed edit open for retry and preserves untouched settings", async () => {
  const { client, workflow } = homeClient();
  const onClose = vi.fn();
  const profile = { ...mockProfile.profile, executor, fullAccess: true, avatar: 5, takeover: "off" as const, recall: false };
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={{ version: 7, profile }} onClose={onClose} />));
  await enterText("Leo", "[name=bot-name]");
  const submit = document.querySelector<HTMLButtonElement>("dialog button[type=submit]")!;
  workflow.mockRejectedValueOnce(new Error("offline"));
  await click(submit);
  expect(onClose).not.toHaveBeenCalled();
  expect(document.querySelector("dialog [role=alert]")?.textContent).toContain("未能保存");
  expect(document.querySelector<HTMLInputElement>("[name=bot-name]")?.value).toBe("Leo");
  await click(submit);
  expect(workflow).toHaveBeenLastCalledWith({type: "bot", request: {
    action: "save", version: 7, profile: { ...profile, name: "Leo" },
  }});
  expect(onClose).toHaveBeenCalledOnce();
});

it("folds a stored tone into the instructions without marking the bot as edited", async () => {
  const { client, workflow } = homeClient();
  const onClose = vi.fn();
  const profile = { ...mockProfile.profile, executor, persona: "简洁", systemPrompt: "审查代码" };
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={{ version: 7, profile }} onClose={onClose} />));
  expect(document.querySelector<HTMLTextAreaElement>("[name=bot-instructions]")?.value).toBe("简洁\n审查代码");
  await click(document.querySelector("dialog footer button")!);
  expect(onClose).toHaveBeenCalledOnce();
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({ type: "bot", request: {
    action: "save", version: 7, profile: { ...profile, persona: "", systemPrompt: "简洁\n审查代码" },
  }});
});

it("keeps an older restriction until a permission is chosen", async () => {
  const { client, workflow } = homeClient();
  const profile = { ...mockProfile.profile, executor, autonomy: "collaborate" as const };
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={{ version: 7, profile }} onClose={vi.fn()} />));
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({ type: "bot", request: { action: "save", version: 7, profile } });
  const choose = vi.fn();
  await act(async () => root.render(<BotPermissionPicker profile={profile} disabled={false} choose={choose} />));
  const trigger = host.querySelector<HTMLButtonElement>(".permission-trigger")!;
  expect(trigger.textContent).toContain("保留原有限制");
  await click(trigger);
  expect(host.querySelector('[role=menuitemradio][aria-checked="true"]')).toBeNull();
  await click(host.querySelector("[role=menuitemradio]")!);
  expect(choose).toHaveBeenCalledWith({ ...profile, fullAccess: false, autonomy: "develop" });
});

it("keeps chat and unsaved changes intact until discard is confirmed", async () => {
  const {client, workflow} = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("未发送的需求");
  host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")!.focus();
  await rightClick(".bot-menu");
  await click(buttonNamed("Bot 设置"));
  await enterText("名字", "[name=bot-name]");
  await click(document.querySelector("dialog footer button")!);
  await click(buttonNamed("继续编辑"));
  expect(document.querySelector<HTMLInputElement>("[name=bot-name]")?.value).toBe("名字");
  await click(document.querySelector("dialog footer button")!);
  await click(buttonNamed("放弃更改"));
  expect(document.querySelector("dialog")).toBeNull();
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("未发送的需求");
  expect(workflow).not.toHaveBeenCalledWith(expect.objectContaining({request: expect.objectContaining({action:"save"})}));
  expect(document.activeElement).toBe(host.querySelector(".bot-composer textarea"));
});

it("uses the shared picker for partial role assignments on creation and restores automatic dispatch on edit", async () => {
  const { client, workflow } = homeClient();
  const worker = { providerId: "kimi", installationId: "worker" };
  const api = workflow.getMockImplementation()!;
  workflow.mockImplementation(async call => (call.request as { action?: string })?.action === "runtimes"
    ? { automatic: executor, choices: [executor], workers: [executor, worker] } : api(call));
  client.availableModels = vi.fn(async () => ({
    defaultModel: "one",
    models: [{ id: "one", label: "Model One", thinkingOptions: [{ id: "low", label: "Low" }], defaultThinking: null }],
  }));
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!} onClose={vi.fn()} />));
  await enterText("Team", "[name=bot-name]");
  const pick = (selector: string) => click(document.querySelector<HTMLButtonElement>(selector)!);
  const trigger = '.be-role .composer-model-trigger[aria-label="开发"]';
  expect(document.querySelector(".be-role")).toBeNull();
  await click(buttonNamed("自定义"));
  expect(document.querySelectorAll(".be-role .composer-model-trigger")).toHaveLength(7);
  expect(document.querySelector('.be-role [aria-label="综合评估"]')?.textContent).toBe("主助手");
  await click(buttonNamed("方案设计"));
  expect(document.querySelectorAll(".be-specialties .be-role")).toHaveLength(3);
  await click(buttonNamed("开发"));
  expect(document.querySelectorAll(".be-specialties .be-role")).toHaveLength(7);
  await pick(trigger);
  await pick(".composer-model-rail button:last-child");
  await click(buttonNamed("Model One"));
  await pick(".composer-model-efforts button");
  expect(document.querySelector(trigger)?.textContent).toContain("低");
  expect(document.querySelector('.be-role [aria-label="前端开发"]')?.textContent).toBe("沿用开发");
  await pick("dialog button[type=submit]");
  const assignments = { implement: { executor: worker, model: "one", thinking: "low" } };
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: { action: "save", version: 0,
    profile: expect.objectContaining({ executor, assignments }) } });
  const initial = { version: 1, profile: { ...mockProfile.profile, executor, assignments } };
  await act(async () => root.render(<BotSettings key="edit" initial={initial} client={client} request={client.workflow!} onClose={vi.fn()} />));
  expect(document.querySelector(trigger)?.textContent).toContain("Model One");
  await click(buttonNamed("自动"));
  expect(document.querySelector(trigger)).toBeNull();
  await click(buttonNamed("自定义"));
  expect(document.querySelector(trigger)?.textContent).toContain("Model One");
  await pick(".be-role .be-reset");
  expect(document.querySelector(trigger)?.textContent).toBe("自动");
  await pick("dialog button[type=submit]");
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: { action: "save", version: 1,
    profile: expect.objectContaining({ executor, assignments: undefined }) } });
  const specific = { ...initial, profile: { ...initial.profile, assignments: { frontend: assignments.implement } } };
  await act(async () => root.render(<BotSettings key="specialty" initial={specific} client={client} request={client.workflow!} onClose={vi.fn()} />));
  expect(document.querySelector('.be-role [aria-label="前端开发"]')?.textContent).toContain("Model One");
  expect(document.querySelector('.be-role [aria-label="后端开发"]')?.textContent).toBe("自动");
  await pick("dialog button[type=submit]");
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: { action: "save", version: 1,
    profile: expect.objectContaining({ assignments: specific.profile.assignments }) } });
});

it("offers native default instead of automatic routing and keeps the chosen agent", async () => {
  const { client, workflow } = homeClient();
  client.availableModels = vi.fn(async () => ({
    defaultModel: "one",
    models: [
      { id: "one", label: "Model One", thinkingOptions: [{ id: "low", label: "low" }], defaultThinking: null },
    ],
  }));
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await rightClick(".bot-menu");
  await click(buttonNamed("Bot 设置"));
  const trigger = document.querySelector<HTMLButtonElement>(".bot-settings .composer-model-trigger")!;
  expect(trigger.textContent).toContain("Antigravity");
  await click(trigger);
  expect(buttonNamed("自动选择")).toBeUndefined();
  expect(buttonNamed("原生默认模型").getAttribute("aria-pressed")).toBe("true");
  await click(document.querySelector('.bot-settings .composer-model-rail [aria-label="Codex"]')!);
  expect(buttonNamed("原生默认模型").getAttribute("aria-pressed")).toBe("false");
  await click(buttonNamed("Model One"));
  await click(document.querySelector(".bot-settings .composer-model-efforts button")!);
  expect(trigger.textContent).toContain("Model One");
  expect(trigger.textContent).toContain("低");
  await click(trigger);
  expect(buttonNamed("自动选择")).toBeUndefined();
  await click(buttonNamed("原生默认模型"));
  expect(trigger.textContent).toContain("Codex");
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: { action: "save", version: 0, profile: { ...mockProfile.profile, executor: { providerId: "codex", installationId: "second" }, thinking: null } },
  });
});

it("leaves intent to the Bot while two requests are streaming", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const ids = ["alpha", "beta"];
  const items = ids.map((requestId, index) => ({
    sequence: index + 1, at: 10, event: "bot.user", data: { requestId, text: "ask " + requestId },
  }));
  workflow.mockImplementation(async call => {
    const req = call.request as { action: string } | undefined;
    if (req?.action === "send") return {};
    if (req?.action !== "inbox") return api(call);
    return { items, more: false, cursor: 2, pending: true, activeRequests: ids,
      streams: ids.map(requestId => ({ requestId, text: "answer " + requestId, orchestrator: "grok" })) };
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const rows = [...host.querySelectorAll(".bot-user, .bot-reply")];
  expect(rows.map(row => row.textContent?.match(/(ask|answer) \w+/)?.[0])).toEqual([
    "ask alpha", "answer alpha", "ask beta", "answer beta"
  ]);
  expect(host.querySelector(".bot-routing, .bot-parallel")).toBeNull();
  await enterText("只评审");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: expect.objectContaining({
    action: "send", text: "只评审", workflowId: null,
  }) });
  await enterText("检查另一个项目");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const sends = workflow.mock.calls.map(([call]) => call.request as {action: string} | undefined)
    .filter(req => req?.action === "send");
  expect(sends).toHaveLength(2);
  for (const send of sends) {
    expect(send).not.toHaveProperty("supplementTo");
    expect(send).not.toHaveProperty("independent");
    expect(send).toMatchObject({workflowId: null});
  }
});

it("keeps a correction as a draft if its request finishes before submission", async () => {
  vi.useFakeTimers();
  try {
    const { client, workflow } = homeClient();
    const api = workflow.getMockImplementation()!;
    let done = false;
    workflow.mockImplementation(async call => {
      if ((call.request as {action:string} | undefined)?.action !== "inbox") return api(call);
      return { items: done
        ? [{ sequence: 2, at: 11, event: "bot.reply", data: { requestId: "old", response: { text: "完成" } } }]
        : [{ sequence: 1, at: 10, event: "bot.user", data: { requestId: "old", text: "任务" } }],
        more: false, cursor: done ? 2 : 1, pending: !done, activeRequests: done ? [] : ["old"] };
    });
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
    await enterText("请再验证");
    done = true;
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(host.querySelector(".bot-routing")).toBeNull();
    const submit = host.querySelector<HTMLButtonElement>(".bot-composer .composer-submit")!;
    expect(submit.disabled).toBe(false);
    await click(submit);
    expect(workflow).toHaveBeenCalledWith({ type: "bot", request: expect.objectContaining({
      action: "send", text: "请再验证",
    }) });
  } finally {
    vi.useRealTimers();
  }
});

it("pairs out-of-order answers with their questions and keeps both local proposals available", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const { flow } = inlineRun(false);
  const items = ["A", "B"].map((name, i) => ({
    event: "bot.user", sequence: i + 1, at: 10, data: { requestId: name, text: "ask " + name },
  }));
  const replies = ["B", "A"].map((name, i) => ({
    event: "bot.reply", sequence: i + 3, at: 11, data: {
      requestId: name, author: { kind: "local_user" }, profileVersion: mockProfile.version,
      response: { dispatch: { id: name, plan: { ...flow.plan, goal: "plan " + name } } },
    },
  }));
  workflow.mockImplementation(async call => {
    if ((call.request as {action:string} | undefined)?.action !== "inbox") return api(call);
    return { items: [...items, ...replies], more: false, cursor: 4, pending: false };
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  expect([...host.querySelectorAll(".bot-user, .bot-reply")].map(row => row.textContent?.match(/(ask|plan) [AB]/)?.[0]))
    .toEqual(["ask A", "plan A", "ask B", "plan B"]);
  expect(host.querySelectorAll(".bot-dispatch .wf-primary")).toHaveLength(2);
});

it("streams only the active Bot answer and replaces it with one durable Markdown reply", async () => {
  vi.useFakeTimers();
  try {
    const { client, workflow } = homeClient();
    const api = workflow.getMockImplementation()!;
    const user = { event: "bot.user", sequence: 1, at: 10, data: { requestId: "current", text: "这个项目做什么？" } };
    const reply = { event: "bot.reply", sequence: 2, at: 11, data: {
      requestId: "current", name: "DogCodes", response: { text: "**天气**记录工具", orchestrator: "grok" },
    } };
    let stream = { revision: 1, requestId: "old", orchestrator: "grok", text: "旧回答", tool: "inspect_project" };
    let done = false;
    workflow.mockImplementation(async (call) => {
      const req = call.request as { action: string; after: number } | undefined;
      if (req?.action === "wait_reply") return null;
      if (req?.action !== "inbox") return api(call);
      return { items: done ? [reply] : req.after ? [] : [user], cursor: done ? 2 : 1, pending: !done, more: false, stream };
    });
    const tick = () => act(async () => { await vi.advanceTimersByTimeAsync(350); });
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
    expect(host.textContent).not.toContain("旧回答");
    stream = { ...stream, requestId: "current", text: "" };
    await tick();
    expect(host.querySelector(".bot-thinking")?.textContent).toContain("探索项目");
    expect(workflow).toHaveBeenCalledWith(expect.objectContaining({
      request: { action: "wait_reply", requestId: "current", revision: 1 },
    }));
    stream = { ...stream, revision: 2, text: "**天气**" };
    await tick();
    expect(host.querySelector(".bot-thinking")).toBeNull();
    expect(host.querySelector(".bot-reply[aria-busy=true] strong")?.textContent).toBe("天气");
    stream = { ...stream, orchestrator: "codex", text: "接手回答" };
    await tick();
    expect(host.querySelector(".bot-reply")?.textContent).toContain("Codex");
    expect(host.querySelector(".bot-reply")?.textContent).not.toContain("天气");
    done = true;
    await tick();
    expect(host.querySelectorAll(".bot-reply")).toHaveLength(1);
    expect(host.querySelector(".bot-reply")?.textContent).toContain("天气记录工具");
    expect(host.querySelector(".bot-reply[aria-busy=true]")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

it("shows only the current draft, grouping parallel steps before their consumer", async () => {
  const { render, add } = inlineRun(true, [], true);
  add("bot.user", { requestId: "current", text: "核查" });
  add("bot.plan", { requestId: "current", nodes: [{id:"old",kind:"plan",inputs:[]}] });
  add("bot.plan", { requestId: "current", nodes: [
    {id:"a",kind:"research",inputs:[]}, {id:"b",kind:"research",inputs:[]},
    {id:"c",kind:"evaluate",inputs:["a","b"]},
  ] });
  add("bot.plan", { requestId: "foreign", nodes: [] });
  await render();
  const stages = host.querySelectorAll(".br-draft li");
  expect(stages).toHaveLength(2);
  expect(stages[0].children).toHaveLength(2);
  expect(stages[1].children).toHaveLength(1);
  expect(host.textContent).not.toContain("bot.plan");
});

function inlineRun(join: boolean, otherIds: string[] = [], pending = false) {
  const nodes = ["claude-code", "kimi", "codex"].slice(0, join ? 3 : 2).map((providerId, i) => ({
    id: "n" + i,
    kind: i === 2 ? "evaluate" : "research",
    access: "supervised",
    executor: { providerId, installationId: providerId },
    instruction: "检查功能 " + i,
    inputs: i === 2 ? ["n0", "n1"] : [],
    after: [],
  }));
  const plan = {
    projectId: "one",
    goal: "功能核查",
    nodes,
    maxParallel: 2,
    maxAttempts: 3,
    deliverable: join ? "n2" : "n1",
    additionalDeliverables: join ? [] : ["n0"],
  } as unknown as Plan;
  const flow = state(plan);
  const others = otherIds.map((id) => ({ ...state(plan), id }));
  const items: unknown[] = [];
  function add(event: string, data: Record<string, unknown>) {
    items.push({ sequence: items.length + 1, at: 10, event, data });
  }
  function step(node: string, phase: Record<string, unknown>, number = 1) {
    flow.attempts[node] = [
      { number, taskId: node, phase, binding: { runId: "run", turnId: "turn" } },
    ] as unknown as Workflow["attempts"][string];
    flow.version++;
  }
  const api = vi.fn(async (call: Record<string, unknown>) => {
    if (call.type === "changes")
      return { cursor: flow.version, rows: structuredClone([flow, ...others]), more: false };
    if (call.type === "control") {
      const { action } = call.control as { action: "pause" | "resume" | "cancel" };
      const status = { pause: "paused", resume: "active", cancel: "cancelling" } as const;
      flow.version++;
      flow.status = status[action];
      return structuredClone(flow);
    }
    if (call.type === "memories") return [{ id: "m1", version: 2, kind: "note", projectId: "one", text: "退款按支付时间统计" }];
    if (call.type === "delete_memory") return {};
    if (call.type === "save_memory") return { id: call.id, version: 1 };
    if (call.type === "screenshot") return "anBlZw==";
    if (call.type === "approval_history") return [{node:"n0",attempt:1,at:10,state:"resolved"}];
    if (call.type === "answer" || call.type==="resume_test") return structuredClone(flow);
    if (call.type === "report") return "## 完整核查\n\n**完成**";
    if (call.type !== "bot") throw Error(String(call.type));
    const req = call.request as { action: string };
    if (req.action === "profile") return mockProfile;
    if (req.action === "runtimes") return { choices: [executor], automatic: executor };
    if (req.action === "start_directory") return structuredClone(flow);
    return { items, cursor: items.length, more: false, pending };
  });
  const open = vi.fn();
  const brief = async (tasks: unknown[] = []) =>
    act(async () => {
      root.render(
        <WorkflowAssistant
          client={{ workflow: api } as unknown as CoreClient}
          projects={projects}
          onOpenTask={open}
          tasks={tasks as import("@dogcodes/protocol").TaskSummary[]}
        />
      );
    });
  /** Tasks arrive folded. Most tests look at what the unfolded card holds. */
  const render = async (tasks: unknown[] = []) => {
    await brief(tasks);
    for (const toggle of host.querySelectorAll<HTMLElement>('.br-toggle[aria-expanded="false"]')) await click(toggle);
  };
  return { api, step, add, brief, render, open, flow };
}

it("shows the current project note and waits for confirmation before forgetting it", async () => {
  const { add, api, render } = inlineRun(false);
  add("bot.reply", { name: "Milo", response: { memoryChange: { action: "forget", id: "m1", version: 2, projectId: "one" } } });
  await render();
  await click(buttonNamed("删除记忆"));
  expect(document.querySelector("dialog")?.textContent).toContain("退款按支付时间统计");
  expect(api).not.toHaveBeenCalledWith(expect.objectContaining({ type: "delete_memory" }));
  await click(document.querySelector("dialog footer .app-dialog-button--danger")!);
  expect(api).toHaveBeenCalledWith({ type: "delete_memory", id: "m1", version: 2, projectId: "one", kind: "note" });
  expect(host.textContent).toContain("记忆已更新");
});

it("never applies a memory correction to a newer version", async () => {
  const { add, api, render } = inlineRun(false);
  add("bot.reply", { name: "Milo", response: {
    memoryChange: { action: "update", id: "m1", version: 1, projectId: "one", text: "按退款时间统计" },
  } });
  await render();
  await click(buttonNamed("更新记忆"));
  expect(api).toHaveBeenCalledWith({ type: "memories", projectId: "one" });
  expect(document.querySelector("dialog")).toBeNull();
  expect(api).not.toHaveBeenCalledWith(expect.objectContaining({ type: "save_memory" }));
});

it("identifies both sources and remembers the folder only after confirmation", async () => {
  const { add, api, render } = inlineRun(false);
  const directoryLink = "📁 测试后端 → /tmp/go-server";
  add("bot.reply", { name: "Milo", response: { readProjectId: "one", readDirectories: ["go-server"], directoryLink } });
  await render();
  expect(host.querySelector(".bot-reply small")?.textContent).toContain("go-server + 钵钵虾");
  expect(api).not.toHaveBeenCalledWith(expect.objectContaining({ type: "save_memory" }));
  await click(buttonNamed("记住此目录，以后允许 Bot 查阅"));
  expect(api).toHaveBeenCalledWith(expect.objectContaining({ type: "save_memory", text: directoryLink, projectId: null }));
});

it("shows the directory before starting the exact proposal by request ID", async () => {
  const { add, api, render, flow } = inlineRun(false);
  const directory = { ...projects[0], projectId: "new", displayName: "go-server", path: "/tmp/go-server" };
  const dispatch = { id: "preview", plan: { ...flow.plan, projectId: "new" }, directory };
  add("bot.reply", { name: "Milo", requestId: "r", response: { dispatch } });
  await render();
  expect(host.querySelector(".br-permission")?.textContent).toContain("确认后将此目录加入项目并执行任务 /tmp/go-server");
  await click(host.querySelector(".br-permission button")!);
  expect(api).toHaveBeenCalledWith({ type: "bot", request: { action: "start_directory", requestId: "r" } });
});

it.each([
  ["mcp_unavailable", "无法连接编排工具"],
  ["stream_interrupted", "回复中途断开"],
  ["unavailable", "这次未能获取回复"],
  ["response_format", "未能生成完整答复"],
  ["runtime_unavailable", "推理强度不可用"],
  ["project_required", "未能确定项目"],
])("keeps %s replies text-only even with memory references", async (error, expected) => {
  const { add, render } = inlineRun(true);
  add("bot.user", { requestId: "r", text: "这个项目在哪里扣积分？" });
  add("bot.reply", { requestId: "r", name: "Milo", response: {
    error, tools: ["inspect_project"], recalled: [{ id: "memo", version: 1 }],
  } });
  await render();
  const reply = host.querySelector(".bot-reply")!;
  expect(reply.querySelector('[role="alert"]')?.textContent).toContain(expected);
  expect(reply.querySelector("button")).toBeNull();
  expect(host.textContent).not.toContain("重新编辑");
});

it.each(["profile", "inbox"])("clears a transient %s error after a read-only refresh", async (action) => {
  vi.useFakeTimers();
  try {
    const { workflow } = homeClient();
    const handler = workflow.getMockImplementation()!;
    let offline = true;
    workflow.mockImplementation(async (call) => {
      if (offline && call.type === "bot" && (call.request as { action: string }).action === action)
        throw new Error("暂时离线");
      return handler(call);
    });
    const client = { workflow } as unknown as CoreClient;
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
    const alert = () => host.querySelector('.bot-home > [role="alert"]');
    expect(alert()?.textContent).toContain("暂时离线");
    expect(alert()?.querySelector("button")).toBeNull();
    offline = false;
    await act(async () => { await vi.advanceTimersByTimeAsync(5100); });
    expect(alert()).toBeNull();
    expect(workflow.mock.calls.some(([call]) => (call.request as { action?: string })?.action === "send")).toBe(false);
  } finally {
    vi.useRealTimers();
  }
});

it("keeps a failed send in the composer and never resends on refresh", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("保留这条消息");
  workflow.mockRejectedValueOnce(new Error("暂时离线"));
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const notice = host.querySelector('.bot-home > [role="alert"]')!;
  expect(notice.textContent).toContain("已保留草稿");
  expect(notice.querySelector("button")).toBeNull();
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("保留这条消息");
  const sends = () => workflow.mock.calls.filter(([call]) => (call.request as { action?: string })?.action === "send");
  expect(sends()).toHaveLength(1);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(sends()).toHaveLength(2);
  expect(sends()[0][0]).toEqual(sends()[1][0]);
  expect(host.querySelector('.bot-home > [role="alert"]')).toBeNull();
});

it.each([
  ["delivery_schema", "验收配置"],
  ["node_schema", "工具调用格式"],
  ["invalid_graph", "依赖关系"],
  [undefined, "计划未通过校验"],
])("explains planning failures without blaming missing user input (%s)", async (reason, message) => {
  const { add, render } = inlineRun(true);
  add("bot.user", { requestId: "r", text: "检查订单页面并优化" });
  add("bot.reply", {
    requestId: "r", name: "Milo",
    response: { error: "invalid_dispatch", reason, tools: ["inspect_project"] },
  });
  await render();
  const alert = host.querySelector('[role="alert"]')?.textContent;
  expect(alert).toContain(message);
  expect(alert).toContain("未派发任务");
  expect(alert).not.toContain("补充目标");
});

it("shows the lead checking a new investigation without a delivery settings panel", async () => {
  const { flow, add, render, step } = inlineRun(false);
  flow.plan.nodes[0].inputs = ["n1"];
  flow.plan.nodes.reverse();
  flow.plan.supervision = { executor: flow.plan.nodes[0].executor } as Plan["supervision"];
  flow.desk = {
    turns: 2, attention: null,
    history: [{ at: 10, wake: { ticket: 1, signal: { kind: "reports" } },
      decision: { action: "proceed", summary: "需要核查边界条件", edits: [
        { id: "n0", template: "n1", inputs: ["n1"], instruction: "核对边界" },
      ] } }],
    pending: { ticket: 2, signal: { kind: "reports" } },
  } as unknown as Workflow["desk"];
  add("workflow.started", { workflowId: flow.id });
  step("n1", { state: "succeeded" });
  step("n0", { state: "succeeded" });
  await render();
  const added = host.querySelector('[data-node="n0"] .br-change');
  expect(added?.textContent).toBe("新增");
  expect(added?.getAttribute("data-tooltip")).toBe("需要核查边界条件");
  expect(host.querySelector(".br-gate")?.textContent).toContain("核对交付内容");
  expect(host.textContent).not.toContain("隔离开发与集成");
});

it("shows the exhausted executor and its replacement on the task card", async () => {
  const { flow, add, step, render } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  step("n2", { state: "running" }, 2);
  flow.attempts.n2.unshift({
    ...flow.attempts.n2[0],
    taskId: "first",
    number: 1,
    executor: flow.plan.nodes[0].executor,
    phase: { state: "failed", reason: "quota_exhausted", retryAt: null },
  });
  await render();
  expect(host.querySelector('[data-node="n2"] .br-agent')?.textContent).toContain("Codex");
  const note = host.querySelector('[data-node="n2"] .br-switch');
  expect(note?.textContent).toBe("接替了 Claude Code");
  expect(note?.getAttribute("data-tooltip")).toBe("额度已用尽");
  expect(host.querySelector('[data-node="n2"] .br-error')).toBeNull();
});

it("shows an account change in chat without repeating the provider", async () => {
  const { add, render } = inlineRun(false);
  add("bot.reply", { name: "Milo", response: { orchestrator: "codex", takenOverFrom: "codex", text: "完成" } });
  await render();
  expect(host.textContent).toContain("Codex · 已切换账号");
  expect(host.textContent).not.toContain("Codex → Codex");
});

it.each([false, true])("keeps quota wait and recovery in the graph (restored=%s)", async (restored) => {
  const { flow, add, step, render } = inlineRun(true);
  const primary = flow.plan.nodes[0].executor;
  const backup = flow.plan.nodes[2].executor;
  const retryAt = Date.now() + 60_000;
  flow.plan.supervision = { executor: primary, takeoverExecutors: [backup] } as Plan["supervision"];
  flow.desk = {
    quotaBlocks: [{ at: 1, ticket: 1, executor: primary, until: retryAt }],
    history: (restored ? [backup, primary] : [backup]).map((coordinator, i) => ({
      at: i ? retryAt + 1 : 2, wake: { coordinator, ticket: 2 + i }, decision: { summary: "继续" },
    })),
  } as unknown as Workflow["desk"];
  add("workflow.started", { workflowId: flow.id });
  step("n0", { state: "failed", reason: "quota_exhausted", retryAt });
  if (restored) {
    const first = { ...flow.attempts.n0[0], executor: primary };
    step("n0", { state: "running" }, 2);
    flow.attempts.n0.unshift(first);
  }
  await render();
  const hub = host.querySelector(".br-hub");
  const node = host.querySelector('[data-node="n0"]');
  expect(hub?.textContent).toContain(restored ? "Claude Code · 已恢复主助手" : "Claude Code → Codex");
  expect(node?.textContent).toContain(restored ? "已自动续跑" : "等待额度恢复 · 预计重试");
  if (restored) expect(node?.textContent).not.toContain("预计重试");
  expect(node?.querySelector(".br-error")).toBeNull();
  const history = host.querySelector(".br-history");
  expect(history?.textContent).toContain("额度已用尽");
  if (restored) expect(history?.textContent).toMatch(/额度已用尽.*Claude Code → Codex.*已恢复主助手/);
});

it.each([true, false])("shows the actual coordinator and disk failure on the task card (expanded %s)", async expanded => {
  const { flow, add, render, brief } = inlineRun(true);
  flow.status = "needs_attention";
  flow.plan.supervision = { executor: flow.plan.nodes[0].executor, model: "primary-only", maxTurns: 24 } as Plan["supervision"];
  flow.desk = {
    pending: { ticket: 3, revision: 1, coordinator: flow.plan.nodes[2].executor, signal: { kind: "question" } },
    consultError: { model: "gpt-6.3-astra", reason: "backendText.installDiskFull" },
    attention: "coordinator_unavailable", deadline: Date.now() + 60000, startAt: 1, turns: 3, approved: null, imports: [], history: [],
  };
  add("workflow.started", { workflowId: flow.id });
  await (expanded ? render() : brief());
  const alert = host.querySelector('.br-team-answer [role="alert"]')?.textContent;
  expect(alert).toContain("协调 Agent · Codex · gpt-6.3-astra");
  expect(alert).toContain("磁盘空间不足");
  expect(alert).not.toContain("primary-only");
  expect(alert).not.toContain("登录");
  expect(host.querySelector('.br-team-answer input')).not.toBeNull();
});

it("shows a localized retry reason without borrowing the primary model for a takeover", async () => {
  const { flow, add, brief } = inlineRun(true);
  flow.plan.supervision = { executor: flow.plan.nodes[0].executor, model: "primary-only" } as Plan["supervision"];
  flow.desk = {
    pending: { ticket: 3, revision: 1, coordinator: flow.plan.nodes[2].executor, signal: { kind: "reports" } },
    consultError: { model: null, reason: "backendText.m83f9c5d0" }, retryConsultAt: Date.now() + 30000,
    attention: null, deadline: Date.now() + 60000, startAt: 1, turns: 3, approved: null, imports: [], history: [],
  };
  add("workflow.started", { workflowId: flow.id });
  await brief();
  const status = host.querySelector('.br-team-answer[role="status"]')?.textContent;
  expect(status).toContain("Codex · 默认模型");
  expect(status).toContain("尚未就绪");
  expect(status).toContain("自动重试时间");
  expect(host.querySelector(".br-team-answer form")).toBeNull();
});

it("uses the configured model for older failures without guessing a login problem", async () => {
  const { flow, add, brief } = inlineRun(true);
  flow.status = "needs_attention";
  flow.plan.supervision = { executor: flow.plan.nodes[2].executor, model: "lead-model" } as Plan["supervision"];
  flow.desk = { pending: null, attention: "coordinator_unavailable", deadline: 100, startAt: 1, turns: 2, approved: null, imports: [], history: [] };
  add("workflow.started", { workflowId: flow.id });
  await brief();
  const alert = host.querySelector('.br-team-answer [role="alert"]')?.textContent;
  expect(alert).toContain("Codex · lead-model");
  expect(alert).toContain("未记录具体原因");
  expect(alert).not.toContain("登录");
});

it("does not report a later consultation retry as another quota wait", async () => {
  const { flow, add, render } = inlineRun(true);
  const primary = flow.plan.nodes[0].executor;
  flow.plan.supervision = { executor: primary } as Plan["supervision"];
  flow.desk = {
    quotaBlocks: [{ at: 1, ticket: 1, executor: primary, until: 2 }],
    pending: { ticket: 3, coordinator: primary },
    retryConsultAt: 40000,
    history: [],
  } as unknown as Workflow["desk"];
  add("workflow.started", { workflowId: flow.id });
  await render();
  expect(host.querySelector(".br-hub")?.textContent).not.toContain("等待额度恢复");
});

it("keeps a task to one line and its steps until it is unfolded, and still shows what needs the user", async () => {
  const { flow, add, step, brief, open } = inlineRun(true);
  flow.plan.goal = "检查功能缺口\n1. 核对退款流程\n2. 核对权限";
  add("workflow.started", { workflowId: flow.id });
  step("n0", { state: "succeeded" });
  step("n1", { state: "failed", reason: "网络中断", retryAt: null });
  await brief();
  const card = host.querySelector(".bot-dispatch")!;
  const toggle = card.querySelector<HTMLButtonElement>(".br-toggle")!;
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(card.querySelector(".br-count")?.textContent).toBe("1/3");
  expect(Array.from(card.querySelectorAll<HTMLElement>(".br-chip"), (chip) => chip.dataset.state)).toEqual(["succeeded", "failed", "blocked"]);
  expect(card.querySelector(".br-map, .br-footer, .br-permission")).toBeNull();
  expect(card.querySelector('[data-alert="n1"]')?.textContent).toContain("网络中断");
  expect(card.querySelectorAll(".br-alerts li")).toHaveLength(1);
  // A step that ran opens its own session. One that has not is only a label.
  await click(card.querySelector<HTMLElement>('[data-chip="n0"]')!);
  expect(open).toHaveBeenCalledWith("n0", flow.id);
  expect(card.querySelector('[data-chip="n2"]')?.tagName).toBe("SPAN");
  await click(card.querySelector<HTMLElement>(".br-alerts button")!);
  expect(document.querySelector("dialog")?.textContent).toContain("功能缺口");
  await click(toggle);
  expect(card.querySelectorAll(".bot-assignment")).toHaveLength(3);
  expect(card.querySelector(".br-strip, .br-alerts")).toBeNull();
});

it("folds the steps of a large plan into a count", async () => {
  const { flow, add, brief } = inlineRun(true);
  flow.plan.nodes = Array.from({ length: 12 }, (_, i) => ({ ...flow.plan.nodes[0]!, id: "s" + i, inputs: i ? ["s" + (i - 1)] : [] }));
  flow.plan.deliverable = "s11";
  add("workflow.started", { workflowId: flow.id });
  await brief();
  expect(host.querySelectorAll("[data-chip]")).toHaveLength(7);
  await click(buttonNamed("+5"));
  expect(host.querySelectorAll(".bot-assignment")).toHaveLength(12);
});

it("adopts a finished delivery from the folded card", async () => {
  const { flow, add, brief } = inlineRun(true);
  flow.status = "completed";
  flow.plan.delivery = { base: "0".repeat(40), maxReworks: 2, candidates: false, checks: ["node"] };
  flow.delivery = { head: "a".repeat(40), directory: "/tmp/isolated", round: 1, pending: [], checking: false, ready: true,
    issue: null, revisions: [], feedback: [], checks: [] };
  add("workflow.started", { workflowId: flow.id });
  await brief();
  expect(host.querySelector(".br-status")?.textContent).toBe("待验收");
  expect(host.querySelector(".br-gate")).toBeNull();
  await click(host.querySelector<HTMLButtonElement>(".br-brief .br-adopt button")!);
  expect(document.querySelector("dialog")?.textContent).toContain("将变更应用到原项目");
});

it.each([true, false])("waits for the Bot to start its own plan and offers a start only if it did not (pending=%s)", async (pending) => {
  const { flow, add, brief, api } = inlineRun(true, [], pending);
  const dispatch = { id: "unstarted", plan: flow.plan };
  add("bot.user", { requestId: "r", text: "核查" });
  add("bot.reply", { requestId: "r", name: "Milo", response: { dispatch, autoStart: true } });
  await brief();
  const status = host.querySelector(".br-status");
  expect(host.textContent).not.toContain("允许执行");
  if (pending) {
    expect(status?.textContent).toBe("正在启动");
    expect(host.querySelector(".br-permission")).toBeNull();
  } else {
    expect(status?.textContent).toBe("未能启动");
    await click(buttonNamed("启动"));
    expect(api).toHaveBeenCalledWith({ type: "start", ...dispatch });
  }
});

it("does not silently pin new messages to the last dispatched workflow", async () => {
  const { client, workflow } = homeClient({ autoStart: true, dispatch: { id: "draft", plan: { projectId: "one", goal: "方案", nodes: [], deliverable: "" } } });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await enterText("出一份方案");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")?.value).toBe("");
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
});

it.each([true, false])("controls only the clicked card while another Bot request is pending=%s", async pending => {
  const { flow, api, add, render } = inlineRun(true, ["other"], pending);
  add("workflow.started", { workflowId: "other" });
  add("workflow.started", { workflowId: flow.id });
  await render();
  const topic = host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")!;
  await change(topic, "other");
  const bar = host.querySelector('[data-bot-run="draft"] .br-bar')!;
  const button = (text: string) => Array.from(bar.querySelectorAll("button"))
    .find((b) => (b.getAttribute("aria-label") ?? b.textContent) === text)!;
  expect(host.querySelector(".bot-composer")?.textContent).not.toMatch(/暂停|恢复|停止|取消运行|定位流程/);
  expect(host.querySelector(".bot-locate")?.textContent).toBe("定位流程");
  await click(button("暂停"));
  expect(document.querySelector("dialog")).toBeNull();
  expect(bar.querySelector(".br-confirm")?.textContent).toContain("正在执行的步骤不受影响");
  expect(api.mock.calls.some(([call]) => call.type === "control")).toBe(false);
  await click(button("确认暂停"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 1, control: { action: "pause" } });
  expect(host.querySelector('[data-bot-run="other"] .br-pause')?.getAttribute("data-tooltip")).toBe("暂停");
  expect(topic.value).toBe("other");
  await click(button("恢复"));
  await click(button("确认恢复"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 2, control: { action: "resume" } });
  await click(button("停止"));
  await click(button("取消"));
  expect(bar.querySelector(".br-confirm")).toBeNull();
  await click(button("停止"));
  await click(button("确认停止"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 3, control: { action: "cancel" } });
  expect(bar.querySelector(".br-controls")).toBeNull();
  expect(api.mock.calls.filter(([call]) => call.type === "control")).toHaveLength(3);
});

it("drops a stale confirmation and removes controls after completion", async () => {
  const { flow, api, step, add, render } = inlineRun(false);
  add("workflow.started", { workflowId: flow.id });
  await render();
  await click(buttonNamed("停止"));
  expect(buttonNamed("确认停止")).toBeTruthy();
  flow.status = "needs_attention";
  step("n0", { state: "failed", reason: "中断" });
  await render();
  expect(buttonNamed("确认停止")).toBeUndefined();
  expect(buttonNamed("暂停")).toBeUndefined();
  expect(buttonNamed("停止")).toBeTruthy();
  flow.status = "completed";
  step("n0", { state: "succeeded" }, 2);
  step("n1", { state: "succeeded" });
  await render();
  expect(host.querySelector(".br-controls")).toBeNull();
  expect(api.mock.calls.some(([call]) => call.type === "control")).toBe(false);
});

it("keeps both forks when the plan feeds reviewers across the implementation stage", async () => {
  const { flow, api, add, render } = inlineRun(true);
  const { plan } = flow;
  function node(
    id: string,
    providerId: string,
    kind: Plan["nodes"][number]["kind"],
    inputs: string[] = []
  ): Plan["nodes"][number] {
    return {
      ...plan.nodes[0],
      id,
      kind,
      executor: { providerId, installationId: providerId },
      inputs,
      access: kind === "implement" ? "write" : "supervised",
    };
  }
  plan.nodes = [
    node("ux", "antigravity", "evaluate"),
    node("ui", "claude-code", "evaluate"),
    node("plan", "codex", "plan", ["ux", "ui"]),
    node("code", "claude-code", "implement", ["plan"]),
    node("a", "grok", "review", ["plan", "code"]),
    node("b", "kimi", "review", ["plan", "code"]),
    node("summary", "codex", "evaluate", ["a", "b"]),
  ];
  plan.deliverable = "summary";
  add("bot.reply", { name: "Milo", response: { dispatch: { id: "preview", plan }, orchestrator: "codex" } });
  await render();
  const card = host.querySelector(".bot-dispatch")!;
  expect(card.textContent).toContain("5 个阶段 · 7 个步骤");
  expect(
    Array.from(card.querySelectorAll(".br-stage"), (row) => row.querySelectorAll(".bot-assignment").length)
  ).toEqual([2, 1, 1, 2, 1]);
  expect(card.querySelectorAll(".br-map > .br-links")).toHaveLength(6);
  const direct = Array.from(
    card.querySelectorAll("g[data-from][data-to]:not([data-via])"),
    (edge) => edge.getAttribute("data-from") + "→" + edge.getAttribute("data-to")
  );
  expect(direct).toEqual(["ux→plan", "ui→plan", "plan→code", "code→a", "code→b", "a→summary", "b→summary"]);
  for (const reviewer of ["a", "b"]) {
    const side = 'g[data-from="plan"][data-to="' + reviewer + '"][data-via="side"]';
    expect(card.querySelectorAll(side)).toHaveLength(3);
    expect(card.querySelector('[data-stage="3"] .br-rail ' + side)).toBeTruthy();
    expect(card.querySelector('[data-node="' + reviewer + '"] .br-via')?.textContent).toContain(
      "沿用 02 · Codex 规划"
    );
  }
  expect(card.querySelector(".wf-primary")).toBeTruthy();
  expect(api.mock.calls.some(([call]) => call.type === "start")).toBe(false);
});

it("distinguishes an ordering constraint from a report and routes early deliverables to collection", async () => {
  const { flow, add, render } = inlineRun(true);
  const { plan } = flow;
  plan.nodes[2].after = ["n0"];
  plan.nodes[2].inputs = ["n1"];
  plan.nodes.push({ ...plan.nodes[2], id: "final", after: [], inputs: ["n2"] });
  plan.deliverable = "final";
  plan.additionalDeliverables = ["n0"];
  add("bot.reply", { name: "Milo", response: { dispatch: { id: "preview", plan } } });
  await render();
  const card = host.querySelector(".bot-dispatch")!;
  expect(card.querySelector('g[data-from="n0"][data-to="n2"][data-order]')).toBeTruthy();
  expect(card.querySelector('g[data-from="n1"][data-to="n2"][data-order]')).toBeNull();
  expect(card.querySelector('[data-node="n2"] .br-meta')?.textContent).toContain(
    "接收 Kimi · 依赖 Claude Code"
  );
  const early = 'g[data-from="n0"][data-via="side"]:not([data-to])';
  expect(card.querySelectorAll(early)).toHaveLength(5);
  expect(card.querySelectorAll(".br-rail " + early)).toHaveLength(2);
  expect(card.querySelectorAll(".br-map > .br-links " + early)).toHaveLength(3);
});

it("updates an auto-start in place from fork to join and reads only the selected attempt as Markdown", async () => {
  const { flow, api, step, add, render } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  add("bot.reply", { name: "Milo", response: { started: flow.id, orchestrator: "codex" } });
  step("n0", { state: "succeeded" });
  step("n1", { state: "running" });
  add("workflow.settled", {
    workflowId: flow.id,
    node: "n0",
    attempt: 1,
    result: "succeeded",
    excerpt: "## 已交付",
  });
  await render();
  const card = host.querySelector(".bot-dispatch")!;
  expect(host.querySelectorAll(".bot-dispatch")).toHaveLength(1);
  expect(host.querySelector(".bot-event")).toBeNull();
  expect(card.querySelectorAll(".br-stage")).toHaveLength(2);
  expect(card.querySelector(".br-stage")!.querySelectorAll(".bot-assignment")).toHaveLength(2);
  expect(card.textContent).toContain("等待 Kimi");
  expect(card.textContent).toContain("已接收 1 / 2");
  expect(card.querySelector(".br-current")).toBeTruthy();
  expect(card.querySelector(".br-reports")).toBeNull();
  step("n1", { state: "succeeded" });
  step("n2", { state: "succeeded" }, 2);
  flow.status = "completed";
  add("workflow.settled", {
    workflowId: flow.id,
    node: "n2",
    attempt: 1,
    result: "succeeded",
    excerpt: "旧版",
  });
  add("workflow.settled", {
    workflowId: flow.id,
    node: "n2",
    attempt: 2,
    result: "succeeded",
    excerpt: "## 评估结果",
  });
  await render();
  expect(host.querySelector(".bot-dispatch")).toBe(card);
  expect(card.querySelector(".br-count")?.textContent).toBe("3/3");
  expect(card.querySelector(".br-current")).toBeNull();
  expect(card.querySelector(".br-reports h2")?.textContent).toBe("评估结果");
  expect(card.textContent).not.toContain("旧版");
  expect(api.mock.calls.some(([c]) => c.type === "report")).toBe(false);
  await click(card.querySelector<HTMLElement>(".br-reports button")!);
  expect(api).toHaveBeenCalledWith({ type: "report", id: flow.id, nodeId: "n2", attempt: 2 });
  expect(card.querySelector(".br-full strong")?.textContent).toBe("完成");
  expect(host.querySelector(".bot-composer")).toBeTruthy();
});

it("retries a failed read from the report header without adding a button below the error", async () => {
  const { flow, api, add, step, render } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  for (const node of ["n0", "n1", "n2"]) step(node, { state: "succeeded" });
  flow.status = "completed";
  add("workflow.settled", { workflowId: flow.id, node: "n2", attempt: 1, result: "succeeded", excerpt: "摘要" });
  await render();
  const trigger = host.querySelector<HTMLButtonElement>(".br-reports .br-report-trigger")!;
  api.mockRejectedValueOnce(new Error("暂时离线"));
  await click(trigger);
  expect(host.querySelector(".br-reports [role=alert]")?.textContent).toContain("暂时离线");
  expect(host.querySelectorAll(".br-reports button")).toHaveLength(1);
  expect(trigger.textContent).toContain("重试");
  await click(trigger);
  expect(host.querySelector(".br-reports [role=alert]")).toBeNull();
  expect(host.querySelector(".br-full strong")?.textContent).toBe("完成");
});

function singleInvestigation() {
  const run = inlineRun(false);
  const { flow, add } = run;
  const node = flow.plan.nodes[0];
  node.executor = { providerId: "codex", installationId: "test" };
  node.access = "read_only";
  flow.plan.nodes = [node];
  flow.plan.deliverable = node.id;
  flow.plan.additionalDeliverables = [];
  add("bot.reply", { name: "Milo", response: { dispatch: { id: flow.id, plan: flow.plan } } });
  return run;
}

it("folds a single investigation into one row and keeps the answer visible", async () => {
  const { flow, step, add, brief, api, open } = singleInvestigation();
  step("n0", { state: "succeeded" });
  flow.status = "completed";
  add("bot.summary", { workflowId: flow.id, text: "**结论** 已核实" });
  await brief();
  const row = host.querySelector(".br-research")!;
  const toggle = row.querySelector<HTMLButtonElement>(".br-toggle")!;
  expect(toggle.textContent).toContain("Codex");
  expect(toggle.textContent).toContain("已完成项目调研");
  expect(row.textContent).not.toContain(flow.plan.goal);
  expect(row.querySelector(".br-strip, .br-reports, .br-footer")).toBeNull();
  expect(host.querySelector(".br-synthesis strong")?.textContent).toBe("结论");
  await click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(row.querySelector(".br-about")?.textContent).toContain(flow.plan.goal);
  expect(row.querySelector(".br-map")).toBeNull();
  expect(row.querySelector(".br-history")).toBeTruthy();
  await click(row.querySelector(".br-project button")!);
  expect(open).toHaveBeenCalledWith("n0", flow.id);
  expect(api).not.toHaveBeenCalledWith(expect.objectContaining({ type: "report" }));
  await click(row.querySelector(".br-report-trigger")!);
  expect(row.querySelector(".br-full h2")?.textContent).toBe("完整核查");
  await click(toggle);
  expect(row.querySelector(".br-report")).toBeNull();
  expect(host.querySelectorAll(".br-synthesis")).toHaveLength(1);
});

it("keeps supervised research controls inline while running and paused", async () => {
  const { flow, step, brief } = singleInvestigation();
  flow.plan.nodes[0].access = "supervised";
  step("n0", { state: "running" });
  await brief();
  const bar = host.querySelector(".br-research .br-bar")!;
  expect(bar.textContent).toContain("正在调研项目");
  expect(bar.querySelector(".br-cancel")).toBeTruthy();
  await click(bar.querySelector(".br-pause")!);
  await click(bar.querySelector(".br-confirm .br-pause")!);
  expect(host.querySelector(".br-research .br-resume")).toBeTruthy();
});

it.each(["write", "review", "device", "fullAccess", "attention", "retry"])(
  "keeps the full workflow for a single step requiring %s", async kind => {
    const { flow, step, brief } = singleInvestigation();
    const node = flow.plan.nodes[0];
    if (kind === "write") node.access = "write";
    if (kind === "review") node.kind = "review";
    if (kind === "device") node.devices = ["computer"];
    if (kind === "fullAccess") flow.plan.fullAccess = true;
    if (kind === "attention") flow.status = "needs_attention";
    if (kind === "retry") step("n0", { state: "failed", reason: "dispatch_not_accepted" });
    await brief();
    expect(host.querySelector(".br-research")).toBeNull();
    expect(host.querySelector(".br-strip")).toBeTruthy();
    await click(host.querySelector(".br-toggle")!);
    expect(host.querySelector(".br-map")).toBeTruthy();
  }
);

it("attaches a completed Bot synthesis to its task without repeating the request", async () => {
  const { flow, add, step, render } = inlineRun(false);
  add("bot.reply", { name: "Milo", response: { dispatch: { id: flow.id, plan: flow.plan } } });
  for (const node of ["n0", "n1"]) step(node, { state: "succeeded" });
  flow.status = "completed";
  add("bot.summary", { workflowId: flow.id, text: "**结论** 已核实" });
  await render();
  expect(host.querySelectorAll(".br-synthesis")).toHaveLength(1);
  expect(host.querySelector(".br-synthesis strong")?.textContent).toBe("结论");
  expect(host.textContent).not.toContain("请助手汇总");
});

it("keeps independent results together and only drafts a request for synthesis", async () => {
  const { flow, api, add, step, render } = inlineRun(false);
  add("bot.reply", { name: "Milo", response: { dispatch: { id: flow.id, plan: flow.plan } } });
  add("workflow.started", { workflowId: flow.id });
  for (const node of ["n0", "n1"]) {
    step(node, { state: "succeeded" });
    add("workflow.settled", {
      workflowId: flow.id,
      node,
      attempt: 1,
      result: "succeeded",
      excerpt: "**发现** " + node,
    });
  }
  flow.status = "completed";
  await render();
  expect(host.querySelectorAll(".br-reports .br-report")).toHaveLength(2);
  expect(host.querySelectorAll(".bot-dispatch")).toHaveLength(1);
  expect(host.querySelector(".bot-dispatch .wf-primary")).toBeNull();
  await click(buttonNamed("请助手汇总"));
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toContain("所有最终报告");
  expect(host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")?.value).toBe(flow.id);
  expect(
    api.mock.calls.some(([c]) => c.type === "start" || (c.request as { action?: string })?.action === "send")
  ).toBe(false);
});

it("only offers matching approvals and shows a blocked handoff and retry without navigating", async () => {
  const { flow, api, step, add, render, open } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  step("n0", { state: "running" });
  const task = (runId: string) => [
    { taskId: "n0", activePrimaryRun: { runId, turnId: "turn", state: "waiting_for_approval" } },
  ];
  await render(task("old"));
  expect(buttonNamed("处理审批")).toBeUndefined();
  await render(task("run"));
  await click(buttonNamed("处理审批"));
  expect(open).toHaveBeenCalledWith("n0", flow.id);
  flow.status = "needs_attention";
  step("n0", { state: "failed", reason: "网络中断" });
  await render();
  expect(host.querySelector(".br-error")?.textContent).toContain("网络中断");
  expect(host.querySelector('[data-state="blocked"]')?.textContent).toContain("Claude Code");
  await click(buttonNamed("重试"));
  expect(document.body.textContent).toContain("旧进程");
  expect(api.mock.calls.some(([c]) => c.type === "control")).toBe(false);
});

it("shows integration evidence in chat and discards stale node states when work is reassigned", async () => {
  const { flow, add, render, step } = inlineRun(true);
  flow.plan.delivery = {base:"0".repeat(40),maxReworks:2,candidates:false,checks:["node"]};
  flow.plan.nodes[0].kind = "implement";
  flow.plan.nodes[1].kind = "test";
  flow.plan.nodes[2].kind = "review";
  flow.delivery = {
    head:"1".repeat(40),directory:"/private/tests",round:2,pending:["n0","n1","n2"],checking:false,
    ready:false,issue:null,revisions:[],feedback:["积分不正确"],
    checks:[{command:"node --test",round:1,at:10,head:"1".repeat(40),exit:1,check:"node",definition:"v1",environment:"CI",output:"expected 42"}]
  };
  step("n0",{state:"succeeded"});
  add("workflow.started",{workflowId:flow.id});
  await render();
  expect(host.querySelector(".br-gate")?.textContent).toContain("返工 1 / 2");
  expect(host.querySelector(".br-gate")?.textContent).toContain("积分不正确");
  expect(host.querySelector(".br-gate")?.textContent).toContain("expected 42");
  expect(host.querySelector(".br-checks summary")?.textContent).not.toContain("本轮通过");
  expect(host.querySelector(".br-count")?.textContent).toBe("0/3");
  expect(host.querySelector(".br-gate")?.textContent).not.toContain("待验收");
});

it("requires explicit confirmation before applying a verified revision from the chat card", async () => {
  const { flow, add, render, api } = inlineRun(true);
  flow.plan.delivery = { base: "0".repeat(40), maxReworks: 2, candidates: false, checks: ["node"] };
  const head = "a".repeat(40);
  flow.status = "completed";
  flow.delivery = {
    head, directory: "/tmp/isolated", round: 1, pending: [], checking: false, ready: true,
    issue: null, revisions: [], feedback: [], checks: [],
  };
  add("workflow.started", { workflowId: flow.id });
  await render();
  await click(host.querySelector<HTMLButtonElement>(".br-adopt button")!);
  expect(api.mock.calls.some(([call]) => call.type === "adopt_delivery")).toBe(false);
  expect(document.body.textContent).toContain("不会提交或推送");
  const action = Array.from(document.querySelectorAll<HTMLButtonElement>("dialog button"))
    .find((b) => b.textContent?.includes("采纳到原项目"));
  await click(action!);
  expect(api).toHaveBeenCalledWith({ type:"adopt_delivery", id:flow.id, version:flow.version, head });
});

it("previews the pinned patch and asks before undoing only that local application", async () => {
  const { flow, add, render, api } = inlineRun(true);
  flow.plan.delivery = { base: "0".repeat(40), maxReworks: 2, candidates: false, checks: ["node"] };
  const head = "d".repeat(40);
  flow.status = "completed";
  flow.delivery = {
    head, adopted: head, directory: "/tmp/isolated", round: 1, pending: [], checking: false, ready: true,
    issue: null, revisions: [], feedback: [], checks: [],
  };
  add("workflow.started", { workflowId: flow.id });
  await render();
  await click(host.querySelector<HTMLButtonElement>(".br-adopt button")!);
  expect(document.body.textContent).toContain("关联项目和远端保持不变");
  expect(document.querySelector("dialog summary")?.textContent).toContain("dddddddd");
  expect(api.mock.calls.some(([call]) => call.type === "undo_adoption")).toBe(false);
  await click(Array.from(document.querySelectorAll<HTMLButtonElement>("dialog button"))
    .find((b) => b.textContent?.includes("撤销采纳"))!);
  expect(api).toHaveBeenCalledWith({ type:"undo_adoption", id:flow.id, version:flow.version, head });
});

it("keeps sidebar selections and status queries scoped to the chosen bot", async () => {
  const bot = {id:"other", name:"Inspector"};
  const open = vi.fn();
  const workflow = vi.fn(async call => call.type === "bots"
    ? [{id:null,name:"DogCodes"},bot] : {rows:[],cursor:0,more:false});
  await act(async () => root.render(<BotEntry client={{workflow} as unknown as CoreClient}
    name={bot.name} onName={vi.fn()} active selected={bot.id} open={open} openChat={vi.fn()} openMemory={vi.fn()} create={vi.fn()} />));
  expect(host.querySelectorAll(".bot-entry")).toHaveLength(2);
  const active=host.querySelector<HTMLButtonElement>(".bot-entry[aria-current=page]")!;
  expect(active.textContent).toContain(bot.name);
  await click(active);
  expect(open).toHaveBeenCalledWith(bot);
  expect(workflow).toHaveBeenCalledWith({type:"as_bot",botId:bot.id,call:{type:"changes",after:0}});
});

it("offers each Bot's actions from its sidebar row without opening it", async () => {
  const bot = { id: "other", name: "Inspector" };
  const profile = { ...mockProfile.profile, executor, name: "Inspector" };
  let busy = false;
  const workflow = vi.fn(async (call: Record<string, unknown>): Promise<unknown> => {
    if (call.type === "bots") return [{ id: null, name: "DogCodes" }, bot];
    const inner = (call.type === "as_bot" ? call.call : call) as { type: string; request?: { action: string } };
    if (inner.type === "changes") return { rows: [], cursor: 0, more: false };
    switch (inner.request?.action) {
      case "profile": return { version: 3, profile };
      case "runtimes": return { automatic: executor, choices: [executor] };
      case "library": return { skills: [], limited: false };
      case "save": return { version: 4, profile };
      case "home": if (busy) throw "bot busy"; return null;
    }
    return null;
  });
  const open = vi.fn(), openChat = vi.fn(), openMemory = vi.fn();
  const client = { workflow } as unknown as CoreClient;
  const renderSidebar = () => act(async () => root.render(<BotEntry client={client} name="DogCodes" onName={vi.fn()}
    active selected={null} open={open} openChat={openChat} openMemory={openMemory} create={vi.fn()} />));
  await renderSidebar();
  const other = ".bot-row:last-of-type";
  const labels = () => Array.from(document.querySelectorAll(".context-menu [role=menuitem]"), item => item.textContent);
  await rightClick(other);
  expect(labels()).toEqual(["新对话", "Bot 设置", "记忆", "打开 Bot 文件夹", "导出模板"]);
  await click(buttonNamed("记忆"));
  expect(openMemory).toHaveBeenCalledWith(bot);
  await click(buttonNamed("Inspector 的操作"));
  await click(buttonNamed("新对话"));
  expect(openChat).toHaveBeenCalledWith(bot);

  busy = true;
  await rightClick(other);
  await click(buttonNamed("打开 Bot 文件夹"));
  expect(document.querySelector(".context-menu [role=alert]")?.textContent).toBe("Bot 正在处理其他操作，请稍后再试。");

  await click(buttonNamed("Bot 设置"));
  expect(document.querySelector<HTMLInputElement>("[name=bot-name]")?.value).toBe("Inspector");
  await renderSidebar();
  expect(workflow.mock.calls.filter(([call]) =>
    (call.call as {request?: {action?: string}} | undefined)?.request?.action === "library")).toHaveLength(1);
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenCalledWith({ type: "as_bot", botId: "other",
    call: { type: "bot", request: { action: "save", version: 3, profile } } });
  expect(document.querySelector("dialog")).toBeNull();
  expect(open).not.toHaveBeenCalled();
});

it("starts a new chat or opens memories when the sidebar asks", async () => {
  const { client, workflow } = homeClient();
  const onCommand = vi.fn();
  const show = (command?: { kind: "chat" | "memory" }) => act(async () => root.render(
    <WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} command={command} onCommand={onCommand} />));
  const resets = () => workflow.mock.calls.filter(([call]) => (call.request as { action?: string })?.action === "reset");
  await show({ kind: "memory" });
  expect(host.querySelector(".wf-memory")).not.toBeNull();
  expect(onCommand).toHaveBeenCalledTimes(1);
  await show();
  await show({ kind: "chat" });
  expect(host.querySelector(".wf-memory")).toBeNull();
  // An empty chat already is a new one.
  expect(onCommand).toHaveBeenCalledTimes(2);
  expect(resets()).toHaveLength(0);
  await show();
  await enterText("第一条");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  await vi.waitFor(async () => { await act(async () => {}); expect(host.querySelector(".bot-user")).not.toBeNull(); });
  await show({ kind: "chat" });
  expect(resets()).toHaveLength(1);
});

it("shows each bot's purpose and main agent icon in the sidebar subtitle", async () => {
  const profiles: Record<string, Record<string, unknown>> = {
    default: {
      name: "牧羊犬",
      persona: "",
      systemPrompt: "负责架构评审\n与代码质量把关",
      executor: { providerId: "claude-code", installationId: "ins_claude" },
      model: "claude-sonnet-4-6",
      learn: true,
      recall: true,
    },
    helper: {
      name: "办公帮手",
      persona: "",
      systemPrompt: "",
      executor: { providerId: "grok", installationId: "ins_grok" },
      model: "grok-4.7",
      learn: true,
      recall: true,
    },
    auto: {
      name: "自动助手",
      persona: "",
      systemPrompt: "",
      executor: null,
      model: null,
      learn: true,
      recall: true,
    },
  };
  const workflow = vi.fn(async (call: Record<string, unknown>) => {
    if (call.type === "bots") {
      return [
        { id: null, name: "牧羊犬" },
        { id: "helper", name: "办公帮手", avatar: 2 },
        { id: "auto", name: "自动助手", avatar: 3 },
      ];
    }
    if (call.type === "bot" && (call.request as { action?: string })?.action === "runtimes") {
      return {
        choices: [
          { providerId: "codex", installationId: "ins_codex" },
          { providerId: "claude-code", installationId: "ins_claude" },
          { providerId: "grok", installationId: "ins_grok" },
        ],
        automatic: { providerId: "codex", installationId: "ins_codex" },
      };
    }
    if (call.type === "bot" && (call.request as { action?: string })?.action === "profile") {
      return { version: 1, profile: profiles.default };
    }
    if (call.type === "as_bot") {
      const inner = call.call as Record<string, unknown>;
      if (inner.type === "bot" && (inner.request as { action?: string })?.action === "profile") {
        return { version: 1, profile: profiles[String(call.botId)] };
      }
    }
    return { rows: [], cursor: 0, more: false };
  });
  await act(async () =>
    root.render(
      <BotEntry
        openChat={vi.fn()}
        openMemory={vi.fn()}
        client={{ workflow } as unknown as CoreClient}
        name="牧羊犬"
        onName={vi.fn()}
        active
        selected={null}
        open={vi.fn()}
        create={vi.fn()}
      />
    )
  );
  const rows = Array.from(host.querySelectorAll<HTMLButtonElement>(".bot-entry"));
  expect(rows).toHaveLength(3);
  expect(rows[0].querySelector(".bot-entry-summary")?.textContent).toBe("负责架构评审 与代码质量把关");
  expect(rows[0].querySelector("small .agent-icon.agent-claude-code")).not.toBeNull();
  expect(rows[1].querySelector(".bot-entry-summary")?.textContent).toBe("grok-4.7");
  expect(rows[1].querySelector("small .agent-icon.agent-grok")).not.toBeNull();
  expect(rows[2].querySelector(".bot-entry-summary")?.textContent).toBe("Codex");
  expect(rows[2].querySelector("small .agent-icon.agent-codex")).not.toBeNull();
  expect(host.textContent).not.toContain("全局助手");

  profiles.helper = { ...profiles.helper, systemPrompt: "整理会议纪要与周报" };
  await act(async () => {
    window.dispatchEvent(new Event("dogcodes:bot-profile"));
  });
  expect(host.querySelectorAll(".bot-entry")[1].querySelector(".bot-entry-summary")?.textContent).toBe("整理会议纪要与周报");
});

it("applies linked revisions only when checked in the confirmation dialog",async()=>{
  const {flow,add,render,api}=inlineRun(true);
  const head="a".repeat(40), linked="b".repeat(40);
  flow.status="completed";
  flow.plan.delivery={base:"0".repeat(40),maxReworks:2,candidates:false,checks:["node"]};
  flow.plan.supervision={executor:flow.plan.nodes[0].executor,model:null,criteria:[],
    maxTurns:24,maxStarts:32,maxMinutes:240,stallMinutes:10,delayMinutes:0,
    companions:[{id:"related",plan:{...flow.plan,goal:"关联接口",projectId:"two"}}]};
  flow.desk={deadline:1,startAt:1,pending:null,attention:null,turns:2,approved:head,history:[],
    imports:[{id:"related",head:linked,summary:"ok"}]};
  flow.delivery={head,directory:"/tmp/isolated",round:1,pending:[],checking:false,ready:true,
    issue:null,revisions:[],feedback:[],checks:[]};
  add("workflow.started",{workflowId:flow.id});
  await render();
  await click(host.querySelector<HTMLButtonElement>(".br-adopt button")!);
  const option=document.querySelector<HTMLInputElement>("dialog input[type=checkbox]")!;
  expect(option.checked).toBe(false);
  await click(option);
  expect(document.querySelector("dialog")!.textContent).toContain("关联接口");
  expect(api.mock.calls.some(([call])=>call.type==="adopt_group")).toBe(false);
  await click(Array.from(document.querySelectorAll<HTMLButtonElement>("dialog button"))
    .find(b=>b.textContent?.includes("采纳到原项目"))!);
  expect(api).toHaveBeenCalledWith({type:"adopt_group",id:flow.id,version:flow.version,head});
});

it("shows decisions and submits a versioned answer from the inline team card",async()=>{
  const {flow,add,render,api}=inlineRun(true);
  flow.status="needs_attention";
  flow.plan.revision=2;
  flow.plan.delivery={base:"0".repeat(40),maxReworks:2,candidates:false,checks:["node","acceptance"]};
  flow.plan.supervision={executor:flow.plan.nodes[0].executor,model:null,criteria:[{kind:"contract",label:"积分余额"}],
    maxTurns:24,maxStarts:32,maxMinutes:240,stallMinutes:10,companions:[],delayMinutes:0};
  flow.desk={deadline:Date.now()+60000,startAt:1,pending:null,attention:"余额要保留小数吗？",turns:2,imports:[],approved:null,
    history:[{at:10,wake:{ticket:1,revision:1,signal:{kind:"reports"}},decision:{summary:"补充分录",action:"proceed",
      owners:[],messages:{n0:"使用 balance"},evidence:[],edits:[{id:"ledger",template:"n0",before:"n1",instruction:"新增流水"}]}}]};
  flow.plan.nodes.splice(1,0,{...flow.plan.nodes[0],id:"ledger",inputs:["n0"]});
  flow.plan.nodes[2].inputs=["ledger"];
  add("workflow.started",{workflowId:flow.id});
  await render();
  const change=host.querySelector('[data-node="ledger"] .br-change');
  expect(change?.textContent).toBe("新增");
  expect(change?.getAttribute("data-tooltip")).toBe("补充分录");
  const panel=host.querySelector(".br-team")!;
  expect(panel.textContent).toContain("余额要保留小数吗？");
  expect(panel.textContent).toContain("补充分录");
  expect(panel.textContent).toContain("使用 balance");
  expect(panel.textContent).toContain("积分余额");
  expect(panel.textContent).not.toMatch(/DC01|n0|ledger/);
  expect(panel.textContent).not.toContain("待验收");
  await enterText("只保留整数",".br-team-answer input");
  await click(buttonNamed("回复并继续"));
  expect(api).toHaveBeenCalledWith({type:"answer",id:flow.id,version:flow.version,reply:"只保留整数"});
});

it("retrieves evidence only when expanded and binds it to the failed revision", async () => {
  const { flow, add, render, api } = inlineRun(true);
  flow.plan.delivery = { base: "0".repeat(40), maxReworks: 2, candidates: false, checks: ["acceptance"], uiRuntime: "android" };
  const head = "1".repeat(40);
  flow.delivery = {
    head: "2".repeat(40), directory: "/private/tests", round: 2, pending: [], checking: false,
    ready: false, issue: null, revisions: [], feedback: [],
    checks: [{ command: "DogCodes acceptance", round: 1, at: 10, head, exit: 1, check: "acceptance",
      definition: "v1", environment: "CI", output: "expected Settings", screenshots: { DC01: "b".repeat(64) } }],
  };
  add("workflow.started", { workflowId: flow.id });
  await render();
  expect(host.querySelector(".br-gate")?.textContent).toContain("Phone Use");
  expect(api.mock.calls.some(([call]) => call.type === "screenshot")).toBe(false);
  const evidence = host.querySelector<HTMLDetailsElement>(".br-screenshot")!;
  await act(async () => {
    evidence.open = true;
    evidence.dispatchEvent(new Event("toggle"));
  });
  expect(api).toHaveBeenCalledWith({ type: "screenshot", id: flow.id, head, round: 1, tag: "DC01" });
  expect(evidence.querySelector("img")?.src).toBe("data:image/jpeg;base64,anBlZw==");
});

it("discloses automatic UI actions and screenshot recipients for every project before approval", async () => {
  const { flow, add, render, api } = inlineRun(true);
  const { plan } = flow;
  plan.nodes[0].kind = "implement";
  plan.nodes[0].access = "write";
  plan.nodes[1].kind = "test";
  plan.nodes[2].kind = "review";
  plan.delivery = { base: "a".repeat(40), maxReworks: 2, candidates: false, checks: ["acceptance"], uiRuntime: "electron" };
  const child: Plan = { ...plan, projectId: "two", delivery: { ...plan.delivery, uiRuntime: "ios" } };
  plan.supervision = {
    executor: plan.nodes[0].executor, model: null, maxTurns: 12, maxStarts: 12, maxMinutes: 60,
    stallMinutes: 10, criteria: [{ label: "打开设置", kind: "ui" }], delayMinutes: 0,
    companions: [{ id: "mobile", plan: child }],
  };
  add("bot.reply", { name: "Milo", response: { dispatch: { id: "preview", plan } } });
  await render();
  const card = host.querySelector(".bot-dispatch .br-gate")!;
  const terms = card.querySelector(".br-terms")!.textContent;
  expect(terms).toContain("自动打开桌面应用");
  expect(terms).toContain("自动打开 iOS 模拟器");
  expect(terms?.match(/验收通过后发给 Codex 复核/g)).toHaveLength(2);
  expect(terms).not.toContain("Computer Use");
  expect(api.mock.calls.some(([call]) => call.type === "start")).toBe(false);
});

it("keeps permission scope visible and separates acceptance criteria from execution details", async () => {
  const { flow, add, render, api } = inlineRun(true);
  const { plan } = flow;
  plan.nodes[0].kind = "implement";
  plan.nodes[0].access = "write";
  plan.nodes[0].devices = ["computer"];
  plan.nodes[1].executor = plan.nodes[0].executor;
  plan.nodes[1].devices = ["computer"];
  plan.nodes[2].kind = "review";
  plan.delivery = {
    base: "a".repeat(40), sourceHead: "b".repeat(40), maxReworks: 2, candidates: false,
    checks: ["npm_ci", "web_build", "acceptance"], uiRuntime: "electron",
  };
  plan.supervision = {
    executor: plan.nodes[0].executor, model: null, maxTurns: 24, maxStarts: 32, maxMinutes: 240,
    stallMinutes: 10, delayMinutes: 0, companions: [],
    criteria: [{ label: "重启后订单列表正常显示", kind: "explore" }, { label: "清除筛选后列表恢复", kind: "ui" }],
  };
  add("bot.reply", { name: "Milo", response: { dispatch: { id: "preview", plan } } });
  await render();
  const terms = host.querySelector(".br-terms")!;
  expect(terms.textContent).toContain("未提交的改动");
  expect(terms.textContent).toContain("本机运行项目测试");
  expect(terms.textContent).toContain("截图保存在本机");
  expect(terms.textContent).toContain("发给 Codex 复核");
  expect(terms.textContent).toContain("读取界面");
  const grants = host.querySelector(".br-device-grants")!;
  expect(grants.textContent).toBe("Claude Code 可以查看并操作本机桌面。");
  const criteria = host.querySelector<HTMLDetailsElement>(".br-criteria")!;
  const execution = host.querySelector<HTMLDetailsElement>(".br-technical")!;
  expect(criteria.open).toBe(false);
  expect(execution.open).toBe(false);
  await click(criteria.querySelector("summary")!);
  expect(criteria.open).toBe(true);
  expect(criteria.querySelectorAll("li")).toHaveLength(2);
  expect(criteria.textContent).not.toMatch(/DC01|npm ci|每个项目上限/);
  expect(execution.open).toBe(false);
  await click(execution.querySelector("summary")!);
  expect(execution.open).toBe(true);
  expect(execution.textContent).toContain("npm ci");
  expect(execution.textContent).toContain("0/24");
  expect(api.mock.calls.some(([call]) => call.type === "start")).toBe(false);
  expect(buttonNamed("允许修改并执行")).toBeTruthy();
});

it("discloses local drafts before launch and restricts snapshot results to local adoption", async () => {
  const { flow } = inlineRun(true);
  const head = "1".repeat(40);
  flow.plan.delivery = { base:"0".repeat(40), sourceHead:"2".repeat(40), maxReworks:1, candidates:false, checks:["acceptance"] };
  const request = vi.fn();
  await act(async () => root.render(<DeliveryPanel plan={flow.plan} request={request}/>));
  expect(host.textContent).toContain("工作区快照");
  expect(host.textContent).toContain("包括未忽略的新文件");
  flow.status = "completed";
  flow.delivery = { head, directory:"/tmp/isolated", round:1, pending:[], checking:false, ready:true,
    issue:null, revisions:[], feedback:[], checks:[] };
  flow.desk = {deadline:100, startAt:1, pending:null, attention:null, turns:1, imports:[], approved:head, history:[]};
  await act(async () => root.render(<DeliveryPanel plan={flow.plan} flow={flow} request={request}/>));
  expect(host.textContent).not.toContain("推送已验收版本");
  await click(host.querySelector<HTMLButtonElement>(".br-adopt button")!);
  expect(document.querySelector("dialog")?.textContent).toContain("只应用 Agent 相对快照的改动");
  expect(request).not.toHaveBeenCalled();
});

it("binds publication to the displayed remote and accepted revision, with draft PR opt-in", async () => {
  const { flow } = inlineRun(true);
  const head = "1".repeat(40);
  flow.plan.delivery = { base:"0".repeat(40), maxReworks:1, candidates:false, checks:["acceptance"] };
  flow.status = "completed";
  flow.delivery = { head, directory:"/tmp/isolated", round:1, pending:[], checking:false, ready:true,
    issue:null, revisions:[], feedback:[], checks:[] };
  flow.desk = {deadline:100, startAt:1, pending:null, attention:null, turns:1, imports:[], approved:head, history:[]};
  const origin = "https://github.com/example/sample.git";
  const request = vi.fn().mockResolvedValueOnce(origin).mockResolvedValueOnce("codex/dogcodes-example");
  // Core refuses to publish work that had no acceptance criteria.
  await act(async () => root.render(<DeliveryPanel plan={flow.plan} flow={flow} request={request}/>));
  expect(host.textContent).not.toContain("推送已验收版本");
  flow.plan.supervision = { executor:flow.plan.nodes[0].executor, model:null, criteria:[{ kind:"contract", label:"积分余额" }],
    maxTurns:24, maxStarts:32, maxMinutes:240, stallMinutes:10, delayMinutes:0, companions:[] };
  await act(async () => root.render(<DeliveryPanel plan={{ ...flow.plan }} flow={flow} request={request}/>));
  await click(buttonNamed("推送已验收版本"));
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith({ type:"publication_target", id:flow.id, version:flow.version, head });
  expect(document.querySelector("dialog")?.textContent).toContain(origin);
  const draft = document.querySelector<HTMLInputElement>("dialog input[type=checkbox]")!;
  expect(draft.checked).toBe(false);
  await click(draft);
  await click(Array.from(document.querySelectorAll<HTMLButtonElement>("dialog button"))
    .find(b => b.textContent?.includes("推送已验收版本"))!);
  expect(request).toHaveBeenLastCalledWith({ type:"publish_candidate", id:flow.id, version:flow.version, head, origin, openPr:true });
});

it("switches between autonomous and full execution permissions from the chat box", async () => {
  const {client, workflow} = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await rightClick(".bot-menu");
  await click(buttonNamed("Bot 设置"));
  expect(document.querySelector("dialog")?.textContent).not.toContain("执行权限");
  await click(document.querySelector("dialog footer button")!);
  const saves = () => workflow.mock.calls.filter(([call]) => (call.request as {action?: string})?.action === "save");
  const trigger = () => host.querySelector<HTMLButtonElement>(".bot-composer .permission-trigger")!;
  const options = () => Array.from(host.querySelectorAll<HTMLButtonElement>(".permission-menu [role=menuitemradio]"));
  expect(trigger().textContent).toContain("自主执行");
  await click(trigger());
  expect(options().map(option => option.querySelector("strong")?.textContent)).toEqual(["自主执行", "完全访问"]);
  expect(options()[1].textContent).toContain("仅用于可信项目");
  await click(options()[0]);
  expect(saves()).toHaveLength(0);

  await click(trigger());
  workflow.mockRejectedValueOnce(new Error("offline"));
  await click(options()[1]);
  expect(host.textContent).toContain("未能更改执行权限");
  expect(trigger().textContent).toContain("自主执行");

  await click(trigger());
  await click(options()[1]);
  expect(saves().at(-1)?.[0]).toEqual({ type: "bot", request: { action:"save",version:0,
    profile:expect.objectContaining({fullAccess:true,autonomy:"develop"}) } });
  expect(trigger().textContent).toContain("完全访问");
});

it("requires a distinct confirmation before a full access workflow starts", async () => {
  const { flow, add, render, api } = inlineRun(true);
  flow.plan.fullAccess = true;
  flow.plan.nodes[0].permissionMode = "bypassPermissions";
  add("bot.reply", { name:"Milo", response:{dispatch:{id:"preview",plan:flow.plan}} });
  await render();
  expect(host.querySelector(".br-full")?.textContent).toContain("项目外");
  expect(host.querySelector('[data-node="n0"] .br-meta')?.textContent).toContain("完全访问");
  expect(host.querySelector('[data-node="n1"] .br-meta')?.textContent).not.toContain("完全访问");
  expect(api.mock.calls.some(([call])=>call.type==="start")).toBe(false);
  expect(buttonNamed("允许完全访问并执行")).toBeTruthy();
});

it("renders the real feedback route, reason and round separately from a manual stop", async () => {
  const { flow, add, step, render } = inlineRun(true);
  const reason = "缩小窗口后订单从 1028 跳到 1026";
  flow.status="needs_attention";
  flow.desk = {deadline:100,startAt:1,pending:null,attention:null,turns:2,imports:[],approved:null,
    history:[{at:11,wake:{ticket:2,revision:1,signal:{kind:"reports",tasks:{n2:"test-task"}}},
      decision:{action:"repair",owners:["n0"],summary:reason,messages:{},edits:[],evidence:[]}}]};
  step("n0",{state:"failed",reason:"user_stopped",retryAt:null},2);
  add("workflow.started",{workflowId:flow.id});
  await render();
  expect(host.querySelector('.br-return [data-from="n2"][data-to="n0"]')).toBeTruthy();
  const node = host.querySelector('[data-node="n0"]')!;
  expect(node.querySelector(".br-rework summary")?.textContent).toContain("第 1 次返工");
  expect(node.querySelector(".br-rework summary")?.textContent).toContain(reason);
  expect(node.textContent).toContain("已手动停止");
  expect(node.querySelector(".br-error button")).toBeTruthy();
  step("n0",{state:"running"},3);
  flow.attempts.n0[0].resumeTree = "a".repeat(40);
  await render();
  expect(host.querySelector('[data-node="n0"]')?.textContent).toContain("已恢复上次改动");
  expect(host.querySelector(".br-rework summary")?.textContent).not.toContain("第 2 次返工");
});

it("shows direct repair owners even without a coordinating agent", async () => {
  const {flow, add, render} = inlineRun(true);
  flow.delivery = {head: "a".repeat(40), directory: "/private", round: 3, pending: ["n0", "n2"],
    ready: false, checking: false, issue: null, revisions: [], checks: [],
    feedback: ["首次验收未通过", "订单重复"], reworkOwners: ["n0"]};
  add("workflow.started", {workflowId:flow.id});
  await render();
  expect(host.querySelectorAll(".br-rework")).toHaveLength(1);
  const label = host.querySelector('[data-node="n0"] .br-rework summary');
  expect(label?.textContent).toContain("第 2 次返工");
  expect(label?.textContent).toContain("订单重复");
  expect(host.querySelector('.br-return [data-from=""][data-to="n0"]')).toBeTruthy();
});

it("shows a per-attempt delivery receipt without claiming the inbox was read", async () => {
  const {flow,step,add,render,api}=inlineRun(true);
  step("n0",{state:"running"});
  flow.messages=[{id:"m",node:"n0",ticket:null,attempt:1,task:"n0",at:10,text:"核对余额",status:"mailbox"}];
  add("workflow.started",{workflowId:flow.id});
  add("workflow.message",{workflowId:flow.id});
  await render();
  const node=host.querySelector('[data-node="n0"]')!;
  expect(node.querySelector("summary")?.textContent).not.toContain("核对余额");
  expect(node.textContent).toContain("未确认读取");
  expect(host.querySelector('[data-node="n1"]')?.textContent).not.toContain("核对余额");
  expect(api).not.toHaveBeenCalledWith({type:"approval_history",id:flow.id});
  const log=host.querySelector<HTMLDetailsElement>(".br-history")!;
  await act(async()=>{log.open=true;log.dispatchEvent(new Event("toggle"));});
  expect(log.textContent).toContain("已处理授权");
  expect(log.textContent).not.toContain("workflow.message");
});

it("offers scoped test aliases only when exploration needs the user", async () => {
  const {flow,add,render,api}=inlineRun(true);
  flow.status="needs_attention";
  flow.plan.delivery={shadow:"folder",base:"0".repeat(40),checks:["acceptance"],candidates:false,maxReworks:1};
  flow.delivery={head:"1".repeat(40),directory:"/private",round:1,pending:[],ready:false,checking:false,issue:"explorer_needs_user",revisions:[],checks:[],feedback:[]};
  add("workflow.started",{workflowId:flow.id});
  await render();
  expect(host.textContent).toContain("继续验收");
  const form=host.querySelector<HTMLFormElement>(".br-team-answer form")!;
  expect(form.checkValidity()).toBe(true);
  await act(async()=>form.requestSubmit());
  expect(api).toHaveBeenCalledWith({type:"resume_test",id:flow.id,version:flow.version,profile:{projectId:"one",account:"test-demo",dataset:"test-demo",search:"00000000000"}});
});

it("pauses new dispatches without stopping a task, then resumes at the saved version", async () => {
  const { client, workflow } = homeClient();
  const original = workflow.getMockImplementation()!;
  let gate = { paused: false, version: 0 };
  workflow.mockImplementation(async call => {
    if (call.type !== "dispatch_gate") return original(call);
    if (typeof call.paused === "boolean") {
      expect(call.version).toBe(gate.version);
      gate = { paused: call.paused, version: gate.version + 1 };
    }
    return gate;
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await click(buttonNamed("任务中心"));
  const toggle = () => host.querySelector<HTMLButtonElement>(".bot-center header button")!;
  expect(toggle().ariaLabel).toBe("暂停派发");
  await click(toggle());
  expect(toggle().ariaLabel).toBe("恢复派发");
  expect(host.querySelector(".bot-gate-note")?.textContent).toContain("运行中的步骤会继续");
  await click(toggle());
  expect(gate).toEqual({paused:false, version:2});
  expect(workflow.mock.calls.some(([c])=>c.type==="control")).toBe(false);
});

it("targets the chosen live task without automatically sending or rebinding a draft", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await click(buttonNamed("任务中心"));
  await click(host.querySelector(".bot-center .br-adjust")!);
  expect(host.querySelector(".bot-center")).toBeNull();
  expect(host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")?.value).toBe("draft");
  expect(workflow.mock.calls.some(([c]) => (c.request as {action?:string})?.action === "send")).toBe(false);
  await enterText("补上边界测试");
  await click(buttonNamed("任务中心"));
  expect(host.querySelector(".bot-center .br-adjust")).toBeNull();
  await click(buttonNamed("任务中心"));
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({type:"bot",request:expect.objectContaining({
    action:"send", workflowId:"draft", projectId:"one", text:"补上边界测试"
  })});
});

it("keeps only task center and new chat in the toolbar and controls the selected task", async () => {
  const { client, workflow } = homeClient();
  const tools = document.createElement("div"),
    heading = document.createElement("div");
  document.body.append(heading, tools);
  await act(async () =>
    root.render(
      <WorkflowAssistant
        client={client}
        projects={projects}
        tools={tools}
        heading={heading}
        onOpenTask={vi.fn()}
      />
    )
  );
  expect([...tools.querySelectorAll("button")].map((b) => b.ariaLabel)).toEqual(["任务中心", "新对话"]);
  expect(heading.textContent).toContain("DogCodes");
  await enterText("另一个独立需求");
  await click(buttonNamed("任务中心"));
  expect(host.querySelector("[data-group=active]")?.textContent).toContain("订单统计");
  await enterText("ＡＮＴＩ　钵钵虾 统计", ".bot-center input");
  expect(host.querySelector(".bot-center-row")?.textContent).toContain("订单统计");
  await enterText("另一项目", ".bot-center input");
  expect(host.querySelector(".bot-center-row")).toBeNull();
  await enterText("钵钵虾", ".bot-center input");
  const pauseTask = host.querySelector<HTMLButtonElement>(".bot-center .br-pause")!;
  await click(pauseTask);
  await click(host.querySelector(".bot-center .br-confirm button")!);
  expect(document.activeElement).toBe(pauseTask);
  await click(pauseTask);
  await click(host.querySelector(".bot-center .br-confirm .br-pause")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "control",
    id: "draft",
    version: 1,
    control: { action: "pause" },
  });
  expect(host.querySelector("[data-group=paused] .br-resume")).toBeTruthy();
  await click(host.querySelector(".bot-center-row")!);
  expect(host.querySelector(".bot-center")).toBeNull();
  expect(host.querySelector(".wf-main")).toBeTruthy();
  await click(host.querySelector(".wf-main .wf-back")!);
  expect(host.querySelector<HTMLButtonElement>(".bot-topic [role=combobox]")?.value).toBe("");
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("另一个独立需求");
  await click(buttonNamed("任务中心"));
  await click(host.querySelector(".bot-center-row")!);
  await click(buttonNamed("新对话"));
  expect(host.querySelector(".wf-main")).toBeNull();
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: { action: "reset", requestId: expect.any(String) },
  });
  heading.remove();
  tools.remove();
});

it("isolates chats from background workflow events and restores the previous draft", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const items: unknown[] = [{ event: "bot.user", thread: 0, sequence: 1, at: 1, data: { text: "需求一" } }];
  workflow.mockImplementation(async (call) => {
    const req = call.request as { action: string; thread: number } | undefined;
    if (req?.action === "inbox") return { items, more: false, pending: false, cursor: items.length };
    if (req?.action === "reset")
      items.push(
        { event: "bot.reset", thread: 2, sequence: 2, at: 2, data: {} },
        { event: "workflow.started", thread: 2, sequence: 3, at: 3, data: { workflowId: "draft" } }
      );
    if (req?.action === "resume_chat")
      items.push({ event: "bot.reset", thread: req.thread, sequence: 4, at: 4, data: { resume: req.thread } });
    return api(call);
  });
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />)
  );
  await enterText("草稿一");
  await click(buttonNamed("新对话"));
  expect(host.querySelector(".bot-log")?.textContent).not.toContain("需求一");
  expect(host.querySelector(".bot-dispatch")).toBeNull();
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("");
  await click(host.querySelector(".bot-menu-trigger")!);
  await click(buttonNamed("需求一"));
  expect(host.querySelector(".bot-log")?.textContent).toContain("需求一");
  expect(host.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.value).toBe("草稿一");
});

it("opens a found message from an older chat that is not loaded yet, and marks it", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const said = (sequence: number, thread: number, text: string) => ({ event: "bot.user", thread, sequence, at: 1, data: { text } });
  const recent: unknown[] = [said(90, 80, "当前需求")];
  const calls: unknown[] = [];
  workflow.mockImplementation(async (call) => {
    const req = call.request as { action: string; thread: number; before?: number } | undefined;
    if (req && !["profile", "runtimes"].includes(req.action)) calls.push(req.before ?? req.action);
    if (req?.action === "inbox") {
      if (req.before === 90) return { items: [said(60, 50, "中间的聊天")], more: true, pending: false, cursor: 60 };
      if (req.before === 60) return { items: [said(20, 0, "要找的消息"), said(10, 0, "最早的需求")], more: true, pending: false, cursor: 20 };
      return { items: recent, more: true, pending: false, cursor: 90 };
    }
    if (req?.action === "resume_chat")
      recent.push({ event: "bot.reset", thread: req.thread, sequence: 91, at: 4, data: { resume: req.thread } });
    return api(call);
  });
  const onRevealed = vi.fn();
  function Page() {
    const [reveal, setReveal] = useState<{ thread: number; sequence: number } | undefined>({ thread: 0, sequence: 20 });
    return <WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} reveal={reveal}
      onRevealed={() => { onRevealed(); setReveal(undefined); }} />;
  }
  await act(async () => root.render(<Page />));
  await act(async () => {});
  expect(calls.filter(call => call !== "inbox")).toEqual([90, 60, "resume_chat", "turn_index"]);
  expect(host.querySelector(".timeline-item-revealed")?.textContent).toContain("要找的消息");
  expect(host.querySelector(".bot-log")?.textContent).not.toContain("当前需求");
  expect(onRevealed).toHaveBeenCalledTimes(1);
});

it("does not leave a chat the Bot is still replying in for a found message", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  workflow.mockImplementation(async (call) => {
    const req = call.request as { action: string } | undefined;
    if (req?.action === "inbox") return { items: [
      { event: "bot.user", thread: 5, sequence: 6, at: 2, data: { text: "进行中" } },
      { event: "bot.user", thread: 0, sequence: 1, at: 1, data: { text: "旧消息" } },
    ], more: false, pending: true, cursor: 6 };
    return api(call);
  });
  const onRevealed = vi.fn();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()}
    reveal={{ thread: 0, sequence: 1 }} onRevealed={onRevealed} />));
  await act(async () => {});
  expect(workflow.mock.calls.some(([call]) => (call.request as { action?: string } | undefined)?.action === "resume_chat")).toBe(false);
  expect(host.querySelector("[role=alert]")?.textContent).toContain("正在回复");
  expect(host.querySelector(".bot-log")?.textContent).toContain("进行中");
  expect(onRevealed).toHaveBeenCalledTimes(1);
});

it("batches code and screenshot notes into one version-bound review", async () => {
  const head = "b".repeat(40);
  const flow = state({
    goal: "修复页面",
    projectId: "one",
    maxAttempts: 4,
    nodes: [
      { ...spec, id: "ui", kind: "implement", access: "write", executor },
      { ...spec, id: "tests", kind: "test", access: "write", executor },
    ],
    delivery: { base: "a".repeat(40), maxReworks: 2, checks: [], candidates: false },
  } as unknown as Plan);
  flow.actor = { kind: "local_user" };
  flow.status = "completed";
  flow.delivery = {
    ready: true,
    head,
    round: 1,
    revisions: [
      { node: "ui", files: ["ui.ts"], attempt: 1, base: "a".repeat(40), source: head, result: head },
      { node: "tests", files: ["ui.test.ts"], attempt: 1, base: "a".repeat(40), source: head, result: head },
    ],
    feedback: [],
    checks: [{ round: 1, head, command: "ui", exit: 0, screenshots: { screen: "digest" } }],
  } as unknown as Workflow["delivery"];
  const request = vi.fn(async (call: { type: string }) =>
    call.type === "delivery_diff"
      ? "diff --git a/ui.ts b/ui.ts\n--- a/ui.ts\n+++ b/ui.ts\n@@ -1 +1 @@\n-previous\n+next" +
        "\ndiff --git a/ui.test.ts b/ui.test.ts\n--- a/ui.test.ts\n+++ b/ui.test.ts\n@@ -0,0 +1 @@\n+test()"
      : call.type === "screenshot"
      ? "aGVsbG8="
      : flow
  );
  await act(async () =>
    root.render(<DeliveryPanel plan={flow.plan} flow={flow} request={request as unknown as WorkflowRequest} />)
  );
  await act(async () => {
    for (const el of host.querySelectorAll("details")) {
      el.open = true;
      el.dispatchEvent(new Event("toggle"));
    }
  });
  await click(buttonNamed("添加批注 · ui.ts:1"));
  await enterText("调整边距", ".br-note-form textarea");
  await click(buttonNamed("添加"));
  await click(buttonNamed("添加批注 · ui.test.ts:1"));
  await enterText("覆盖窄窗口", ".br-note-form textarea");
  await click(buttonNamed("添加"));
  const image = buttonNamed("添加批注 · screen");
  image.setPointerCapture = vi.fn();
  image.getBoundingClientRect = () => new DOMRect(0, 0, 200, 100);
  await act(async () => {
    image.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, clientX: 20, clientY: 20 }));
    image.dispatchEvent(new MouseEvent("pointerup", { bubbles: true, clientX: 120, clientY: 50 }));
  });
  await enterText("调整对比度", ".br-note-form textarea");
  await click(buttonNamed("添加"));
  await click(buttonNamed("提交返工并复验"));
  expect(request).not.toHaveBeenCalledWith(expect.objectContaining({ type: "review_candidate" }));
  await click(document.querySelector("dialog footer button:last-child")!);
  expect(request).toHaveBeenCalledWith({
    type: "review_candidate",
    id: flow.id,
    head,
    version: 1,
    notes: [
      { owner: "ui", text: "调整边距", anchor: { kind: "line", row: 5 } },
      { owner: "tests", text: "覆盖窄窗口", anchor: { kind: "line", row: 10 } },
      {
        owner: "ui",
        text: "调整对比度",
        anchor: { kind: "region", tag: "screen", digest: "digest", rect: [1000, 2000, 5000, 3000] },
      },
    ],
  });
});

it("opens the actual child attempt and shows quota retries as waiting until work restarts", async () => {
  const { flow, step, add, render, open } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  step("n0", { state: "failed", reason: "quota_exhausted", retryAt: Date.now() + 60000 });
  await render();
  await click(buttonNamed("任务中心"));
  expect(host.querySelector("[data-group=waiting]")?.textContent).toContain("等待额度恢复");
  step("n1", { state: "running" });
  await render();
  expect(host.querySelector("[data-group=active]")?.textContent).toContain("功能核查");
  await click(host.querySelector(".bot-center header button")!);
  await click(host.querySelector('[data-node="n1"] .br-workspace')!);
  expect(open).toHaveBeenCalledWith("n1", flow.id);
});

const footerControls = () =>
  Array.from(host.querySelector(".bot-composer .composer-controls")!.children, (el) =>
    el.matches(".composer-icon") ? "attach" : el.matches(".spacer") ? "space" : el.matches(".composer-submit") ? "send"
      : el.matches(".permission-trigger, .mode-chip") || el.querySelector(".permission-trigger") ? "permission" : "model"
  );

it("uses the project chat box with execution permissions, under the Bot's name", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  workflow.mockImplementation(async (call) =>
    (call.request as { action?: string } | undefined)?.action === "profile"
      ? { ...mockProfile, profile: { ...mockProfile.profile, name: "Milo" } }
      : api(call)
  );
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  expect(host.querySelector(".bot-empty h2")?.textContent).toBe("Milo");
  expect(footerControls()).toEqual(["attach", "permission", "space", "model", "send"]);
  expect(host.querySelector<HTMLButtonElement>(".bot-composer .composer-submit")!.disabled).toBe(true);
});

it("sends files with a message, shows them in the chat, and keeps unsent ones with their chat", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("crypto", webcrypto);
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  let sent: { text: string; attachments?: unknown[] } | undefined;
  const items: unknown[] = [];
  workflow.mockImplementation(async (call) => {
    const req = call.request as { action: string; text: string; thread: number; attachments?: unknown[] } | undefined;
    if (req?.action === "inbox") return { items, more: false, pending: false, cursor: items.length };
    if (req?.action === "send") {
      sent = req;
      items.push({ sequence: 1, thread: 0, at: 10, event: "bot.user", data: { text: req.text, attachments: req.attachments } });
      return;
    }
    if (req?.action === "reset") items.push({ sequence: 2, thread: 2, at: 11, event: "bot.reset", data: {} });
    if (req?.action === "resume_chat") items.push({ sequence: 3, thread: 0, at: 12, event: "bot.reset", data: { resume: 0 } });
    return api(call);
  });
  Object.assign(client, {
    attachmentUploadReceipt: async () => null,
    uploadAttachment: async (upload: AttachmentUploadRequest) => ({
      name: upload.name,
      path: "/kept/" + upload.name,
      mimeType: upload.mimeType,
      integrity: { sha256: upload.sha256, byteLength: upload.byteLength },
    }),
  });
  const choose = async (name: string) => {
    const file = new File([name], name, { type: "text/plain" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new TextEncoder().encode(name).buffer });
    const picker = host.querySelector<HTMLInputElement>(".bot-home input[type=file]")!;
    await act(async () => {
      Object.defineProperty(picker, "files", { configurable: true, value: [file] });
      picker.dispatchEvent(new Event("change", { bubbles: true }));
    });
  };
  const waiting = () => Array.from(host.querySelectorAll(".bot-composer .attachment-card strong"), (el) => el.textContent);
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await choose("error.log");
  expect(waiting()).toEqual(["error.log"]);
  // The file alone is enough to send.
  await click(host.querySelector(".bot-composer .composer-submit")!);
  await vi.waitFor(async () => {
    await act(async () => {});
    expect(host.querySelector(".bot-user .sent-attachments")?.textContent).toContain("error.log");
  });
  expect(sent).toMatchObject({ text: "", attachments: [{ name: "error.log", path: "/kept/error.log", mimeType: "text/plain" }] });
  expect(waiting()).toEqual([]);
  await choose("next.txt");
  await click(buttonNamed("新对话"));
  expect(waiting()).toEqual([]);
  await click(host.querySelector(".bot-menu-trigger")!);
  await click(buttonNamed("error.log"));
  expect(waiting()).toEqual(["next.txt"]);
});

it("adds, searches, edits and deletes memories in the scope that was chosen", async () => {
  const note = { id: "mem_1", projectId: "one", kind: "note", text: "金额按分存储", version: 3, updatedAt: 1,
    author: { kind: "local" }, meta: { source: "conversation" } };
  let rows: unknown[] = [];
  const request = vi.fn(async (call: { type: string }) => (call.type === "memories" ? rows : undefined));
  const type = async (selector: string, value: string) =>
    act(async () => {
      const field = document.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)!;
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value")!.set!.call(field, value);
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
  const submit = () => click(document.querySelector<HTMLButtonElement>(".app-dialog button[type=submit]")!);
  await act(async () =>
    root.render(<MemoryPanel request={request as unknown as WorkflowRequest} projects={projects} projectId="one" onProject={vi.fn()} />));
  expect(host.textContent).toContain("还没有记忆");
  expect(host.querySelector("input[type=search]")).toBeNull();

  await click(host.querySelector<HTMLButtonElement>(".page-empty .page-button")!);
  await click(document.querySelector<HTMLInputElement>("input[value=alias]")!);
  await type(".app-dialog input.page-input", "a/b");
  expect(document.querySelector(".app-dialog [role=alert]")).not.toBeNull();
  expect(document.querySelector<HTMLButtonElement>(".app-dialog button[type=submit]")!.disabled).toBe(true);
  await click(document.querySelector<HTMLInputElement>("input[value=global]")!);
  await type(".app-dialog textarea", " 先给结论 ");
  rows = [note];
  await submit();
  expect(request).toHaveBeenCalledWith(expect.objectContaining({
    type: "save_memory", version: 0, projectId: null, kind: "note", text: "先给结论",
  }));
  expect(document.querySelector(".app-dialog")).toBeNull();
  expect(host.querySelector(".wm-row")!.textContent).toContain("来自对话");

  await type("input[type=search]", "没有这条");
  expect(host.textContent).toContain("没有匹配的记忆");
  await type("input[type=search]", "金额");
  await click(host.querySelector<HTMLButtonElement>('[aria-label="编辑"]')!);
  await type(".app-dialog textarea", "金额按元存储");
  request.mockRejectedValueOnce(new Error("version conflict"));
  await submit();
  expect(document.querySelector(".app-dialog [role=alert]")!.textContent).toContain("未能保存");
  await submit();
  expect(request).toHaveBeenCalledWith({
    type: "save_memory", id: "mem_1", version: 3, projectId: "one", kind: "note", text: "金额按元存储",
  });

  await click(host.querySelector<HTMLButtonElement>('[aria-label="删除"]')!);
  expect(document.querySelector(".app-dialog")!.textContent).toContain("金额按分存储");
  rows = [];
  await click(Array.from(document.querySelectorAll<HTMLButtonElement>(".app-dialog footer button")).at(-1)!);
  expect(request).toHaveBeenCalledWith({ type: "delete_memory", id: "mem_1", version: 3, projectId: "one", kind: "note" });
  expect(host.textContent).toContain("还没有记忆");
});

it("opens a finished task on its result, and explains failures without internal codes", async () => {
  const flow = state({
    goal: "评估订单页", projectId: "one", deliverable: "sum", maxAttempts: 2, maxParallel: 2,
    nodes: [
      { ...spec, id: "r1", after: [], executor },
      { ...spec, id: "sum", kind: "review", after: ["r1"], executor },
    ],
  } as unknown as Plan);
  const attempt = (number: number, phase: unknown) => ({
    number, taskId: "t" + number, inputs: [], createFingerprint: "fp", binding: null, terminalSequence: null, phase,
  });
  flow.status = "completed";
  flow.attempts = {
    r1: [attempt(1, { state: "failed", reason: "quota_exhausted" }), attempt(2, { state: "succeeded", report: "r" })],
    sum: [attempt(1, { state: "succeeded", report: "s" })],
  } as unknown as Workflow["attempts"];
  const read = vi.fn().mockRejectedValueOnce(new Error("disk")).mockResolvedValue("**可以发布**");
  await act(async () =>
    root.render(<WorkflowDetail workflow={flow} projectName="商城" onControl={vi.fn()} onOpenTask={vi.fn()} readReport={read} />));
  expect(read).toHaveBeenCalledWith("sum", 1);
  expect(host.querySelector(".wd-result")!.textContent).toContain("disk");
  await click(host.querySelector<HTMLButtonElement>(".wd-result .inline-error button")!);
  expect(host.querySelector(".wd-result strong + p, .wd-result p strong")!.textContent).toBe("可以发布");
  expect(host.querySelector(".wf-problems")).toBeNull();
  expect(host.querySelector(".wd-meta")!.textContent).toContain("已完成 2 / 2");
  const step = host.querySelector('[data-step="r1"]')!;
  expect(step.textContent).toContain("额度已用完");
  expect(step.textContent).not.toContain("quota_exhausted");

  flow.status = "needs_attention";
  flow.attempts = { r1: [attempt(1, { state: "failed", reason: "connection_lost" })] } as unknown as Workflow["attempts"];
  await act(async () =>
    root.render(<WorkflowDetail workflow={{ ...flow, id: "other" }} onControl={vi.fn()} onOpenTask={vi.fn()} readReport={read} />));
  expect(host.querySelector(".wf-problems")!.textContent).toContain("连接中断");
  expect(host.querySelector(".wd-result")).toBeNull();
});

it("opens the saved Bot's home without submitting the settings form", async () => {
  const { client, workflow } = homeClient();
  const onClose = vi.fn();
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={mockProfile} onClose={onClose} />));
  const open = document.querySelector<HTMLButtonElement>(".be-row .app-dialog-button")!;
  expect(open.type).toBe("button");
  await click(open);
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: { action: "home" } });
  expect(onClose).not.toHaveBeenCalled();
});

it("keeps disabled skills in the profile and out of exports until saved", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!}
    initial={mockProfile} onClose={vi.fn()} />));
  const skills = document.querySelector<HTMLDetailsElement>(".be-template")!;
  expect(skills.textContent).toContain("review");
  await click(skills.querySelector("input")!);
  expect(document.querySelector<HTMLButtonElement>(".be-sections .be-row:last-child button")!.disabled).toBe(true);
  await click(document.querySelector("dialog button[type=submit]")!);
  expect(workflow).toHaveBeenLastCalledWith({type:"bot",request: {
    action:"save", version:0, profile:expect.objectContaining({disabledSkills:["review"]})
  }});
});

it("keeps the new Bot dialog open when the template file picker is canceled", async () => {
  const { client } = homeClient();
  const onClose = vi.fn();
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!} onClose={onClose} />));
  const input = document.querySelector<HTMLInputElement>(".bot-settings input[type=file]")!;
  const openPicker = vi.fn();
  input.addEventListener("click", openPicker);
  await click(buttonNamed("从模板创建"));
  await act(async () => { input.dispatchEvent(new Event("cancel", { bubbles: true })); });
  expect(onClose).not.toHaveBeenCalled();
  await click(buttonNamed("从模板创建"));
  expect(openPicker).toHaveBeenCalledTimes(2);
  await click(buttonNamed("取消"));
  expect(onClose).toHaveBeenCalledOnce();
});

it("previews template instructions without accepting any embedded authority", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<BotSettings client={client} request={client.workflow!} onClose={vi.fn()} />));
  const input = document.querySelector<HTMLInputElement>(".bot-settings input[type=file]")!;
  const template = {format:"dogcodes.bot.v1",name:"QA",instructions:"Check tests",soul:"Use fixtures",
    skills:{verify:"Inspect reports"}, fullAccess:true,executor:{providerId:"other"},shareProjectMemory:true};
  Object.defineProperty(input, "files",{value:[{size:256,text:async () => JSON.stringify(template)}]});
  await act(async () => { input.dispatchEvent(new Event("change", {bubbles:true})); });
  expect(document.querySelector(".be-template")!.textContent).toContain("Inspect reports");
  expect(document.querySelector(".be-template")!.textContent).toContain("Use fixtures");
  await click(document.querySelector("dialog button[type=submit]")!);
  const request = workflow.mock.calls.at(-1)![0].request;
  expect(request).toMatchObject({action:"import_template", profile:{name:"QA",executor,systemPrompt:"Check tests"}});
  expect(JSON.stringify(request)).not.toContain("fullAccess");
  expect(JSON.stringify(request)).not.toContain("shareProjectMemory");
});

it("opens Agent management from Bot settings only after unsaved edits are discarded", async () => {
  const { client, workflow } = homeClient();
  workflow.mockResolvedValue({ choices: [], automatic: null, skills: [], limited: false });
  const manage = vi.fn(), close = vi.fn();
  await act(async () => root.render(<ManageAgentsContext.Provider value={manage}>
    <BotSettings client={client} request={client.workflow!} initial={mockProfile} onClose={close} />
  </ManageAgentsContext.Provider>));
  expect(document.querySelector<HTMLButtonElement>("[name=bot-takeover]")?.disabled).toBe(true);
  await enterText("Changed", "[name=bot-name]");
  await click(document.querySelector<HTMLButtonElement>(".be-unavailable button")!);
  expect(manage).not.toHaveBeenCalled();
  expect(close).not.toHaveBeenCalled();
  await click(document.querySelector<HTMLButtonElement>(".app-dialog-button--danger")!);
  expect(manage).toHaveBeenCalledOnce();
  expect(close).toHaveBeenCalledOnce();
});

it("uses the last real workspace when recovery fails before task creation", async () => {
  const { flow, step, add, brief, open } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  step("n1", { state: "cancelled" });
  const old = flow.attempts.n1[0];
  flow.attempts.n1.push({ ...old, number: 2, taskId: "missing", binding: null,
    phase: { state: "failed", reason: "resume_conflict", retryAt: null } });
  flow.status = "needs_attention";
  await brief();
  await click(host.querySelector('[data-chip="n1"]')!);
  expect(open).toHaveBeenCalledWith("n1", flow.id);
  await click(host.querySelector(".br-toggle")!);
  await click(host.querySelector('[data-node="n1"] .br-workspace')!);
  expect(open).toHaveBeenLastCalledWith("n1", flow.id);
  expect(open).toHaveBeenCalledTimes(2);
});

it("keeps retry errors on the failed step and never opens an uncreated task", async () => {
  const { flow, step, add, brief, api } = inlineRun(true);
  add("workflow.started", { workflowId: flow.id });
  step("n1", { state: "failed", reason: "dispatch_not_accepted", retryAt: null });
  flow.attempts.n1[0].binding = null;
  flow.status = "needs_attention";
  await brief();
  expect(host.querySelector('[data-chip="n1"]')?.tagName).toBe("SPAN");
  await click(host.querySelector(".br-alerts button")!);
  api.mockRejectedValueOnce(new Error("workflow refused"));
  await click(document.querySelector("dialog footer button:last-child")!);
  expect(api).toHaveBeenCalledWith({type:"control",id:flow.id,version:flow.version,control:{action:"retry",nodeId:"n1"}});
  expect(host.querySelector('[data-alert="n1"]')?.textContent).toContain("重试未启动");
  expect(host.querySelector(".bot-notice")).toBeNull();
  expect(host.textContent).not.toContain("操作未完成，请重试。");
  await click(host.querySelector(".br-toggle")!);
  expect(host.querySelector('[data-node="n1"] .br-workspace')).toBeNull();
});

it("loads older Bot turns once on scroll and keeps the reading position while the composer remains usable", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const said = (sequence: number, text: string) => ({ sequence, at: 1, event: "bot.user", data: { text } });
  let release!: () => void;
  const page = new Promise<void>(resolve => { release = resolve; });
  const requests: number[] = [];
  workflow.mockImplementation(async call => {
    const req = call.request as { action: string; before?: number } | undefined;
    if (req?.action !== "inbox") return api(call);
    if (!req.before) return { items: [said(90, "当前消息")], more: true, pending: false, cursor: 90 };
    requests.push(req.before);
    await page;
    return { items: [said(40, "历史消息")], more: false, pending: false, cursor: 40 };
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const log = host.querySelector<HTMLElement>('[role="log"].bot-log')!;
  expect(log.textContent).not.toContain("更早的消息");
  Object.defineProperties(log, {
    clientHeight: { value: 500 },
    scrollHeight: { get: () => log.textContent?.includes("历史消息") ? 1800 : 1200 },
  });
  await act(async () => {
    log.dispatchEvent(new WheelEvent("wheel", { deltaY: -100, bubbles: true }));
    log.scrollTop = 120;
    log.dispatchEvent(new Event("scroll"));
    log.dispatchEvent(new Event("scroll"));
  });
  expect(requests).toEqual([90]);
  expect(host.querySelector<HTMLTextAreaElement>(".bot-dock textarea")?.disabled).toBe(false);
  await act(async () => {
    log.scrollTop = 50;
    log.dispatchEvent(new Event("scroll"));
    release();
  });
  expect(log.textContent).toContain("历史消息");
  expect(log.scrollTop).toBe(650);
  const jump = log.querySelector<HTMLButtonElement>(".conversation-latest")!;
  await act(async () => jump.click());
  expect(log.querySelector(".conversation-latest")).toBeNull();
});

it("fills a short Bot chat across unrelated pages and stops at its starting event", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const requests: (number | undefined)[] = [];
  workflow.mockImplementation(async call => {
    const req = call.request as { action: string; before?: number } | undefined;
    if (req?.action !== "inbox") return api(call);
    requests.push(req.before);
    const item = req.before === 90
      ? { sequence: 70, thread: 0, event: "bot.user", data: { text: "其他对话" } }
      : req.before === 70
        ? { sequence: 50, thread: 50, event: "bot.reset", data: {} }
        : { sequence: 90, thread: 50, event: "bot.user", data: { text: "本次对话" } };
    return { items: [{ ...item, at: 1 }], more: true, pending: false, cursor: 90 };
  });
  const size = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  try {
    await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
    expect(requests).toEqual([undefined, 90, 70]);
    const log = host.querySelector(".bot-log")!;
    expect(log.textContent).toContain("本次对话");
    expect(log.textContent).not.toContain("其他对话");
  } finally {
    size.mockRestore();
  }
});

it("retains the visible Bot reply when an earlier page supplies its question", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  workflow.mockImplementation(async call => {
    const req = call.request as { action: string; before?: number } | undefined;
    if (req?.action !== "inbox") return api(call);
    const item = req.before
      ? { sequence: 10, event: "bot.user", data: { requestId: "pair", text: "上一页的问题" } }
      : { sequence: 11, event: "bot.reply", data: { requestId: "pair", response: { text: "正在阅读的回复" } } };
    return { items: [{ ...item, at: 1 }], more: !req.before, pending: false, cursor: 11 };
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const log = host.querySelector<HTMLElement>(".bot-log")!;
  const reply = log.querySelector<HTMLElement>(".bot-reply")!;
  Object.defineProperties(log, { clientHeight: { value: 400 }, scrollHeight: { value: 1400 } });
  reply.getBoundingClientRect = () => new DOMRect(0, log.querySelector(".bot-user") ? 175 : 25, 300, 200);
  await act(async () => {
    log.dispatchEvent(new WheelEvent("wheel", { deltaY: -100, bubbles: true }));
    log.scrollTop = 45;
    log.dispatchEvent(new Event("scroll"));
  });
  expect(log.textContent).toContain("上一页的问题");
  expect(log.querySelector(".bot-reply")).toBe(reply);
  expect(log.scrollTop).toBe(195);
});

it("previews a previous Bot turn without paging until it is selected", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const page = vi.fn();
  workflow.mockImplementation(async call => {
    const req = call.request as { action: string; before?: number } | undefined;
    if (req?.action === "turn_index") return [{ sequence: 1, question: "最早的需求", answer: "最早的回答" }];
    if (req?.action === "inbox") {
      if (req.before) page(req.before);
      const sequence = req.before ? 1 : 90;
      return { items: [{ event: "bot.user", thread: 0, sequence, at: 1,
        data: { text: req.before ? "最早的需求" : "现在的需求" } }],
        more: !req.before, pending: false, cursor: sequence };
    }
    return api(call);
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const first = host.querySelector<HTMLElement>('.turn-rail [aria-posinset="1"]')!;
  await act(async () => { first.dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); });
  expect(host.querySelector(".turn-rail-preview")?.textContent).toContain("最早的回答");
  expect(page).not.toHaveBeenCalled();
  await click(first);
  expect(page).toHaveBeenCalledWith(90);
  expect(host.querySelector(".timeline-item-revealed")?.textContent).toContain("最早的需求");
});

it("routes an inline Bot approval and stop to their originating native turn", async () => {
  const { client, workflow } = homeClient();
  const api = workflow.getMockImplementation()!;
  const ids = ["alpha", "beta"];
  const items = ids.map((requestId, index) => ({
    sequence: index + 1, at: 10, event: "bot.user", data: { requestId, text: "ask " + requestId },
  }));
  workflow.mockImplementation(async call => {
    const action = (call.request as { action: string } | undefined)?.action;
    if (action === "respond_approval" || action === "stop_direct") return null;
    if (action !== "inbox") return api(call);
    return { items, more: false, cursor: 2, pending: true, activeRequests: ids,
      streams: ids.map(requestId => ({ requestId, turnId: "turn-" + requestId, text: "", orchestrator: "codex",
        approvals: [{ turnId: "turn-" + requestId, approvalId: "shared-id", toolName: "commandExecution",
          commandSummary: "echo " + requestId, requestedAtSequence: 3, options: [
            {optionId:"decline",label:"Decline",semanticRole:"reject"},
            {optionId:"allow",label:"Allow",semanticRole:"approve_once"},
          ] }],
      })) };
  });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const rows = host.querySelectorAll(".bot-reply");
  expect(rows).toHaveLength(2);
  expect(rows[1].querySelector(".approval-card")?.textContent).toContain("echo beta");
  await click(rows[1].querySelector(".approval-secondary")!);
  expect(workflow).toHaveBeenCalledWith({ type:"bot", request: expect.objectContaining({
    action:"respond_approval", requestId:"beta", turnId:"turn-beta", approvalId:"shared-id", requestedAtSequence:3, optionId:"decline",
  }) });
  await click(rows[0].querySelector(".bot-live-title button")!);
  expect(workflow).toHaveBeenCalledWith({type:"bot", request:{action:"stop_direct", requestId:"alpha", turnId:"turn-alpha"}});
});
