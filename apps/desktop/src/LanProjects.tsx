import { bindRuntime, ProjectRuntime, lanTaskId } from "./projectRuntime";
export { lanTaskId } from "./projectRuntime";
import { createContext, useLayoutEffect, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { lanCall, type Action, type TerminalPolicy, type Mode, type LanTurn } from "./lanApi";
import type { ProjectId, TaskId, TaskSummary, ProjectSummary } from "@dogcodes/protocol";
import { SidebarNavIcon } from "./SidebarNavIcon";


export type Pending = { id: string; name: string; inbound: boolean; address: string | null; seconds: number; code: string };
type Computer = { key: string; name: string };
type Status = { enabled: false; name: string; startupError?: string } | {
  enabled: true; name: string; addresses: string[]; discovery: boolean;
  nearby: { instance: string; name: string; addresses: string[] }[];
  pending: Pending[]; pairError?: string;
  links: (Computer & { nearby: boolean; revision: string })[];
  requests: (Computer & { id: string; project: Project })[];
  deviceRequests?: { id: string; name: string; device: "assistant" | "terminal" | "preview" | "run" | "browser" | "phone" | "git"; project: Project; detail: string }[];
  grants: (Computer & { trusted?: boolean; delegate?: boolean; sharing?: boolean; terminal: TerminalPolicy; mode: Mode; approved: Project[]; revision: string })[];
};
type Project = { target?: string; id: string; name: string; version: number };
export type LanTask = {
  id: string; project: string; title: string; provider: string; version: number;
  updated?: string; running: boolean; forkedFrom?: string;
};
export type LanProject = Project & { key: string; machine: string; allowed?: boolean; task?: LanTask };
type Page = { assistants?: string[]; targets?: Record<string, string>; approved: string[]; name: string; chat: boolean; projects: Project[]; next: number | null };
type Catalog = { assistants?: string[]; projects: LanProject[]; error?: string; name?: string };

type Draft = { files?: import("./attachments").Attachment[]; text: string; retry?: LanTurn; choice?: { provider: string; model?: string; thinking?: string } };
type Connection = {
  runtime?: ProjectRuntime;
  drafts: Map<string, Draft>;
  status?: Status; error: string; busy: boolean;
  run: (action: Action) => void;
  catalogs: Map<string, Catalog>;
  histories: Map<string, LanTask[]>;
  refreshHistory: () => void;
  refresh: () => void;
  open: (project: LanProject) => void;
  selected?: LanProject;
};
const LanContext = createContext<Connection | null>(null);
export function useLan() { return useContext(LanContext); }

// Each host refreshes independently so one unreachable machine never holds up
// the other project lists. Dropping a link also drops its in-memory catalog.
function HostCatalog({ peer, update }: { peer: string; update: (key: string, data?: Catalog) => void }) {
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function fetchProjects() {
      try {
        let offset = 0;
        const projects: LanProject[] = [];
        let assistants: string[] | undefined;
        for (;;) {
          const { Catalog: page }: { Catalog: Page } = await lanCall({ type: "catalog", key: peer, offset });
          if (stopped) return;
          if (!offset) assistants = page.assistants;
          projects.push(...page.projects.map(p => ({ ...p, key: peer, machine: p.target ? page.name + " → " + (page.targets?.[p.target] || "SSH") : page.name, allowed: (!p.target && page.chat) || page.approved.includes(p.id) })));
          if (page.next == null) {
            update(peer, { projects, name: page.name, assistants });
            break;
          }
          if (page.next !== offset + 64 || projects.length >= 10000) throw "Invalid";
          offset = page.next;
        }
      } catch (error) {
        if (stopped) return;
        update(peer, { projects: [], error: String(error) });
      }
      timer = setTimeout(fetchProjects, 15000);
    }
    void fetchProjects();
    return () => { stopped = true; clearTimeout(timer); update(peer); };
  }, [peer, update]);
  return null;
}

// Fetch one history per paired computer, independent of the number of projects.
// A failed or revoked read removes its rows instead of leaving stale titles.
function HostHistory({ peer, revision, update }: {
  peer: string; revision: number; update: (key: string, tasks?: LanTask[]) => void;
}) {
  useEffect(() => () => update(peer), [peer, update]);
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const rows = new Map<string, LanTask>();
        let offset = 0;
        for (;;) {
          const { History: page } = await lanCall<{ History: { tasks: LanTask[]; next: number | null } }>({ type: "history", key: peer, offset });
          if (stopped) return;
          for (const task of page.tasks) rows.set(task.id, task);
          if (page.next == null) break;
          if (page.next !== offset + 128 || page.next > 100000) throw "Invalid";
          offset = page.next;
        }
        update(peer, [...rows.values()]);
      } catch {
        if (stopped) return;
        update(peer);
      }
      timer = setTimeout(poll, 6000);
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [peer, revision, update]);
  return null;
}

export function LanProvider({ children, enabled, open, selected }: {
  children: ReactNode; enabled: boolean; open: Connection["open"]; selected?: LanProject;
}) {
  const runtime = useMemo(() => selected?.task && new ProjectRuntime({ key: selected.key, project: selected.id, task: selected.task.id }, selected.target),
    [selected?.key, selected?.id, selected?.task?.id, selected?.target]);
  useLayoutEffect(() => runtime && bindRuntime(runtime), [runtime]);
  const drafts = useRef(new Map<string, Draft>()).current;
  const startup = useRef<Promise<Status> | null | undefined>(undefined);
  const [status, setStatus] = useState<Status>();
  const [failure, setFailure] = useState("");
  const [pollError, setPollError] = useState("");
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const [catalogRevision, setCatalogRevision] = useState(0);
  const [historyRevision, setHistoryRevision] = useState(0);
  const [histories, setHistories] = useState(new Map<string, LanTask[]>());
  const updateHistory = useMemo(() => (peer: string, tasks?: LanTask[]) => setHistories(previous => {
    const next = new Map(previous);
    if (tasks) next.set(peer, tasks); else next.delete(peer);
    return next;
  }), []);
  const [catalogs, setCatalogs] = useState(new Map<string, Catalog>());
  const update = useMemo(() => (key: string, data?: Catalog) => setCatalogs(previous => {
    const next = new Map(previous);
    if (data) next.set(key, data); else next.delete(key);
    return next;
  }), []);
  useEffect(() => {
    if (!enabled || busy) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    // Only the desktop's main window starts discovery. Share the first call
    // across StrictMode effects and respect a saved opt-out on every launch.
    async function poll() {
      try {
        if (startup.current === undefined) startup.current = lanCall<Status>({ type: "startup" });
        const result = await (startup.current ?? lanCall<Status>({ type: "status" }));
        if (stopped) return;
        startup.current = null;
        setStatus(result);
        setPollError(result && !result.enabled ? result.startupError ?? "" : "");
        // Manual restart remains available even after a credential error.
        if (!result?.enabled) return;
      } catch (e) {
        if (stopped) return;
        if (startup.current) startup.current = undefined;
        setPollError(String(e));
        setStatus(undefined);
      }
      timer = setTimeout(poll, 2000);
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [enabled, busy, revision]);

  async function run(action: Action) {
    if (busy) return;
    setBusy(true);
    setFailure("");
    try {
      await lanCall(action);
    } catch (error) {
      setFailure(String(error));
    } finally {
      setBusy(false);
      setRevision(n => n + 1);
    }
  }
  const refreshHistory = () => setHistoryRevision(n => n + 1);
  const refresh = () => { refreshHistory(); setCatalogRevision(n => n + 1); setRevision(n => n + 1); };
  const error = pollError || failure || (status?.enabled && status.pairError) || "";
  return <LanContext.Provider value={{ runtime, drafts, status, error, busy, run, catalogs, histories, refreshHistory, refresh, open, selected }}>
    {status?.enabled && status.links.map(l =>
      <HostCatalog key={l.key + l.revision + catalogRevision} peer={l.key} update={update} />)}
    {status?.enabled && status.links.map(l =>
      <HostHistory key={l.key + l.revision} peer={l.key} revision={historyRevision} update={updateHistory} />)}
    {children}
  </LanContext.Provider>;
}

export function useLanItems(query = "", enabled = true) {
  const connection = useLan();
  const lan = enabled ? connection : null;
  const search = query.trim().toLocaleLowerCase();
  const items = lan?.status?.enabled ? lan.status.links.flatMap(l => lan.catalogs.get(l.key)?.projects ?? [])
    .filter(p => !search || (p.name + " " + p.machine).toLocaleLowerCase().includes(search)) : [];
  const loading = lan?.status?.enabled && lan.status.links.some(l => !lan.catalogs.has(l.key));
  return { items, loading, selected: lan?.selected, open: lan?.open };
}

export function LanProjectRows({ list, finish }: {
  list: ReturnType<typeof useLanItems>; finish?: () => void;
}) {
  return <>{list.items.map(p => {
    const active = list.selected?.key === p.key && list.selected.id === p.id;
    return <button key={p.key + ":" + p.id} type="button" aria-pressed={active}
      className="lan-picker-row"
      data-tooltip={p.name + " · " + p.machine + " · " + p.key.slice(0, 8)}
      onClick={() => { finish?.(); list.open?.(p); }}>
      <SidebarNavIcon kind="lan" /><span className="project-picker-copy"><bdi>{p.name}</bdi></span>
      <small className="sidebar-project-host"><bdi>{p.machine}</bdi></small>
    </button>;
  })}</>;
}


// Synthetic IDs are confined to the presentation layer. A task ID can occur
// on multiple computers, including the computer rendering the sidebar.

export function lanSummary(project: LanProject): ProjectSummary {
  return { projectId: `prj_lan:${project.key}:${project.id}`, displayName: project.name,
    path: project.machine, targetId: project.key, additionalDirectories: [], taskCount: 0 };
}

export function useLanHistory() {
  const lan = useLan();
  const selected = lan?.selected;
  const history = useMemo(() => {
    const items = lan?.status?.enabled ? lan.status.links.flatMap(l => lan.catalogs.get(l.key)?.projects ?? []) : [];
    const projects = new Map<ProjectId, LanProject>();
    const chats = new Map<TaskId, LanProject>();
    const tasks: TaskSummary[] = [];
    const summaries = items.map(project => {
      const summary = lanSummary(project);
      projects.set(summary.projectId, project);
      return summary;
    });
    const byId = new Map(summaries.map(summary => [summary.projectId, summary]));
    for (const [peer, rows] of lan?.histories ?? []) {
      for (const row of rows) {
        const summary = byId.get(`prj_lan:${peer}:${row.project}`);
        if (!summary) continue;
        const taskId = lanTaskId(peer, row.id);
        const project = projects.get(summary.projectId)!;
        chats.set(taskId, { ...project, task: row });
        summary.taskCount++;
        tasks.push({ taskId, projectId: summary.projectId, title: row.title, updatedAt: row.updated,
          preferredExecutor: { providerId: row.provider, installationId: null }, streamVersion: row.version,
          activePrimaryRun: null, forkedFrom: row.forkedFrom ? lanTaskId(peer, row.forkedFrom) : null });
      }
    }
    return { summaries, projects, chats, tasks };
  }, [lan?.status, lan?.catalogs, lan?.histories]);
  async function rename(task: TaskSummary, title: string) {
    const remote = history.chats.get(task.taskId);
    if (!lan || !remote?.task) throw new Error("Denied");
    try {
      const reply = await lanCall<string>({ type: "rename", key: remote.key, project: remote.id,
        task: remote.task.id, expected: remote.task.version, title });
      if (reply !== "Renamed") throw new Error("Invalid");
    } finally {
      // Fetch the host's title and version even after a conflict or lost reply.
      lan.refreshHistory();
    }
  }
  return { ...history, open: lan?.open, rename,
    selected: selected?.task ? lanTaskId(selected.key, selected.task.id) : undefined };
}
