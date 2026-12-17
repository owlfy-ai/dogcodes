import { useEffect, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import type { ComputerUseStatus, CoreClient } from "@dogcodes/protocol";
import { useI18n } from "./i18n";
import { LoadingStatus } from "./LoadingStatus";

export function ComputerUseControl({ client }: { client: CoreClient }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<ComputerUseStatus | null>(null);
  const [pending, setPending] = useState<boolean | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let disposed = false;
    setStatus(null);
    setError("");
    void client.computerUse?.({ type: "status" }).then(
      value => { if (!disposed) setStatus(value); },
      reason => { if (!disposed) setError(String(reason)); },
    );
    return () => { disposed = true; };
  }, [client]);

  if (!client.computerUse) return null;
  const label = t("computerUse.menuLabel");
  const hint = status?.available
    ? t(status.enabled ? "computerUse.enabledHint" : "computerUse.enableHint")
    : t(status?.unavailableReason === "macos_version" ? "computerUse.macosVersion" : "computerUse.unavailable");

  async function toggle() {
    if (!status || pending !== null || !client.computerUse) return;
    const enabled = !status.enabled;
    setPending(enabled);
    setError("");
    try {
      if (enabled && isTauri()) {
        const permissions = await invoke<{ required: boolean; accessibility: boolean; screenRecording: boolean }>(
          "computer_use_permissions", { prompt: true },
        );
        if (permissions.required && (!permissions.accessibility || !permissions.screenRecording)) {
          throw new Error(t("computerUse.permissions"));
        }
      }
      setStatus(await client.computerUse({ type: "set", enabled }));
    } catch (reason) {
      setError(String(reason));
    } finally {
      setPending(null);
    }
  }

  return <>
    <button type="button" role="switch" className="preferences-switch" aria-label={label}
      aria-checked={pending ?? status?.enabled ?? false} aria-busy={pending !== null || undefined}
      data-tooltip={error || (status ? hint : undefined)}
      disabled={!status || (!status.available && !status.enabled)} onClick={toggle}>
      <svg className="preferences-icon" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <rect x="2.5" y="3" width="15" height="10" rx="1.5"/><path d="M10 13v4M6.5 17h7"/>
      </svg>
      <span>{label}</span>
      {!status && !error
        ? <LoadingStatus><span className="sr-only">{label}</span></LoadingStatus>
        : <span className="preferences-switch-track" aria-hidden="true"><span /></span>}
    </button>
    {error && <p className="preferences-switch-error" role="alert">{error}</p>}
  </>;
}
