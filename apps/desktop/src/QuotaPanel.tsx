import { useContext, useEffect, useId, useRef, useState, type DragEvent, type ReactNode } from "react";
import { AgentAccountsContext } from "./agentPickerOptions";
import { defaultLoginEmail } from "./agentOptions";
import type { InstallationSummary, QuotaSnapshot, QuotaSnapshotView } from "@dogcodes/protocol";
import { t, useI18n, type ResolvedLanguage } from "./i18n";
import { AgentLogin, agentAccountIssue, needsAgentLogin } from "./AgentLogin";
import { AGENT_DRAG_TYPE, AgentDragHandle, AgentEnabledToggle } from "./AgentManagementControls";
import { InstallationLink, supportedAgents } from "./AgentWelcome";
import { agentDropSlot, moveAgentToSlot, orderAgents, useAgentPreferences } from "./agentPreferences";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { AgentUpdateControl, type AgentUpdateActions } from "./agentUpdates";
import "./agentManagement.css";
import { shownPercent, useQuotaDisplay } from "./quotaDisplay";
import { AgentAccessSupportBadge, AgentRuntimeBadge } from "./AgentRuntimeBadge";
import { agentRequiresCli } from "./agentRuntimeSource";
import { quotaShowsLastReading } from "./quotaFallback";
import { localizedAgentMessage } from "./agentI18n";
import type { HostAgentInstall } from "./executionTargetClient";
import { visibleQuotaViews } from "./quotaInstallations";
import { balanceKey, formatProviderBalance, formatQuotaPercent, providerBalanceLabel, quotaExtras, formatResetCountdown, formatResetTime, latestQuotaCollection, quotaColor, quotaNativeResetLabel, quotaPlanLabel, quotaScopeLabel, quotaWindowHasReset, quotaWindowLabel, remainingPercent } from "./quotaPresentation";

export interface HostAgentActions {
  supports: (providerId: string) => boolean;
  installs: HostAgentInstall[];
  install: (providerId: string) => void;
  login: (installationId: string, providerId: string) => void;
}

export function quotaDiagnostic(code?: string | null, lang?: ResolvedLanguage): string {
  switch (code) {
    case "quota_network_error": return t("agentUi.quotaNetworkHint", undefined, lang);
    case "quota_timeout": return t("agentUi.quotaTimeoutHint", undefined, lang);
    case "quota_login_required": return t("agentUi.quotaLoginHint", undefined, lang);
    case "quota_subscription_required": return t("agentUi.quotaSubscriptionHint", undefined, lang);
    case "quota_access_denied": return t("quota.accessDeniedHint", undefined, lang);
    case "quota_not_configured": return t("agentUi.quotaConfigurationHint", undefined, lang);
    case "quota_exhausted": return t("agentUi.quotaExhaustedHint", undefined, lang);
    case "quota_rate_limited": return t("agentUi.quotaRateHint", undefined, lang);
    case "opencode_go_not_configured": return t("agentUi.goConfigurationHint", undefined, lang);
    case "claude_quota_custom_provider": return t("agentUi.claudeCustomHint", undefined, lang);
    case "claude_quota_login_expired": return t("backendText.claudeLoginExpired", undefined, lang);
    case "claude_quota_refresh_busy": return t("backendText.claudeRefreshBusy", undefined, lang);
    case "claude_quota_access_denied": return t("backendText.claudeAccessDenied", undefined, lang);
    case "claude_quota_unavailable": return t("quota.claudeNativeUsageHint", undefined, lang);
    case "claude_quota_login_required": return t("agentUi.claudeLoginHint", undefined, lang);
    case "claude_quota_transport_unavailable": return t("quota.claudeNativeUsageHint", undefined, lang);
    case "claude_quota_rate_limited": return t("agentUi.claudeRateHint", undefined, lang);
    case "claude_quota_token_expired": return t("quota.claudeTokenExpiredHint", undefined, lang);
    case "claude_quota_network_error":
    case "claude_quota_timeout": return t("agentUi.claudeNetworkHint", undefined, lang);
    case "claude_quota_invalid_response":
    case "claude_quota_no_windows": return t("agentUi.claudeInvalidHint", undefined, lang);
    default: return t("agentUi.quotaEmptyHint", undefined, lang);
  }
}

/** "Updated 01:38" for a whole page of quota readings. */
export function QuotaCollectedTime({ views }: { views: QuotaSnapshotView[] }) {
  const { resolvedLanguage: lang } = useI18n();
  const newest = latestQuotaCollection(views);
  if (newest == null) return null;
  const date = new Date(newest);
  return <time className="agent-management-updated" dateTime={date.toISOString()} data-tooltip={date.toLocaleString(lang)}>
    {t("agentUi.updatedAt", { time: date.toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) }, lang)}
  </time>;
}

/** Each quota window of a reading: what is left and when it resets. */
export function QuotaWindows({ quota, lang }: { quota: QuotaSnapshot; lang: ResolvedLanguage }) {
  const mode = useQuotaDisplay();
  return <div className="agent-quota-windows">
      {quota.windows.map(window => {
        const reset = quotaWindowHasReset(window);
        const remaining = reset ? null : remainingPercent(window.usedPercent);
        const label = `${quotaScopeLabel(window.scope) ? `${quotaScopeLabel(window.scope)} · ` : ""}${quotaWindowLabel(window.windowMinutes, window.id, lang)}`;
        const resetLabel = window.resetsAtUnix ? t("agentUi.resetAt", { time: formatResetTime(window.resetsAtUnix, Date.now(), lang) }, lang) : quotaNativeResetLabel(quota, window, lang);
        return <div className="agent-quota-window" key={window.id}>
          <div className="agent-quota-label"><span>{label}</span><strong style={remaining === 0 ? { color: quotaColor(0) } : undefined}>{reset ? t("agentUi.refreshPending", undefined, lang) : remaining == null ? t("agentUi.unknown", undefined, lang) : formatQuotaPercent(shownPercent(remaining, mode), lang)}</strong></div>
          <div className="agent-quota-meter" role={remaining == null ? undefined : "progressbar"} aria-label={`${label}${lang.startsWith("zh") ? "" : " "}${t(mode === "used" ? "agentUi.usedQuota" : "agentUi.remainingQuota", undefined, lang)}`} aria-valuemin={remaining == null ? undefined : 0} aria-valuemax={remaining == null ? undefined : 100} aria-valuenow={remaining == null ? undefined : shownPercent(remaining, mode)} data-unknown={remaining == null || undefined}>
            {remaining != null && <i style={{ width: `${shownPercent(remaining, mode)}%`, background: quotaColor(remaining) }} />}
          </div>
          <small className="agent-quota-reset">{reset ? t("agentUi.resetPending", undefined, lang) : remaining == null ? t("agentUi.usageUnknown", undefined, lang) : remaining === 0 ? t("agentUi.usedUp", undefined, lang) : ""}{!reset && resetLabel && <span>{resetLabel}</span>}</small>
        </div>;
      })}
  </div>;
}

const EXPANDED_KEY = "dogcodes.agents.expanded.v1";
function readExpanded(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(EXPANDED_KEY) ?? "[]");
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
  } catch { return []; }
}
/** Which agent rows show their details; remembered so the page opens the way it was left. */
function useExpandedAgents() {
  const [expanded, setExpanded] = useState<string[]>(readExpanded);
  const update = (next: string[]) => {
    setExpanded(next);
    try { localStorage.setItem(EXPANDED_KEY, JSON.stringify(next)); } catch { /* Not remembering is harmless. */ }
  };
  return [expanded, update] as const;
}

function windowLabel(window: QuotaSnapshot["windows"][number], lang: ResolvedLanguage) {
  const scope = quotaScopeLabel(window.scope);
  return `${scope ? `${scope} · ` : ""}${quotaWindowLabel(window.windowMinutes, window.id, lang)}`;
}

/** The first quota windows of a reading in a row: what is left, as small meters. The rest are in the details. */
/** With `all`, every window and balance of the reading, as the status bar's hover card shows them. */
export function QuotaSummary({ quota, diagnostic, lang, all = false }: { quota: QuotaSnapshot | null; diagnostic?: string | null; lang: ResolvedLanguage; all?: boolean }) {
  // Time left until a reset is shown in minutes, like the Agent picker; keep it current while the page is open.
  const mode = useQuotaDisplay();
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = window.setInterval(() => tick(value => value + 1), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  if (!quota || (!quota.windows.length && !quota.balances?.length)) return <span className="agent-row-placeholder" data-tooltip={quotaDiagnostic(diagnostic, lang)}>{t("agentUi.quotaUnavailable", undefined, lang)}</span>;
  const outdated = quota.windows.length > 0 && quotaShowsLastReading(diagnostic);
    // A row shows only the first model group (such as Gemini's 5-hour and weekly windows); other groups are in the details.
  const scope = quota.windows[0]?.scope ?? null;
  // All windows keep each model group together, in the order the groups first appear.
  const groups = [...new Set(quota.windows.map(window => window.scope ?? null))];
  const shown = all ? groups.flatMap(group => quota.windows.filter(window => (window.scope ?? null) === group))
    : quota.windows.filter(window => (window.scope ?? null) === scope).slice(0, 2);
  // Balances lead a reading that has nothing else; beside windows only the hover card lists them, after the windows.
  const balances = (quota.balances ?? []).slice(0, all ? undefined : 2).map(balance => <div className="agent-mini-quota" data-balance="" key={balanceKey(balance)}>
    <span>{providerBalanceLabel(balance, lang)}</span><b>{formatProviderBalance(balance.amount, balance.currency, lang)}</b><small className="agent-mini-reset" />
  </div>);
  return <div className="agent-quota-summary" data-outdated={outdated || undefined}>
    {!quota.windows.length && balances}
    {shown.map(window => {
      const reset = quotaWindowHasReset(window);
      const remaining = reset ? null : remainingPercent(window.usedPercent);
      const label = windowLabel(window, lang);
      const resetLabel = window.resetsAtUnix ? t("agentUi.resetAt", { time: formatResetTime(window.resetsAtUnix, Date.now(), lang) }, lang) : quotaNativeResetLabel(quota, window, lang);
      const value = reset ? t("agentUi.refreshPending", undefined, lang) : remaining == null ? t("agentUi.unknown", undefined, lang) : formatQuotaPercent(shownPercent(remaining, mode), lang);
      return <div className="agent-mini-quota" key={window.id} data-tooltip={[`${label} · ${value}`, resetLabel].filter(Boolean).join("\n")}>
        <span>{label}</span>
        <span className="agent-quota-meter" role={remaining == null ? undefined : "progressbar"} aria-label={`${label}${lang.startsWith("zh") ? "" : " "}${t(mode === "used" ? "agentUi.usedQuota" : "agentUi.remainingQuota", undefined, lang)}`}
          aria-valuemin={remaining == null ? undefined : 0} aria-valuemax={remaining == null ? undefined : 100} aria-valuenow={remaining == null ? undefined : shownPercent(remaining, mode)} data-unknown={remaining == null || undefined}>
          {remaining != null && <i style={{ width: `${shownPercent(remaining, mode)}%`, background: quotaColor(remaining) }} />}
        </span>
        <b style={remaining === 0 ? { color: quotaColor(0) } : undefined}>{value}</b>
        <small className="agent-mini-reset">{window.resetsAtUnix && !reset && <>
          <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true"><circle cx="8" cy="8" r="6" /><path d="M8 5v3.2l2 1.3" /></svg>
          {formatResetCountdown(window.resetsAtUnix, Date.now(), lang)}
        </>}</small>
      </div>;
    })}
    {all && quota.windows.length > 0 && balances}
    {all && quotaExtras(quota, lang).map(extra => <div className="agent-mini-quota" data-extra={extra.key} key={extra.key}>
      <span>{extra.label}</span><span aria-hidden="true" /><b>{extra.value}</b><small className="agent-mini-reset">{extra.note}</small>
    </div>)}
  </div>;
}

function Chevron() {
  return <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>;
}

/// The management list of agents: one row each, with details that open below it.
export function QuotaPanel({
  views,
  installations = [],
  agentUpdates,
  management = false,
  onDetect,
  onRecheck,
  host,
  accounts,
  summary,
}: {
  management?: boolean;
  /** This machine's managed accounts of an agent, shown in its details. */
  accounts?: (providerId: string, installationId: string) => ReactNode;
  /** The agents of a server: what it can run and how to act on them over there. */
  host?: HostAgentActions;
  /** Scans for the given agents again, so ones installed after first launch can be enabled. */
  onDetect?: (providerIds: string[]) => Promise<void>;
  /** Checks one agent's sign-in again once its login has been opened. */
  onRecheck?: (installationId: string, providerId: string) => Promise<void>;
  /** Shown at the end of the list's toolbar, such as when quotas were read. */
  summary?: ReactNode;
  views: QuotaSnapshotView[];
  installations?: Array<Pick<InstallationSummary, "installationId" | "version"> & Partial<Pick<InstallationSummary, "providerId" | "status" | "diagnostic" | "executable">>>;
  agentUpdates?: AgentUpdateActions;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const quotaMode = useQuotaDisplay();
  const preferences = useAgentPreferences();
  const { defaultLogins } = useContext(AgentAccountsContext);
  const [dragged, setDragged] = useState<string | null>(null);
  // The drag source is read synchronously from a ref; the state only styles the row a frame later,
  // so the drag image captured at dragstart is the row at full opacity.
  const draggedRef = useRef<string | null>(null);
  const [drop, setDrop] = useState<{ providerId: string; edge: "before" | "after"; slot: number } | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [detecting, setDetecting] = useState(false);
  const [expanded, setExpanded] = useExpandedAgents();
  const listId = useId();
  const installedViews = management ? installations.filter(item => item.providerId && item.providerId !== "fake").map(item =>
    views.find(view => view.installationId === item.installationId && !view.accountId) ?? { providerId: item.providerId!, installationId: item.installationId, quota: null, diagnostic: null }) : visibleQuotaViews(views, installations);
  // Only installed agents take part in ordering; known but missing ones are listed compactly below.
  const uninstalled = management ? supportedAgents.filter(agent => (!host || host.supports(agent.id)) && !installedViews.some(view => view.providerId === agent.id)) : [];
  const visible = orderAgents(installedViews, item => item.providerId, preferences);
  const providerOrder = visible.map(view => view.providerId);
  const sortable = management && !host;
  // The page shows when quotas were read; a row repeats it only when it lags behind.
  const newest = latestQuotaCollection(visible);
  const allExpanded = visible.length > 0 && visible.every(view => expanded.includes(view.providerId));
  const toggle = (providerId: string) => setExpanded(expanded.includes(providerId) ? expanded.filter(id => id !== providerId) : [...expanded, providerId]);
  const endDrag = () => { draggedRef.current = null; setDragged(null); setDrop(null); };
  const announce = (providerId: string, position: number) => setAnnouncement(t("agentUi.movedTo", { name: providerLabel(providerId, lang), position: position + 1, total: providerOrder.length }, lang));
  const startDrag = (event: DragEvent<HTMLElement>, providerId: string) => {
    event.stopPropagation();
    event.dataTransfer.setData(AGENT_DRAG_TYPE, providerId);
    // WebKit only carries a drag that has a standard type as well.
    event.dataTransfer.setData("text/plain", providerId);
    event.dataTransfer.effectAllowed = "move";
    const row = event.currentTarget.closest<HTMLElement>(".agent-row");
    if (row && event.dataTransfer.setDragImage) {
      const rect = row.getBoundingClientRect();
      event.dataTransfer.setDragImage(row, event.clientX - rect.left, event.clientY - rect.top);
    }
    draggedRef.current = providerId;
    setAnnouncement("");
    requestAnimationFrame(() => { if (draggedRef.current === providerId) setDragged(providerId); });
  };
  const dragOver = (event: DragEvent<HTMLDivElement>) => {
    const source = draggedRef.current;
    // The source is known from the ref; WebKit may hide custom types until drop.
    if (!source) return;
    event.preventDefault();
    const row = (event.target as Element).closest<HTMLElement>(".agent-row[data-provider-id]");
    // Outside any row (the header, a border) the last indicator stays, so it does not flicker.
    if (!row) { event.dataTransfer.dropEffect = drop ? "move" : "none"; return; }
    const rect = row.getBoundingClientRect();
    const edge = event.clientY < rect.top + rect.height / 2 ? "before" : "after";
    const providerId = row.dataset.providerId!;
    const slot = agentDropSlot(source, providerId, edge, providerOrder);
    event.dataTransfer.dropEffect = slot == null ? "none" : "move";
    const next = slot == null ? null : { providerId, edge, slot } as const;
    if (next?.providerId !== drop?.providerId || next?.edge !== drop?.edge) setDrop(next);
  };
  const dragLeave = (event: DragEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const inside = event.clientX >= rect.left && event.clientX <= rect.right && event.clientY >= rect.top && event.clientY <= rect.bottom;
    if (!inside) setDrop(null);
  };
  const dropRow = (event: DragEvent<HTMLDivElement>) => {
    const source = draggedRef.current;
    if (!source) return;
    event.preventDefault();
    // Only the slot the indicator showed is applied; no indicator means the order stays as it is.
    if (drop) { moveAgentToSlot(source, drop.slot, providerOrder); announce(source, drop.slot > providerOrder.indexOf(source) ? drop.slot - 1 : drop.slot); }
    endDrag();
  };
  const versionFor = (installationId: string) => {
    const engine = installations.find((installation) => installation.installationId === installationId)?.version;
    const desktop = agentUpdates?.updates[installationId]?.desktopVersion;
    const provider = visible.find(view => view.installationId === installationId)?.providerId;
    if (desktop) return t("agentUi.clientEngine", { client: desktop, engine: engine ?? t("agentUi.unknownVersion", undefined, lang) }, lang);
    return provider === "codex" || provider === "zcode" ? t("agentUi.engine", { version: engine ?? t("agentUi.unknownVersion", undefined, lang) }, lang) : engine ?? t("agentUi.unknownVersion", undefined, lang);
  };
  const timeOf = (unixMs: number) => {
    const date = new Date(unixMs);
    return <time className="agent-row-updated" dateTime={date.toISOString()} data-tooltip={date.toLocaleString(lang)}>{t("agentUi.updatedAt", { time: date.toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) }, lang)}</time>;
  };
  const list = <div className="agent-list" data-static={!sortable || undefined} data-plain={!management || undefined} data-dragging={sortable && (dragged || drop) ? "" : undefined}
    onDragOver={sortable ? dragOver : undefined} onDragLeave={sortable ? dragLeave : undefined} onDrop={sortable ? dropRow : undefined}>
    <div className="agent-list-header" aria-hidden="true">
      {sortable && <span />}
      <span>{t("agentUi.listAgent", undefined, lang)}</span>
      <span>{t(quotaMode === "used" ? "agentUi.listQuotaUsed" : "agentUi.listQuota", undefined, lang)}</span>
      <span>{t("agentUi.listUpdate", undefined, lang)}</span>
      {sortable && <span>{t("agentUi.listStatus", undefined, lang)}</span>}
      {management && <span />}
    </div>
    {visible.map((view, index) => {
      const quota = view.quota;
      const installation = installations.find(item => item.installationId === view.installationId);
      const installed = !!installation;
      const loginAgent = supportedAgents.find(agent => agent.id === view.providerId);
      const accountIssue = agentAccountIssue(installation, view, lang);
      const email = management && installation?.status === "ready" && !accountIssue?.loginRequired
        ? defaultLoginEmail(view.providerId, quotaShowsLastReading(view.diagnostic) ? null : quota?.account?.email,
            host ? undefined : defaultLogins)
        : null;
      // A server's only way to sign in is its own terminal, so any missing login gets offered.
      const loginRequired = management && loginAgent && (needsAgentLogin(installation, view) || (!!host && installation?.status === "not_configured"));
      const enabled = !preferences.disabled.includes(view.providerId);
      // Outside management the panel is a plain reading: every row shows its details.
      const open = !management || expanded.includes(view.providerId);
      const name = providerLabel(view.providerId, lang);
      const detailsId = `${listId}-details-${index}`;
      const lagging = quota && (newest == null || newest - quota.collectedAtUnixMs > 5 * 60_000);
      const notice = quota ? ((!quota.windows.length && !quota.balances?.length) || quotaShowsLastReading(view.diagnostic)) : true;
      return <section className="agent-row" key={view.installationId} aria-label={name}
        data-expanded={open || undefined} data-attention={loginRequired || undefined}
        data-disabled={management && !enabled || undefined} data-provider-id={management ? view.providerId : undefined}
        data-dragging={sortable && dragged === view.providerId || undefined} data-drop-edge={drop?.providerId === view.providerId ? drop.edge : undefined}
        data-drag-root={sortable || undefined} onDragStart={sortable ? event => startDrag(event, view.providerId) : undefined} onDragEnd={sortable ? endDrag : undefined}>
        <div className="agent-row-main" data-toggle={management || undefined} onClick={!management ? undefined : event => {
          // The row opens from anywhere but its own controls.
          if ((event.target as Element).closest("button, a, input, [role='switch'], .agent-update, .agent-login")) return;
          if (window.getSelection()?.toString()) return;
          toggle(view.providerId);
        }}>
          {sortable && <AgentDragHandle providerId={view.providerId} order={providerOrder}
            onDragStart={() => {}} onDragEnd={() => {}} onMoved={announce} />}
          <div className="agent-row-identity">
            <AgentIcon providerId={view.providerId} />
            <div className="agent-card-identity">
              <h3><span className="agent-runtime-name">{name}</span><AgentRuntimeBadge installation={installation} /></h3>
              {email && <span data-tooltip={email} data-tooltip-overflow="">{email}</span>}
              {loginRequired ? <span className="agent-card-login-status">{accountIssue!.label}{host
                ? <button type="button" className="agent-login-button" aria-label={t("agentUi.loginAction", { name: loginAgent.name }, lang)} onClick={() => host.login(view.installationId, view.providerId)}>{t("agentUi.login", undefined, lang)}</button>
                : <AgentLogin installationId={view.installationId} name={loginAgent.name}
                    onRecheck={onRecheck && (() => onRecheck(view.installationId, view.providerId))} />}</span>
                : <span>{accountIssue?.label ?? (quota ? quotaPlanLabel(quota, lang) || (quota.balances?.length ? t("agentUi.providerBalance", undefined, lang) : t("agentUi.subscriptionQuota", undefined, lang)) : t("agentUi.quotaUnavailable", undefined, lang))}</span>}
            </div>
          </div>
          <div className="agent-row-quota"><QuotaSummary quota={quota} diagnostic={view.diagnostic} lang={lang} />{lagging && quota && timeOf(quota.collectedAtUnixMs)}</div>
          <div className="agent-row-version">
            {/* The version itself is in the details; the row only says when there is a new one. */}
            {installed && <AgentUpdateControl id={view.installationId} actions={agentUpdates} />}
          </div>
          {sortable && <AgentEnabledToggle providerId={view.providerId} enabled={enabled} />}
          {management && <button type="button" className="agent-row-toggle" aria-expanded={open} aria-controls={detailsId}
            aria-label={t(open ? "agentUi.hideDetails" : "agentUi.showDetails", { name }, lang)} data-tooltip={t(open ? "agentUi.hideDetails" : "agentUi.showDetails", { name }, lang)}
            onClick={() => toggle(view.providerId)}><Chevron /></button>}
        </div>
        <div className="agent-row-details" id={detailsId} hidden={!open}>
          <div className="agent-card-content">
            {quota && !!quota.balances?.length && <div className="agent-provider-balances" aria-label={t("agentUi.providerBalance", undefined, lang)}>
              {quota.balances.map(balance => <div className="agent-quota-label" key={balanceKey(balance)}><span>{providerBalanceLabel(balance, lang)}</span><strong>{formatProviderBalance(balance.amount, balance.currency, lang)}</strong></div>)}
            </div>}
            {quota && quota.windows.length > 0 && <QuotaWindows quota={quota} lang={lang} />}
            {quotaExtras(quota, lang).length > 0 && <div className="agent-provider-balances" data-extras="">
              {quotaExtras(quota, lang).map(extra => <div className="agent-quota-label" key={extra.key}>
                <span>{extra.label}{extra.note && <small>{extra.note}</small>}</span><strong>{extra.value}</strong></div>)}
            </div>}
            {notice && <p className="agent-quota-notice" data-outdated={(quota?.windows.length ?? 0) > 0 || undefined}>{quotaDiagnostic(view.diagnostic, lang)}{(quota?.windows.length ?? 0) > 0 && t("agentUi.previousReading", undefined, lang)}</p>}
            {quota?.context && <div className="agent-context"><span>{t("agentUi.sessionContext", undefined, lang)}</span><b>{quota.context.usedTokens.toLocaleString(lang)} / {quota.context.windowTokens.toLocaleString(lang)}</b>{quota.context.cacheHitRatePercent != null && <small>{t("agentUi.cacheHit", { percent: new Intl.NumberFormat(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(quota.context.cacheHitRatePercent) }, lang)}</small>}</div>}
          </div>
          {sortable && accounts?.(view.providerId, view.installationId)}
          {installed && <dl className="agent-row-facts">
            <div><dt>{t("agentUi.listVersion", undefined, lang)}</dt><dd className="agent-card-version">{versionFor(view.installationId)}</dd></div>
            {installation?.executable && <div><dt>{t("agentUi.detailsExecutable", undefined, lang)}</dt><dd><code data-tooltip={installation.executable} data-tooltip-overflow="">{installation.executable}</code></dd></div>}
            {quota && <div><dt>{t("agentUi.detailsQuota", undefined, lang)}</dt><dd>{timeOf(quota.collectedAtUnixMs)}</dd></div>}
          </dl>}
        </div>
      </section>;
    })}
  </div>;
  const toolbar = management && visible.length > 0 && <div className="agent-management-summary">
    <span>{t("agentManagement.installedCount", { count: visible.length }, lang)}</span>
    <span className="agent-management-meta">{summary}
      {visible.length > 1 && <button type="button" className="agent-expand-all" onClick={() => setExpanded(allExpanded ? [] : providerOrder)}>{t(allExpanded ? "agentUi.collapseAll" : "agentUi.expandAll", undefined, lang)}</button>}
    </span>
  </div>;
  const status = sortable && <span className="agent-order-status" role="status" aria-live="polite">{announcement}</span>;
  if (!uninstalled.length) return <>{toolbar}{list}{status}</>;
  return <>{toolbar}{list}{status}
    <section className="agent-uninstalled" aria-labelledby="agent-uninstalled-title">
      <header><h3 id="agent-uninstalled-title">{t("agentUi.notInstalled", undefined, lang)}<span className="agent-uninstalled-count">{uninstalled.length}</span></h3><span>{t(host ? "agentUi.installOnHostHint" : "agentUi.installRescanHint", undefined, lang)}</span>
        {onDetect && <button className="agent-detect-button" type="button" disabled={detecting} aria-busy={detecting}
          onClick={() => { setDetecting(true); void onDetect(uninstalled.map(agent => agent.id)).finally(() => setDetecting(false)); }}>
          {detecting && <span className="task-running-spinner" aria-hidden="true" />}{detecting ? t("agentUi.rescanning", undefined, lang) : t("agentUi.rescan", undefined, lang)}
        </button>}
      </header>
      {uninstalled.some(agent => agentRequiresCli(agent.id)) && <p className="agent-cli-install-hint">{t("agentUi.cliOnlyHint", undefined, lang)}</p>}
      <ul>{uninstalled.map(agent => {
        const install = host?.installs.find(item => item.providerId === agent.id);
        return <li key={agent.id} aria-label={agent.name}>
        <AgentIcon providerId={agent.id} /><span className="agent-uninstalled-name"><span className="agent-runtime-name">{agent.name}</span><AgentAccessSupportBadge providerId={agent.id} /></span>
        {host
          ? <button type="button" className="agent-install-link" disabled={install?.status === "installing"} aria-busy={install?.status === "installing"} aria-label={t("agentUi.installOnHost", { name: agent.name }, lang)} onClick={() => host.install(agent.id)}>
              {install?.status === "installing" && <span className="task-running-spinner" aria-hidden="true" />}
              {t(install?.status === "installing" ? "agentUi.installing" : install ? "agentUi.retryInstall" : "agentUi.install", undefined, lang)}
            </button>
          : <InstallationLink url={agent.installUrl} name={agent.name} providerId={agent.id} cli={agentRequiresCli(agent.id)} className="agent-install-link" errorClassName="agent-install-error" />}
        {install?.status === "failed" && <span className="agent-install-error" role="alert">{localizedAgentMessage(install.message, "installFailed", lang)}</span>}
      </li>;
      })}</ul>
    </section></>;
}
