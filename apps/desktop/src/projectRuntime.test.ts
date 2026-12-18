import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { bindRuntime, invoke, ProjectRuntime, watchRuntime } from "./projectRuntime";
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
