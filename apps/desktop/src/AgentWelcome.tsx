import { SelectField } from "./ChoiceControls";
import { t, useI18n, type ResolvedLanguage, type UiLanguage } from "./i18n";
import { shownFigure, shownPercent, useQuotaDisplay } from "./quotaDisplay";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { localizedAgentError } from "./agentI18n";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { BootstrapSnapshot, CoreClient, ExecutorRef, InstallationSummary, QuotaSnapshotView, QuotaWindow } from "@dogcodes/protocol";
import { quotaScopeLabel, quotaColor, quotaIsStale, quotaNativeResetLabel, quotaWindowHasReset, quotaWindowLabel, formatResetTime, remainingPercent, formatProviderBalance, providerBalanceLabel, balanceKey } from "./quotaPresentation";
import { quotaRequestTimeoutMs } from "./quotaRefresh";
import { quotaShowsLastReading, withLastReading } from "./quotaFallback";
import { AgentLogin, agentAccountIssue, needsAgentLogin } from "./AgentLogin";
import { enabledAgents, orderAgents, useAgentPreferences } from "./agentPreferences";
import { LoadingStatus } from "./LoadingStatus";
import { ThemeOptionIcon, type UiTheme } from "./ThemeOptionIcon";
import { WelcomeFlock } from "./WelcomeFlock";
import { AgentAccessSupportBadge, AgentRuntimeBadge } from "./AgentRuntimeBadge";
import { agentRequiresCli } from "./agentRuntimeSource";
import "./agentWelcome.css";

export const supportedAgents = [
  { id: "codex", installUrl: "https://developers.openai.com/codex/cli/", name: "Codex" },
  { id: "claude-code", installUrl: "https://code.claude.com/docs/en/setup", name: "Claude Code" },
  { id: "grok", installUrl: "https://docs.x.ai/build/overview", name: "Grok Build" },
  { id: "antigravity", installUrl: "https://antigravity.google/docs/cli", name: "Antigravity" },
  { id: "zcode", installUrl: "https://zcode.z.ai/en/docs/install", name: "ZCode" },
  { id: "kimi", installUrl: "https://moonshotai.github.io/kimi-code/", name: "Kimi Code" },
  { id: "codebuddy", installUrl: "https://www.codebuddy.cn/docs/cli/installation", name: "CodeBuddy" },
  // Runs on CodeBuddy's CLI, signed in to a WorkBuddy account.
  { id: "workbuddy", installUrl: "https://www.codebuddy.cn/docs/cli/installation", name: "WorkBuddy" },
  { id: "pi", installUrl: "https://pi.dev/docs/latest/quickstart", name: "Pi" },
  { id: "muse", installUrl: "https://dev.meta.ai/docs/muse-code", name: "Muse Code" },
  { id: "opencode", installUrl: "https://opencode.ai/docs/", name: "OpenCode" },
  { id: "deepseek-harness", installUrl: "https://github.com/deepseek-ai/deepseek-harness#run", name: "DeepSeek Harness" },
  { id: "kiro", installUrl: "https://kiro.dev/downloads/", name: "Kiro" },
  { id: "qoder-cn", installUrl: "https://qoder.com.cn/", name: "Qoder CN" },
  { id: "qoder", installUrl: "https://docs.qoder.com/cli/installation", name: "Qoder" },
  { id: "minimax-code", installUrl: "https://code.minimax.cn/docs/cli/quick-start", name: "MiniMax Code" },
] as const;
const withoutQuota = new Set(["codebuddy", "workbuddy"]);
const independentAccounts = new Set(["pi", "opencode", "deepseek-harness", "minimax-code"]);
const canReadQuota = (installation: InstallationSummary) => !withoutQuota.has(installation.providerId)
  && installation.status !== "unsupported_version";

type Reading = { installation: InstallationSummary; view?: QuotaSnapshotView; pending?: boolean; failed?: boolean; observedAt?: number };
export function welcomeStatus(reading?: Reading, lang: ResolvedLanguage = "zh-CN"): { label: string; tone: string; detail: string } {
  if (!reading) return { label: t("agentUi.notInstalled", undefined, lang), tone: "muted", detail: t("agentUi.installHint", undefined, lang) };
  const { installation: i, view, pending, failed } = reading;
  if (view?.quota?.confidence === "demo" || i.version === "demo") return { label: t("agentUi.demo", undefined, lang), tone: "muted", detail: t("agentUi.demoHint", undefined, lang) };
  const accountIssue = agentAccountIssue(i, view, lang);
  if (accountIssue) return { label: accountIssue.label, tone: "warning", detail: accountIssue.detail };
  if (i.status === "unsupported_version") return { label: t("agentUi.incompatible", undefined, lang), tone: "warning", detail: t("agentUi.incompatibleHint", undefined, lang) };
  if (i.status === "broken") return { label: t("agentUi.connectionFailed", undefined, lang), tone: "warning", detail: t("agentUi.connectionFailedHint", undefined, lang) };
  if (pending) return { label: t("agentUi.verifying", undefined, lang), tone: "muted", detail: t("agentUi.queryingHint", undefined, lang) };
  if (view?.diagnostic === "quota_exhausted")
    return { label: t("agentUi.exhausted", undefined, lang), tone: "warning", detail: t("agentUi.exhaustedHint", undefined, lang) };
  if (view?.diagnostic === "claude_quota_token_expired")
    return { label: t("agentUi.tokenExpired", undefined, lang), tone: "warning", detail: t("agentUi.tokenExpiredHint", undefined, lang) };
  if (quotaShowsLastReading(view?.diagnostic))
    return { label: t("agentUi.rateLimited", undefined, lang), tone: "warning", detail: view?.quota?.windows.length
      ? t("agentUi.lastReadingHint", { time: new Date(view.quota.collectedAtUnixMs).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) }, lang)
      : t("agentUi.rateLimitedHint", undefined, lang) };
  if (view?.diagnostic === "quota_network_error")
    return { label: t("agentUi.networkError", undefined, lang), tone: "warning", detail: t("agentUi.networkErrorHint", undefined, lang) };
  if (view?.diagnostic === "quota_timeout")
    return { label: t("agentUi.timeout", undefined, lang), tone: "warning", detail: t("agentUi.timeoutHint", undefined, lang) };
  if (view?.diagnostic === "claude_quota_custom_provider")
    return { label: t("agentUi.customProvider", undefined, lang), tone: "third-party", detail: t("agentUi.customProviderHint", undefined, lang) };
  if (view?.diagnostic === "opencode_go_not_configured")
    return { label: i.status === "ready" ? t("agentUi.connected", undefined, lang) : t("agentUi.goMissing", undefined, lang), tone: i.status === "ready" ? "ready" : "warning", detail: t("agentUi.goMissingHint", undefined, lang) };
  // Authentication is an observation made when this run receives its response.
  // Expiring a quota reading later is not a new authentication failure.
  if (i.status === "ready" && view?.quota?.windows.length
    && !quotaIsStale(view.quota.staleAfterUnixMs, reading.observedAt ?? Date.now())
    && view.quota.confidence === "provider_reported")
    return { label: t("agentUi.loggedIn", undefined, lang), tone: "ready", detail: quotaIsStale(view.quota.staleAfterUnixMs)
      ? t("agentUi.quotaVerifiedExpired", undefined, lang)
      : t("agentUi.quotaVerified", undefined, lang) };
  if (i.status === "ready" && view?.quota?.balances?.length
    && !quotaIsStale(view.quota.staleAfterUnixMs, reading.observedAt ?? Date.now())
    && view.quota.confidence === "provider_reported")
    return { label: t("agentUi.balanceVerified", undefined, lang), tone: "ready", detail: quotaIsStale(view.quota.staleAfterUnixMs)
      ? t("agentUi.balanceVerifiedExpired", undefined, lang)
      : t("agentUi.balanceVerifiedHint", undefined, lang) };
  if (withoutQuota.has(i.providerId) && i.status === "ready")
    return { label: t("agentUi.connected", undefined, lang), tone: "ready", detail: t("agentUi.unsupportedQuotaHint", undefined, lang) };
  if (independentAccounts.has(i.providerId) && i.status === "ready" && !failed)
    return { label: t("agentUi.connected", undefined, lang), tone: "ready", detail: t("agentUi.noBalanceHint", undefined, lang) };
  return { label: failed ? t("agentUi.detectionFailed", undefined, lang) : t("agentUi.authPending", undefined, lang), tone: "warning", detail: t("agentUi.noReadingHint", undefined, lang) };
}

function WindowRing({ window, quota, scope = "" }: { window?: QuotaWindow; quota?: QuotaSnapshotView["quota"]; scope?: string }) {
  const { resolvedLanguage: lang } = useI18n();
  const expired = window && quotaWindowHasReset(window);
  const mode = useQuotaDisplay();
  const used = mode === "used";
  const remaining = expired ? null : remainingPercent(window?.usedPercent);
  const label = window ? quotaWindowLabel(window.windowMinutes, window.id, lang) : t(used ? "agentUi.usedQuota" : "agentUi.remainingQuota", undefined, lang);
  const reset = window?.resetsAtUnix
    ? expired ? t("agentUi.resetPending", undefined, lang) : t("agentUi.resetAt", { time: formatResetTime(window.resetsAtUnix, Date.now(), lang) }, lang)
    : window && quota ? quotaNativeResetLabel(quota, window, lang) || t("agentUi.resetMissing", undefined, lang) : "";
  return <div className="welcome-window">
    <div className="welcome-ring" role="img" aria-label={`${quotaScopeLabel(window?.scope)} ${label}${lang.startsWith("zh") ? "：" : ": "}${remaining == null ? t("agentUi.unknown", undefined, lang) : t(used ? "agentUi.usedPercent" : "agentUi.remainingPercent", { percent: new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(shownPercent(remaining!, mode)) }, lang)}`}>
      <svg viewBox="0 0 100 100" aria-hidden="true"><circle className="welcome-ring-track" cx="50" cy="50" r="42" />
        {remaining != null && <circle cx="50" cy="50" r="42" pathLength="100" stroke={quotaColor(remaining)} strokeDasharray={`${shownPercent(remaining, mode)} 100`} className="welcome-ring-value" />}</svg>
      <span><b>{remaining == null ? "—" : shownFigure(remaining, mode)}{remaining != null && <small>%</small>}</b><em>{remaining === 0 ? t("agentUi.usedUp", undefined, lang) : t(used ? "agentUi.used" : "agentUi.remaining", undefined, lang)}</em></span>
    </div>
    <div className="welcome-window-copy">
      <span className="welcome-window-title"><strong>{window ? t(used ? "agentUi.windowUsed" : "agentUi.windowRemaining", { window: lang === "zh-CN" || lang === "zh-TW" ? label.replace(/\s+/g, "") : label }, lang) : label}</strong>{scope && <em>{scope}</em>}</span>
      {reset && <small>{reset}</small>}
    </div>
  </div>;
}

// Bound the UI wait as well as the native probe: hot reload can orphan an IPC reply.
function awaitDetection<T>(request: Promise<T>, signal: AbortSignal, timeoutMs: number): Promise<T> {
  return new Promise((resolve, reject) => {
    const finish = (action: () => void) => {
      clearTimeout(timer);
      signal.removeEventListener("abort", abort);
      action();
    };
    const abort = () => finish(() => reject(new Error("detection cancelled")));
    const timer = setTimeout(() => finish(() => reject(new Error("detection timed out"))), timeoutMs);
    signal.addEventListener("abort", abort, { once: true });
    if (signal.aborted) abort();
    request.then(value => finish(() => resolve(value)), error => finish(() => reject(error)));
  });
}

/** Agents whose CLI this computer installs from here, by running the vendor's own command
 * in a terminal. WorkBuddy's app can't be driven, so having only the app still needs CodeBuddy's CLI. */
const terminalInstalls = new Set(["workbuddy"]);

export function InstallationLink({ url, name, providerId, className = "welcome-install-link", errorClassName = "welcome-error", cli = false, onOpen }: { onOpen?: () => void; url: string; name: string; providerId?: string; className?: string; errorClassName?: string; cli?: boolean }) {
  const { resolvedLanguage: lang } = useI18n();
  const [error, setError] = useState(false);
  const [started, setStarted] = useState(false);
  const failure = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (error) failure.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  if (providerId && terminalInstalls.has(providerId) && isTauri()) return <>
    <button type="button" className={className} aria-label={t("agentUi.installHere", { name }, lang)} onClick={() => {
      setError(false);
      // Without a terminal to run it in, the vendor's instructions are the next best thing.
      void invoke("open_agent_install", { providerId }).then(() => { setStarted(true); onOpen?.(); },
        () => invoke("open_website", { url }).then(onOpen).catch(() => setError(true)));
    }}>{t("agentUi.installCli", undefined, lang)}</button>
    {started && <span className="agent-install-started" role="status">{t("agentUi.installStarted", undefined, lang)}</span>}
    {error && <span ref={failure} className={errorClassName} role="alert">{t("agentUi.browserFailed", undefined, lang)}</span>}</>;
  return <><a className={className} href={url} target="_blank" rel="noopener noreferrer"
    aria-label={t("agentUi.installWebsite", { name }, lang)}
    onClick={event => {
      if (!isTauri()) { onOpen?.(); return; }
      event.preventDefault(); setError(false);
      void invoke("open_website", { url }).then(onOpen).catch(() => setError(true));
    }}>{t(cli ? "agentUi.installCli" : "agentUi.install", undefined, lang)} <span aria-hidden="true">↗</span></a>
    {error && <span ref={failure} className={errorClassName} role="alert">{t("agentUi.browserFailed", undefined, lang)}</span>}</>;
}

type DetectionHandler = (provider: string, snapshot: BootstrapSnapshot) => void;

function useWelcomeDetection(client: CoreClient, onDetected?: DetectionHandler) {
  const [readings, setReadings] = useState<Reading[]>([]);
  const [pendingAgents, setPendingAgents] = useState<string[]>(supportedAgents.map(a => a.id));
  const [failedAgents, setFailedAgents] = useState<string[]>([]);
  const [failureDetails, setFailureDetails] = useState<Record<string, unknown>>({});
  const [refreshing, setRefreshing] = useState(true);
  const [rechecking, setRechecking] = useState<string[]>([]);
  const checks = useRef(new Map<string, AbortController>());
  const mounted = useRef(false);
  const busy = useRef(false);
  const generation = useRef(0);
  const activeRun = useRef<AbortController | null>(null);
  const detectedRef = useRef(onDetected); detectedRef.current = onDetected;
  const run = async (fresh = true) => {
    if (busy.current) return;
    busy.current = true;
    const runId = ++generation.current;
    const controller = new AbortController();
    activeRun.current = controller;
    const current = () => mounted.current && generation.current === runId;
    setPendingAgents(supportedAgents.map(a => a.id)); setFailedAgents([]);
    setReadings([]); setFailureDetails({}); setRefreshing(true);
    cancelChecks();
    setRechecking([]);
    const pendingReads = new Map<string, Promise<void>>();
    const scanned = new Set<string>();
    const readQuota = (installation: InstallationSummary): Promise<void> => {
      const id = installation.installationId;
      const pending = pendingReads.get(id);
      if (pending) return pending;
      const request = (async () => {
        let view: QuotaSnapshotView | undefined;
        let failed = false;
        try {
          const found = (await awaitDetection(client.quotaSnapshots(null, id), controller.signal, quotaRequestTimeoutMs(installation.providerId)))
            .find(v => v.installationId === id && v.providerId === installation.providerId);
          view = found && withLastReading(found);
          failed = !found;
        } catch { failed = true; }
        const observedAt = Date.now();
        if (current()) setReadings(previous => previous.map(r => r.installation.installationId === id ? { ...r, view, failed, observedAt, pending: false } : r));
      })();
      pendingReads.set(id, request);
      void request.finally(() => pendingReads.delete(id));
      return request;
    };
    // Account APIs do not depend on a successful model/session handshake. Read
    // known installations while discovery runs, including when a scan is blocked.
    const accounts = (async () => {
      if (!client.bootstrap) return;
      try {
        const snapshot = await awaitDetection(client.bootstrap(), controller.signal, 35_000);
        if (!current()) return;
        const installations = snapshot.installations.filter(i => !i.targetId && independentAccounts.has(i.providerId)
          && canReadQuota(i) && !scanned.has(i.providerId));
        setReadings(previous => [...previous, ...installations.filter(i => !previous.some(r => r.installation.installationId === i.installationId))
          .map(installation => ({ installation, pending: true }))]);
        await Promise.all(installations.map(readQuota));
      } catch { /* Discovery still supplies installations when bootstrap fails. */ }
    })();
    try {
      await Promise.all([accounts, ...supportedAgents.map(async agent => {
        try {
          const snapshot = await awaitDetection(client.scanAgent(agent.id, fresh), controller.signal, 100_000);
          if (!current()) return;
          const installations = snapshot.installations.filter(i => !i.targetId && i.providerId === agent.id);
          scanned.add(agent.id);
          detectedRef.current?.(agent.id, snapshot);
          setReadings(previous => [...previous.filter(r => r.installation.providerId !== agent.id),
            ...installations.map(installation => ({ ...previous.find(r => r.installation.installationId === installation.installationId), installation, pending: canReadQuota(installation) }))]);
          setPendingAgents(previous => previous.filter(id => id !== agent.id));
          await Promise.all(installations.filter(canReadQuota).map(readQuota));
          if (current()) setReadings(previous => previous.map(r => r.installation.providerId === agent.id ? { ...r, pending: false } : r));
        } catch (cause) {
          if (current()) {
            setFailureDetails(previous => ({ ...previous, [agent.id]: cause }));
            setFailedAgents(previous => [...previous, agent.id]);
            setPendingAgents(previous => previous.filter(id => id !== agent.id));
          }
        }
      })]);
    } finally {
      if (current()) { busy.current = false; activeRun.current = null; setRefreshing(false); }
    }
  };
  function cancelChecks() {
    for (const check of checks.current.values()) check.abort();
    checks.current.clear();
  }
  // A slow probe for another provider must not block login, installation or retry.
  const recheck = async (providerId: string) => {
    if (!mounted.current || pendingAgents.includes(providerId) || checks.current.has(providerId)) return;
    const controller = new AbortController();
    checks.current.set(providerId, controller);
    setRechecking(ids => [...ids, providerId]);
    const { signal } = controller;
    const current = () => mounted.current && !signal.aborted;
    try {
      const snapshot = await awaitDetection(client.scanAgent(providerId), signal, 100_000);
      if (!current()) return;
      detectedRef.current?.(providerId, snapshot);
      const installations = snapshot.installations.filter(i => !i.targetId && i.providerId === providerId);
      const views = new Map(await Promise.all(installations.filter(canReadQuota).map(async installation => {
        const id = installation.installationId;
        try {
          const found = (await awaitDetection(client.quotaSnapshots(null, id, true), signal, quotaRequestTimeoutMs(providerId)))
            .find(v => v.installationId === id && v.providerId === providerId);
          return [id, found && withLastReading(found)] as const;
        } catch { return [id, undefined] as const; }
      })));
      if (!current()) return;
      const observedAt = Date.now();
      setFailedAgents(ids => ids.filter(id => id !== providerId));
      setReadings(previous => [...previous.filter(r => r.installation.providerId !== providerId),
        ...installations.map(installation => {
          const id = installation.installationId;
          const view = views.get(id);
          return { installation, view, failed: canReadQuota(installation) && !view, observedAt, pending: false };
        })]);
      return installations.length ? "installed" : "absent";
    } catch (cause) {
      if (!current()) return;
      setFailureDetails(previous => ({ ...previous, [providerId]: cause }));
      setFailedAgents(ids => [...new Set([...ids, providerId])]);
      return "failed";
    } finally {
      if (current()) {
        checks.current.delete(providerId);
        setRechecking(ids => ids.filter(id => id !== providerId));
      }
    }
  };
  useEffect(() => {
    mounted.current = true;
    // Join the service's already-running startup probes. Only an explicit rescan
    // needs another probe after those finish.
    void run(false);
    return () => {
      mounted.current = false;
      generation.current++;
      activeRun.current?.abort();
      cancelChecks();
      activeRun.current = null;
      busy.current = false;
    };
  }, [client]);
  return { readings, pendingAgents, failedAgents, failureDetails, refreshing, rechecking, recheck, run };
}

export function AgentWelcome({ client, onContinue, renderIcon, onDetected, onLanguage, theme, onTheme, resume }: {
  resume?: boolean;
  onLanguage?: (language: UiLanguage) => void;
  theme?: UiTheme;
  onTheme?: (theme: UiTheme) => void;
  client: CoreClient; onContinue: (executor?: ExecutorRef) => void; renderIcon: (id: string) => ReactNode;
  onDetected?: DetectionHandler;
}) {
  const { resolvedLanguage: lang, language, supportedLanguages, t: tr } = useI18n();
  const preferences = useAgentPreferences();
  const [chosen, setChosen] = useState<string>();
  const [expanded, setExpanded] = useState<string>();
  const [browsing, setBrowsing] = useState(false);
  const [query, setQuery] = useState("");
  const [openedInstall, setOpenedInstall] = useState<string>();
  const { readings, pendingAgents, failedAgents, failureDetails, refreshing, rechecking, recheck, run } =
    useWelcomeDetection(client, onDetected);
  // Keep reset/expiry labels honest while the welcome page remains open.
  const [, tick] = useState(0);
  useEffect(() => { const timer = setInterval(() => tick(n => n + 1), 30_000); return () => clearInterval(timer); }, []);
  // The installer opens outside the app. On return, check just that provider once.
  useEffect(() => {
    if (!openedInstall) return;
    const check = () => {
      setOpenedInstall(undefined);
      void recheck(openedInstall).then(result => {
        if (result === "installed" || result === "failed") setBrowsing(false);
      });
    };
    window.addEventListener("focus", check, { once: true });
    return () => window.removeEventListener("focus", check);
  }, [openedInstall, recheck]);

  const installedAgents = new Set(readings.map(reading => reading.installation.providerId));
  const installationRank = (id: string) => installedAgents.has(id) ? 0 : failedAgents.includes(id) ? 1 : 2;
  const orderedAgents = orderAgents(supportedAgents, agent => agent.id, preferences)
    .sort((left, right) => installationRank(left.id) - installationRank(right.id));
  const cards = orderedAgents.map(agent => {
    const reading = readings.find(r => r.installation.providerId === agent.id);
    const scanning = pendingAgents.includes(agent.id) && !reading;
    const failed = failedAgents.includes(agent.id);
    const uninstalled = !reading && !scanning && !failed;
    const state = reading && preferences.disabled.includes(agent.id) && !failed
      ? { label: tr("agentUi.disabled"), tone: "muted", detail: tr("composer.enableInManagement") }
      : scanning ? { label: tr("agentUi.waitingDetection"), tone: "muted", detail: tr("agentUi.scanningHint") }
      : failed ? { label: tr("agentUi.detectionFailed"), tone: "warning", detail: tr("agentUi.incompleteHint") } : welcomeStatus(reading, lang);
    return { agent, reading, scanning, failed, uninstalled, state };
  });
  const connected = cards.filter(card => !card.uninstalled && !card.scanning);
  const scanning = cards.filter(card => card.scanning);
  const available = cards.filter(card => card.uninstalled);
  // A cached balance can arrive before discovery verifies the local executable.
  const eligible = enabledAgents(connected.filter(({ reading, state, agent }) =>
    !pendingAgents.includes(agent.id) && reading?.installation.status === "ready"
      && (state.tone === "ready" || state.tone === "third-party")),
    card => card.agent.id, preferences);
  const selected = eligible.find(card => card.agent.id === chosen) ?? eligible[0];
  // A late result may insert a row above the current one, but must not change the action.
  const selectedId = selected?.agent.id;
  useEffect(() => {
    if (selectedId && !chosen) setChosen(selectedId);
  }, [selectedId, chosen]);
  const empty = !connected.length && !scanning.length;
  const catalog = empty || (browsing && available.length > 0);
  const needle = query.trim().toLowerCase();
  const matches = available.filter(({ agent }) => agent.name.toLowerCase().includes(needle));
  const search = useRef<HTMLInputElement>(null);
  const add = useRef<HTMLButtonElement>(null);
  const wasBrowsing = useRef(false);
  useEffect(() => {
    if (catalog && browsing) search.current?.focus();
    else if (wasBrowsing.current) add.current?.focus();
    wasBrowsing.current = catalog && browsing;
    setQuery("");
  }, [catalog, browsing]);

  function finish() {
    const installation = selected?.reading?.installation;
    onContinue(installation ? { providerId: installation.providerId, installationId: installation.installationId } : undefined);
  }

  const renderCard = ({ agent, reading, scanning, failed, uninstalled, state }: typeof cards[number]) => {
    const id = agent.id;
    const checking = rechecking.includes(id);
    if (uninstalled) return <article className="welcome-agent-card uninstalled" key={id} aria-label={agent.name}>
      <header>
        {renderIcon(id)}
        <div>
          <h2><span className="agent-runtime-name">{agent.name}</span></h2>
          <AgentAccessSupportBadge providerId={id} />
          <small className="welcome-sr-only">{tr(agentRequiresCli(id) ? "agentUi.cliNotDetected" : "agentUi.notInstalled")}</small>
        </div>
        <div className="welcome-install">
          {checking ? <LoadingStatus>{tr("agentUi.rescanning")}</LoadingStatus>
            : <InstallationLink url={agent.installUrl} name={agent.name} providerId={id} cli={agentRequiresCli(id)} onOpen={() => setOpenedInstall(id)} />}
        </div>
      </header>
    </article>;
    const busy = scanning || checking || Boolean(reading?.pending);
    const selectable = eligible.some(card => card.agent.id === id);
    const active = selected?.agent.id === id;
    const open = expanded === id;
    const detailLabel = tr(open ? "agentUi.hideDetails" : "agentUi.showDetails", { name: agent.name });
    const diagnostic = failed ? localizedAgentError(failureDetails[id], "agentUi.scanUnavailable", lang) : state.detail;
    const login = !failed && !preferences.disabled.includes(id) && !pendingAgents.includes(id)
      && reading && !reading.pending && needsAgentLogin(reading.installation, reading.view);
    const quota = reading?.view?.quota;
    const displayWindows = (quota?.windows ?? []).filter(w => agent.id !== "antigravity"
      || ((w.scope === "Gemini Models" || w.id.startsWith("Gemini Models:"))
        && (w.windowMinutes === 300 || w.windowMinutes === 10_080)));
    const groups = [...new Set(displayWindows.map(w => w.scope ?? ""))];
    // A reading that could not be refreshed is shown greyed with its time, never as current.
    const outdated = !scanning && displayWindows.length > 0 && quotaShowsLastReading(reading?.view?.diagnostic);
    const emptyMessage = failed ? tr("agentUi.incomplete")
      : withoutQuota.has(agent.id) ? tr("agentUi.quotaUnsupported")
      : reading?.view?.diagnostic === "opencode_go_not_configured" ? tr("agentUi.goMissingEmpty")
      : independentAccounts.has(agent.id) ? (reading?.failed ? tr("agentUi.quotaFailed") : state.tone === "warning" ? state.detail : tr("agentUi.noBalance"))
      : tr("agentUi.noQuota");
    return <article className="welcome-agent-card" key={id} aria-label={agent.name} data-selected={active || undefined}>
      <header onClick={event => {
        if (!selectable || (event.target as Element).closest("button, input")) return;
        const radio = event.currentTarget.querySelector("input");
        radio?.focus({ preventScroll: true });
        radio?.click();
      }}>
        {selectable && <input type="radio" name="welcome-agent" checked={active} aria-labelledby={`welcome-name-${id}`}
          onChange={() => setChosen(id)} />}
        {renderIcon(id)}
        <div className="welcome-identity">
          <h2><span className="agent-runtime-name" id={`welcome-name-${id}`}>{agent.name}</span><AgentRuntimeBadge installation={reading?.installation} /></h2>
          <small className={outdated ? "" : "welcome-sr-only"}>{tr(reading ? "agentUi.installed" : scanning ? "agentUi.finding" : "agentUi.installationPending")}
            {outdated && quota && ` · ${tr("agentUi.lastReading", { time: new Date(quota.collectedAtUnixMs).toLocaleString(lang, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" }) })}`}</small>
        </div>
        <span className={`welcome-status ${state.tone}`} data-tooltip={diagnostic} aria-busy={busy}>
          {busy && !scanning ? <LoadingStatus>{checking ? tr("agentUi.rescanning") : state.label}</LoadingStatus> : <><i aria-hidden="true" />{state.label}</>}
          {login && <AgentLogin inlineError key={reading.installation.installationId} installationId={reading.installation.installationId} name={agent.name}
            onRecheck={async () => { await recheck(id); }} />}
        </span>
        {!busy && !login && (failed || state.tone === "warning") &&
          <button type="button" className="welcome-retry" onClick={() => void recheck(id)}>{tr("agentUi.retry")}</button>}
        {!scanning && <button type="button" className="welcome-disclosure" aria-expanded={open}
          aria-controls={`welcome-details-${id}`} data-tooltip={detailLabel} aria-label={detailLabel}
          onClick={event => {
            const row = event.currentTarget.closest("article");
            setExpanded(open ? undefined : id);
            if (!open) requestAnimationFrame(() => row?.scrollIntoView?.({ block: "nearest" }));
          }}><WelcomeIcon kind="down" /></button>}
      </header>
      <div className="welcome-details" id={`welcome-details-${id}`} hidden={!open}>
        <p>{diagnostic}</p>
        <div className={`welcome-card-quotas${outdated ? " outdated" : ""}`}>
          {!scanning && (displayWindows.length > 0 || !!quota?.balances?.length) ? <>
            {groups.map(group => <section key={group} aria-label={quotaScopeLabel(group) || tr("agentUi.accountQuota")}>
            <div className="welcome-rings">{displayWindows.filter(w => (w.scope ?? "") === group)
              .map(w => <WindowRing key={w.id} window={w} quota={quota} scope={agent.id !== "antigravity" ? quotaScopeLabel(group) : ""} />)}</div>
            </section>)}
            {!!quota?.balances?.length && <section className="welcome-provider-balances" aria-label={tr("agentUi.providerBalance")}>
              {quota.balances.map(balance => <div className="welcome-provider-balance" key={balanceKey(balance)}>
                <span>{providerBalanceLabel(balance, lang)}</span><strong>{formatProviderBalance(balance.amount, balance.currency, lang)}</strong>
              </div>)}
              <small>{quotaIsStale(quota.staleAfterUnixMs) ? `${tr("agentUi.stale")} · ` : ""}{t("agentUi.updatedAt", { time: new Date(quota.collectedAtUnixMs).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) }, lang)}</small>
            </section>}
          </> : !busy && emptyMessage !== diagnostic && <p>{emptyMessage}</p>}
        </div>
        {reading && <details><summary>{tr("agentUi.installationPath")}</summary><code>{reading.installation.executable}</code></details>}
      </div>
    </article>;
  };

  const heading = catalog ? (empty ? "agentUi.noneFound" : "agentUi.moreAgents")
    : selected ? "agentUi.chooseAgent" : "agentWelcome.title";
  const hint = catalog ? (empty ? "agentUi.noneFoundHint" : "agentUi.moreAgentsHint")
    : selected ? "agentUi.intro" : connected.length === 0 ? "agentUi.discoveryHint" : "agentUi.connectHint";
  const logo = new URL("../src-tauri/icons/128x128.png", import.meta.url).href;
  return <main className="agent-welcome" onKeyDown={event => {
    if (event.key === "Escape" && browsing && !event.nativeEvent.isComposing && !query) setBrowsing(false);
  }}>
    <aside className="welcome-scene">
      <WelcomeFlock agents={supportedAgents} renderIcon={renderIcon} />
      <div className="welcome-brand"><img src={logo} alt="" draggable={false} />dog.codes</div>
      <p lang={lang}>{tr("agentUi.heroFirst")}{!lang.startsWith("zh") && <br />}{tr("agentUi.heroSecond")}</p>
    </aside>
    <header className="welcome-topbar" data-tauri-drag-region="deep" />
    <div className="welcome-preferences">
      {resume && selected && <button type="button" className="welcome-resume" onClick={() => onContinue()}>{tr("agentUi.skip")}</button>}
      {onLanguage && <label className="welcome-language">
        <WelcomeIcon kind="globe" />
        <span>{supportedLanguages.find(item => item.id === lang)?.nativeLabel}</span>
        <WelcomeIcon kind="down" />
        <SelectField overlay aria-label={tr("preferences.language")} value={language} onChange={value => onLanguage(value as UiLanguage)}>
          {supportedLanguages.map(item => <option key={item.id} value={item.id}>{item.id === "system" ? tr("preferences.system") : item.nativeLabel}</option>)}
        </SelectField>
      </label>}
      {onTheme && <div className="welcome-theme" role="group" aria-label={tr("preferences.theme")}>
        {(["system", "light", "dark"] as const).map(kind => {
          const label = tr(kind === "system" ? "preferences.system" : `common.${kind}`);
          return <button type="button" key={kind} aria-pressed={theme === kind} aria-label={label} data-tooltip={label}
            onClick={() => onTheme(kind)}><ThemeOptionIcon kind={kind} /></button>;
        })}
      </div>}
    </div>
    <section className="welcome-setup" aria-labelledby="welcome-title">
      <div className="welcome-intro">
        <h1 id="welcome-title">{tr(heading)}</h1>
        <p>{tr(hint)}</p>
      </div>
      <div className="welcome-tools">
        {catalog ? <label className="welcome-search">
          <WelcomeIcon kind="search" />
          <input type="search" ref={search} value={query} onChange={event => setQuery(event.target.value)}
            aria-label={tr("agentUi.searchAgents")} placeholder={tr("agentUi.searchAgents")} />
        </label> : <span role="status">{scanning.length && !installedAgents.size
          ? tr("agentUi.yourAgents") : tr("agentUi.discovered", { count: installedAgents.size })}</span>}
        <button className="welcome-rescan" type="button" disabled={refreshing} onClick={() => {
          setBrowsing(false); setExpanded(undefined); setOpenedInstall(undefined); void run();
        }}>
          {refreshing ? <LoadingStatus>{tr("agentUi.rescanning")}{!!pendingAgents.length && ` ${supportedAgents.length - pendingAgents.length} / ${supportedAgents.length}`}</LoadingStatus> : <><WelcomeIcon kind="refresh" />{tr("agentUi.rescan")}</>}
        </button>
      </div>
      <div className="welcome-list" hidden={catalog}>
        {!!failedAgents.length && <p className="welcome-error" role="alert">{tr("agentUi.partialFailure")}</p>}
        {connected.map(renderCard)}
        {!!scanning.length && <details className="welcome-pending">
          <summary>{tr("agentUi.waitingDetection")} ({scanning.length})</summary>
          {scanning.map(renderCard)}
        </details>}
      </div>
      <div className="welcome-list" hidden={!catalog}>
        {matches.map(renderCard)}
        {!matches.length && <p className="welcome-no-match" role="status">{tr("agentUi.noAgentsMatch")}</p>}
      </div>
      <footer className="welcome-actions">
        {catalog && !empty ? <button className="welcome-secondary" type="button" onClick={() => setBrowsing(false)}>
          <WelcomeIcon kind="back" />{tr("agentUi.back")}</button>
          : !catalog && !!available.length && <button ref={add} className="welcome-secondary" type="button" onClick={() => setBrowsing(true)}>
            <WelcomeIcon kind="add" />{tr("agentUi.moreAgents")}</button>}
        <button className={selected ? "welcome-primary" : "welcome-skip"} type="button" onClick={finish}>
          {selected ? tr("agentUi.startWith", { name: selected.agent.name }) : tr("agentUi.skip")}<WelcomeIcon kind="next" />
        </button>
      </footer>
    </section>
  </main>;
}

const icons = {
  globe: <><circle cx="10" cy="10" r="7.5" /><ellipse cx="10" cy="10" rx="3.25" ry="7.5" /><path d="M2.5 10h15" /></>,
  down: <path d="m5.5 8 4.5 4.5L14.5 8" />,
  add: <path d="M4 10h12M10 4v12" />,
  next: <path d="M3 10h14m-6-6 6 6-6 6" />,
  back: <path d="M17 10H3m6-6-6 6 6 6" />,
  search: <><circle cx="8.5" cy="8.5" r="5.75" /><path d="m13 13 4.5 4.5" /></>,
  refresh: <path d="M17 10a7 7 0 1 1-2-5l1.5 1.5m0-4v4h-4" />,
};

function WelcomeIcon({ kind }: { kind: keyof typeof icons }) {
  return <svg className="welcome-icon" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6"
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{icons[kind]}</svg>;
}
