// @vitest-environment jsdom
import { it, expect, vi, beforeEach } from "vitest";
import type { CoreClient, ProjectReviewRequest, TurnReviewRun } from "@dogcodes/protocol";
import { lanCall } from "../lanApi";
import { reviewClient, type ReviewSnapshot } from "../reviewClient";
import { destination, dispatch, freeze, peers, readRun, tickets, type Peer } from "./consult";
import { identity, material, skillEntry, type Binding, type Env } from "./context";
import { reviewStartOperations } from "../reviewStartOperations";
import { invoke } from "@tauri-apps/api/core";

vi.mock("../lanApi", () => ({ lanCall: vi.fn() }));
vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke: vi.fn(),
}));
const agents = [
  { providerId: "codex", installationId: "A" },
  { providerId: "claude-code", installationId: "B" },
];
const source = {
  taskId: "tsk_a",
  id: "frozen",
  roots: [{ root: { id: "one", path: "/repo" }, files: [{ path: "a.ts", after: { hash: "1" } }] }],
} as ReviewSnapshot;
const peer: Peer = { kind: "peer", key: "machine", revision: "r1", id: "other", version: 4, task: "tsk_other" };
let ctx: Env, started: ProjectReviewRequest[], runs: TurnReviewRun[];
beforeEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
  vi.mocked(invoke).mockResolvedValue(agents);
  localStorage.clear();
  runs = [];
  started = [];
  const client = {
    bootstrap: async () => ({
      tasks: [{ taskId: "tsk_a", projectId: "prj_1" }],
      projects: [{ projectId: "prj_1" }],
      installations: agents.map((e) => ({ ...e, status: "ready" })),
    }),
    reviewExecutors: async () => agents,
    turnReviews: async () => runs,
    startProjectReview: vi.fn(async (request: ProjectReviewRequest) => {
      started.push(request);
      runs.push({ request, status: "running" } as TurnReviewRun);
      throw new Error("lost acknowledgement");
    }),
  } as unknown as CoreClient;
  ctx = {
    project: {
      projectId: "prj_1",
      streamVersion: 1,
      path: "/repo",
      taskCount: 1,
      additionalDirectories: [],
      displayName: "Repo",
    },
    task: "tsk_a",
    scope: "origin",
    client,
    agents: agents.map((executor) => ({ executor })),
    current: agents[0],
    projects: [],
    timeline: [],
    lan: {
      status: { enabled: true, links: [{ key: "machine", revision: "r1" }] },
      catalogs: new Map([
        ["machine", { projects: [{ key: "machine", id: "other", machine: "Win", name: "App", version: 4, allowed: true }] }],
      ]),
    } as unknown as Env["lan"],
  };
});
it("compares a single immutable baseline, recovers lost replies without another turn, leaves the primary unchanged", async () => {
  vi.spyOn(reviewClient, "query").mockResolvedValue({ ...source, id: "check" });
  await dispatch(ctx, destination(ctx), "compare", source, "what changed?", agents);
  expect(started.map((r) => r.sourceSnapshot)).toEqual(["consult:frozen", "consult:frozen"]);
  expect(new Set(started.map((r) => r.runId)).size).toBe(2);
  expect(tickets(ctx)).toHaveLength(2);
  for (const t of tickets(ctx)) {
    expect(reviewStartOperations.read(t.task, t.id)).toBeNull();
    expect((await readRun(ctx, t))?.status).toBe("running");
  }
  expect(started).toHaveLength(2);
  expect(ctx.current).toEqual(agents[0]);
});
it("aborts before dispatch if a selected project changed", async () => {
  vi.spyOn(reviewClient, "query").mockResolvedValue({ ...source, roots: [] });
  await expect(dispatch(ctx, destination(ctx), "compare", source, "?", agents)).rejects.toThrow();
  expect(started).toHaveLength(0);
  expect(tickets(ctx)).toHaveLength(0);
});
it("routes remote queries and receipts through their own task, and fails closed after re-pairing", async () => {
  vi.mocked(lanCall).mockImplementation(async (call: any) => {
    if (call.type === "composer") return { Composer: agents };
    expect(call.key).toBe(peer.key);
    expect(call.task).toBe(peer.task);
    expect(call.project).toBe(peer.id);
    const { kind, args } = call.operation;
    if (kind === "reviewExecutors") return { Runtime: { data: agents } };
    if (kind === "taskState") return { Runtime: { data: { version: 8, sequence: 0 } } };
    if (kind === "reviews") return { Runtime: { data: runs } };
    expect(args.arguments.taskId).toBe("tsk_other");
    if (args.operation === "query") return { Runtime: { data: { ...source, taskId: "tsk_other" } } };
    expect(args.operation).toBe("start_project_review");
    const request = args.arguments;
    runs.push({ request, status: "completed", result: "done" } as TurnReviewRun);
    return { Runtime: { data: runs[0] } };
  });
  const target = destination(ctx, peer);
  const snap = await freeze(target, "review");
  await dispatch(ctx, target, "review", snap, "focus", agents.slice(1));
  expect(ctx.client?.startProjectReview).not.toHaveBeenCalled();
  const ticket = tickets(ctx)[0];
  expect(ticket.task).not.toBe(peer.task);
  expect((await readRun(ctx, ticket))?.result).toBe("done");
  expect(() => destination(ctx, { ...peer, revision: "r2" })).toThrow();
  expect(() => peers([{ ref: peer }, { ref: { ...peer, id: "different" } }] as Binding[])).toThrow();
  ctx.lan?.catalogs.clear();
  await expect(readRun(ctx, ticket)).rejects.toThrow();
});
it("separates built-in commands from skills and refuses a changed executor or changed SKILL.md", async () => {
  const skill = {
    root: 1,
    source: "#1/.agents/skills",
    name: "review",
    description: "",
    path: "review/SKILL.md",
    version: "v1",
  };
  const entry = { ...skillEntry(ctx, skill), scope: identity(ctx), token: "@【review】" };
  vi.mocked(invoke).mockResolvedValueOnce([skill]).mockResolvedValueOnce({ text: "instructions", version: "v1" });
  expect((await material(ctx, entry)).text).toMatch(/^\$review /);
  await expect(material({ ...ctx, current: agents[1] }, entry)).rejects.toThrow();
  vi.mocked(invoke).mockResolvedValueOnce([{ ...skill, version: "v2" }]);
  await expect(material(ctx, entry)).rejects.toThrow();
});

it("runs a review and a comparison directly against their snapshots without a pre-send dialog", async () => {
  const { runCommand } = await import("./ToolsDialog");
  vi.spyOn(reviewClient, "query").mockResolvedValue(source);
  const delivery = { current: () => ctx, clear: vi.fn(), send: vi.fn(), retry: { current: null } };
  await runCommand("review", "check tests", [], delivery);
  expect(started).toHaveLength(1);
  expect(started[0].consultation).toMatchObject({ mode: "review", question: "check tests" });
  await runCommand("compare", "check tests", [], delivery);
  expect(started.slice(1).map((r) => r.executor)).toEqual(agents);
  expect(delivery.clear).toHaveBeenCalledTimes(2);
  expect(delivery.send).not.toHaveBeenCalled();
});
