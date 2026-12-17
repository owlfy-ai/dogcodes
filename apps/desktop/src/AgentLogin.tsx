import { t, useI18n, type ResolvedLanguage } from "./i18n";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import type { InstallationSummary, QuotaSnapshotView } from "@dogcodes/protocol";
import { LoadingStatus } from "./LoadingStatus";
import { localizedAgentError } from "./agentI18n";
import "./agentLogin.css";

type AccountInstallation = Partial<Pick<InstallationSummary, "status" | "version" | "diagnostic">>;
export function agentAccountIssue(installation: AccountInstallation | undefined, view?: QuotaSnapshotView, lang: ResolvedLanguage = "zh-CN"): { label: string; detail: string; loginRequired: boolean } | null {
  if (!installation || installation.version === "demo" || view?.quota?.confidence === "demo") return null;
  for (const code of [view?.diagnostic, installation.diagnostic]) {
    switch (code) {
      case "claude_quota_login_expired": return { label: t("quota.claudeLoginExpiredLabel", undefined, lang), detail: t("backendText.claudeLoginExpired", undefined, lang), loginRequired: true };
      case "claude_quota_access_denied": return { label: t("agentUi.accessDenied", undefined, lang), detail: t("backendText.claudeAccessDenied", undefined, lang), loginRequired: false };
      case "claude_quota_login_required": return { label: t("agentUi.subscriptionLoginMissing", undefined, lang), detail: t("agentUi.subscriptionLoginHint", undefined, lang), loginRequired: true };
      case "authentication_failed":
      case "quota_login_required": return { label: t("agentUi.loginMissing", undefined, lang), detail: t("agentUi.loginMissingHint", undefined, lang), loginRequired: true };
      case "subscription_required":
      case "quota_subscription_required": return { label: t("agentUi.subscriptionMissing", undefined, lang), detail: t("agentUi.subscriptionMissingHint", undefined, lang), loginRequired: false };
      case "access_denied":
      case "quota_access_denied": return { label: t("agentUi.accessDenied", undefined, lang), detail: t("agentUi.accessDeniedHint", undefined, lang), loginRequired: false };
      case "quota_not_configured":
      case "driver_not_configured": return { label: t("agentUi.notConfigured", undefined, lang), detail: t("agentUi.notConfiguredHint", undefined, lang), loginRequired: false };
    }
  }
  return installation.status === "not_configured"
    ? { label: t("agentUi.notConfigured", undefined, lang), detail: t("agentUi.notConfiguredHint", undefined, lang), loginRequired: false }
    : null;
}
export function needsAgentLogin(installation: AccountInstallation | undefined, view?: QuotaSnapshotView) {
  return agentAccountIssue(installation, view)?.loginRequired ?? false;
}

/** How often, and for how long after a login was opened, the sign-in is checked again unprompted. */
export const loginRecheckIntervalMs = 20_000;
export const loginRecheckWindowMs = 5 * 60_000;

/**
 * Once a login has been opened elsewhere (a terminal, a browser), check the agent again whenever
 * this window comes back into view, and every so often for a while in case it never left view.
 * The login control unmounts once the agent reads as signed in, which ends the checks.
 */
function useLoginRecheck(recheck: (() => Promise<void> | void) | undefined) {
  const [openedAt, setOpenedAt] = useState<number | null>(null);
  const latest = useRef(recheck);
  latest.current = recheck;
  useEffect(() => {
    if (openedAt == null) return;
    let running = false;
    let last = 0;
    const check = () => {
      // Focus and visibility often arrive together; one check answers both.
      if (running || Date.now() - last < 3_000 || !latest.current) return;
      running = true; last = Date.now();
      void Promise.resolve().then(() => latest.current?.()).catch(() => {}).finally(() => { running = false; });
    };
    const shown = () => { if (document.visibilityState === "visible") check(); };
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", shown);
    const timer = setInterval(() => {
      if (Date.now() - openedAt >= loginRecheckWindowMs) clearInterval(timer);
      else check();
    }, loginRecheckIntervalMs);
    return () => {
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", shown);
      clearInterval(timer);
    };
  }, [openedAt]);
  return () => setOpenedAt(Date.now());
}

export function AgentLogin({ installationId, name, onRecheck, inlineError = false }: {
  inlineError?: boolean;
  installationId: string; name: string;
  /** Reads the agent's sign-in again; called after the login has been opened. */
  onRecheck?: () => Promise<void> | void;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const watch = useLoginRecheck(onRecheck);
  const busy = useRef(false);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const feedback = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (inlineError && error) feedback.current?.scrollIntoView?.({ block: "nearest" });
  }, [error, inlineError]);
  const open = async () => {
    if (busy.current) return;
    if (!isTauri()) { setError("agentUi.loginDesktopOnly"); return; }
    busy.current = true;
    setOpening(true); setError(null);
    try {
      await invoke("open_agent_login", { installationId });
      watch();
    } catch (cause) {
      setError(cause);
    } finally {
      busy.current = false;
      setOpening(false);
    }
  };
  return <span className="agent-login">
    <button type="button" className="agent-login-button" onClick={() => void open()} disabled={opening}
      aria-label={t("agentUi.loginAction", { name }, lang)} aria-busy={opening} data-tooltip={error ? localizedAgentError(error, "agentUi.loginFailed", lang) : undefined}>
      {opening ? <LoadingStatus>{t("agentUi.opening", undefined, lang)}</LoadingStatus> : error ? t("agentUi.retry", undefined, lang) : t("agentUi.login", undefined, lang)}
    </button>
    {!!error && <span ref={feedback} className="agent-login-feedback" role="alert">{localizedAgentError(error, "agentUi.loginFailed", lang)}</span>}
  </span>;
}
