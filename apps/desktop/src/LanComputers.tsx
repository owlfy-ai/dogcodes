import { tauriTargetApi } from "./executionTargetClient";
import type { ProjectSummary } from "@dogcodes/protocol";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { lanCopy, lanFormat, type LanCopy } from "./i18n/lan";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { copyText } from "./clipboard";
import { lanError } from "./lanApi";
import { useLan, type LanProject, type LanOnlineStatus, type Pending } from "./LanProjects";
import "./remoteDevices.css";
import "./pageKit.css";
import "./lanComputers.css";

type IconKind = "globe" | "chevron" | "computer" | "copy" | "check" | "refresh" | "shield" | "alert" | "folder" | "link";
function LanIcon({ kind }: { kind: IconKind }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "computer" ? <><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8m-4-4v4" /></>
      : kind === "chevron" ? <path d="m6 9 6 6 6-6" />
      : kind === "globe" ? <><circle cx="12" cy="12" r="9" /><ellipse cx="12" cy="12" rx="4" ry="9" /><path d="M3 12h18" /></>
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
const ADDRESS = /^((?:\d{1,3}\.){3}\d{1,3}):(\d{1,5})$/;

function PairDialog({ lang, pending }: { lang: string; pending: Pending }) {
  const { run, busy, error } = useLan()!;
  const copy = lanCopy(lang);
  const reject = () => { if (!busy) run({ type: "reject", id: pending.id }); };
  return <AppDialog title={<><bdi>{pending.name}</bdi> · {copy.incoming}</>} onCancel={reject} actions={<>
    <DialogButton icon="cancel" disabled={busy} onClick={reject}>{copy.reject}</DialogButton>
    <DialogButton tone="primary" icon="check" disabled={busy} onClick={() => run({ type: "approve", id: pending.id })}>{copy.allow}</DialogButton>
  </>}>
    <div className="lan-verify"><span>{copy.verify}</span><code className="lan-code">{formatCode(pending.code)}</code></div>
    <p className="lan-dialog-note">{copy.pairRisk}</p>
    {error && <p className="lan-dialog-error" role="alert">{lanError(copy, error)}</p>}
  </AppDialog>;
}

export function LanRequests({ lang }: { lang: string }) {
  const lan = useLan();
  const status = lan?.status;
  // Keep the current prompt stable when another computer requests access.
  const [active, setActive] = useState("");
  const queue = status?.enabled ? status.pending.filter(p => p.inbound) : [];
  const next = queue.find(r => r.id === active) ?? queue[0];
  useEffect(() => setActive(next?.id ?? ""), [next?.id]);
  if (!lan || !next || !status?.enabled) return null;
  return <PairDialog key={next.id} lang={lang} pending={next} />;
}

/** An address the other computer can type in, copied with one click. */
function AddressChip({ address, copy }: { address: string; copy: LanCopy }) {
  const [result, setResult] = useState("");
  useEffect(() => {
    if (!result) return;
    const timer = setTimeout(() => setResult(""), 1600);
    return () => clearTimeout(timer);
  }, [result]);
  const label = lanFormat(copy.copyAddress, { address });
  return <button type="button" className="lan-address" aria-label={label} data-tooltip={result || label}
    onClick={() => void copyText(address).then(() => setResult(copy.copied), () => setResult(copy.copyFailed))}>
    <code>{address}</code>{result && <span role="status">{result}</span>}<LanIcon kind={result === copy.copied ? "check" : "copy"} />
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

function Pairing({ status, copy }: { status: LanOnlineStatus; copy: LanCopy }) {
  const { run, busy } = useLan()!;
  const [address, setAddress] = useState("");
  const [showInput, setShowInput] = useState(false);
  const manual = address.trim();
  const parts = ADDRESS.exec(manual);
  const valid = !!parts && parts[1]!.split(".").every(n => Number(n) <= 255)
    && Number(parts[2]) >= 1024 && Number(parts[2]) <= 65535;
  const waiting = status.pending.filter(p => !p.inbound);
  if (waiting.length) return <section className="page-section">
    <SectionHeader title={copy.pending} />
    <ul className="page-list lan-pending">
      {waiting.map(p => <li key={p.id} className="page-row">
        <span className="page-row-icon"><LanIcon kind="link" /></span>
        <div className="page-row-main">
          <span className="page-row-title"><bdi>{p.name}</bdi><span className="page-badge" data-tone="warn">{copy.outgoing}</span></span>
          <span className="page-row-meta">{lanFormat(copy.pendingHint, { name: p.name })}</span>
          <span className="page-row-meta"><code className="lan-code">{formatCode(p.code)}</code>
            <span className="lan-countdown">{lanFormat(copy.expiresIn, { seconds: p.seconds })}</span></span>
        </div>
        <button type="button" className="page-button" onClick={() => run({ type: "reject", id: p.id })}>{copy.cancel}</button>
      </li>)}
    </ul>
  </section>;

  return <section className="page-section lan-pairing">
    <SectionHeader title={copy.add} hint={copy.intro} />
    <div className="page-list">
      <ol className="lan-steps">
        {[[copy.same, copy.sameHint], [copy.choose, !status.discovery ? copy.useAddress : copy.chooseHint], [copy.approve, copy.approveHint]].map(([label, hint], i) =>
          <li key={i}><span>{i + 1}</span><div><strong>{label}</strong><p>{hint}</p></div></li>)}
      </ol>
      <div className="lan-discovery">
        <SectionHeader title={copy.nearby} count={status.nearby.length}>
          {status.discovery && <button type="button" className="page-button" data-tone="ghost" aria-expanded={showInput}
            onClick={() => setShowInput(!showInput)}><LanIcon kind="link" />{copy.manualTitle}</button>}
        </SectionHeader>
        {status.nearby.map(n => <div key={n.instance} className="page-row">
          <span className="page-row-icon"><LanIcon kind="computer" /></span>
          <div className="page-row-main">
            <span className="page-row-title"><bdi>{n.name}</bdi></span>
            <span className="page-row-meta"><code>{n.addresses.join(" · ")}</code></span>
          </div>
          <button type="button" className="send" disabled={!n.addresses.length}
            onClick={() => run({ type: "pair", address: n.addresses[0] })}>{copy.pair}</button>
        </div>)}
        {!status.nearby.length && <p className="lan-nearby-empty">{status.discovery ? copy.empty : copy.noDiscovery}</p>}
        {(showInput || !status.discovery) && <form className="lan-manual" onSubmit={event => {
          event.preventDefault();
          if (valid && !busy) run({ type: "pair", address: manual });
        }}>
          <label htmlFor="lan-address">{copy.manual}</label>
          <div className="lan-inline-form">
            <input id="lan-address" className="page-input lan-address-input" placeholder="192.168.1.20:45454" value={address}
              aria-invalid={!!manual && !valid} aria-describedby="lan-manual-hint" spellCheck={false} onChange={e => setAddress(e.target.value)} />
            <button className="page-button" disabled={!valid}>{copy.pair}</button>
          </div>
          <span className="page-row-meta" id="lan-manual-hint">{manual && !valid ? copy.invalidAddress : copy.manualHint}</span>
        </form>}
      </div>
    </div>
  </section>;
}

export function LanComputers({ lang, projects = [] }: { lang: string; projects?: ProjectSummary[] }) {
  const [internet, setInternet] = useState<{ key: string; revision: string; name: string }>();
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
  const [settings, setSettings] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [managing, setManaging] = useState<string>();
  const [adding, setAdding] = useState(false);
  const [confirm, setConfirmState] = useState<{ type: "revoke" | "forget"; key: string; name: string } | null>(null);
  const confirmTrigger = useRef<HTMLElement | null>(null);
  const setConfirm = (next: typeof confirm, trigger?: HTMLElement) => { if (trigger) confirmTrigger.current = trigger; setConfirmState(next); };
  const lan = useLan()!;
  const { status, busy, run, error, catalogs } = lan;
  const name = alias ?? status?.name ?? "";
  const outgoing = status?.enabled && status.pending.some(p => !p.inbound);
  const linkCount = status?.enabled ? status.links.length : 0;
  useEffect(() => { setAdding(false); }, [linkCount]);
  const firstConnection = !linkCount && !(status?.enabled && status.grants.length);
  const showPairing = firstConnection || adding || outgoing;

  return <section className="workspace remote-page lan-page" aria-label={copy.title} aria-busy={busy}>
    <div className="remote-page-content">
      {error && <div className="page-alert" role="alert"><LanIcon kind="alert" /><span>{lanError(copy, error)}</span></div>}
      {!status && !error && <LoadingStatus layout="panel">{copy.loading}</LoadingStatus>}
      <fieldset className="lan-body" disabled={busy}>
        {status && !status.enabled && <form className="lan-off" onSubmit={e => { e.preventDefault(); if (name.trim()) run({ type: "enable", name: name.trim() }); }}>
          <span className="page-empty-icon"><SidebarNavIcon kind="lan" /></span>
          <strong>{copy.offTitle}</strong>
          <p>{copy.offHint}</p><p>{copy.notice}</p>
          <div className="lan-inline-form">
            <input className="page-input" aria-label={copy.alias} placeholder={copy.alias} maxLength={48} value={name} onChange={e => setAlias(e.target.value)} />
            <button className="send" disabled={!name.trim()}>{copy.enable}</button>
          </div>
        </form>}

        {status?.enabled && <>
          <section className="page-section lan-host">
            <div className="page-row">
              <span className="page-row-icon"><LanIcon kind="computer" /></span>
              <div className="page-row-main">
                <span className="page-row-title"><bdi>{status.name}</bdi><span className="page-badge">{copy.local}</span></span>
                <span className="page-status" data-tone={status.discovery ? "ok" : "warn"} role="status">{status.discovery ? copy.statusOn : copy.statusManual}</span>
              </div>
              <div className="page-row-actions">
                <button type="button" className="page-button lan-toggle" data-tone="ghost" aria-expanded={settings}
                  onClick={() => setSettings(!settings)}>{copy.settings}<LanIcon kind="chevron" /></button>
                {!firstConnection && !outgoing && <button type="button" className="page-button" aria-expanded={adding}
                  onClick={() => setAdding(!adding)}>{adding ? copy.cancel : copy.add}</button>}
              </div>
            </div>
            {settings && <div className="page-row lan-settings">
              <div className="page-row-main">
                <span className="page-row-meta">{status.addresses.length ? copy.localAddress : copy.noAddress}</span>
                <div className="lan-addresses">{status.addresses.map(a => <AddressChip key={a} address={a} copy={copy} />)}</div>
              </div>
              <button type="button" className="page-button" data-tone="danger" onClick={e => {
                confirmTrigger.current = e.currentTarget;
                setStopping(true);
              }}>{copy.disable}</button>
            </div>}
          </section>

          {showPairing && <Pairing copy={copy} status={status} />}
          {status.links.length > 0 && <section className="page-section">
            <SectionHeader title={copy.links} count={status.links.length} hint={copy.wait}>
              <button type="button" className="page-button" data-tone="ghost" onClick={lan.refresh}><LanIcon kind="refresh" />{copy.refresh}</button>
            </SectionHeader>
            <ul className="page-list">{status.links.map(l => {
              const catalog = catalogs.get(l.key);
              const label = catalog?.name || l.name;
              const route = catalog?.error ? copy.offline : l.path ? copy[l.path] : l.nearby ? copy.visible : null;
              return <li key={l.key} className="lan-link">
                <div className="page-row">
                  <span className="page-row-icon"><LanIcon kind="computer" /></span>
                  <div className="page-row-main">
                    <span className="page-row-title"><bdi data-tooltip={label} data-tooltip-overflow="">{label}</bdi>
                      {status.links.some(other => other.key !== l.key && (catalogs.get(other.key)?.name || other.name) === label) && <code>{l.key.slice(0, 12)}</code>}
                      {route && <span className="page-badge" data-tone={catalog?.error ? "warn" : l.path ? "ok" : undefined}>{route}</span>}
                    </span>
                    <span className="page-row-meta">
                      {catalog && !catalog.error && <span>{lanFormat(copy.projectCount, { count: catalog.projects.length })}</span>}
                      {(!l.path || l.path === "lan" || catalog?.error) && <span>{l.internet ? copy.readyWan : copy.localOnly}</span>}
                    </span>
                  </div>
                  <button className="page-button lan-toggle" data-tone="ghost" aria-expanded={managing === l.key}
                    onClick={() => setManaging(managing === l.key ? undefined : l.key)}>{copy.manage}<LanIcon kind="chevron" /></button>
                </div>
                {managing === l.key && <div className="page-row lan-settings">
                  <span className="page-row-meta">{copy.identity}<code data-tooltip={l.key}>{l.key.slice(0, 12)}</code></span>
                  <button type="button" className="page-button" data-tone="danger" onClick={event => setConfirm({ type: "forget", key: l.key, name: label }, event.currentTarget)}>{copy.forget}</button>
                </div>}
                <ul className="page-subrows">
                  {!catalog ? <li className="page-subrows-note"><LoadingStatus>{copy.loadingProjects}</LoadingStatus></li>
                    : catalog.error ? <li className="page-subrows-note lan-subrow-error" role="alert">{lanError(copy, catalog.error)}</li>
                    : !catalog.projects.length ? <li className="page-subrows-note">{copy.noProjects}</li>
                    : catalog.projects.map(p => <LanProjectRow key={p.id} project={p} copy={copy} onOpen={() => lan.open(p)}
                      active={lan.selected?.key === p.key && lan.selected.id === p.id} />)}
                </ul>
              </li>;
            })}</ul>
          </section>}
          {!outgoing && (showPairing || status.links.some(l => !l.internet)) && <details className="lan-away">
            <summary><LanIcon kind="globe" />{copy.away}<LanIcon kind="chevron" /></summary>
            <p>{copy.awayHint}</p>
          </details>}

          {!outgoing && !status.grants.length && <section className="page-section lan-invite">
            <span className="page-row-icon"><LanIcon kind="shield" /></span>
            <div><h2>{copy.shareHere}</h2>
              <p>{status.discovery ? lanFormat(copy.invite, { name: status.name }) : status.addresses.length ? copy.inviteManual : copy.noAddress}</p>
            </div>
          </section>}
          {status.grants.length > 0 && <section className="page-section">
            <SectionHeader title={copy.grants} count={status.grants.length} hint={copy.grantsHint} />
            <ul className="page-list">
              {status.grants.map(g => <li key={g.key} className="lan-grant">
                <div className="page-row">
                  <span className="page-row-icon"><LanIcon kind="computer" /></span>
                  <div className="page-row-main">
                    <span className="page-row-title"><bdi data-tooltip={copy.identity + " · " + g.key}>{g.name}</bdi>
                      {status.grants.some(other => other.key !== g.key && other.name === g.name) && <code>{g.key.slice(0, 12)}</code>}
                      <span className="page-badge" data-tone={g.internet ? (g.listening && g.synced ? "ok" : "warn") : undefined}>
                        {!g.internet ? copy.localOnly : !g.listening ? copy.connectingWan : g.synced ? copy.readyWan : copy.syncWan}
                      </span>
                    </span>
                    {g.internet && !g.synced && <span className="page-row-meta">{copy.syncHint}</span>}
                  </div>
                  <div className="page-row-actions">
                    <button type="button" className="page-button" disabled={busy} onClick={e => {
                      if (g.internet) run({ type: "setInternet", key: g.key, revision: g.revision, enabled: false });
                      else { confirmTrigger.current = e.currentTarget; setInternet(g); }
                    }}>
                      {g.internet ? copy.disableWan : copy.enableWan}
                    </button>
                    {g.sharing && <button type="button" className="page-button" onClick={() => run({ type: "releaseDevices", key: g.key, revision: g.revision })}>{copy.stopSharing}</button>}
                    <button type="button" className="page-button" data-tone="danger" onClick={event => setConfirm({ type: "revoke", key: g.key, name: g.name }, event.currentTarget)}>{copy.revoke}</button>
                  </div>
                </div>
                {g.approved.length > 0 && <ul className="page-subrows" aria-label={copy.approvedProjects}>
                  {g.approved.map(p => <li key={p.id}>
                    <span className="lan-project-icon"><LanIcon kind="folder" /></span><bdi>{p.target && sshLabel(p.target)}{p.name}</bdi>
                    <button type="button" className="page-button" data-tone="ghost" onClick={() => run({ type: "revokeProject", key: g.key, revision: g.revision, project: p.id })}>{copy.revokeProject}</button>
                  </li>)}
                </ul>}
                {servers.length > 0 && <ul className="page-subrows" aria-label={copy.shareSsh}>
                  {servers.filter(p => !g.approved.some(a => a.id === p.projectId && a.version === p.streamVersion && a.target === p.targetId)).map(p =>
                    <li key={p.projectId}>
                      <span className="lan-project-icon"><LanIcon kind="folder" /></span><bdi data-tooltip={p.path}>{sshLabel(p.targetId!)}{p.displayName}</bdi>
                      <button type="button" className="page-button" onClick={e => { confirmTrigger.current = e.currentTarget; setShare({ key: g.key, revision: g.revision, name: g.name, project: p }); }}>{copy.shareSsh}</button>
                    </li>)}
                </ul>}
              </li>)}
            </ul>
            <details className="lan-away">
              <summary><LanIcon kind="shield" />{copy.scope}<LanIcon kind="chevron" /></summary>
              <p>{copy.pairRisk}</p>
            </details>
          </section>}
        </>}
      </fieldset>
    </div>
    {stopping && status?.enabled && <ConfirmDialog title={copy.stopTitle} tone="danger" icon="stop" busy={busy}
      confirmLabel={copy.disable} cancelLabel={copy.cancel} returnFocus={confirmTrigger} onCancel={() => setStopping(false)}
      onConfirm={() => { setStopping(false); setAlias(status.name); setSettings(false); run({ type: "disable" }); }}>
      <p>{copy.notice}</p>
    </ConfirmDialog>}
    {internet && <ConfirmDialog returnFocus={confirmTrigger} title={copy.enableWan} busy={busy} confirmLabel={copy.enableWan} cancelLabel={copy.cancel}
      onCancel={() => setInternet(undefined)} onConfirm={() => {
        run({ type: "setInternet", key: internet.key, revision: internet.revision, enabled: true });
        setInternet(undefined);
      }}>
      <p><bdi>{internet.name}</bdi> · <code>{internet.key.slice(0, 12)}</code></p>
      <p>{copy.riskWan}</p>
    </ConfirmDialog>}
    {share && <ConfirmDialog returnFocus={confirmTrigger} title={copy.shareSsh} busy={busy} confirmLabel={copy.shareSsh} cancelLabel={copy.cancel}
      onCancel={() => setShare(undefined)} onConfirm={() => {
        run({ type: "shareSsh", key: share.key, revision: share.revision, project: share.project.projectId, version: share.project.streamVersion!, target: share.project.targetId! });
        setShare(undefined);
      }}>
      <p><bdi>{share.name}</bdi> → <bdi>{sshLabel(share.project.targetId!)}{share.project.displayName}</bdi></p>
      <p><bdi>{share.project.path}</bdi></p>
      <p className="lan-dialog-note">{copy.sshRisk}</p>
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
    <button type="button" className="lan-project-open" aria-label={copy.open + " " + project.name} onClick={onOpen}>
      <span className="lan-project-icon"><LanIcon kind="folder" /></span>
      <bdi data-tooltip={project.name} data-tooltip-overflow="">{project.name}</bdi>
      <span>{copy.open}<LanIcon kind="chevron" /></span>
    </button>
  </li>;
}
