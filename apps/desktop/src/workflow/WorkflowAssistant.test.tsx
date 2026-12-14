// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { CoreClient, ProjectSummary } from "@dogcodes/protocol";
import { WorkflowAssistant } from "./WorkflowAssistant";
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

function homeClient(resolution = { match: "ambiguous", ids: ["one", "two"] }) {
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
    if (call.type === "resolve_project") return { mention: "钵钵虾", project: resolution };
    if (call.type === "control") return { ...flow, version: 2, status: "paused" };
    if (call.type !== "bot") return [];
    const req = call.request as { action: string; profile: typeof settings.profile; text: string };
    switch (req.action) {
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
            data: { name: "DogCodes", projectId: "one", response: { text: "正在执行" } },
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
  expect(project.textContent).toContain("自动识别项目");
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

it("routes a pasted product name to the resolved project and detaches an unrelated workflow", async () => {
  const { client, workflow } = homeClient({ match: "unique", ids: ["two"] });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await change(host.querySelector<HTMLSelectElement>(".bot-selects select")!, "draft");
  await enterText("在钵钵虾项目中，订单统计在哪里？");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", projectId: "two", workflowId: null }),
  });
});

it("waits for a choice when the mentioned project is ambiguous, even with a linked workflow", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await change(host.querySelector<HTMLSelectElement>(".bot-selects select")!, "draft");
  await enterText("在钵钵虾项目中，订单统计在哪里？");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const choices = host.querySelectorAll<HTMLButtonElement>(".bot-uncertain button");
  expect(choices).toHaveLength(2);
  expect(workflow).not.toHaveBeenCalledWith({ type: "bot", request: expect.objectContaining({ action: "send" }) });
  await click(choices[1]!);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", projectId: "two", workflowId: null }),
  });
});

it("recognizes the product without the word project and routes the entire message to the Bot once", async () => {
  const { client, workflow } = homeClient({ match: "unique", ids: ["one"] });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const text = "钵钵虾的功能还有什么不完善的，claude和kimi都看一下";
  vi.useFakeTimers();
  try {
    await enterText(text);
    await act(async () => vi.advanceTimersByTimeAsync(350));
    expect(host.querySelector(".bot-recognized")?.textContent).toContain("钵钵虾");
  } finally {
    vi.useRealTimers();
  }
  expect(host.querySelector(".wf-new, .wf-compose, .bot-examples")).toBeNull();
  expect(host.textContent).not.toMatch(/手动编排|编排任务|用模型规划|预览计划/);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", text, projectId: "one" }),
  });
  expect(workflow.mock.calls.some(([c]) => ["preview", "propose", "start"].includes(String(c.type)))).toBe(false);
});

it("lets the model interpret free-form assignments without leaking a previous project", async () => {
  const { client, workflow } = homeClient({ match: "missing", ids: [] });
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await change(host.querySelector<HTMLSelectElement>(".bot-selects select")!, "draft");
  const text = "顺便看看钵钵虾项目，找两个人分头查查退货流程";
  await enterText(text);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith({
    type: "bot",
    request: expect.objectContaining({ action: "send", text, projectId: null, workflowId: null }),
  });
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
      items: [{ sequence: 1, at: 0, event: "bot.reply", data: { name: "DogCodes", response: { dispatch } } }],
      cursor: 1,
      pending: false,
      more: false,
    };
  });
  await act(async () =>
    root.render(
      <WorkflowAssistant client={{ workflow } as unknown as CoreClient} projects={projects} onOpenTask={vi.fn()} />
    )
  );
  expect(host.querySelectorAll(".bot-assignment")).toHaveLength(2);
  expect(host.querySelector(".bot-dispatch")?.textContent).toContain("Kimi");
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
  await click(buttonNamed("允许执行"));
  expect(workflow).toHaveBeenCalledWith({ type: "start", ...dispatch });
  expect(host.querySelector(".bot-dispatch .wf-primary")).toBeNull();
});

it("confirms a natural language amendment against the exact step and workflow version", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  await change(host.querySelectorAll<HTMLSelectElement>(".bot-selects select")[0]!, "draft");
  await enterText("给 proposal 补充：核对退款口径");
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

it("saves Bot identity, system prompt and automatic recall preference", async () => {
  const onName = vi.fn();
  const { client, workflow } = homeClient();
  await act(async () =>
    root.render(<WorkflowAssistant onName={onName} client={client} projects={projects} onOpenTask={vi.fn()} />)
  );
  await click(buttonNamed("Bot 设置"));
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
        persona: "concise",
        systemPrompt: "Use Chinese",
        recall: false,
      }),
    },
  });
  expect(onName).toHaveBeenLastCalledWith("Milo");
});

it("confirms pause for the linked workflow and returns to global scope on a new topic", async () => {
  const { client, workflow } = homeClient();
  await act(async () => root.render(<WorkflowAssistant client={client} projects={projects} onOpenTask={vi.fn()} />));
  const project = host.querySelector(".bot-selects .project-picker-trigger")!;
  const topic = host.querySelector<HTMLSelectElement>(".bot-selects select");
  await change(topic!, "draft");
  await enterText("暂停");
  await click(host.querySelector(".bot-composer .composer-submit")!);
  const expected = { type: "control", id: "draft", version: 1, control: { action: "pause" } };
  expect(workflow).not.toHaveBeenCalledWith(expected);
  await click(buttonNamed("确认"));
  expect(workflow).toHaveBeenCalledWith(expected);
  await click(buttonNamed("新话题"));
  await click(buttonNamed("确认"));
  expect(workflow).toHaveBeenCalledWith({ type: "bot", request: expect.objectContaining({ action: "reset" }) });
  expect(project.textContent).toContain("自动识别项目");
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
