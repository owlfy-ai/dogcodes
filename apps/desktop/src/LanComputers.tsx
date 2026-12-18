import { useEffect, useState } from "react";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { lanCopy } from "./i18n/lan";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { lanError, type Mode } from "./lanApi";
import { LanProjectRows, useLan, useLanItems, type Pending } from "./LanProjects";
import "./remoteDevices.css";
import "./lanComputers.css";

function PairDialog({ lang, pending }: { lang: string; pending: Pending }) {
  const { run, busy, error } = useLan()!;
  const copy = lanCopy(lang);
  const [mode, setMode] = useState<Mode>("perProject");
  const reject = () => { if (!busy) run({ type: "reject", id: pending.id }); };
  return <AppDialog title={<><bdi>{pending.name}</bdi> · {copy.incoming}</>} onCancel={reject} actions={<>
    <DialogButton icon="cancel" disabled={busy} onClick={reject}>{copy.reject}</DialogButton>
    <DialogButton tone="primary" icon="check" disabled={busy} onClick={() => run({ type: "approve", id: pending.id, mode })}>{copy.allow}</DialogButton>
  </>}>
    <p>{copy.verify} <code className="lan-code">{pending.code.match(/.{4}/g)?.join(" ")}</code></p>
    <fieldset className="lan-scope" disabled={busy}>
      <legend>{copy.scope}</legend>
      {(["all", "perProject"] as const).map(choice => <label key={choice}>
        <input type="radio" name="lan-mode" value={choice} checked={choice === mode} onChange={() => setMode(choice)} />
        <span>{copy[choice]}<small>{choice === "all" ? copy.allHint : copy.individualHint}</small></span>
      </label>)}
    </fieldset>
    <p>{copy.chatScope} {copy.agentNotice}</p>
    {error && <p role="alert">{lanError(copy, error)}</p>}
  </AppDialog>;
}

export function LanRequests({ lang }: { lang: string }) {
  const lan = useLan();
  const status = lan?.status;
  // Keep the current prompt stable when another computer requests access.
  const [active, setActive] = useState("");
  const queue = status?.enabled ? [...status.pending.filter(p => p.inbound), ...status.requests] : [];
  const next = queue.find(r => r.id === active) ?? queue[0];
  useEffect(() => setActive(next?.id ?? ""), [next?.id]);
  if (!lan || !next) return null;
  if ("inbound" in next) return <PairDialog key={next.id} lang={lang} pending={next} />;
  const copy = lanCopy(lang);
  const decide = (allow: boolean) => lan.run({ type: "decide", id: next.id, allow });
  return <ConfirmDialog key={next.id} title={<><bdi>{next.name}</bdi> · {copy.wantsChat}</>}
    confirmLabel={copy.allowChat} cancelLabel={copy.reject} busy={lan.busy}
    onConfirm={() => decide(true)} onCancel={() => decide(false)}>
    <p><strong><bdi>{next.project.name}</bdi></strong> · {copy.onlyProject}</p>
    <p>{status?.enabled && status.grants.find(g => g.key === next.key)?.sharedChats === false ? copy.ownScope : copy.chatScope} {copy.agentNotice}</p>
    {lan.error && <p role="alert">{lanError(copy, lan.error)}</p>}
  </ConfirmDialog>;
}

export function LanComputers({ lang }: { lang: string }) {
  const copy = lanCopy(lang);
  const [alias, setAlias] = useState<string>();
  const [address, setAddress] = useState("");
  const lan = useLan()!;
  const list = useLanItems();
  const { status, busy, run, error, catalogs } = lan;
  const name = alias ?? status?.name ?? "";
  return <section className="workspace remote-page lan-page">
    <div className="remote-page-content">
      <div className="remote-header"><div className="remote-heading-icon"><SidebarNavIcon kind="lan" /></div><p>{copy.intro}</p></div>
      {error && <p role="alert">{lanError(copy, error)}</p>}
      {(busy || (!status && !error)) && <LoadingStatus>{copy.loading}</LoadingStatus>}
      <fieldset disabled={busy}>
        {status && !status.enabled && <form className="lan-card" onSubmit={e => { e.preventDefault(); run({ type: "enable", name: name.trim() }); }}>
          <h2>{copy.local}</h2>
          <div className="lan-row"><input className="lan-grow" aria-label={copy.alias} placeholder={copy.alias} maxLength={48} value={name} onChange={e => setAlias(e.target.value)} />
            <button className="lan-primary" disabled={!name.trim()}>{copy.enable}</button></div>
          <p>{copy.notice}</p>
        </form>}
        {status?.enabled && <>
          {status.pending.filter(p => !p.inbound).map(p => <section key={p.id} className="lan-card lan-request">
            <div className="lan-row">
              <strong className="lan-grow">{copy.outgoing} <bdi>{p.name}</bdi></strong>
              <small>{p.seconds} {copy.seconds}</small>
              <button onClick={() => run({ type: "reject", id: p.id })}>{copy.cancel}</button>
            </div>
            <span>{copy.verify} <code>{p.code.match(/.{4}/g)?.join(" ")}</code></span>
          </section>)}
          <section className="lan-card">
            <div className="lan-row"><h2 className="lan-grow">{copy.local} · {status.name}</h2>
              <button onClick={() => { setAlias(status.name); run({ type: "disable" }); }}>{copy.disable}</button></div>
            <code>{status.addresses.join(" · ") || copy.noAddress}</code><p>{copy.notice}</p>
          </section>
          {status.links.length > 0 && <section className="lan-card">
            <div className="lan-row"><h2 className="lan-grow">{copy.links}</h2><button onClick={lan.refresh}>{copy.refresh}</button></div>
            <p>{copy.wait}</p>
            {status.links.map(l => {
              const catalog = catalogs.get(l.key);
              return <div key={l.key}>
                <div className="lan-row">
                  <strong className="lan-grow"><bdi>{catalog?.name || l.name}</bdi><small>{l.key.slice(0, 12)}{l.nearby && " · " + copy.visible}</small></strong>
                  <button onClick={() => run({ type: "forget", key: l.key })}>{copy.forget}</button>
                </div>
                {!catalog ? <LoadingStatus>{copy.loading}</LoadingStatus> : catalog.error ? <p role="alert">{lanError(copy, catalog.error)}</p>
                  : !catalog.projects.length ? <p>{copy.noProjects}</p>
                  : <div className="lan-shared-list"><LanProjectRows list={{ ...list, items: catalog.projects }} /></div>}
              </div>;
            })}
          </section>}
          <section className="lan-card">
            <h2>{copy.nearby}</h2>
            {!status.nearby.length && <p>{status.discovery ? copy.empty : copy.noDiscovery}</p>}
            {status.nearby.map(n => <div key={n.instance} className="lan-row">
              <span className="lan-grow"><bdi>{n.name}</bdi><small>{n.addresses.join(" · ")}</small></span>
              <button disabled={status.pending.some(p => p.address && n.addresses.includes(p.address))} onClick={() => run({ type: "pair", address: n.addresses[0] })}>{copy.pair}</button>
            </div>)}
            <form className="lan-row" onSubmit={e => { e.preventDefault(); run({ type: "pair", address: address.trim() }); }}>
              <input className="lan-grow" aria-label={copy.manual} placeholder={copy.manual} value={address} onChange={e => setAddress(e.target.value)} />
              <button disabled={!address.trim()}>{copy.pair}</button>
            </form>
          </section>
          {status.grants.length > 0 && <section className="lan-card">
            <h2>{copy.grants}</h2>
            <p>{copy.agentNotice}</p>
            {status.grants.map(g => <div key={g.key} className="lan-grant">
              <div className="lan-row">
                <span className="lan-grow"><bdi>{g.name}</bdi><small>{g.key.slice(0, 12)}</small></span>
                <select aria-label={g.name + " · " + copy.scope} value={g.project != null ? "legacy" : g.mode}
                  onChange={e => run({ type: "setMode", key: g.key, revision: g.revision, mode: e.target.value as Mode })}>
                  {g.project != null && <option disabled value="legacy">{g.project}</option>}
                  <option value="all">{copy.all}</option><option value="perProject">{copy.perProject}</option>
                </select>
                <button onClick={() => run({ type: "revoke", key: g.key })}>{copy.revoke}</button>
              </div>
              {g.approved.map(p => <div className="lan-row" key={p.id}>
                <span className="lan-grow"><bdi>{p.name}</bdi></span>
                <button onClick={() => run({ type: "revokeProject", key: g.key, revision: g.revision, project: p.id })}>{copy.revokeProject}</button>
              </div>)}
              <label><input type="checkbox" checked={g.sharedChats} onChange={e => run({ type: "sharedChats", key: g.key, revision: g.revision, enabled: e.target.checked })} />{copy.sharedChats}</label>
              {!g.sharedChats && g.messages && <label><input type="checkbox" checked={g.messages} onChange={e => run({ type: "messages", key: g.key, enabled: e.target.checked })} />{copy.messages}</label>}
            </div>)}
          </section>}
        </>}
      </fieldset>
    </div>
  </section>;
}
