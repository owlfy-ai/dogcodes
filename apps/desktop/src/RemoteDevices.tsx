import { PageButton } from "./PageButton";
import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import QRCode from "qrcode";
import { LoadingStatus } from "./LoadingStatus";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { displayBackendText } from "./backendText";
import { ConfirmDialog } from "./AppDialog";
import { t, useI18n, type ResolvedLanguage } from "./i18n";
import "./remoteDevices.css";
import "./pageKit.css";

type Status = {
  service?: string;
  connected: boolean;
  configured: boolean;
  error?: string;
  invitation?: { uri: string; expiresAt: number };
  devices: { deviceId: string; publicKey: string; revoked: boolean }[];
};
type LocalError = "qrFailed" | "copyFailed";
const SERVICE_ORIGIN = "https://global.dog.codes";

function PairingIcon({ kind }: { kind: "qr" | "shield" | "copy" }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "qr" ? <><rect x="3" y="3" width="6" height="6" rx="1" /><rect x="15" y="3" width="6" height="6" rx="1" /><rect x="3" y="15" width="6" height="6" rx="1" /><path d="M15 15h3v3h3m-6 3h3m3-9v3M3 12h3m6-9v3m0 6v6" /></>
      : kind === "shield" ? <><path d="m12 3 8 3v6c0 4-4 7-8 9-4-2-8-5-8-9V6z" /><path d="m8.5 12 2.5 2.5 4.5-5" /></>
      : <><rect x="8" y="8" width="12" height="13" rx="2" /><path d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3" /></>}
  </svg>;
}

export function RemoteDevices({ lang }: { lang?: ResolvedLanguage }) {
  const { resolvedLanguage } = useI18n();
  const language = lang ?? resolvedLanguage;
  const tr = (key: string, params?: Record<string, string | number>) => t(`remoteDevices.${key}`, params, language);
  const descriptionId = useId();
  const dialogId = useRef("");
  const mounted = useRef(false);
  const requestBusy = useRef(false);
  const requestRevision = useRef(0);
  const [status, setStatus] = useState<Status>();
  const [busy, setBusy] = useState(false);
  const [generating, setGenerating] = useState(false);
  const [error, setError] = useState("");
  const [statusError, setStatusError] = useState("");
  const [localError, setLocalError] = useState<LocalError>();
  const [qr, setQr] = useState("");
  const [copied, setCopied] = useState(false);
  const [time, setTime] = useState(Date.now());
  const [revoking, setRevoking] = useState<string | null>(null);
  const revokeTrigger = useRef<HTMLElement | null>(null);

  async function call(request: Record<string, unknown>) {
    if (requestBusy.current) return;
    requestBusy.current = true;
    requestRevision.current += 1;
    setBusy(true);
    setError("");
    setLocalError(undefined);
    try {
      const result = await invoke<Status>("core_remote_control", { call: { ...request, dialogId: dialogId.current } });
      if (mounted.current) setStatus(result);
    } catch (cause) {
      if (mounted.current) setError(String(cause));
    } finally {
      requestBusy.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  useEffect(() => {
    mounted.current = true;
    let closed = false;
    const id = crypto.randomUUID();
    dialogId.current = id;
    let initialAttempted = false;
    let expiredAttempt: string | undefined;
    let producedInvitation: string | undefined;
    const generate = async (expiredUri?: string) => {
      if (closed || requestBusy.current) return;
      initialAttempted = true;
      expiredAttempt = expiredUri;
      requestBusy.current = true;
      requestRevision.current += 1;
      setGenerating(true);
      setError("");
      setLocalError(undefined);
      try {
        const value = await invoke<Status>("core_remote_control", { call: { type: "invite", service: SERVICE_ORIGIN, dialogId: id } });
        if (!closed) {
          setStatus(value);
          if (value.invitation) producedInvitation = value.invitation.uri;
        }
      } catch (cause) {
        if (!closed) setError(String(cause));
      } finally {
        requestBusy.current = false;
        if (!closed) setGenerating(false);
      }
    };
    const refresh = () => {
      if (closed || requestBusy.current) return;
      const revision = requestRevision.current;
      void invoke<Status>("core_remote_control", { call: { type: "status" } }).then(value => {
        if (closed || revision !== requestRevision.current) return;
        setStatus(value);
        setStatusError("");
        if (value.service && value.service.replace(/\/+$/, "") !== SERVICE_ORIGIN) return;
        const expiredUri = value.invitation && value.invitation.expiresAt * 1000 <= Date.now() ? value.invitation.uri : undefined;
        const refreshKey = expiredUri ?? (!value.invitation && producedInvitation ? `missing:${producedInvitation}` : undefined);
        if (!initialAttempted || (refreshKey && refreshKey !== expiredAttempt)) {
          void generate(refreshKey);
        }
      }).catch(cause => { if (!closed && revision === requestRevision.current) setStatusError(String(cause)); });
    };
    refresh();
    const timer = setInterval(refresh, 1500);
    // The countdown ticks every second, independent of status polling.
    const clock = setInterval(() => setTime(Date.now()), 1000);
    return () => {
      mounted.current = false;
      closed = true;
      clearInterval(timer);
      clearInterval(clock);
      void invoke("core_remote_control", { call: { type: "cancel_invitation", dialogId: id } }).catch(() => {});
    };
    // Keep the invitation while on this page; leaving cancels only this page's invitation.
  }, []);

  useEffect(() => {
    let closed = false;
    setQr("");
    setCopied(false);
    setLocalError(undefined);
    if (status?.invitation) {
      void QRCode.toDataURL(status.invitation.uri, { width: 300, margin: 2, errorCorrectionLevel: "M" })
        .then(value => { if (!closed) setQr(value); })
        .catch(() => { if (!closed) setLocalError("qrFailed"); });
    }
    return () => { closed = true; };
  }, [status?.invitation?.uri]);

  async function copyInvitation() {
    if (!status?.invitation || status.invitation.expiresAt * 1000 <= Date.now()) return;
    try {
      await navigator.clipboard.writeText(status.invitation.uri);
      if (mounted.current) { setCopied(true); setLocalError(undefined); }
    } catch {
      if (mounted.current) setLocalError("copyFailed");
    }
  }

  const serviceUpdateRequired = Boolean(status?.service && status.service.replace(/\/+$/, "") !== SERVICE_ORIGIN);
  const active = !generating && !serviceUpdateRequired && status?.invitation && status.invitation.expiresAt * 1000 > time;
  const expiredInvitation = !serviceUpdateRequired && status?.invitation && !active;
  const devices = status?.devices.filter(device => !device.revoked) ?? [];
  const revokingDevice = devices.find(device => device.deviceId === revoking);
  const backendFailure = error || statusError || status?.error || "";
  const failure = serviceUpdateRequired ? tr("serviceUpdateRequired") : backendFailure ? displayBackendText(backendFailure, language) : "";
  const connection = failure ? "disconnected" : status?.connected ? "connected" : "connecting";
  // A countdown reads at a glance; a clock time ("1:44") could be either.
  const left = status?.invitation ? Math.max(0, Math.ceil(status.invitation.expiresAt - time / 1000)) : 0;
  const expiry = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;

  return <section className="workspace remote-page" aria-label={tr("title")} aria-describedby={descriptionId}>
    <div className="remote-page-content">
      <div className="remote-pairing-layout">
        <div className="remote-setup">
          <h2>{tr("setupTitle")}</h2>
          <p className="remote-description" id={descriptionId}>{tr("description")}</p>
          <ol className="remote-steps"><li>{tr("stepOpen")}</li><li>{tr("stepScan")}</li></ol>
          {/* Status and the trust note sit at the bottom, level with the QR panel. */}
          <div className="remote-setup-footer">
            {status?.configured && <p className={`remote-connection ${connection}`} role="status"><span aria-hidden="true" />{tr(connection)}</p>}
            {!status && !failure && <LoadingStatus>{tr("loading")}</LoadingStatus>}
            <p className="remote-trust-note"><PairingIcon kind="shield" />{tr("trustNote")}</p>
          </div>
        </div>
        <div className={`remote-qr-panel${active && qr ? " ready" : ""}`}>
          {active && qr ? <>
            <div className="remote-qr-image"><img src={qr} alt={tr("qrAlt")} /></div>
            <strong>{tr("scanTitle")}</strong>
            <small>{tr("expires", { time: expiry })}</small>
          </> : <>
            <div className="remote-qr-placeholder"><PairingIcon kind="qr" /></div>
            {generating ? <LoadingStatus>{tr("processing")}</LoadingStatus> : <>
              <strong>{tr(expiredInvitation ? "expiredTitle" : "qrPlaceholder")}</strong>
              <p>{tr(expiredInvitation ? "expired" : "qrHint")}</p>
            </>}
          </>}
          {active && <PageButton className="remote-copy" onClick={() => void copyInvitation()}><PairingIcon kind="copy" /><span role="status">{tr(copied ? "copied" : "copy")}</span></PageButton>}
        </div>
      </div>
      {(failure || localError) && <div className="remote-error" role="alert"><strong>{tr(localError ?? "requestFailed")}</strong>{failure && <p>{failure}</p>}</div>}
      <section className="page-section remote-devices" aria-label={tr("pairedDevices")}>
        <header className="page-section-header"><h2>{tr("pairedDevices")}</h2>{status && <span className="page-count remote-device-count">{devices.length}</span>}</header>
        {devices.length ? <ul className="page-list">{devices.map(device => <li className="page-row remote-device" key={device.deviceId}>
          <span className="page-row-icon"><SidebarNavIcon kind="phone" /></span>
          <div className="page-row-main remote-device-identity"><span className="page-row-title">{tr("phone")}</span><span className="page-row-meta"><code>{device.publicKey.slice(0, 12)}</code></span></div>
          <div className="page-row-actions">
            <PageButton className="remote-revoke" tone="danger" disabled={busy || generating} aria-label={tr("revokeDevice", { id: device.publicKey.slice(0, 12) })}
              onClick={event => { revokeTrigger.current = event.currentTarget; setRevoking(device.deviceId); }}>{tr("revoke")}</PageButton>
          </div>
        </li>)}</ul> : <div className="page-empty remote-empty">
          {status ? <><span className="page-empty-icon"><SidebarNavIcon kind="phone" /></span><p>{tr("emptyDevices")}</p></> : <LoadingStatus>{tr("loading")}</LoadingStatus>}
        </div>}
      </section>
      {revokingDevice && <ConfirmDialog tone="danger" icon="trash" title={tr("revokeDevice", { id: revokingDevice.publicKey.slice(0, 12) })}
        confirmLabel={tr("revoke")} busy={busy} returnFocus={revokeTrigger}
        onCancel={() => setRevoking(null)} onConfirm={() => { setRevoking(null); void call({ type: "revoke", deviceId: revokingDevice.deviceId }); }} />}
    </div>
  </section>;
}
