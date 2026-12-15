// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { CoreClient, ProjectSummary } from "@dogcodes/protocol";
import { WorkflowAssistant } from "./WorkflowAssistant";
import { DeliveryPanel } from "./DeliveryPanel";
import { WorkflowDetail } from "./WorkflowDetail";
import type { Plan, Workflow } from "./types";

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
const change = async (el: HTMLSelectElement, value: string) =>
  act(async () => {
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
  });
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  Object.assign(HTMLDialogElement.prototype, { showModal: vi.fn(), close: vi.fn() });
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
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
    const field = host.querySelector(selector)!;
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
  const workflow = vi.fn(async (call: Record<string, unknown>) => {
    if (call.type === "changes") return { cursor: 1, rows: [flow], more: false };
    if (call.type === "control") return { ...flow, version: 2, status: "paused" };
    if (call.type !== "bot") return [];
    const req = call.request as { action: string; profile: typeof settings.profile; text: string; requestId: string };
    switch (req.action) {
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
  return { workflow, client: { workflow } as unknown as CoreClient };
}

it("starts globally, asks about a linked workflow, and renders a report without executing its text", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const project = host.querySelector(".bot-selects .project-picker-trigger")!;
  const topic = host.querySelector<HTMLSelectElement>(".bot-selects select");
  expect(project.textContent).toContain("由助手识别项目");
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
  expect(host.querySelectorAll(".bot-assignment")).toHaveLength(2);
  expect(host.querySelector(".bot-dispatch")?.textContent).toContain("Kimi");
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
  const grants = host.querySelector(".br-device-grants")?.textContent;
  expect(grants).toContain("(r1) → 浏览器 + 本机桌面");
  expect(grants).toContain("(r2) → 移动模拟器");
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
  await change(host.querySelectorAll<HTMLSelectElement>(".bot-selects select")[0]!, "draft");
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
  expect(host.querySelector(".bot-reply")?.textContent).toContain("查询工作流 · 读取报告");
  expect(host.querySelector<HTMLButtonElement>(".bot-reply button")?.disabled).toBe(true);
  expect(document.querySelector("dialog")).toBeNull();
  expect(workflow.mock.calls.some(([c]) => c.type === "control")).toBe(false);
});

it("saves Bot identity, system prompt and automatic recall preference", async () => {
  const onName = vi.fn();
  const { client, workflow } = homeClient();
  await act(async () =>
    root.render(<WorkflowAssistant onName={onName} client={client} projects={projects} onOpenTask={vi.fn()} />)
  );
  await click(buttonNamed("Bot 设置"));
  expect(host.querySelector<HTMLInputElement>('.bot-autonomy input[value="develop"]')?.checked).toBe(true);
  await click(host.querySelector('.bot-autonomy input[value="deliver"]')!);
  await enterText("Milo", ".bot-settings input");
  await enterText("concise", ".bot-settings textarea");
  await enterText("Use Chinese", ".bot-settings label:has(textarea) + label textarea");
  await click(Array.from(host.querySelectorAll<HTMLInputElement>(".bot-settings input[type=checkbox]")).at(-1)!);
  await click(host.querySelector(".bot-settings .wf-primary")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: {
      action: "save",
      version: 0,
      profile: expect.objectContaining({
        name: "Milo",
        autonomy: "deliver",
        persona: "concise",
        systemPrompt: "Use Chinese",
        recall: false,
      }),
    },
  });
  expect(onName).toHaveBeenLastCalledWith("Milo");
});

it("confirms pause for the linked workflow and returns to global scope on a new topic", async () => {
  const { client, workflow } = homeClient({ decision: { id: "draft", version: 1, control: { action: "pause" } } });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const project = host.querySelector(".bot-selects .project-picker-trigger")!;
  const topic = host.querySelector<HTMLSelectElement>(".bot-selects select");
  await change(topic!, "draft");
  await enterText("先让他们歇会儿，等我说继续");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const expected = { type: "control", id: "draft", version: 1, control: { action: "pause" } };
  expect(workflow).not.toHaveBeenCalledWith(expected);
  await click(buttonNamed("确认"));
  expect(workflow).toHaveBeenCalledWith(expected);
  await click(buttonNamed("新话题"));
  await click(buttonNamed("确认"));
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
  await click(buttonNamed("记忆"));
  expect(workflow).toHaveBeenCalledWith({ type: "memories", projectId: "one" });
  await click(host.querySelector(".bot-nav")!);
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

it("resets the model and effort together when restoring automatic orchestration", async () => {
  const { client, workflow } = homeClient();
  client.availableModels = vi.fn(async () => ({
    defaultModel: "one",
    models: [
      { id: "one", label: "Model One", thinkingOptions: [{ id: "low", label: "low" }], defaultThinking: null },
    ],
  }));
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await click(buttonNamed("Bot 设置"));
  const auto = host.querySelector<HTMLInputElement>(".bot-settings input[type=checkbox]")!;
  expect(auto.checked).toBe(true);
  await click(auto);
  const model = host.querySelector<HTMLSelectElement>(".bot-settings select")!;
  await change(model, "one");
  const effort = host.querySelectorAll<HTMLSelectElement>(".bot-settings select")[1];
  expect(effort.textContent).toContain("低");
  await change(effort, "low");
  await click(auto);
  expect(model.disabled).toBe(true);
  expect(host.querySelectorAll(".bot-settings select")).toHaveLength(1);
  await click(host.querySelector(".bot-settings .wf-primary")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: { action: "save", version: 0, profile: { ...mockProfile.profile, thinking: null } },
  });
});

function inlineRun(join: boolean, otherIds: string[] = []) {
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
    if (call.type === "screenshot") return "anBlZw==";
    if (call.type === "answer") return structuredClone(flow);
    if (call.type === "report") return "## 完整核查\n\n**完成**";
    if (call.type !== "bot") throw Error(String(call.type));
    const req = call.request as { action: string };
    if (req.action === "profile") return mockProfile;
    if (req.action === "runtimes") return { choices: [executor], automatic: executor };
    return { items, cursor: items.length, more: false, pending: false };
  });
  const open = vi.fn();
  const render = async (tasks: unknown[] = []) =>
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
  return { api, step, add, render, open, flow };
}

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

it.each([false, true])("keeps quota wait and recovery in the graph (restored=%s)", async (restored) => {
  const { flow, add, step, render } = inlineRun(true);
  const primary = flow.plan.nodes[0].executor;
  const backup = flow.plan.nodes[2].executor;
  const retryAt = Date.now() + 60_000;
  flow.plan.supervision = { executor: primary, backupExecutor: backup } as Plan["supervision"];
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

it("controls only the card that was clicked, independently of the linked conversation", async () => {
  const { flow, api, add, render } = inlineRun(true, ["other"]);
  add("workflow.started", { workflowId: "other" });
  add("workflow.started", { workflowId: flow.id });
  await render();
  const topic = host.querySelector<HTMLSelectElement>(".bot-topic select")!;
  await change(topic, "other");
  const footer = host.querySelector('[data-bot-run="draft"] .br-footer')!;
  const button = (text: string) => Array.from(footer.querySelectorAll("button")).find((b) => b.textContent === text)!;
  expect(host.querySelector(".bot-composer")?.textContent).not.toMatch(/暂停|恢复|停止|取消运行|定位流程/);
  expect(host.querySelector(".bot-locate")?.textContent).toBe("定位流程");
  await click(button("暂停"));
  expect(document.querySelector("dialog")).toBeNull();
  expect(footer.querySelector(".br-confirm")?.textContent).toContain("正在执行的节点不受影响");
  expect(api.mock.calls.some(([call]) => call.type === "control")).toBe(false);
  await click(button("确认暂停"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 1, control: { action: "pause" } });
  expect(host.querySelector('[data-bot-run="other"] .br-controls')?.textContent).toContain("暂停");
  expect(topic.value).toBe("other");
  await click(button("恢复"));
  await click(button("确认恢复"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 2, control: { action: "resume" } });
  await click(button("停止"));
  await click(button("取消"));
  expect(footer.querySelector(".br-confirm")).toBeNull();
  await click(button("停止"));
  await click(button("确认停止"));
  expect(api).toHaveBeenCalledWith({ type: "control", id: flow.id, version: 3, control: { action: "cancel" } });
  expect(footer.querySelector(".br-controls")).toBeNull();
  expect(api.mock.calls.filter(([call]) => call.type === "control")).toHaveLength(3);
});

it("drops a stale footer confirmation and removes controls after completion", async () => {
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
  expect(card.querySelector("progress")?.value).toBe(3);
  expect(card.querySelector(".br-current")).toBeNull();
  expect(card.querySelector(".br-reports h2")?.textContent).toBe("评估结果");
  expect(card.textContent).not.toContain("旧版");
  expect(api.mock.calls.some(([c]) => c.type === "report")).toBe(false);
  await click(card.querySelector<HTMLElement>(".br-reports button")!);
  expect(api).toHaveBeenCalledWith({ type: "report", id: flow.id, nodeId: "n2", attempt: 2 });
  expect(card.querySelector(".br-full strong")?.textContent).toBe("完成");
  expect(host.querySelector(".bot-composer")).toBeTruthy();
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
  expect(host.querySelector<HTMLSelectElement>(".bot-topic select")?.value).toBe(flow.id);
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
  expect(open).toHaveBeenCalledWith("n0");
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
  expect(host.querySelector(".br-progress progress")?.getAttribute("value")).toBe("0");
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
  add("workflow.started",{workflowId:flow.id});
  await render();
  const panel=host.querySelector(".br-team")!;
  expect(panel.textContent).toContain("余额要保留小数吗？");
  expect(panel.textContent).toContain("补充分录");
  expect(panel.textContent).toContain("使用 balance");
  expect(panel.textContent).toContain("DC01");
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
  expect(card.textContent).toContain("Computer Use · Electron 独立窗口 → codex");
  expect(card.textContent).toContain("Phone Use · iOS 模拟器 → codex");
  expect(card.textContent).toContain("发送给审查 Agent");
  expect(api.mock.calls.some(([call]) => call.type === "start")).toBe(false);
});

it("discloses local drafts before launch and restricts snapshot results to local adoption", async () => {
  const { flow } = inlineRun(true);
  const head = "1".repeat(40);
  flow.plan.delivery = { base:"0".repeat(40), sourceHead:"2".repeat(40), maxReworks:1, candidates:false, checks:["acceptance"] };
  const request = vi.fn();
  await act(async () => root.render(<DeliveryPanel allowPublish plan={flow.plan} request={request}/>));
  expect(host.textContent).toContain("工作区快照");
  expect(host.textContent).toContain("包括未忽略的新文件");
  flow.status = "completed";
  flow.delivery = { head, directory:"/tmp/isolated", round:1, pending:[], checking:false, ready:true,
    issue:null, revisions:[], feedback:[], checks:[] };
  flow.desk = {deadline:100, startAt:1, pending:null, attention:null, turns:1, imports:[], approved:head, history:[]};
  await act(async () => root.render(<DeliveryPanel allowPublish plan={flow.plan} flow={flow} request={request}/>));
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
  await act(async () => root.render(<DeliveryPanel allowPublish plan={flow.plan} flow={flow} request={request}/>));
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
