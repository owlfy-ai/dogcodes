import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { lanCopy, type LanCopy } from "./i18n/lan";
import "./remoteDevices.css";
import "./lanComputers.css";

type Project = { id: string; name: string; version: number };
type Pending = { id: string; name: string; inbound: boolean; seconds: number; code: string };
type Computer = { key: string; name: string };
type Status = { enabled: false } | {
  enabled: true; name: string; addresses: string[]; discovery: boolean;
  nearby: { instance: string; name: string; addresses: string[] }[];
  pending: Pending[]; projects: Project[];
  links: (Computer & { nearby: boolean })[];
  grants: (Computer & { project: string; messages: boolean })[];
};
type Preview = {
  name: string; messages: boolean;
  tasks: { id: string; title: string; running: boolean }[];
};
type Excerpt = { user: boolean; text: string };
type View = { key: string; project: Preview; task?: string; excerpts?: Excerpt[] };
type Action =
  | { type: "enable"; name: string } | { type: "disable" }
  | { type: "pair"; address: string } | { type: "approve"; id: string; project?: Project; messages: boolean }
  | { type: "reject"; id: string } | { type: "revoke" | "forget"; key: string }
  | { type: "read"; key: string; task?: string };

function control<T>(call: Action | { type: "status" }) {
  return invoke<T>("core_lan_control", { call });
}

function PairRequest({ request, projects, copy, run }: {
  request: Pending; projects: Project[]; copy: LanCopy; run: (a: Action) => void;
}) {
  const { id, inbound, name, code, seconds } = request;
  const [selected, setSelected] = useState("");
  const [messages, setMessages] = useState(false);
  const project = projects.find(p => JSON.stringify(p) === selected);
  return <section className="lan-card lan-request">
    <h2>{inbound ? <><bdi>{name}</bdi> · {copy.incoming}</> : <>{copy.outgoing} <bdi>{name}</bdi></>}</h2>
    <p>{copy.verify}</p>
    <div className="lan-row"><strong className="lan-code">{code.match(/.{4}/g)?.join(" ")}</strong><small>{seconds} {copy.seconds}</small></div>
    {inbound && <>
      <select aria-label={copy.choose} value={selected} onChange={e => { setSelected(e.target.value); setMessages(false); }}>
        <option value="">{projects.length ? copy.choose : copy.noProjects}</option>
        {projects.map(p => <option key={p.id} value={JSON.stringify(p)}>{p.name} · {p.id.slice(-6)}</option>)}
      </select>
      <p>{copy.scope}</p>
      <label><input type="checkbox" checked={messages} onChange={e => setMessages(e.target.checked)} />{copy.messages}</label>
    </>}
    <div className="lan-row">
      <button className="lan-primary" disabled={inbound && !project} onClick={() => run({ type: "approve", id, project, messages })}>{inbound ? copy.allow : copy.trust}</button>
      <button onClick={() => run({ type: "reject", id })}>{inbound ? copy.reject : copy.cancel}</button>
    </div>
  </section>;
}

function ProjectView({ view, copy, run, close }: { view: View; copy: LanCopy; run: (a: Action) => void; close: () => void }) {
  const { project, key } = view;
  return <section className="lan-preview">
    <div className="lan-row"><strong className="lan-grow">{project.name}</strong><button onClick={close}>{copy.close}</button></div>
    <p>{copy.preview}</p>
    {!project.tasks.length && <p>{copy.noTasks}</p>}
    {project.tasks.map(t => <div key={t.id} className="lan-task">
      <div className="lan-row">
        <span className="lan-grow">{t.title}</span><small>{t.running ? copy.running : copy.idle}</small>
        {project.messages && <button onClick={() => run({ type: "read", key, task: t.id })}>{copy.read}</button>}
      </div>
      {view.task === t.id && (view.excerpts?.length ? view.excerpts.map((m, index) =>
        <blockquote key={index}><small>{m.user ? copy.user : copy.assistant}</small><div>{m.text}</div></blockquote>) : <p>{copy.noMessages}</p>)}
    </div>)}
  </section>;
}

export function LanComputers({ lang }: { lang: string }) {
  const copy = lanCopy(lang);
  const [status, setStatus] = useState<Status>();
  const [alias, setAlias] = useState("");
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState("");
  const [view, setView] = useState<View>();
  const revision = useRef(0);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    if (busy) return;
    const current = ++revision.current;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const result = await control<Status>({ type: "status" });
        if (current !== revision.current) return;
        setStatus(result);
        setView(old => result.enabled && result.links.some(l => l.key === old?.key) ? old : undefined);
      } catch (e) {
        if (current !== revision.current) return;
        setFailure(String(e));
        setStatus(undefined);
        setView(undefined);
      }
      timer = setTimeout(poll, 2000);
    }
    void poll();
    return () => { revision.current++; clearTimeout(timer); };
  }, [busy, refresh]);

  async function run(action: Action) {
    if (busy) return;
    revision.current++;
    setBusy(true);
    setFailure("");
    setView(undefined);
    try {
      if (action.type === "read") {
        const response = await control<{ Project: Preview } | { Messages: Excerpt[] }>(action);
        if ("Project" in response) setView({ key: action.key, project: response.Project });
        else if (view?.key === action.key) setView({ ...view, task: action.task, excerpts: response.Messages });
      } else {
        await control(action);
        if (action.type === "pair") setAddress("");
      }
    } catch (e) {
      setFailure(String(e));
    } finally {
      setBusy(false);
      setRefresh(n => n + 1);
    }
  }

  return <section className="workspace remote-page lan-page">
    <div className="remote-page-content">
      <div className="remote-header"><div className="remote-heading-icon"><SidebarNavIcon kind="lan" /></div><p>{copy.intro}</p></div>
      {failure && <p role="alert">{Object.hasOwn(copy.errors, failure) ? copy.errors[failure as keyof typeof copy.errors] : copy.failed}</p>}
      {(busy || (!status && !failure)) && <LoadingStatus>{copy.loading}</LoadingStatus>}
      <fieldset disabled={busy}>
        {status && !status.enabled && <form className="lan-card" onSubmit={e => { e.preventDefault(); void run({ type: "enable", name: alias.trim() }); }}>
          <h2>{copy.local}</h2>
          <div className="lan-row"><input className="lan-grow" aria-label={copy.alias} placeholder={copy.alias} maxLength={48} value={alias} onChange={e => setAlias(e.target.value)} />
            <button className="lan-primary" disabled={!alias.trim()}>{copy.enable}</button></div>
          <p>{copy.notice}</p>
        </form>}
        {status?.enabled && <>
          <section className="lan-card">
            <div className="lan-row"><h2 className="lan-grow">{copy.local} · {status.name}</h2>
              <button onClick={() => { setAlias(status.name); void run({ type: "disable" }); }}>{copy.disable}</button></div>
            <code>{status.addresses.join(" · ") || copy.noAddress}</code><p>{copy.notice}</p>
          </section>
          {status.pending.map(p => <PairRequest key={p.id} request={p} projects={status.projects} copy={copy} run={run} />)}
          {status.grants.length > 0 && <section className="lan-card">
            <h2>{copy.grants}</h2>
            {status.grants.map(g => <div key={g.key} className="lan-row">
              <span className="lan-grow"><bdi>{g.name}</bdi> · {g.project}<small>{g.key.slice(0, 12)} · {g.messages ? copy.body : copy.summary}</small></span>
              <button onClick={() => run({ type: "revoke", key: g.key })}>{copy.revoke}</button>
            </div>)}
          </section>}
          {status.links.length > 0 && <section className="lan-card">
            <h2>{copy.links}</h2><p>{copy.wait}</p>
            {status.links.map(l => <div key={l.key}>
              <div className="lan-row">
                <span className="lan-grow"><bdi>{l.name}</bdi><small>{l.key.slice(0, 12)}{l.nearby && " · " + copy.visible}</small></span>
                <button className="lan-primary" onClick={() => run({ type: "read", key: l.key })}>{view?.key === l.key ? copy.refresh : copy.open}</button>
                <button onClick={() => run({ type: "forget", key: l.key })}>{copy.forget}</button>
              </div>
              {view?.key === l.key && <ProjectView view={view} copy={copy} run={run} close={() => setView(undefined)} />}
            </div>)}
          </section>}
          <section className="lan-card">
            <h2>{copy.nearby}</h2>
            {!status.nearby.length && <p>{status.discovery ? copy.empty : copy.noDiscovery}</p>}
            {status.nearby.map(n => <div key={n.instance} className="lan-row">
              <span className="lan-grow"><bdi>{n.name}</bdi><small>{n.addresses.join(" · ")}</small></span>
              <button onClick={() => run({ type: "pair", address: n.addresses[0] })}>{copy.pair}</button>
            </div>)}
            <form className="lan-row" onSubmit={e => { e.preventDefault(); void run({ type: "pair", address: address.trim() }); }}>
              <input className="lan-grow" aria-label={copy.manual} placeholder={copy.manual} value={address} onChange={e => setAddress(e.target.value)} />
              <button disabled={!address.trim()}>{copy.pair}</button>
            </form>
          </section>
        </>}
      </fieldset>
    </div>
  </section>;
}
