import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import "./browserComponent.css";

type Action = "inspect" | "choose" | "reset" | "install" | "remove";
type Status = {
  available: boolean;
  path?: string;
  version?: string;
  failed?: boolean;
  source?: "managed" | "system" | "custom";
  installed?: string;
  custom?: string;
  release?: string;
  intact?: boolean;
  bytes?: number;
};

export const engineChanged = "browser-component-changed";
export function browserDependencies(taskId: string) {
  return invoke<Status>("core_browser_use", { taskId, call: { type: "dependencies" } });
}

const mib = (bytes: number) => (bytes / 1048576).toFixed(1);

export function BrowserComponentDialog({ remoteTask, onClose }: { remoteTask?: string; onClose: () => void }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<Status>();
  const [pending, setPending] = useState<Action>();
  const [received, setReceived] = useState(0);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState("");
  const operation = useRef(0);
  async function run(action: Action) {
    const id = ++operation.current;
    setPending(action);
    setReceived(0);
    setError("");
    try {
      let next: Status;
      if (remoteTask) {
        next = await browserDependencies(remoteTask);
      } else {
        const progress = new Channel<number>();
        progress.onmessage = size => { if (id === operation.current) setReceived(size); };
        next = await invoke<Status>("core_browser_component", { action, progress });
      }
      if (id === operation.current) {
        setStatus(next);
        if (action !== "inspect" || remoteTask) window.dispatchEvent(new Event(engineChanged));
      }
    } catch (reason) {
      if (id === operation.current) setError(String(reason) === "browser_busy" ? t("browserUse.busyEngine")
        : String(reason) === "browser_integrity" ? t("browserUse.integrity") : t("browserUse.failed"));
    } finally {
      if (id === operation.current) setPending(undefined);
    }
  }
  useEffect(() => {
    void run("inspect");
    return () => { ++operation.current; };
  }, [remoteTask]);
  const busy = !!pending;
  const close = () => { if (!busy || pending === "inspect") onClose(); };
  const total = status?.bytes;
  const download = pending === "install" && total && received < total;
  const source = remoteTask ? "SSH" : status?.source === "system" ? t("browserUse.systemEngine")
    : status?.source === "managed" ? t("browserUse.fallback") : t("browserUse.engine");
  return <>
    <AppDialog title={t("browserUse.engine")} onCancel={close} actions={<>
      <DialogButton icon="refresh" disabled={busy} onClick={() => void run("inspect")}>{t("browserUse.reload")}</DialogButton>
      <DialogButton disabled={busy && pending !== "inspect"} onClick={close}>{t("common.close")}</DialogButton>
    </>}>
      {status && <div className="browser-engine">
        <strong>{status.available ? [source, status.version].filter(Boolean).join(" · ") : t("browserUse.missingEngine")}</strong>
        {status.path && <span className="app-dialog-path">{status.path}</span>}
        {status.failed && <span role="alert">{t("browserUse.failed")}</span>}
        {remoteTask ? !status.available && <span>{t("browserUse.remoteMissing")}</span> : <>
          <span>{t("browserUse.agentFallback")}</span>
          {status.custom && status.custom !== status.path && <span role="alert" className="app-dialog-path">{status.custom}</span>}
          <div>
            <DialogButton disabled={busy} onClick={() => void run("choose")}>{t("browserUse.chooseEngine")}</DialogButton>
            {status.custom && <DialogButton disabled={busy} onClick={() => void run("reset")}>{t("browserUse.resetEngine")}</DialogButton>}
          </div>
          {(total || status.installed) && <>
            <strong className="engine-secondary">{t("browserUse.fallback")} · Chrome Headless Shell {status.installed}</strong>
            <div>
              {!!total && (!status.intact || status.installed !== status.release || status.failed) &&
                <DialogButton tone="primary" icon="download" disabled={busy} onClick={() => void run("install")}>
                  {t("browserUse.update")} · {status.release} ({mib(total)} MiB)
                </DialogButton>}
              {status.installed && <DialogButton icon="trash" disabled={busy} onClick={() => setConfirm(true)}>{t("browserUse.removeEngine")}</DialogButton>}
            </div>
          </>}
        </>}
      </div>}
      {!!download && total ? <div role="status" className="browser-engine">
        <progress max={total} value={received} aria-label={t("browserUse.update")}/>
        {mib(received)} / {mib(total)} MiB
      </div> : busy && <LoadingStatus>{t("browserUse.verifying")}</LoadingStatus>}
      {error && <p role="alert">{error}</p>}
    </AppDialog>
    {confirm && <ConfirmDialog title={t("browserUse.removeEngine")} tone="danger" icon="trash"
      confirmLabel={t("browserUse.removeEngine")} onCancel={() => setConfirm(false)}
      onConfirm={() => { setConfirm(false); void run("remove"); }}>{t("browserUse.removeHint")}</ConfirmDialog>}
  </>;
}
