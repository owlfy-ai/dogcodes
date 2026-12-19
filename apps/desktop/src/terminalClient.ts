import type { ProjectRuntime } from "./projectRuntime";
import { invoke } from "@tauri-apps/api/core";
import { translate as t } from "./i18n";

export type TerminalStatus = "starting" | "running" | "stopping" | "exited" | "failed" | "unknown";
export interface TerminalInfo {
  id: string; epoch: string; projectId: string; directoryIndex: number;
  taskId: string | null; commandId: string | null; label: string; cwd: string; command: string | null;
  status: TerminalStatus; exitCode: number | null; error: string | null; outputEnd: number; createdAt: number;
  /** Current PTY size shared by every attached client; the latest resize wins. */
  cols?: number; rows?: number;
}
export interface OutputBatch { info: TerminalInfo; from: number; next: number; gap: boolean; bytes: number[] }
export type TerminalOutput = { kind: "data"; bytes: number[] } | { kind: "state"; info: TerminalInfo }
  | { kind: "gap" } | { kind: "disconnected"; error: string };
export interface TerminalConnection { id: string; detach: () => void }
export const terminalActive = (info: TerminalInfo) => ["starting", "running", "stopping"].includes(info.status);
export const terminalEnded = (info: TerminalInfo) => info.status === "exited" || info.status === "failed";

// One bounded long poll per attached view. Detach drops only this reader; the
// service drains the PTY regardless of whether any view is attached.
export function followTerminal(info: TerminalInfo, receive: (event: TerminalOutput) => void, read?: (id: string, after: number) => Promise<OutputBatch>): TerminalConnection {
  let detached = false;
  const expectedId = info.id, expectedEpoch = info.epoch;
  receive({ kind: "state", info });
  void (async () => {
    let cursor = 0, state = "";
    try {
      while (!detached) {
        const batch = read ? await read(expectedId, cursor) : await invoke<OutputBatch>("core_terminal_read", { id: expectedId, after: cursor });
        if (detached) return;
        if (batch.info.id !== expectedId || batch.info.epoch !== expectedEpoch) throw new Error(t("terminalClient.identityChanged"));
        if (batch.gap) receive({ kind: "gap" });
        if (batch.bytes.length) receive({ kind: "data", bytes: batch.bytes });
        cursor = batch.next;
        const current = JSON.stringify([batch.info.status, batch.info.exitCode, batch.info.error]);
        if (current !== state) { state = current; receive({ kind: "state", info: batch.info }); }
        // A completed process can still have more buffered output to drain.
        if (!terminalActive(batch.info) && cursor >= batch.info.outputEnd) return;
      }
    } catch (error) {
      if (!detached) receive({ kind: "disconnected", error: String(error) });
    }
  })();
  return { id: expectedId, detach: () => { detached = true; } };
}
export const terminalClient = {
  open: async (projectId: string, directoryIndex: number, cols: number, rows: number,
    receive: (event: TerminalOutput) => void, operationId: string, taskId?:string): Promise<TerminalConnection> => {
    let existing: TerminalInfo | undefined;
    try { existing = await invoke<TerminalInfo>("core_terminal_get", { id: operationId }); } catch { /* same-ID launch below */ }
    if (existing && (existing.projectId !== projectId || existing.directoryIndex !== directoryIndex || existing.taskId !== (taskId ?? null))) throw new Error(t("terminalClient.idInUse"));
    const info = existing ?? await invoke<TerminalInfo>("core_terminal_open", { projectId, directoryIndex, cols, rows, operationId, taskId });
    return followTerminal(info, receive);
  },
  attach: async (id: string, receive: (event: TerminalOutput) => void): Promise<TerminalConnection> =>
    followTerminal(await invoke<TerminalInfo>("core_terminal_get", { id }), receive),
  list: (projectId: string) => invoke<TerminalInfo[]>("core_terminal_list", { projectId }),
  get: (id: string) => invoke<TerminalInfo>("core_terminal_get", { id }),
  input: (id: string, request: Record<string, unknown>) => invoke<unknown>("core_terminal_input", { request: { ...request, terminalId: id } }),
  resize: (id: string, cols: number, rows: number) => invoke<void>("core_terminal_resize", { id, cols, rows }),
  close: (id: string, expectedEpoch: string) => invoke<void>("core_terminal_close", { id, expectedEpoch }),
};
export type TerminalApi = typeof terminalClient;

/** What a shell opened on a host, outside any project, is listed under. Set by the service. */
export const hostTerminalScope = (targetId: string) => `target:${targetId}`;

const hostClients = new Map<string, TerminalApi>();

/** The same terminal operations for shells on a host. The service picks the directory. */
export function hostTerminalClient(targetId: string): TerminalApi {
  let client = hostClients.get(targetId);
  if (!client) hostClients.set(targetId, client = {
    ...terminalClient,
    open: async (_scope, _directoryIndex, cols, rows, receive, operationId) => {
      let existing: TerminalInfo | undefined;
      try { existing = await invoke<TerminalInfo>("core_terminal_get", { id: operationId }); } catch { /* same-ID launch below */ }
      if (existing && existing.projectId !== hostTerminalScope(targetId)) throw new Error(t("terminalClient.idInUse"));
      return followTerminal(existing ?? await invoke<TerminalInfo>("core_terminal_open_on_target", { targetId, operationId, cols, rows }), receive);
    },
  });
  return client;
}

export function lanTerminal(runtime: ProjectRuntime): TerminalApi {
  const call = async <T>(action: string, args: Record<string, unknown> = {}) =>
    runtime.ids(await runtime.call<T>("terminal", { action, ...args }), true);
  const follow = (info: TerminalInfo, receive: (e: TerminalOutput) => void) =>
    followTerminal(info, receive, (id, after) => call("read", { id, after }));
  const get = (id: string) => call<TerminalInfo>("get", { id });
  return {
    get,
    list: () => call("list"),
    open: async (_, directoryIndex, cols, rows, receive, id) => {
      const info = await get(id).catch(() => call<TerminalInfo>("open", { id, directoryIndex, cols, rows }));
      return follow(info, receive);
    },
    attach: async (id, receive) => follow(await get(id), receive),
    input: (id, request) => call("input", { id, request: { ...request, terminalId: id } }),
    resize: (id, cols, rows) => call("resize", { id, cols, rows }),
    close: (id, epoch) => call("close", { id, epoch }),
  };
}
