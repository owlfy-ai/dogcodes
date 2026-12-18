import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { LoadingStatus } from "./LoadingStatus";
import { lanCopy, type LanCopy } from "./i18n/lan";

type Pending = { id: string; name: string; inbound: boolean; address: string | null; seconds: number; code: string };
type Computer = { key: string; name: string };
type Status = { enabled: false; name: string } | {
  enabled: true; name: string; addresses: string[]; discovery: boolean;
  nearby: { instance: string; name: string; addresses: string[] }[];
  pending: Pending[]; pairError?: string;
  links: (Computer & { nearby: boolean; revision: string })[];
  grants: (Computer & { project: string | null; messages: boolean })[];
};
export type Action =
  | { type: "enable"; name: string } | { type: "disable" }
  | { type: "pair"; address: string } | { type: "approve" | "reject"; id: string }
  | { type: "revoke" | "forget" | "shareAll"; key: string }
  | { type: "messages"; key: string; enabled: boolean };

type Project = { id: string; name: string; version: number };
export type LanProject = Project & { key: string; machine: string };
type Page = { name: string; messages: boolean; projects: Project[]; next: number | null };
type Catalog = { projects: LanProject[]; messages?: boolean; error?: string; name?: string };

export function lanCall<T>(call: Action | { type: "status" } | { type: "catalog"; key: string; offset: number }
  | { type: "read"; key: string; project: string; task?: string }) {
  return invoke<T>("core_lan_control", { call });
}
export function lanError(copy: LanCopy, error: string) {
  return Object.hasOwn(copy.errors, error) ? copy.errors[error as keyof typeof copy.errors] : copy.failed;
}

type Connection = {
  status?: Status; error: string; busy: boolean;
  run: (action: Action) => void;
  catalogs: Map<string, Catalog>;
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
        for (;;) {
          const { Catalog: page }: { Catalog: Page } = await lanCall({ type: "catalog", key: peer, offset });
          if (stopped) return;
          projects.push(...page.projects.map(p => ({ ...p, key: peer, machine: page.name })));
          if (page.next == null) {
            update(peer, { projects, messages: page.messages, name: page.name });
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

export function LanProvider({ children, enabled, open, selected }: {
  children: ReactNode; enabled: boolean; open: Connection["open"]; selected?: LanProject;
}) {
  const [status, setStatus] = useState<Status>();
  const [failure, setFailure] = useState("");
  const [pollError, setPollError] = useState("");
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const [catalogRevision, setCatalogRevision] = useState(0);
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
    async function poll() {
      try {
        const result = await lanCall<Status>({ type: "status" });
        if (stopped) return;
        setStatus(result);
        setPollError("");
        // Only the main window can enable LAN. No polling while disabled.
        if (!result?.enabled) return;
      } catch (e) {
        if (stopped) return;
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
  const refresh = () => { setCatalogRevision(n => n + 1); setRevision(n => n + 1); };
  const error = pollError || failure || (status?.enabled && status.pairError) || "";
  return <LanContext.Provider value={{ status, error, busy, run, catalogs, refresh, open, selected }}>
    {status?.enabled && status.links.map(l =>
      <HostCatalog key={l.key + l.revision + catalogRevision} peer={l.key} update={update} />)}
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

export function LanProjectRows({ list, finish, history = false }: {
  list: ReturnType<typeof useLanItems>; finish?: () => void; history?: boolean;
}) {
  return <>{list.items.map(p => {
    const active = list.selected?.key === p.key && list.selected.id === p.id;
    return <button key={p.key + ":" + p.id} type="button" aria-pressed={active}
      className={history ? "lan-history-row" : "lan-picker-row"}
      data-tooltip={p.name + " · " + p.machine + " · " + p.key.slice(0, 8)}
      onClick={() => { finish?.(); list.open?.(p); }}>
      <SidebarNavIcon kind="lan" /><span className="project-picker-copy"><bdi>{p.name}</bdi></span>
      <small className="sidebar-project-host"><bdi>{p.machine}</bdi></small>
    </button>;
  })}</>;
}

export function LanHistory() {
  const list = useLanItems();
  return <LanProjectRows list={list} history />;
}

type Preview = {
  name: string; messages: boolean;
  tasks: { id: string; title: string; running: boolean }[];
};
type Excerpt = { user: boolean; text: string };

export function LanProjectPage({ selected, lang }: { selected: LanProject; lang: string }) {
  const lan = useLan();
  const copy = lanCopy(lang);
  const host = lan?.catalogs.get(selected.key);
  const current = host?.projects.find(p => p.id === selected.id);
  const linked = lan?.status?.enabled && lan.status.links.some(l => l.key === selected.key);
  if (!current) return <section className="workspace remote-page lan-page"><div className="remote-page-content lan-card">
    {host || !linked ? <><p role="alert">{lanError(copy, host?.error || "Denied")}</p><button onClick={lan?.refresh}>{copy.refresh}</button></>
      : <LoadingStatus>{copy.loading}</LoadingStatus>}
  </div></section>;
  return <LanPreview key={current.key + ":" + current.id + ":" + current.version + ":" + host?.messages} project={current} copy={copy} />;
}

function LanPreview({ project, copy }: { project: LanProject; copy: LanCopy }) {
  const [preview, setPreview] = useState<Preview>();
  const [task, setTask] = useState<string>();
  const [messages, setMessages] = useState<Excerpt[]>();
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    let stopped = false;
    setError("");
    setMessages(undefined);
    if (!task) setPreview(undefined);
    void lanCall<{ Project: Preview } | { Messages: Excerpt[] }>({ type: "read", key: project.key, project: project.id, task })
      .then(response => {
        if (stopped) return;
        if ("Project" in response) setPreview(response.Project);
        else setMessages(response.Messages);
      }).catch(e => {
        if (stopped) return;
        setPreview(undefined);
        setError(String(e));
      });
    return () => { stopped = true; };
  }, [project.key, project.id, revision, task]);
  return <section className="workspace remote-page lan-page"><div className="remote-page-content lan-card">
    <div className="lan-row"><p className="lan-grow">{copy.preview}</p>
      <button onClick={() => { setTask(undefined); setRevision(n => n + 1); }}>{copy.refresh}</button>
    </div>
    {error && <p role="alert">{lanError(copy, error)}</p>}
    {!error && !preview && <LoadingStatus>{copy.loading}</LoadingStatus>}
    {preview && !preview.tasks.length && <p>{copy.noTasks}</p>}
    {preview?.tasks.map(t => <div key={t.id} className="lan-task">
      <div className="lan-row">
        <span className="lan-grow">{t.title}</span><small>{t.running ? copy.running : copy.idle}</small>
        {preview.messages && <button onClick={() => setTask(task === t.id ? undefined : t.id)}>{task === t.id ? copy.close : copy.read}</button>}
      </div>
      {task === t.id && (!messages ? <LoadingStatus>{copy.loading}</LoadingStatus> : messages.length ? messages.map((m, index) =>
        <blockquote key={index}><small>{m.user ? copy.user : copy.assistant}</small><div>{m.text}</div></blockquote>) : <p>{copy.noMessages}</p>)}
    </div>)}
  </div></section>;
}
