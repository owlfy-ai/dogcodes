// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { lanCall } from "../lanApi";
import { reviewClient } from "../reviewClient";
import { projectHost } from "../projectRuntime";
import { identity, material, type Ref, type Binding, type Env } from "./context";
import { jobs } from "./mentionJobs";
import { sendMentions, type Delivery } from "./sendMentions";

vi.mock("../lanApi", async (original) => ({ ...(await original<typeof import("../lanApi")>()), lanCall: vi.fn() }));
vi.mock("../projectRuntime", async (original) => ({
  ...(await original<typeof import("../projectRuntime")>()),
  projectHost: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke: vi.fn(),
}));
const codex = { providerId: "codex", installationId: null };
const claude = { providerId: "claude-code", installationId: null };
const project = {
  projectId: "prj_x",
  path: "/repo",
  displayName: "Repo",
  additionalDirectories: [],
  streamVersion: 1,
  taskCount: 0,
} as const;
const peer = { kind: "peer", key: "peer1", id: "prj_remote", task: "tsk_other", revision: "r1", version: 3 } as const;
const projectOnPeer = {
  key: peer.key,
  id: peer.id,
  version: peer.version,
  machine: "Win",
  name: "remote",
};
const open = vi.fn(),
  refreshHistory = vi.fn(),
  send = vi.fn(),
  clear = vi.fn();
let ctx: Env, delivery: Delivery;
function bind(ref: Ref, label = ref.kind as string): Binding {
  return { label, ref, token: "@【" + label + "】", category: "context", scope: identity(ctx) };
}
function deliver(...refs: Binding[]) {
  return sendMentions(refs.map((b) => b.token).join(" ") + " inspect this", refs, delivery);
}
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  ctx = {
    scope: "active",
    task: "tsk_local",
    project: { ...project, additionalDirectories: [] },
    projects: [],
    timeline: [],
    agents: [{ executor: codex }, { executor: claude }],
    current: codex,
    lan: {
      status: { enabled: true, links: [{ key: peer.key, revision: "r1" }] },
      catalogs: new Map([[peer.key, { projects: [projectOnPeer], assistants: ["codex"] }]]),
      open,
      refreshHistory,
    } as unknown as Env["lan"],
  };
  delivery = { current: () => ctx, send, clear, retry: { current: null } };
});
afterEach(() => vi.restoreAllMocks());

it("routes a named agent and passes only paths for files, folders and projects, even with spaces", async () => {
  const other = { ...project, projectId: "prj_b", path: "/other repo", streamVersion: 3 };
  ctx.client = { bootstrap: async () => ({ projects: [other] }) } as any;
  ctx.tasks = [{ taskId: ctx.task, projectId: project.projectId, workingDirectory: "/worktree" }] as any;
  await deliver(
    bind({ kind: "agent", executor: claude }),
    bind({ kind: "file", file: { root: 0, path: "a.ts", directory: false } }),
    bind({ kind: "file", file: { root: 0, path: "src", directory: true } }, "src"),
    bind({ kind: "project", id: "prj_b", version: 3 })
  );
  expect(send).toHaveBeenCalledWith("/worktree/a.ts /worktree/src/ /other repo inspect this", claude);
  expect(invoke).not.toHaveBeenCalled();
  expect(lanCall).not.toHaveBeenCalled();
});
it("keeps directories relative to the active LAN workspace, and preserves Windows separators on a Windows host", async () => {
  const file = { kind: "file", file: { root: 0, path: "app/src", directory: true } } as const;
  ctx.project!.path = "C:\\work\\project";
  await deliver(bind(file));
  expect(send.mock.calls[0][0]).toBe("C:\\work\\project\\app\\src\\ inspect this");
  ctx.remote = projectOnPeer;
  await deliver(bind(file));
  expect(send.mock.calls[1][0]).toBe("./app/src/ inspect this");
  expect(lanCall).not.toHaveBeenCalled();
});
it("runs a named project agent, keeps the result in the origin and never switches to the remote task", async () => {
  vi.mocked(lanCall)
    .mockResolvedValueOnce({ Project: { agents: ["codex", "claude-code"] } })
    .mockResolvedValueOnce({ Sent: { task: "tsk_new" } });
  await deliver(bind({ ...peer, provider: "claude-code" }));
  const call = vi.mocked(lanCall).mock.calls[1][0] as any;
  expect(call).toMatchObject({
    type: "mention",
    key: peer.key,
    revision: "r1",
    request: {
      target: { kind: "project", id: peer.id, version: 3 },
      action: { kind: "start", provider: "claude-code", prompt: "inspect this" },
    },
  });
  expect(call.request.task).toBeUndefined();
  expect(open).not.toHaveBeenCalled();
  expect(jobs(ctx.scope)).toMatchObject([
    { operation: call.request.operation, label: "Win · remote", provider: "claude-code" },
  ]);
  expect(JSON.stringify(jobs(ctx.scope))).not.toContain("inspect this");
  expect(refreshHistory).toHaveBeenCalledOnce();
  expect(clear).toHaveBeenCalledOnce();
  expect(send).not.toHaveBeenCalled();
});
it("keeps an invited Bot on one request after a lost acknowledgement and quotes only visible turns", async () => {
  const attempts: {requestId: string; text:string}[] = [];
  ctx.client = { workflow: async (input:any) => {
    if(input.type==="bots")return [{id:"guest",name:"Reviewer"}];
    const req=input.call.request;
    if(req.action==="profile")return {version:1};
    if(req.action==="send"){
      attempts.push(req);
      if (attempts.length===1)throw new Error("Network");
      return {};
    }
    throw Error(req.action);
  }} as any;
  ctx.timeline = [
    {sequence:1, taskId:ctx.task, kind:"user_message", text:"Earlier question\n\n<dogcodes-context>\nprivate data\n</dogcodes-context>"},
    {sequence:2, taskId:ctx.task, kind:"tool_call", text:"private tool"},
    {sequence:3, taskId:"tsk_elsewhere", kind:"user_message", text:"private chat"},
    {sequence:4, taskId:ctx.task, kind:"assistant_message", text:"Earlier answer"},
  ] as any;
  const guest = bind({kind:"bot",id:"guest"},"Reviewer");
  await expect(deliver(guest)).rejects.toThrow();
  expect(jobs(ctx.scope)).toEqual([]);
  await deliver(guest);
  expect(attempts).toHaveLength(2);
  expect(attempts[1].requestId).toBe(attempts[0].requestId);
  expect(attempts[1].text).toContain("Earlier question");
  expect(attempts[1].text).toContain("Earlier answer");
  expect(attempts[1].text).not.toContain("private");
  expect(jobs(ctx.scope)).toHaveLength(1);
  expect(send).not.toHaveBeenCalled();
});

it("reuses the remote operation ID when retrying a lost acknowledgement", async () => {
  const info = { Project: { agents: ["codex"] } };
  vi.mocked(lanCall)
    .mockResolvedValueOnce(info)
    .mockRejectedValueOnce("Network")
    .mockResolvedValueOnce(info)
    .mockResolvedValueOnce({ Sent: { task: "tsk_new" } });
  await expect(deliver(bind(peer))).rejects.toThrow();
  expect(clear).not.toHaveBeenCalled();
  await deliver(bind(peer));
  expect(vi.mocked(lanCall).mock.calls[1][0]).toEqual(vi.mocked(lanCall).mock.calls[3][0]);
});
it("blocks cross-host context, attachments, stale pairings, permission loss and ambiguous recipients without fallback", async () => {
  await expect(deliver(bind(peer), bind({ kind: "changes" }))).rejects.toThrow();
  await expect(deliver(bind(peer), bind({ kind: "agent", executor: codex }))).rejects.toThrow();
  ctx.hasAttachments = true;
  await expect(deliver(bind(peer))).rejects.toThrow();
  ctx.hasAttachments = false;
  await expect(deliver(bind({ ...peer, revision: "old" }))).rejects.toThrow();
  expect(lanCall).not.toHaveBeenCalled();
  vi.mocked(lanCall).mockRejectedValueOnce("Denied");
  await expect(deliver(bind(peer))).rejects.toThrow();
  expect(lanCall).toHaveBeenCalledTimes(1);
  expect(send).not.toHaveBeenCalled();
  expect(clear).not.toHaveBeenCalled();
});
it("delivers evidence from messages, notes, previous conversations, changes, latest failure and review results", async () => {
  ctx.timeline = [{ itemId: "m", text: "current conversation", kind: "user_message" }] as any;
  ctx.client = {
    bootstrap: async () => ({ tasks: [{ taskId: "tsk_other", projectId: project.projectId, streamVersion: 2 }] }),
    timeline: async () => [{ kind: "assistant_message", text: "prior answer" }],
    workflow: async () => [{ id: "n", kind: "note", version: 1, projectId: project.projectId, text: "project rule" }],
    turnReviews: async () => [{ createdAt: "now", request: { executor: codex }, result: "review finding" }],
  } as any;
  vi.spyOn(reviewClient, "query").mockResolvedValue({ roots: [{ files: [{ path: "foo.ts", kind: "added" }] }] } as any);
  vi.mocked(projectHost).mockReturnValue({
    terminal: () => ({ list: async () => [{ status: "failed", epoch: 3, createdAt: 5, outputEnd: 9 }] }),
    output: async () => ({ info: { epoch: 3 }, bytes: Array.from(new TextEncoder().encode("run failed")) }),
  } as any);
  await deliver(
    bind({ kind: "message", id: "m" }),
    bind({ kind: "history", id: "tsk_other", version: 2 }),
    bind({ kind: "memory", id: "n", version: 1 }),
    bind({ kind: "changes" }),
    bind({ kind: "issue" }),
    bind({ kind: "findings" })
  );
  const text = send.mock.calls[0][0];
  for (const expected of [
    "current conversation",
    "prior answer",
    "project rule",
    "review finding",
    "foo.ts (added)",
    "run failed",
  ])
    expect(text).toContain(expected);
  expect(text).not.toContain("@【");
  await expect(material(ctx, bind({ kind: "memory", id: "n", version: 2 }))).rejects.toThrow();
});

it("can ask a host with no shared projects, binding the receipt to a new origin without sending local history", async () => {
  ctx.lan!.catalogs.set(peer.key, { projects: [], name: "Win", assistants: ["claude-code"] });
  ctx.task = null;
  ctx.startMentionThread = vi.fn(async () => "tsk_origin" as const);
  ctx.openTask = vi.fn();
  ctx.timeline = [{ text: "secret" }] as any;
  vi.mocked(lanCall).mockResolvedValueOnce({ Sent: { task: "tsk_scratch" } });
  const host = bind({ kind: "machine", key: peer.key, revision: "r1" });
  await deliver(host);
  expect(lanCall).toHaveBeenCalledOnce();
  expect(lanCall).toHaveBeenCalledWith({
    type: "mention",
    key: peer.key,
    revision: "r1",
    request: {
      operation: expect.any(String),
      target: { kind: "machine" },
      action: { kind: "start", provider: "claude-code", prompt: "inspect this" },
    },
  });
  expect(send).not.toHaveBeenCalled();
  expect(open).not.toHaveBeenCalled();
  expect(ctx.openTask).toHaveBeenCalledWith("tsk_origin");
  expect(jobs("tsk_origin")).toMatchObject([{ label: "Win" }]);
  expect(jobs(ctx.scope)).toEqual([]);
  await expect(deliver(host, bind(peer))).rejects.toThrow();
  await expect(deliver(host, bind({ kind: "changes" }))).rejects.toThrow();
  await expect(deliver(bind({ kind: "machine", key: peer.key, revision: "old" }))).rejects.toThrow();
  expect(lanCall).toHaveBeenCalledOnce();
});

it("requests a peer update before dispatching to a host without mention support", async () => {
  ctx.lan!.catalogs.set(peer.key, { projects: [projectOnPeer] });
  await expect(deliver(bind(peer))).rejects.toThrow(/DogCodes/);
  expect(lanCall).not.toHaveBeenCalled();
  expect(clear).not.toHaveBeenCalled();
  expect(send).not.toHaveBeenCalled();
});

it("binds a remote bot to the selected pairing and never falls back to the host agent", async () => {
  const host = { projects: [], name: "Win", assistants: ["codex"], bots: [{ id: null, name: "Shepherd" }] };
  ctx.lan!.catalogs.set(peer.key, host);
  const ref = { kind: "remoteBot", key: peer.key, revision: "r1", id: null } as const;
  const bot = bind(ref, "Win · Shepherd");
  expect((await material(ctx, bot, true)).text).toContain("Win · Shepherd");
  await expect(deliver(bot, bind({ kind: "changes" }))).rejects.toThrow();
  await expect(deliver(bind({ ...ref, revision: "old" }))).rejects.toThrow();
  ctx.lan!.catalogs.set(peer.key, { ...host, bots: [] });
  await expect(deliver(bot)).rejects.toThrow();
  expect(lanCall).not.toHaveBeenCalled();
  expect(send).not.toHaveBeenCalled();
  expect(clear).not.toHaveBeenCalled();
});
