import { createContext, useContext, useEffect, useMemo, useRef, useImperativeHandle, useState, type ReactNode, type Ref } from "react";
import { lanCall, lanError, type Action, type Mode } from "./lanApi";
import { LanChat } from "./LanChat";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { LoadingStatus } from "./LoadingStatus";
import { lanCopy, type LanCopy } from "./i18n/lan";

export type Pending = { id: string; name: string; inbound: boolean; address: string | null; seconds: number; code: string };
type Computer = { key: string; name: string };
type Status = { enabled: false; name: string; startupError?: string } | {
  enabled: true; name: string; addresses: string[]; discovery: boolean;
  nearby: { instance: string; name: string; addresses: string[] }[];
  pending: Pending[]; pairError?: string;
  links: (Computer & { nearby: boolean; revision: string })[];
  requests: (Computer & { id: string; project: Project })[];
  grants: (Computer & { project: string | null; messages: boolean; mode: Mode; approved: Project[]; revision: string })[];
};
type Project = { id: string; name: string; version: number };
export type LanProject = Project & { key: string; machine: string; allowed?: boolean };
type Page = { approved?: string[]; name: string; chat: boolean; messages: boolean; projects: Project[]; next: number | null };
type Catalog = { projects: LanProject[]; messages?: boolean; error?: string; name?: string };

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
          projects.push(...page.projects.map(p => ({ ...p, key: peer, machine: page.name, allowed: page.chat || page.approved?.includes(p.id) })));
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
  const startup = useRef<Promise<Status> | null | undefined>(undefined);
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
  name: string; messages: boolean; chat: boolean; asking: boolean; agents: string[];
  tasks: { id: string; title: string; running: boolean; owned: boolean }[];
};
type Excerpt = { user: boolean; text: string };

type NewConversation = Ref<() => void>;
export function LanProjectPage({ selected, lang, newConversation }: { selected: LanProject; lang: string; newConversation?: NewConversation }) {
  const lan = useLan();
  const copy = lanCopy(lang);
  const host = lan?.catalogs.get(selected.key);
  const current = host?.projects.find(p => p.id === selected.id);
  const linked = lan?.status?.enabled && lan.status.links.some(l => l.key === selected.key);
  // Keep an in-progress draft and its retry id through a transient LAN outage.
  // A denied or removed link still unmounts the view immediately.
  const [activeChat, setActiveChat] = useState(false);
  if (linked && host?.error === "Network" && activeChat) {
    return <LanPreview key={selected.key + ":" + selected.id + ":" + selected.version} project={selected} copy={copy} onChat={setActiveChat} permission="offline" />;
  }
  if (!current) return <section className="workspace remote-page lan-page"><div className="remote-page-content lan-card">
    {host || !linked ? <><p role="alert">{lanError(copy, host?.error || "Denied")}</p><button onClick={lan?.refresh}>{copy.refresh}</button></>
      : <LoadingStatus>{copy.loading}</LoadingStatus>}
  </div></section>;
  return <LanPreview newConversation={newConversation} key={current.key + ":" + current.id + ":" + current.version} project={current} copy={copy} onChat={setActiveChat} permission={String(current.allowed) + ":" + String(host?.messages)} />;
}

function LanPreview({ project, copy, permission, onChat, newConversation }: { newConversation?: NewConversation; project: LanProject; copy: LanCopy; permission: string; onChat: (active: boolean) => void }) {
  const [chat, setChat] = useState<string>();
  const [draft, setDraft] = useState(0);
  const composing = useRef<HTMLTextAreaElement>(null);
  const requestButton = useRef<HTMLButtonElement>(null);
  useEffect(() => { onChat(!!chat); }, [chat, onChat]);
  const [asked, setAsked] = useState(false);
  const [asking, setAsking] = useState(false);
  const [preview, setPreview] = useState<Preview>();
  const [task, setTask] = useState<string>();
  const [messages, setMessages] = useState<Excerpt[]>();
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (permission === "offline") return;
    let stopped = false;
    setError("");
    setMessages(undefined);
    if (!task && !asked && !chat) setPreview(undefined);
    void lanCall<{ Project: Preview } | { Messages: Excerpt[] }>({ type: "read", key: project.key, project: project.id, task })
      .then(response => {
        if (stopped) return;
        if ("Project" in response) {
          setPreview(response.Project);
          if (response.Project.chat) {
            if (asked) setChat("new");
            setAsked(false);
          } else {
            setChat(undefined);
            if (response.Project.asking) setAsked(true);
            if (asked && response.Project.asking === false) {
              setAsked(false);
              setError("Rejected");
            }
          }
        }
        else setMessages(response.Messages);
      }).catch(e => {
        if (stopped) return;
        setPreview(undefined);
        setError(String(e));
      });
    return () => { stopped = true; };
  }, [project.key, project.id, revision, task, permission]);
  useEffect(() => {
    if (!asked) return;
    const timer = setInterval(() => setRevision(n => n + 1), 2500);
    const expiry = setTimeout(() => { setAsked(false); setError("Rejected"); }, 120000);
    return () => { clearInterval(timer); clearTimeout(expiry); };
  }, [asked]);

  async function requestChat() {
    setAsking(true);
    try {
      await lanCall({ type: "ask", key: project.key, project: project.id, version: project.version });
      setTask(undefined);
      setError("");
      setAsked(true);
    } catch (e) { setError(String(e)); }
    finally { setAsking(false); }
  }
  useImperativeHandle(newConversation, () => () => {
    if (!preview?.chat) {
      requestButton.current?.focus();
      return;
    }
    // Never discard a draft or an unacknowledged send.
    if (composing.current?.value || composing.current?.readOnly) {
      composing.current.focus();
      return;
    }
    setChat("new");
    setDraft(value => value + 1);
  });
  if (chat && preview?.chat) return <LanChat key={draft} inputRef={composing} project={project} copy={copy} providers={preview.agents}
    offline={permission === "offline"} initialTask={chat === "new" ? undefined : chat} back={() => { setChat(undefined); setTask(undefined); setRevision(n => n + 1); }} />;
  return <section className="workspace remote-page lan-page"><div className="remote-page-content lan-card">
    <div className="lan-row"><p className="lan-grow">{preview && !preview.chat && !preview.tasks.length ? copy.requestHint : copy.preview}</p>
      {preview && (preview.chat
        ? <button className="lan-primary" onClick={() => setChat("new")}>{copy.newChat}</button>
        : <button ref={requestButton} className="lan-primary" disabled={asking || asked} onClick={requestChat}>{asked ? copy.awaitChat : copy.askChat}</button>)}
      <button onClick={() => { setTask(undefined); setRevision(n => n + 1); }}>{copy.refresh}</button>
    </div>
    {error && <p role="alert">{lanError(copy, error)}</p>}
    {!error && !preview && <LoadingStatus>{copy.loading}</LoadingStatus>}
    {preview?.chat && !preview.tasks.length && <p>{copy.noTasks}</p>}
    {preview?.tasks.map(t => <div key={t.id} className="lan-task">
      <div className="lan-row">
        <span className="lan-grow">{t.title}</span><small>{t.running ? copy.running : copy.idle}</small>
        {t.owned && preview.chat ? <button onClick={() => setChat(t.id)}>{copy.openChat}</button> : preview.messages && <button onClick={() => setTask(task === t.id ? undefined : t.id)}>{task === t.id ? copy.close : copy.read}</button>}
      </div>
      {task === t.id && (!messages ? <LoadingStatus>{copy.loading}</LoadingStatus> : messages.length ? messages.map((m, index) =>
        <blockquote key={index}><small>{m.user ? copy.user : copy.assistant}</small><div>{m.text}</div></blockquote>) : <p>{copy.noMessages}</p>)}
    </div>)}
  </div></section>;
}
