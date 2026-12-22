import { createInvalidationSubscriber } from "./invalidationWatch";
import { runOperations } from "./projectRunOperations";
import { availableAgentExecutors } from "./availableAgentExecutors";
import { invoke, watchRuntime, type ProjectRuntime } from "./projectRuntime";
import type { ExecutorRef } from "@dogcodes/protocol";
import { terminalClient, lanTerminal, followTerminal, terminalEnded, type TerminalApi, type TerminalInfo } from "./terminalClient";
import { translate as t } from "./i18n";
import type { AgentModelChoice } from "./AuxiliaryModelPicker";
import { auxiliaryModelCache } from "./modelCatalogCache";
import { TauriCoreClient } from "./tauriClient";

export interface ProjectRunCommand { id: string; label: string; command: string; cwd: string; source: string; pinned?: boolean }
export interface ProjectRunDirectory { path: string; status: "analyzing" | "ready" | "error"; commands: ProjectRunCommand[]; error: string | null; userModified?: boolean }
export type ProjectRunEdit = { action: "rename"; label: string } | { action: "delete" } | { action: "pin"; pinned: boolean };
export interface ProjectRunCatalog { projectId: string; platform: string; shell: string; generation: string; executor: ExecutorRef | null; model?: string | null; thinking?: string | null; directories: ProjectRunDirectory[] }
export interface RunProcess { id: string; api: TerminalApi; stop: (options?: { waitForExit?: boolean }) => Promise<void> }
function process(id: string, onExit: (info?: TerminalInfo) => void, start?: (cols: number, rows: number) => Promise<TerminalInfo>, restored?: TerminalInfo, terminal = terminalClient): RunProcess {
  let stopping = false, attempted = false, canceledBeforeStart = false;
  let opening: Promise<TerminalInfo> | undefined, closing: Promise<void> | undefined;
  let target = restored && { id: restored.id, epoch: restored.epoch };
  let dimensions: { cols: number; rows: number } | undefined;
  const bind = (info: TerminalInfo) => {
    if (info.id !== id || target && info.epoch !== target.epoch) throw new Error(t("runClient.identityChanged"));
    target = { id: info.id, epoch: info.epoch };
    return info;
  };
  const closeTarget = () => {
    if (!target) throw new Error(t("runClient.startUnconfirmed"));
    closing ??= terminal.close(id, target.epoch).catch(error => { closing = undefined; throw error; });
    return closing;
  };
  return {
    id,
    api: {
      ...terminal,
      open: async (_projectId, _index, cols, rows, receive) => {
        if (stopping && !attempted && start) { onExit(); throw new Error(t("runClient.cancelled")); }
        dimensions ??= { cols, rows };
        const reconnectOnly = attempted || !start;
        attempted = true;
        const pending = (async () => {
          let info: TerminalInfo | undefined;
          try { info = await terminal.get(id); } catch (error) { if (reconnectOnly) throw error; }
          if (!info && stopping) { canceledBeforeStart = true; onExit(); throw new Error(t("runClient.cancelled")); }
          return bind(info ?? await start!(dimensions!.cols, dimensions!.rows));
        })();
        opening = pending;
        try {
          const info = await pending;
          if (stopping) await closeTarget();
          return terminal === terminalClient ? followTerminal(info, event => { receive(event); if (event.kind === "state" && terminalEnded(event.info)) onExit(event.info); }) : terminal.attach(info.id, event => { receive(event); if (event.kind === "state" && terminalEnded(event.info)) onExit(event.info); });
        } finally { if (opening === pending) opening = undefined; }
      },
      attach: async (_id, receive) => terminal.attach(bind(await terminal.get(id)).id, event => {
        receive(event); if (event.kind === "state" && terminalEnded(event.info)) onExit(event.info);
      }),
    },
    stop: async ({ waitForExit = false } = {}) => {
      stopping = true;
      if (!target && opening) {
        try { await opening; } catch {
          if (canceledBeforeStart) return;
          throw new Error(t("runClient.startUnconfirmed"));
        }
      }
      if (!target) {
        if (attempted && !canceledBeforeStart) throw new Error(t("runClient.startUnconfirmed"));
        if (!canceledBeforeStart) onExit();
        return;
      }
      await closeTarget();
      if (!waitForExit) return;
      // Close can acknowledge "stopping" before the host reaps the process.
      const deadline = Date.now() + 10000;
      while (true) {
        const info = bind(await terminal.get(id));
        if (terminalEnded(info)) return;
        if (info.status === "unknown" || Date.now() >= deadline) throw new Error(t("projectRun.stopFailed"));
        await new Promise(resolve => setTimeout(resolve, 100));
      }
    },
  };
}
const subscribe = createInvalidationSubscriber("core_project_runs_watch", "core_project_runs_unwatch");
export const projectRunClient = {
  watch: (taskId: string, refresh: () => void, error?: (message: string) => void) => subscribe(taskId, { taskId }, refresh, error),
  ...runOperations,
  modelCache: auxiliaryModelCache(new TauriCoreClient()),
  get: (taskId: string) => invoke<ProjectRunCatalog>("core_project_runs", { taskId }),
  analyze: (taskId: string, executor: ExecutorRef | null, overwriteGeneration: string | undefined, expectedGeneration: string, selection?: Pick<AgentModelChoice, "model" | "thinking">) => runOperations.mutate("core_project_runs_analyze", { operationId: crypto.randomUUID(), taskId, executor, overwriteGeneration: overwriteGeneration ?? null, expectedGeneration, ...selection }),
  edit: (taskId: string, generation: string, directoryIndex: number, commandId: string, edit: ProjectRunEdit) => runOperations.mutate("core_project_run_edit", { operationId: crypto.randomUUID(), taskId, generation, directoryIndex, commandId, edit }),
  executors: availableAgentExecutors,
  list: terminalClient.list,
  restore: (info: TerminalInfo, onExit: (info?: TerminalInfo) => void) => process(info.id, onExit, undefined, info),
  launch(taskId: string, catalog: ProjectRunCatalog, directoryIndex: number, commandId: string, onExit: (info?: TerminalInfo) => void): RunProcess {
    const operationId = crypto.randomUUID();
    return process(operationId, onExit, (cols, rows) => invoke<TerminalInfo>("core_project_run_open", {
      taskId, generation: catalog.generation, directoryIndex, commandId, cols, rows, operationId,
    }));
  },
};
export type ProjectRunApi = Omit<typeof projectRunClient, "modelCache"> & Partial<Pick<typeof projectRunClient, "modelCache">>;

export function lanRunClient(runtime: ProjectRuntime): ProjectRunApi {
  const terminal = lanTerminal(runtime);
  return {
    ...projectRunClient,
    modelCache: auxiliaryModelCache(runtime.client),
    executors: () => runtime.client.reviewExecutors!(),
    watch: (id, refresh, error) => watchRuntime(id, refresh, error),
    list: terminal.list,
    restore: (info, onExit) => process(info.id, onExit, undefined, info, terminal),
    launch(_, catalog, directoryIndex, commandId, onExit) {
      const operationId = crypto.randomUUID();
      return process(operationId, onExit, (cols, rows) => runtime.call("terminal", { action: "run",
        taskId: runtime.scope.task, generation: catalog.generation, directoryIndex, commandId, cols, rows, operationId,
      }), undefined, terminal);
    },
  };
}
