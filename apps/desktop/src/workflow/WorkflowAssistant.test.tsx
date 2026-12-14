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
  await click(host.querySelector(".wf-example")!);
  await click(host.querySelector("form .wf-primary")!);
  const project = host.querySelector<HTMLSelectElement>(".wf-content select")!;
  expect(project.value).toBe("");
  expect(host.querySelector(".wf-plan")).toBeNull();
  await change(project, "two");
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
  await click(host.querySelector(".wf-example")!);
  await click(host.querySelector("form [aria-pressed]")!);
  expect(workflow.mock.calls.some(([call]) => call.type === "propose")).toBe(false);
  await click(host.querySelector("form fieldset .wf-primary")!);
  const proposed = workflow.mock.calls.filter(([call]) => call.type === "propose");
  expect(proposed).toEqual([
    [{ type: "propose", text: expect.any(String), model: null, executor: planner, allowWrite: false }],
  ]);
  expect(host.querySelector<HTMLSelectElement>(".wf-content select")!.value).toBe("");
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
      call.type === "changes" ? { cursor: 1, rows: [], more: false } : call.type === "candidates" ? [executor] : [],
  } as unknown as CoreClient;
  await act(async () =>
    root.render(<WorkflowAssistant client={client} projects={projects} current={projects[0]} onOpenTask={vi.fn()} />)
  );
  const button = (text: string) =>
    Array.from(host.querySelectorAll("button")).find((b) => b.textContent?.includes(text))!;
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
