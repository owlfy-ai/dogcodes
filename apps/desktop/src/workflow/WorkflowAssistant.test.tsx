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
function botFixture(call: Record<string, unknown>) {
  return (call.request as { action: string }).action === "profile"
    ? mockProfile
    : { items: [], pending: false, cursor: 0, more: false };
}
const executor = { providerId: "antigravity", installationId: "test" };
const spec = { id: "proposal", kind: "propose", instruction: "出方案", agent: "gemini", inputs: [] };
const preview = {
  id: "draft",
  project: { match: "ambiguous", ids: ["one", "two"] },
  intent: { goal: "订单统计", nodes: [spec] },
};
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

it("waits for explicit project, Gemini model and supervised permission consent", async () => {
  const workflow = vi.fn(async (call: Record<string, unknown>) => {
    switch (call.type) {
      case "bot":
        return botFixture(call);
      case "changes":
        return { cursor: 0, rows: [], more: false };
      case "preview":
        return preview;
      case "candidates":
        return [executor];
      case "start":
        return state(call.plan as Plan);
      default:
        return [];
    }
  });
  const client = {
    workflow,
    permissionCatalog: async () => ({ modes: [{ id: "default", dangerous: false }] }),
    availableModels: async () => ({ models: ["gemini-a", "gemini-b", "other"].map((id) => ({ id, label: id })) }),
  } as unknown as CoreClient;
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  await click(host.querySelector(".wf-new")!);
  await click(host.querySelector(".wf-example")!);
  await click(host.querySelector("form .wf-primary")!);
  expect(host.querySelector(".wf-choices")?.textContent).toContain("/two");
  expect(host.querySelector(".wf-plan")).toBeNull();
  await click(host.querySelectorAll<HTMLButtonElement>(".wf-choices button")[1]!);
  const model = host.querySelector<HTMLSelectElement>(".wf-pickers select")!;
  expect(Array.from(model.options, (o) => o.value)).toEqual(["", "gemini-a", "gemini-b"]);
  const run = host.querySelector<HTMLButtonElement>(".wf-plan .wf-primary")!;
  expect(run.disabled).toBe(true);
  await change(model, "gemini-b");
  expect(run.disabled).toBe(true);
  await click(host.querySelector(".wf-notice input")!);
  expect(run.disabled).toBe(false);
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
  await click(run);
  expect(workflow.mock.calls.filter(([call]) => call.type === "start")).toEqual([
    [
      expect.objectContaining({
        id: "draft",
        plan: expect.objectContaining({
          projectId: "two",
          projectVersion: 2,
          targetId: "remote",
          nodes: [expect.objectContaining({ executor, model: "gemini-b", access: "supervised" })],
        }),
      }),
    ],
  ]);
  expect(host.querySelectorAll<HTMLSelectElement>(".bot-selects select")[0]?.value).toBe("draft");
  await click(buttonNamed("查看进度"));
  expect(host.querySelector(".workflow-detail")).toBeTruthy();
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

it("sends only a one-shot planning request and requires a fresh project selection", async () => {
  const planner = { providerId: "claude-code", installationId: "one" };
  const workflow = vi.fn(async (call: Record<string, unknown>) => {
    switch (call.type) {
      case "bot":
        return botFixture(call);
      case "changes":
        return { cursor: 7, rows: [], more: false };
      case "planners":
        return [planner];
      case "propose":
        return { ...preview, project: { match: "missing", ids: [] } };
      default:
        return [];
    }
  });
  const client = { workflow, availableModels: async () => ({ models: [] }) } as unknown as CoreClient;
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  await click(host.querySelector(".wf-new")!);
  await click(host.querySelector(".wf-example")!);
  await click(host.querySelector("form [aria-pressed]")!);
  expect(workflow.mock.calls.some(([call]) => call.type === "propose")).toBe(false);
  await click(host.querySelector("form fieldset .wf-primary")!);
  const proposed = workflow.mock.calls.filter(([call]) => call.type === "propose");
  expect(proposed).toEqual([
    [{ type: "propose", text: expect.any(String), model: null, executor: planner, allowWrite: false }],
  ]);
  expect(host.querySelector(".wf-choices")).toBeTruthy();
  expect(workflow.mock.calls.some(([call]) => call.type === "start")).toBe(false);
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
it("lets a manual draft fan out and requires a connected delivery", async () => {
  const client = {
    workflow: async (call: Record<string, unknown>) =>
      call.type === "bot"
        ? botFixture(call)
        : call.type === "changes"
        ? { cursor: 1, rows: [], more: false }
        : call.type === "candidates"
        ? [executor]
        : [],
  } as unknown as CoreClient;
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  const button = (text: string) =>
    Array.from(host.querySelectorAll("button")).find((b) => b.textContent?.includes(text))!;
  await click(host.querySelector(".wf-new")!);
  await click(button("手动编排"));
  await click(button("添加步骤"));
  expect(host.querySelectorAll(".wf-config")).toHaveLength(2);
  await click(host.querySelector(".wf-structure input")!);
  expect(host.textContent).toContain("未汇入");
  await click(button("添加步骤"));
  expect(host.querySelectorAll(".wf-config")).toHaveLength(3);
  expect(host.textContent).not.toContain("未汇入");
  expect(host.querySelectorAll(".wf-structure input:checked")).toHaveLength(2);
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

function homeClient(resolution = preview.project) {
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
    if (call.type === "preview") return preview;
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
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[1]} onOpenTask={vi.fn()} />)
  );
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
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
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
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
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

it("shows the product match while composing in chat and carries it over to the workflow editor", async () => {
  const { client } = homeClient({ match: "unique", ids: ["two"] });
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  vi.useFakeTimers();
  try {
    const text = "在钵钵虾项目中调研订单统计";
    await enterText(text);
    await act(async () => vi.advanceTimersByTimeAsync(350));
    expect(host.querySelector(".bot-recognized")?.textContent).toContain("钵钵虾");
    expect(host.querySelector(".bot-selects .project-picker-trigger")?.getAttribute("data-tooltip")).toBe("/two");
    await click(host.querySelector(".wf-new")!);
    await act(async () => vi.advanceTimersByTimeAsync(350));
    expect(host.querySelector<HTMLTextAreaElement>(".wf-compose textarea")?.value).toBe(text);
    expect(host.querySelector(".wf-project-line .project-picker-trigger")?.getAttribute("data-tooltip")).toBe("/two");
  } finally {
    vi.useRealTimers();
  }
});

it("routes delegation to an editable preview without sending to the chat model", async () => {
  const { client, workflow } = homeClient();
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  await click(host.querySelector(".bot-examples button")!);
  await click(host.querySelector(".bot-composer .composer-submit")!);
  expect(workflow).toHaveBeenCalledWith(expect.objectContaining({ type: "preview", projectId: null }));
  expect(host.querySelector(".wf-choices")).toBeTruthy();
  expect(
    workflow.mock.calls.some(([c]) => c.type === "start" || (c.request as { action: string })?.action === "send")
  ).toBe(false);
});

it("confirms a natural language amendment against the exact step and workflow version", async () => {
  const { client, workflow } = homeClient();
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={null} onOpenTask={vi.fn()} />)
  );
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
    root.render(
      <WorkflowAssistant onName={onName} client={client} projects={projects} current={null} onOpenTask={vi.fn()} />
    )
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
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[1]} onOpenTask={vi.fn()} />)
  );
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
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[1]} onOpenTask={vi.fn()} />)
  );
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
