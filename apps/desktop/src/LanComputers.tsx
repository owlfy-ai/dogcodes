import { tauriTargetApi } from "./executionTargetClient";
import type { ProjectSummary } from "@dogcodes/protocol";
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { lanCopy, lanFormat, type LanCopy } from "./i18n/lan";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { copyText } from "./clipboard";
import { lanError, type Mode, type TerminalPolicy } from "./lanApi";
import { useLan, type LanProject, type Pending } from "./LanProjects";
import "./remoteDevices.css";
import "./pageKit.css";
import "./lanComputers.css";

type IconKind = "computer" | "copy" | "check" | "refresh" | "shield" | "alert" | "folder" | "link";
function LanIcon({ kind }: { kind: IconKind }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "computer" ? <><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8m-4-4v4" /></>
      : kind === "copy" ? <><rect x="8" y="8" width="12" height="12" rx="2" /><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" /></>
      : kind === "check" ? <path d="m5 12.5 4.5 4.5L19 7.5" />
      : kind === "refresh" ? <><path d="M20 11a8 8 0 0 0-14.6-4.5L4 8" /><path d="M4 4v4h4m-4 5a8 8 0 0 0 14.6 4.5L20 16" /><path d="M20 20v-4h-4" /></>
      : kind === "shield" ? <><path d="m12 3 8 3v6c0 4-4 7-8 9-4-2-8-5-8-9V6z" /><path d="m8.5 12 2.5 2.5 4.5-5" /></>
      : kind === "alert" ? <><circle cx="12" cy="12" r="9" /><path d="M12 7.5v5.5m0 3.5v.01" /></>
      : kind === "folder" ? <path d="M3 18V6a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
      : <><path d="M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-6.4-6.4l-1 1" /><path d="M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 6.4 6.4l1-1" /></>}
  </svg>;
}

const formatCode = (code: string) => code.match(/.{1,4}/g)?.join(" ") ?? code;
// Checked here so a typo is pointed out before the request goes out and times out.
const ADDRESS = /^(\d{1,3}\.){3}\d{1,3}:\d{1,5}$/;

function PairDialog({ lang, pending }: { lang: string; pending: Pending }) {
  const { run, busy, error } = useLan()!;
  const copy = lanCopy(lang);
  const [trusted, setTrusted] = useState(false);
  const [mode, setMode] = useState<Mode>("perProject");
  const reject = () => { if (!busy) run({ type: "reject", id: pending.id }); };
  return <AppDialog title={<><bdi>{pending.name}</bdi> · {copy.incoming}</>} onCancel={reject} actions={<>
    <DialogButton icon="cancel" disabled={busy} onClick={reject}>{copy.reject}</DialogButton>
    <DialogButton tone="primary" icon="check" disabled={busy} onClick={() => run({ type: "approve", id: pending.id, mode, ...(trusted && { trusted }) })}>{copy.allow}</DialogButton>
  </>}>
    <div className="lan-verify"><span>{copy.verify}</span><code className="lan-code">{formatCode(pending.code)}</code></div>
    <fieldset className="lan-scope" disabled={busy}>
      <legend>{copy.scope}</legend>
      {(["all", "perProject"] as const).map(choice => <label key={choice}>
        <input type="radio" name="lan-mode" value={choice} checked={choice === mode} onChange={() => setMode(choice)} />
        <span>{copy[choice]}<small>{choice === "all" ? copy.allHint : copy.individualHint}</small></span>
      </label>)}
    </fieldset>
    <label className="lan-terminal-grant"><input type="checkbox" disabled={busy} checked={trusted}
      onChange={e => setTrusted(e.target.checked)} /> {copy.trustMine}</label>
    <p className="lan-dialog-note">{trusted ? copy.trustHint : copy.collaboratorHint} {copy.terminalRisk}</p>
    <p className="lan-dialog-note">{copy.chatScope} {copy.agentNotice}</p>
    {error && <p className="lan-dialog-error" role="alert">{lanError(copy, error)}</p>}
  </AppDialog>;
}

export function LanRequests({ lang }: { lang: string }) {
  const lan = useLan();
  const status = lan?.status;
  // Keep the current prompt stable when another computer requests access.
  const [active, setActive] = useState("");
  const queue = status?.enabled ? [...status.pending.filter(p => p.inbound), ...status.requests, ...status.deviceRequests ?? []] : [];
  const next = queue.find(r => r.id === active) ?? queue[0];
  useEffect(() => setActive(next?.id ?? ""), [next?.id]);
  if (!lan || !next || !status?.enabled) return null;
  if ("inbound" in next) return <PairDialog key={next.id} lang={lang} pending={next} />;
  const copy = lanCopy(lang);
  if ("device" in next) {
    const decideDevice = (allow: boolean, always = false) => lan.run({ type: "deviceDecision", id: next.id, allow, always });
    return <AppDialog key={next.id} title={<><bdi>{next.name}</bdi> · {copy.deviceRequest[next.device]}</>}
      onCancel={() => { if (!lan.busy) decideDevice(false); }} actions={<>
        <DialogButton disabled={lan.busy} onClick={() => decideDevice(false)}>{copy.reject}</DialogButton>
        {next.device === "terminal" && <DialogButton disabled={lan.busy} onClick={() => decideDevice(true, true)}>{copy.always}</DialogButton>}
        <DialogButton tone="primary" disabled={lan.busy} onClick={() => decideDevice(true)}>{copy.once}</DialogButton>
      </>}>
      <p><bdi>{next.project.name}</bdi></p>
      {next.detail && <pre style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}><bdi>{next.detail}</bdi></pre>}
      <p className="lan-dialog-note">{next.device === "assistant" ? copy.assistantRisk : next.device === "git" ? copy.gitRisk : next.device === "terminal" || next.device === "run" ? copy.terminalRisk : next.device === "preview" ? copy.previewRisk : copy.deviceRisk}</p>
      {lan.error && <p className="lan-dialog-error" role="alert">{lanError(copy, lan.error)}</p>}
    </AppDialog>;
  }
  const decide = (allow: boolean) => lan.run({ type: "decide", id: next.id, allow });
  return <ConfirmDialog key={next.id} title={<><bdi>{next.name}</bdi> · {copy.wantsChat}</>}
    confirmLabel={copy.allowChat} cancelLabel={copy.reject} busy={lan.busy}
    onConfirm={() => decide(true)} onCancel={() => decide(false)}>
    <p><strong><bdi>{next.project.name}</bdi></strong> · {copy.onlyProject}</p>
    {status.grants.some(g => g.key === next.key && g.trusted) && <p className="lan-dialog-note">{copy.trustHint}</p>}
    <p className="lan-dialog-note">{copy.chatScope} {copy.agentNotice}</p>
    {lan.error && <p className="lan-dialog-error" role="alert">{lanError(copy, lan.error)}</p>}
  </ConfirmDialog>;
}

/** An address the other computer can type in, copied with one click. */
function AddressChip({ address, copy }: { address: string; copy: LanCopy }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1600);
    return () => clearTimeout(timer);
  }, [copied]);
  const label = lanFormat(copy.copyAddress, { address });
  return <button type="button" className="lan-address" aria-label={label} data-tooltip={copied ? copy.copied : label}
    onClick={() => void copyText(address).then(() => setCopied(true), () => {})}>
    <code>{address}</code><LanIcon kind={copied ? "check" : "copy"} />
  </button>;
}

function SectionHeader({ title, count, hint, children }: { title: string; count?: number; hint?: string; children?: ReactNode }) {
  return <header className="page-section-header">
    <h2>{title}</h2>
    {count !== undefined && <span className="page-count">{count}</span>}
    {children && <div className="page-section-actions">{children}</div>}
    {hint && <p>{hint}</p>}
  </header>;
}

export function LanComputers({ lang, projects = [] }: { lang: string; projects?: ProjectSummary[] }) {
  const [trust, setTrust] = useState<{ key: string; revision: string; name: string; trusted: boolean }>();
  const trustTrigger = useRef<HTMLSelectElement>(null);
  const [share, setShare] = useState<{ key: string; revision: string; name: string; project: ProjectSummary }>();
  const servers = projects.filter(p => p.targetId && p.streamVersion != null);
  const targetIds = JSON.stringify(servers.map(p => p.targetId));
  const [aliases, setAliases] = useState(new Map<string, string>());
  useEffect(() => {
    if (targetIds === "[]") return;
    let active = true;
    void tauriTargetApi.list().then(entries => {
      if (active) setAliases(new Map(entries.map(({ target }) => [target.targetId, target.displayName])));
    }).catch(() => { /* Keep the stable target ID visible when offline. */ });
    return () => { active = false; };
  }, [targetIds]);
  const sshLabel = (id: string) => `SSH · ${aliases.get(id) || id} · `;
  const copy = lanCopy(lang);
  const [alias, setAlias] = useState<string>();
  const [address, setAddress] = useState("");
  const [confirm, setConfirmState] = useState<{ type: "revoke" | "forget"; key: string; name: string } | null>(null);
  const confirmTrigger = useRef<HTMLElement | null>(null);
  const setConfirm = (next: typeof confirm, trigger?: HTMLElement) => { if (trigger) confirmTrigger.current = trigger; setConfirmState(next); };
  const lan = useLan()!;
  const { status, busy, run, error, catalogs } = lan;
  const name = alias ?? status?.name ?? "";
  const manual = address.trim();
  const manualInvalid = manual !== "" && !ADDRESS.test(manual);
  const pair = (event: FormEvent) => {
    event.preventDefault();
    if (!manualInvalid && manual) { run({ type: "pair", address: manual }); setAddress(""); }
  };
  const outgoing = status?.enabled ? status.pending.filter(p => !p.inbound) : [];
  const state = !status ? null : !status.enabled ? { tone: undefined, label: copy.statusOff }
    : status.discovery ? { tone: "ok", label: copy.statusOn } : { tone: "warn", label: copy.statusManual };

  return <section className="workspace remote-page lan-page" aria-label={copy.title} aria-busy={busy}>
    <div className="remote-page-content">
      <header className="page-intro">
        <p>{copy.intro}</p>
        {status && <div className="page-intro-actions">
          {state && <span className="page-status" data-tone={state.tone} role="status">{state.label}</span>}
          {status.enabled && <button type="button" className="page-button" disabled={busy} data-tooltip={copy.notice}
            onClick={() => { setAlias(status.name); run({ type: "disable" }); }}>{copy.disable}</button>}
        </div>}
      </header>
      {error && <div className="page-alert" role="alert"><LanIcon kind="alert" /><span>{lanError(copy, error)}</span></div>}
      {!status && !error && <LoadingStatus layout="panel">{copy.loading}</LoadingStatus>}
      <fieldset className="lan-body" disabled={busy}>
        {status && !status.enabled && <form className="lan-off" onSubmit={e => { e.preventDefault(); run({ type: "enable", name: name.trim() }); }}>
          <span className="page-empty-icon"><SidebarNavIcon kind="lan" /></span>
          <strong>{copy.offTitle}</strong>
          <p>{copy.offHint} {copy.notice}</p>
          <div className="lan-inline-form">
            <input className="page-input" aria-label={copy.alias} placeholder={copy.alias} maxLength={48} value={name} onChange={e => setAlias(e.target.value)} />
            <button className="send" disabled={!name.trim()}>{copy.enable}</button>
          </div>
        </form>}

        {status?.enabled && <>
          {outgoing.length > 0 && <section className="page-section">
            <SectionHeader title={copy.pending} count={outgoing.length} />
            <ul className="page-list lan-pending">
              {outgoing.map(p => <li key={p.id} className="page-row">
                <span className="page-row-icon"><LanIcon kind="link" /></span>
                <div className="page-row-main">
                  <span className="page-row-title"><bdi>{p.name}</bdi><span className="page-badge" data-tone="warn">{copy.outgoing}</span></span>
                  <span className="page-row-meta"><span>{copy.verify}</span><code className="lan-code lan-code--inline">{formatCode(p.code)}</code>
                    <span className="lan-countdown">{lanFormat(copy.expiresIn, { seconds: p.seconds })}</span></span>
                </div>
                <div className="page-row-actions">
                  <button type="button" className="page-button" onClick={() => run({ type: "reject", id: p.id })}>{copy.cancel}</button>
                </div>
              </li>)}
            </ul>
          </section>}

          <section className="page-section">
            <SectionHeader title={copy.local} />
            <div className="page-list">
              <div className="page-row">
                <span className="page-row-icon"><LanIcon kind="computer" /></span>
                <div className="page-row-main">
                  <span className="page-row-title"><bdi>{status.name}</bdi></span>
                  <span className="page-row-meta">{status.addresses.length ? copy.addresses : copy.noAddress}</span>
                </div>
                {status.addresses.length > 0 && <div className="page-row-actions lan-addresses">
                  {status.addresses.map(a => <AddressChip key={a} address={a} copy={copy} />)}
                </div>}
              </div>
            </div>
          </section>

          <section className="page-section">
            <SectionHeader title={copy.links} count={status.links.length} hint={status.links.length ? copy.wait : undefined}>
              {status.links.length > 0 && <button type="button" className="page-button" data-tone="ghost" onClick={lan.refresh}><LanIcon kind="refresh" />{copy.refresh}</button>}
            </SectionHeader>
            {!status.links.length ? <div className="page-empty"><p>{copy.linksEmpty}</p></div>
              : <ul className="page-list">{status.links.map(l => {
                const catalog = catalogs.get(l.key);
                const label = catalog?.name || l.name;
                return <li key={l.key} className="lan-link">
                  <div className="page-row">
                    <span className="page-row-icon"><LanIcon kind="computer" /></span>
                    <div className="page-row-main">
                      <span className="page-row-title"><bdi>{label}</bdi>{l.nearby && <span className="page-badge" data-tone="ok">{copy.visible}</span>}</span>
                      <span className="page-row-meta"><code data-tooltip={l.key}>{l.key.slice(0, 12)}</code>
                        {catalog && !catalog.error && <span>{lanFormat(copy.projectCount, { count: catalog.projects.length })}</span>}</span>
                    </div>
                    <div className="page-row-actions">
                      <button type="button" className="page-button" data-tone="danger" onClick={event => setConfirm({ type: "forget", key: l.key, name: label }, event.currentTarget)}>{copy.forget}</button>
                    </div>
                  </div>
                  <ul className="page-subrows">
                    {!catalog ? <li className="page-subrows-note"><LoadingStatus>{copy.loadingProjects}</LoadingStatus></li>
                      : catalog.error ? <li className="page-subrows-note lan-subrow-error" role="alert">{lanError(copy, catalog.error)}</li>
                      : !catalog.projects.length ? <li className="page-subrows-note">{copy.noProjects}</li>
                      : catalog.projects.map(p => <LanProjectRow key={p.id} project={p} copy={copy} onOpen={() => lan.open(p)}
                        active={lan.selected?.key === p.key && lan.selected.id === p.id} />)}
                  </ul>
                </li>;
              })}</ul>}
          </section>

          <section className="page-section">
            <SectionHeader title={copy.nearby} count={status.nearby.length} />
            <ul className="page-list">
              {!status.nearby.length && <li className="lan-nearby-empty">{status.discovery ? copy.empty : copy.noDiscovery}</li>}
              {status.nearby.map(n => {
                const waiting = status.pending.some(p => p.address && n.addresses.includes(p.address));
                return <li key={n.instance} className="page-row">
                  <span className="page-row-icon"><LanIcon kind="computer" /></span>
                  <div className="page-row-main">
                    <span className="page-row-title"><bdi>{n.name}</bdi></span>
                    <span className="page-row-meta"><code>{n.addresses.join(" · ")}</code></span>
                  </div>
                  <div className="page-row-actions">
                    {waiting ? <span className="page-badge" data-tone="warn">{copy.outgoing}</span>
                      : <button type="button" className="page-button" onClick={() => run({ type: "pair", address: n.addresses[0] })}>{copy.pair}</button>}
                  </div>
                </li>;
              })}
              <li className="lan-manual">
                <form className="page-row" onSubmit={pair}>
                  <div className="page-row-main">
                    <span className="page-row-title">{copy.manualTitle}</span>
                    <span className="page-row-meta" id="lan-manual-hint">{manualInvalid ? copy.invalidAddress : copy.manualHint}</span>
                  </div>
                  <div className="page-row-actions lan-inline-form">
                    <input className="page-input lan-address-input" aria-label={copy.manual} placeholder={copy.manual} value={address}
                      aria-invalid={manualInvalid} aria-describedby="lan-manual-hint" spellCheck={false} onChange={e => setAddress(e.target.value)} />
                    <button className="page-button" disabled={!manual || manualInvalid}>{copy.pair}</button>
                  </div>
                </form>
              </li>
            </ul>
          </section>

          {status.grants.length > 0 && <section className="page-section">
            <SectionHeader title={copy.grants} count={status.grants.length} />
            <ul className="page-list">
              {status.grants.map(g => <li key={g.key} className="lan-grant">
                <div className="page-row">
                  <span className="page-row-icon"><LanIcon kind="computer" /></span>
                  <div className="page-row-main">
                    <span className="page-row-title"><bdi>{g.name}</bdi></span>
                    <span className="page-row-meta"><code data-tooltip={g.key}>{g.key.slice(0, 12)}</code></span>
                  </div>
                  <div className="page-row-actions">
                    <select className="page-select" aria-label={g.name + " · " + copy.trustLevel}
                      value={g.trusted ? "trusted" : "collaborator"} onChange={event => {
                        trustTrigger.current = event.currentTarget;
                        setTrust({ key: g.key, revision: g.revision, name: g.name, trusted: event.currentTarget.value === "trusted" });
                      }}>
                      <option value="collaborator">{copy.collaborator}</option>
                      <option value="trusted">{copy.trusted}</option>
                    </select>
                    <select className="page-select" aria-label={g.name + " · " + copy.scope} value={g.mode}
                      onChange={e => run({ type: "setMode", key: g.key, revision: g.revision, mode: e.target.value as Mode })}>
                      <option value="all">{copy.all}</option><option value="perProject">{copy.perProject}</option>
                    </select>
                    {!g.trusted && <>
                      <label className="lan-terminal-policy">{copy.terminal}
                        <select className="page-select" aria-label={g.name + " · " + copy.terminal} value={g.terminal ?? "ask"}
                          onChange={e => run({ type: "terminalPolicy", key: g.key, revision: g.revision, policy: e.target.value as TerminalPolicy })}>
                          <option value="ask">{copy.ask}</option><option value="allow">{copy.always}</option><option value="deny">{copy.deny}</option>
                        </select>
                      </label>
                      <label className="lan-terminal-policy">{copy.delegate}
                        <select className="page-select" aria-label={g.name + " · " + copy.delegate} value={g.delegate ? "allow" : "deny"}
                          onChange={e => run({ type: "delegate", key: g.key, revision: g.revision, allow: e.target.value === "allow" })}>
                          <option value="deny">{copy.onlyHost}</option><option value="allow">{copy.both}</option>
                        </select>
                      </label>
                    </>}
                    {g.sharing && <button type="button" className="page-button" onClick={() => run({ type: "releaseDevices", key: g.key, revision: g.revision })}>{copy.stopSharing}</button>}
                    <button type="button" className="page-button" data-tone="danger" onClick={event => setConfirm({ type: "revoke", key: g.key, name: g.name }, event.currentTarget)}>{copy.revoke}</button>
                  </div>
                </div>
                {(g.mode === "perProject" || g.approved.length > 0) && <ul className="page-subrows" aria-label={copy.approvedProjects}>
                  {!g.approved.length && <li className="page-subrows-note">{copy.noApprovedProjects}</li>}
                  {g.approved.map(p => <li key={p.id}>
                    <span className="lan-project-icon"><LanIcon kind="folder" /></span><bdi>{p.target && sshLabel(p.target)}{p.name}</bdi>
                    <button type="button" className="page-button" data-tone="ghost" onClick={() => run({ type: "revokeProject", key: g.key, revision: g.revision, project: p.id })}>{copy.revokeProject}</button>
                  </li>)}
                </ul>}
                {servers.length > 0 && <ul className="page-subrows" aria-label={copy.shareSsh}>
                  {servers.filter(p => !g.approved.some(a => a.id === p.projectId && a.version === p.streamVersion && a.target === p.targetId)).map(p =>
                    <li key={p.projectId}>
                      <span className="lan-project-icon"><LanIcon kind="folder" /></span><bdi data-tooltip={p.path}>{sshLabel(p.targetId!)}{p.displayName}</bdi>
                      <button type="button" className="page-button" onClick={() => setShare({ key: g.key, revision: g.revision, name: g.name, project: p })}>{copy.shareSsh}</button>
                    </li>)}
                </ul>}
              </li>)}
            </ul>
            <p className="page-note"><LanIcon kind="shield" /><span>{copy.chatScope} {copy.agentNotice} {copy.terminalRisk}</span></p>
          </section>}
        </>}
      </fieldset>
    </div>
    {trust && <ConfirmDialog title={lanFormat(trust.trusted ? copy.trustTitle : copy.downgradeTitle, { name: trust.name })}
      busy={busy} confirmLabel={trust.trusted ? copy.trustConfirm : copy.downgrade} cancelLabel={copy.cancel} returnFocus={trustTrigger}
      onCancel={() => setTrust(undefined)} onConfirm={() => {
        run({ type: "trust", key: trust.key, revision: trust.revision, trusted: trust.trusted });
        setTrust(undefined);
      }}>
      <p><bdi>{trust.name}</bdi> · <code>{trust.key.slice(0, 12)}</code></p>
      <p>{trust.trusted ? copy.trustHint : copy.downgradeNote}</p>
      {trust.trusted && <p className="lan-dialog-note">{copy.terminalRisk}</p>}
    </ConfirmDialog>}
    {share && <ConfirmDialog title={copy.shareSsh} busy={busy} confirmLabel={copy.shareSsh} cancelLabel={copy.cancel}
      onCancel={() => setShare(undefined)} onConfirm={() => {
        run({ type: "shareSsh", key: share.key, revision: share.revision, project: share.project.projectId, version: share.project.streamVersion!, target: share.project.targetId! });
        setShare(undefined);
      }}>
      <p><bdi>{share.name}</bdi> → <bdi>{sshLabel(share.project.targetId!)}{share.project.displayName}</bdi></p>
      <p><bdi>{share.project.path}</bdi></p>
      {status?.enabled && status.grants.some(g => g.key === share.key && g.trusted) && <p className="lan-dialog-note">{copy.trustHint}</p>}
      <p className="lan-dialog-note">{copy.sshRisk} {copy.chatScope} {copy.terminalRisk}</p>
    </ConfirmDialog>}
    {confirm && <ConfirmDialog tone="danger" icon="trash"
      title={lanFormat(confirm.type === "revoke" ? copy.revokeTitle : copy.forgetTitle, { name: confirm.name })}
      confirmLabel={confirm.type === "revoke" ? copy.revoke : copy.forget} cancelLabel={copy.cancel} busy={busy} returnFocus={confirmTrigger}
      onCancel={() => setConfirm(null)} onConfirm={() => { run({ type: confirm.type, key: confirm.key }); setConfirm(null); }}>
      <p>{confirm.type === "revoke" ? copy.revokeBody : copy.forgetBody}</p>
    </ConfirmDialog>}
  </section>;
}

function LanProjectRow({ project, copy, active, onOpen }: { project: LanProject; copy: LanCopy; active: boolean; onOpen: () => void }) {
  return <li className="lan-project" data-active={active || undefined}>
    <span className="lan-project-icon"><LanIcon kind="folder" /></span>
    <bdi>{project.name}</bdi>
    <span className="page-badge" data-tone={project.allowed ? "ok" : undefined}>{project.allowed ? copy.canChat : copy.needsApproval}</span>
    <button type="button" className="page-button" data-tone="ghost" aria-label={`${copy.open} ${project.name}`} onClick={onOpen}>{copy.open}</button>
  </li>;
}
