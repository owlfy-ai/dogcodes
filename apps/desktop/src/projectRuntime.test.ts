import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { bindProjectHosts, projectHost, bindRuntime, invoke, ProjectRuntime, watchRuntime } from "./projectRuntime";
import { lanTerminal } from "./terminalClient";
const api = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: api, isTauri: () => true }));

describe("project runtime", () => {
  const scope = { key: "Windows", task: "tsk_42", project: "p" };
  const runtime = new ProjectRuntime(scope);
  const taskId = runtime.id;
  let release: () => void;
  beforeEach(() => { api.mockReset(); release = bindRuntime(runtime); });
  afterEach(() => release());

  it("routes local, SSH, LAN and LAN-managed SSH through the owning Core", async () => {
    const unbind = bindProjectHosts({
      projects: [{ projectId: "prj_1", targetId: "server", path: "/repo", taskCount: 1, additionalDirectories: [], displayName: "P" }],
      tasks: [{ taskId: "tsk_ssh", projectId: "prj_1", title: "session", preferredExecutor: { providerId: "codex", installationId: null }, streamVersion: 1, activePrimaryRun: null }],
    });
    const relay = new ProjectRuntime({ ...scope, key: "second" }, "server");
    const stop = bindRuntime(relay);
    try {
      for (const [id, route] of [["tsk_local", "local"], ["tsk_ssh", "ssh"], [taskId, "lan"], [relay.id, "lan-ssh"]]) {
        const host = projectHost(id);
        expect(host.route).toBe(route);
        expect(host.capabilities.localPaths).toBe(route === "local");
        expect(host.capabilities.computerUse).toBe(route === "local");
        const paired = route.startsWith("lan");
        api.mockResolvedValueOnce(paired ? { Runtime: { data: ["/repo"] } } : ["/repo"]);
        expect(await invoke("core_workspace_roots", { taskId: id })).toEqual(["/repo"]);
        const last = api.mock.calls.at(-1)!;
        expect(last[0]).toBe(paired ? "core_lan_control" : "core_workspace_roots");
        if (paired) expect(last[1].call).toMatchObject({ key: host.owner, task: scope.task, project: scope.project });
      }
    } finally { unbind(); stop(); }
    expect(projectHost(relay.id).connected).toBe(false);
    expect(() => projectHost(relay.id).terminal()).toThrow();
  });

  it("reads once on subscribe, skips idle polls and resyncs after a LAN interruption", async () => {
    vi.useFakeTimers();
    const refresh = vi.fn(), error = vi.fn(), cancelled = vi.fn();
    const directory = { taskId, root: 0, path: "" };
    api.mockResolvedValue({ Runtime: { data: false } })
      .mockResolvedValueOnce({ Runtime: { data: false } })
      .mockRejectedValueOnce(new Error("offline"));
    const stop = watchRuntime(taskId, refresh, error, directory);
    watchRuntime(taskId, cancelled, undefined, directory)();
    try {
      await vi.advanceTimersByTimeAsync(0);
      expect(cancelled).not.toHaveBeenCalled();
      expect(refresh).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(120);
      expect(error).toHaveBeenLastCalledWith(expect.stringContaining("offline"));
      await vi.advanceTimersByTimeAsync(3000);
      expect(error).toHaveBeenLastCalledWith("");
      expect(refresh).toHaveBeenCalledTimes(2);
      await vi.advanceTimersByTimeAsync(120);
      expect(refresh).toHaveBeenCalledTimes(2);
    } finally { stop(); vi.useRealTimers(); }
  });

  it("routes a native id only locally, and never falls back when unbound", async () => {
    await invoke("core_workspace_roots", { taskId: scope.task });
    expect(api).toHaveBeenCalledWith("core_workspace_roots", { taskId: scope.task });
    release();
    await expect(invoke("core_workspace_roots", { taskId })).rejects.toThrow();
    expect(api).toHaveBeenCalledTimes(1);
  });
  it("requests child history only from the owning task", async () => {
    api.mockResolvedValueOnce({ Runtime: { data: [] } });
    await invoke("core_subagent_history", { taskId, itemId: `tool:${taskId}:a` });
    expect(api.mock.calls[0][1].call).toEqual({ type: "runtime", ...scope,
      operation: { kind: "subagent", args: `tool:${scope.task}:a` } });
  });
  it("scopes reads and mutation receipts without rewriting patches", async () => {
    const file = { taskId, path: taskId, root: 0 };
    api.mockResolvedValueOnce({ Runtime: { data: { text: scope.task } } });
    expect(await invoke("core_workspace_preview", file)).toEqual({ text: scope.task });
    expect(api.mock.calls[0][1].call).toEqual({ type: "runtime", ...scope, operation:
      { kind: "preview", args: { ...file, taskId: scope.task } } });
    api.mockResolvedValueOnce({ Runtime: { data: { taskId: scope.task, path: scope.task } } });
    const args = { operationId: "op", request: file };
    expect(await invoke("core_turn_undo", args)).toEqual({ taskId, path: scope.task });
    expect(api.mock.calls[1][1].call.operation.args).toEqual({ operation: "undo",
      arguments: { operationId: "op", request: { ...file, taskId: scope.task } } });
  });
  it("routes text searches to the project and preserves typed mutation errors", async () => {
    api.mockResolvedValueOnce({ Runtime: { data: { files: [], partial: false } } });
    await invoke("core_workspace_find_files", { taskId, query: "src/main", hideNoise: true });
    expect(api.mock.calls[0][1].call.operation).toEqual({ kind: "find", args: { taskId: scope.task, query: "src/main", hideNoise: true } });
    const failure = { kind: "rejected", code: "stale", message: "Changed" };
    api.mockResolvedValueOnce({ Runtime: { data: { Err: failure } } });
    await expect(invoke("core_project_run_edit", { request: { taskId, operationId: "op" } })).rejects.toEqual(failure);
  });
  it("keeps terminal ids in the owning runtime and surfaces denial", async () => {
    api.mockResolvedValue({ Runtime: { error: "Denied" } });
    await expect(lanTerminal(runtime).get("pty")).rejects.toThrow("Denied");
    expect(api.mock.calls[0][1].call.operation).toEqual({ kind: "terminal", args: { action: "get", id: "pty" } });
  });
  it("uses only the explicitly selected device for the lifetime of the panel", async () => {
    api.mockResolvedValue({ Runtime: { data: {} } });
    const stop = await runtime.useLocal("phone");
    await runtime.device("phone", { type: "status" });
    await runtime.device("browser", { type: "status" });
    stop();
    expect(api.mock.calls.map(([, { call }]) => call.type)).toEqual(["provide", "provide", "runtime", "provide"]);
    const session = api.mock.calls[0][1].call.session;
    expect(api.mock.calls[3][1].call).toEqual({ type: "provide", ...scope, session, device: "phone", action: "stop" });
  });
});
