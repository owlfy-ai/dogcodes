import { useState } from "react";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { lanCopy } from "./i18n/lan";
import { lanError } from "./lanApi";
import { LanProjectRows, useLan, useLanItems } from "./LanProjects";
import "./remoteDevices.css";
import "./lanComputers.css";

export function LanRequests({ lang, inline = false }: { lang: string; inline?: boolean }) {
  const lan = useLan();
  if (!lan?.status?.enabled) return null;
  const copy = lanCopy(lang);
  const pending = lan.status.pending.filter(p => !inline || p.inbound);
  const requests = lan.status.grants.filter(g => g.asking && !g.chat);
  if (!pending.length && !requests.length) return null;
  return <div className={inline ? "remote-page lan-page lan-incoming" : "lan-pending"}>
    {requests.map(g => <section key={g.key} className="lan-card lan-request">
      <strong><bdi>{g.name}</bdi> · {copy.wantsChat}</strong>
      <p>{copy.chatScope}</p>
      <div className="lan-row">
        <button className="lan-primary" disabled={lan.busy} onClick={() => lan.run({ type: "chatAccess", key: g.key, revision: g.revision, enabled: true })}>{copy.allowChat}</button>
        <button disabled={lan.busy} onClick={() => lan.run({ type: "chatAccess", key: g.key, revision: g.revision, enabled: false })}>{copy.reject}</button>
      </div>
    </section>)}
    {pending.map(p => <section key={p.id} className="lan-card lan-request">
      <div className="lan-row">
        <strong className="lan-grow">{p.inbound ? <><bdi>{p.name}</bdi> · {copy.incoming}</> : <>{copy.outgoing} <bdi>{p.name}</bdi></>}</strong>
        <small>{p.seconds} {copy.seconds}</small>
      </div>
      {p.inbound && <p>{copy.scope}</p>}
      <div className="lan-row">
        <span className="lan-grow">{copy.verify} <code>{p.code.match(/.{4}/g)?.join(" ")}</code></span>
        {p.inbound && <button className="lan-primary" disabled={lan.busy} onClick={() => lan.run({ type: "approve", id: p.id })}>{copy.allow}</button>}
        <button disabled={lan.busy} onClick={() => lan.run({ type: "reject", id: p.id })}>{p.inbound ? copy.reject : copy.cancel}</button>
      </div>
    </section>)}
    {inline && lan.error && <p role="alert">{lanError(copy, lan.error)}</p>}
  </div>;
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
          <LanRequests lang={lang} />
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
            {status.grants.map(g => <div key={g.key} className="lan-grant">
              <div className="lan-row">
                <span className="lan-grow"><bdi>{g.name}</bdi> · {g.project ?? copy.all}<small>{g.key.slice(0, 12)}</small></span>
                {g.project != null && <button onClick={() => run({ type: "shareAll", key: g.key })}>{copy.shareAll}</button>}
                <button onClick={() => run({ type: "revoke", key: g.key })}>{copy.revoke}</button>
              </div>
              <label><input type="checkbox" checked={!!g.chat} onChange={e => run({ type: "chatAccess", key: g.key, revision: g.revision, enabled: e.target.checked })} />{copy.chatScope}</label>
              <label><input type="checkbox" checked={g.messages} onChange={e => run({ type: "messages", key: g.key, enabled: e.target.checked })} />{copy.messages}</label>
            </div>)}
          </section>}
        </>}
      </fieldset>
    </div>
  </section>;
}
