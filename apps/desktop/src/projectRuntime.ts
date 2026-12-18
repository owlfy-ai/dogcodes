import { lanTerminal, terminalClient } from "./terminalClient";
import { invoke as localInvoke } from "@tauri-apps/api/core";
import type { BootstrapSnapshot, CoreClient, ExecutorRef, ModelCatalog, ForkReceipt, TaskId, TurnReviewRun } from "@dogcodes/protocol";
import { lanCall } from "./lanApi";
import { translate } from "./i18n";

export type Scope = { key: string; project: string; task: string };
type Params = Record<string, unknown>;
export type CapabilitySet = { protocol: number; execution: "ssh" | "local"; platform: string; features: string[] };
export type Operation = "subagent" | "answer" | "attachment" | "wait" | "taskState" | "capabilities" | "directory" | "find" | "roots" | "preview" | "watchDirectory" | "watchChanges"
  | "artifact" | "fork" | "forkReceipt" | "forkTarget" | "review" | "reviews" | "reviewExecutors" | "reviewSource" | "reviewStart"
  | "reviewCancel" | "repair" | "runs" | "runEdit" | "runAnalyze" | "runOperation" | "terminal" | "browser" | "phone" | "devices";

// Service calls always carry the native task and the authorized project. Mirror
// IDs stay in view state, pending-operation journals and caches on this desktop.
const bindings = new Map<string, ProjectRuntime>();
export function bindRuntime(runtime: ProjectRuntime) {
  bindings.set(runtime.id, runtime);
  return () => { if (bindings.get(runtime.id) === runtime) bindings.delete(runtime.id); };
}
export function runtimeFor(id: string) {
  return bindings.get(id);
}
export function isLanTask(id: string) { return id.startsWith("tsk_lan:"); }
export const lanTaskId = (peer: string, id: string): TaskId => `tsk_lan:${peer}:${id}`;

// Ownership and execution are independent. The owning Core, never the view,
// resolves SSH credentials and project paths. Target IDs are routing hints for
// presentation only and are never accepted as RPC destinations from peers.
const targets = new Map<string, { target: string }>();
export function bindProjectHosts(snapshot: Pick<BootstrapSnapshot, "projects" | "tasks">) {
  const projects = new Map(snapshot.projects.map(p => [p.projectId, p.targetId]));
  const bound = new Map<string, { target: string }>();
  for (const task of snapshot.tasks) {
    const target = projects.get(task.projectId);
    if (target && !isLanTask(task.taskId)) {
      const entry = { target };
      bound.set(task.taskId, entry);
      targets.set(task.taskId, entry);
    }
  }
  return () => { for (const [id, entry] of bound) if (targets.get(id) === entry) targets.delete(id); };
}

export function projectHost(id: string, supplied?: ProjectRuntime, sshHint = false) {
  const peer = isLanTask(id);
  const runtime = peer ? (supplied?.id === id ? supplied : runtimeFor(id)) : undefined;
  const target = peer ? runtime?.target : targets.get(id)?.target;
  const ssh = !!target || (!peer && sshHint);
  const route = peer ? (ssh ? "lan-ssh" : "lan") : (ssh ? "ssh" : "local");
  const capabilities = {
    localPaths: route === "local", computerUse: route === "local",
    browserSource: route === "ssh" ? "ssh" : peer ? "paired" : "local",
    streamVideo: !peer, deviceSetup: !peer, nativeProfiles: !peer && !ssh,
    pairedDevices: peer, directTerminal: !peer,
  } as const;
  function via<T>(native: () => T, paired: (connection: ProjectRuntime) => T): T {
    if (!peer) return native();
    if (!runtime) throw new Error(translate("app.taskMissing"));
    return paired(runtime);
  }
  return {
    id, route, target, owner: runtime?.scope.key, runtime, capabilities, via,
    connected: !peer || !!runtime,
    terminal: () => via(() => terminalClient, lanTerminal),
    output: <T>(terminalId: string, after: number) => invoke<T>("core_terminal_read", { id: terminalId, after, ...(peer && { taskId: id }) }),
    subscribe: (native: () => () => void, listener: Listener, directory?: Params) =>
      peer ? watchRuntime(id, listener.refresh, listener.error, directory) : native(),
  };
}

export class ProjectRuntime {
  readonly id: TaskId;
  readonly client: CoreClient;
  constructor(readonly scope: Scope, readonly target?: string) {
    this.id = lanTaskId(scope.key, scope.task);
    this.client = this.createClient();
  }
  private readonly providers = new Map<"phone" | "browser", string>();
  async useLocal(device: "browser" | "phone") {
    const session = crypto.randomUUID();
    const scope = { ...this.scope, device, session, type: "provide" as const };
    await lanCall({ ...scope, action: "start" });
    this.providers.set(device, session);
    const heartbeat = setInterval(() => {
      void lanCall({ ...scope, action: "heartbeat" }).catch(() => clearInterval(heartbeat));
    }, 10000);
    return () => {
      clearInterval(heartbeat);
      if (this.providers.get(device) === session) this.providers.delete(device);
      void lanCall({ ...scope, action: "stop" }).catch(() => {});
    };
  }
  device<T>(device: "browser" | "phone", action: unknown): Promise<T> {
    const session = this.providers.get(device);
    if (session) return lanCall<T>({ ...this.scope, type: "provide", device, session, action });
    return this.call<T>(device, action);
  }
  async call<T>(kind: Operation, args?: unknown): Promise<T> {
    const { Runtime } = await lanCall<{ Runtime: { data: T; error?: string } }>({
      type: "runtime", ...this.scope, operation: { kind, args },
    });
    if (Runtime.error) throw new Error(Runtime.error);
    return Runtime.data;
  }
  // Only translate structural identifiers. Never rewrite titles, patches or file contents.
  ids<T>(value: T, inbound = false): T {
    if (value == null) return value;
    const from = inbound ? this.scope.task : this.id, to = inbound ? this.id : this.scope.task;
    return JSON.parse(JSON.stringify(value, (key, item) => key === "taskId" && item === from ? to : item)) as T;
  }
  async review<T>(operation: string, args: unknown): Promise<T> {
    return this.ids(await this.call<T>("review", { operation, arguments: this.ids(args) }), true);
  }
  private createClient(): CoreClient {
    const executors = () => this.call<ExecutorRef[]>("reviewExecutors");
    // Only expose the conversation capabilities. Unsupported local methods must
    // never run against a coincidentally identical ID on this computer.
    const client: Partial<CoreClient> = {
      bootstrap: async () => {
        const [list, state] = await Promise.all([executors(), this.call<{ sequence: number; version: number; running: boolean }>("taskState")]);
        return { tasks: [{ taskId: this.id, projectId: this.scope.project, streamVersion: state.version,
            activePrimaryRun: state.running ? { state: "running" } : null }],
          projects: [{ projectId: this.scope.project }], lastSequence: state.sequence,
          installations: list.map(e => ({ providerId: e.providerId, installationId: e.installationId, status: "ready" })) } as unknown as BootstrapSnapshot;
      },
      reviewExecutors: executors,
      availableModels: async executor => {
        const { key, project } = this.scope;
        return (await lanCall<{ Models: ModelCatalog }>({ type: "models", project, key, provider: executor.providerId })).Models;
      },
      readArtifact: request => this.call("artifact", this.ids(request)),
      forkTask: request => this.call("fork", this.ids(request)),
      forkReceipt: async (_, target) => this.ids(await this.call<ForkReceipt | null>("forkReceipt", target), true),
      reviewSource: (_, run, file) => this.call("reviewSource", { run, file }),
      turnReviews: async () => this.ids(await this.call<TurnReviewRun[]>("reviews"), true),
      startTurnReview: async request => this.ids(await this.call<TurnReviewRun>("reviewStart", this.ids(request)), true),
      startProjectReview: request => this.review("start_project_review", request),
      cancelTurnReview: (_, run) => this.call("reviewCancel", run),
      reviewRepair: async request => this.ids(await this.call<Awaited<ReturnType<NonNullable<CoreClient["reviewRepair"]>>>>("repair", this.ids(request)), true),
    };
    return client as CoreClient;
  }
}

const operations: Record<string, Operation> = {
  core_workspace_find_files: "find", core_workspace_directory: "directory", core_workspace_preview: "preview", core_workspace_roots: "roots",
  core_project_runs: "runs", core_project_runs_analyze: "runAnalyze", core_project_run_edit: "runEdit", core_project_run_operation: "runOperation",
};
export async function invoke<T>(method: string, args: Params = {}): Promise<T> {
  const input = (args.request ?? (typeof args.query === "object" ? args.query : args)) as Params;
  const id = String(input.taskId ?? "");
  return projectHost(id).via(() => localInvoke<T>(method, args), runtime => invokePeer<T>(runtime, method, args, input));
}

async function invokePeer<T>(runtime: ProjectRuntime, method: string, args: Params, input: Params): Promise<T> {
  if (method === "core_subagent_history") {
    return runtime.call<T>("subagent", String(args.itemId).replace(`tool:${runtime.id}:`, `tool:${runtime.scope.task}:`));
  }
  if (method === "core_available_models") return runtime.client.availableModels!(args.executor as ExecutorRef) as Promise<T>;
  if (method === "core_terminal_read") return runtime.ids(await runtime.call<T>("terminal", { action: "read", id: args.id, after: args.after }), true);
  if (method === "core_browser_frame") {
    const page = await runtime.device<{image?: string}>("browser", { type: "frame", since: args.since });
    if (page.image) page.image = "data:image/jpeg;base64," + page.image;
    return page as T;
  }
  if (method === "core_browser_use") {
    if ((args.call as Params)?.type === "profiles") return { profiles: [] } as T;
    return runtime.device<T>("browser", args.call);
  }
  if (method === "core_phone_use") {
    if ((args.call as Params)?.type === "sources") return { targets: [], current: null, project: null } as T;
    return runtime.device<T>("phone", args.call);
  }
  if (method === "core_workspace_file_path") return runtime.review("workspace_path", input);
  const op = operations[method];
  if (op) {
    const result = await runtime.call<T>(op, op === "roots" || op === "runs" ? undefined : runtime.ids(input));
    if (op === "runAnalyze" || op === "runEdit") {
      const outcome = result as { Ok: T } | { Err: unknown };
      if ("Err" in outcome) throw outcome.Err;
      return runtime.ids(outcome.Ok, true);
    }
    return op.startsWith("run") ? runtime.ids(result, true) : result;
  }
  const operation = method.replace(/^core_(review_|turn_)/, "").replace("snapshot_lease", "lease");
  return runtime.review<T>(operation, args.operationId && args.request ? args : input);
}

// Changes, run lists and undo cards for one task share a single subscription.
// Bound open folder subscriptions so terminal input never queues behind them.
type Listener = { refresh: () => void; error?: (message: string) => void };
const streams = new Map<string, Set<Listener>>();
let activeDirectories = 0;
export function watchRuntime(id: string, refresh: () => void, error?: (message: string) => void, directory?: Params) {
  const key = JSON.stringify([id, directory]);
  const listener = { refresh, error };
  const listeners = streams.get(key) ?? new Set<Listener>();
  listeners.add(listener);
  let recovering = false;
  async function watch() {
    if (streams.get(key) !== listeners) return;
    const runtime = runtimeFor(id);
    let delay = 120;
    if (directory && activeDirectories >= 4) {
      setTimeout(() => {
        listeners.forEach(l => l.refresh());
        void watch();
      }, 4500);
      return;
    }
    if (directory) activeDirectories++;
    try {
      if (!runtime) throw new Error(translate("app.taskMissing"));
      const changed = await runtime.call<boolean>(directory ? "watchDirectory" : "watchChanges", directory && runtime.ids(directory));
      if (recovering) listeners.forEach(l => l.error?.(""));
      if (changed || recovering) listeners.forEach(l => l.refresh());
      recovering = false;
    } catch (e) {
      recovering = true;
      listeners.forEach(l => l.error?.(String(e)));
      delay = 3000;
    } finally {
      if (directory) activeDirectories--;
    }
    if (listeners.size) setTimeout(watch, delay);
  }
  if (!streams.has(key)) {
    streams.set(key, listeners);
    queueMicrotask(() => void watch());
  }
  // LAN directory polls only report changes. Every subscriber needs its own
  // initial read, including a preview joining an already open folder's poll.
  if (directory) queueMicrotask(() => { if (listeners.has(listener)) refresh(); });
  return () => {
    listeners.delete(listener);
    if (!listeners.size && streams.get(key) === listeners) streams.delete(key);
  };
}
