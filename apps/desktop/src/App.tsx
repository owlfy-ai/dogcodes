import { SelectField } from "./ChoiceControls";
import { MentionReply } from "./composer/BotCall";
import { moveJobs, useMentionTimeline, type MentionItem } from "./composer/mentionJobs";
import { lanAttachmentPath } from "./lanAttachments";
import { bindProjectHosts, projectHost } from "./projectRuntime";
import { InlineError } from "./InlineError";
import { useLanConversation } from "./useLanConversation";
import { LanProvider, lanSummary, lanTaskId, useLan, type LanProject } from "./LanProjects";
import { GitHubDesk } from "./workflow/GitHubDesk";
import { LanComputers, LanRequests } from "./LanComputers";
import { lanCopy } from "./i18n/lan";
import { RemoteDevices } from "./RemoteDevices";
import { ComputerUsePreviewOverlay } from "./ComputerUsePreviewOverlay";
import { ComputerUseControl } from "./ComputerUseControl";
import { BrowserPanel } from "./BrowserPanel";
import { useWorkspaceReceiver } from "./workspaceAttachments";
import { WorkspaceShell, useWorkspacePage, rememberedPage } from "./WorkspaceShell";
import { ExecutionTargets, HostProjectDialog, TargetOfflineBanner } from "./ExecutionTargets";
import type { TargetEntry } from "./executionTargetClient";
import { GitCredentialPrompt } from "./GitCredentialPrompt";
import { AppUpdateNotice } from "./AppUpdateNotice";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AttachmentUploadRecovery } from "./AttachmentUploadRecovery";
import {
  type UiLanguage,
  type ResolvedLanguage,
  SUPPORTED_LANGUAGES,
  resolveLanguage,
  getPreferenceLabels,
  translate as t,
  I18nProvider,
  useI18n,
  setGlobalResolvedLanguage,
} from "./i18n";
import { SCRATCH_PROJECT_NAME, UNTITLED_TASK_TITLE, projectDisplayName, taskDisplayTitle } from "./displayNames";
import { ulid } from "ulid";
import { usePendingSubmissions, useStuckSubmissionCleanup, useUnconfirmedSubmissions } from "./submissionCleanup";
import { PendingSubmissionError, UnconfirmedSubmissionError, submissionOperations } from "./submissionOperations";
import { ApprovalRecovery, usePendingApprovalResponses } from "./ApprovalRecovery";
import { approvalOperations } from "./approvalOperations";
import { ContextUsageRing } from "./ContextUsageRing";
import { CancelRecovery } from "./CancelRecovery";
import { cancelOperations } from "./cancelOperations";
import { enabledAgents, useAgentPreferences, type AgentPreferences } from "./agentPreferences";
import "./agentManagement.css";
import { LoadingStatus } from "./LoadingStatus";
import { revealLocalProject } from "./localProject";
import { AgentPickerMenu } from "./AgentPickerMenu";
import { focusComposerInput } from "./composerFocus";
import { StartupShell } from "./StartupShell";
import { StartupRecovery } from "./StartupGate";
import { userFacingError } from "./userFacingError";
import { QuotaCollectedTime, QuotaPanel, quotaDiagnostic } from "./QuotaPanel";
import { AgentAccountsSection } from "./AgentAccountsSection";
import { AgentQuotaContext, AgentQuotaRing } from "./AgentQuotaRing";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { SidebarWindowControls } from "./SidebarWindowControls";
import { isWindowsPlatform, WindowsBrand, WindowsCaptionButtons } from "./WindowsTitleBar";
import { SentPrompt } from "./composer/SentPrompt";
import { ComposerForm } from "./composer/ComposerForm";
import { unavailable as composerUnavailable, type Panel } from "./i18n/composer";
export { ComposerInput } from "./ComposerInput";
import { BotSettings, ManageAgentsContext } from "./workflow/BotSettings";
import { assistantCopy } from "./i18n/workflowAssistant";
import { BotEntry, botRequest, type Identity } from "./workflow/BotNavigation";
import { WorkflowAssistant } from "./workflow/WorkflowAssistant";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { ActivityIcon } from "./ActivityIcon";
import { useConversationNavigation } from "./useConversationNavigation";
import { useConversationReview } from "./useConversationReview";
import type { PendingAgent } from "./AgentPending";
import { useAgentUpdates, type AgentUpdateActions } from "./agentUpdates";
import { ComposerControls } from "./composer/ComposerControls";
import { useFileDrop } from "./composer/useFileDrop";
import { traceStartup } from "./startupTiming";
import { FloatingPopover } from "./FloatingPopover";
import { ThemeOptionIcon, type UiTheme } from "./ThemeOptionIcon";
import { AgentWelcome } from "./AgentWelcome";
import { SidebarResizeHandle, useSidebarWidth } from "./SidebarResizeHandle";
import { ReviewResizeHandle, useReviewWidth } from "./ReviewResizeHandle";
import { AttachmentPreviews, pendingAttachment, SentAttachments, useAttachments } from "./attachments";
import { useModelReadyExecutors } from "./useModelReadyExecutors";
import { ModelCatalogCache } from "./modelCatalogCache";
import { useModelCatalog } from "./useModelCatalog";
import { initialModelChoice, normalizeLegacyModelChoice, rememberModel } from "./modelPreferences";
import { useCatalogWarmup } from "./useCatalogWarmup";
import { PermissionPicker } from "./PermissionPicker";
import { ComposerModelPicker } from "./ComposerModelPicker";
import { useReviewWindow } from "./reviewWindow";
import { ConversationLoading } from "./ConversationLoading";
import { StreamingTimeline, isTimelineDelta } from "./streamingTimeline";
import { ConversationPages } from "./ConversationPages";
import { StreamingMarkdownMessage } from "./MarkdownMessage";
import { TranscriptModeContext, transcriptModes, type TranscriptMode } from "./AgentPlan";
import { ConversationContent, SubagentPanel, activityOf } from "./ConversationActivity";
import { type ComponentProps, useImperativeHandle, lazy, memo, Suspense, Fragment, type ReactNode, type RefObject, FormEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { adjustUiScale, parseUiScale, scaleShortcut, MIN_UI_SCALE, MAX_UI_SCALE, type ScaleAction } from "./uiScale";
import type {
  BootstrapSnapshot,
  PendingApproval,
  SubmissionResolution,
  QuotaSnapshotView,
  CoreClient,
  EventStreamMessage,
  ExecutorRef,
  InstallationSummary,
  InstallationStatus,
  TaskId,
  ProjectId,
  ProjectSummary,
  TaskSummary,
  TimelineItem,
} from "@dogcodes/protocol";
import { ProjectPicker } from "./ProjectPicker";
import { loadProjectFilter, saveProjectFilter, SidebarProjectMenu, SidebarProjectSummary } from "./SidebarProjectMenu";
import { tasksInProject } from "./forkTree";
import { ProjectDialog } from "./ProjectDialog";
import { DemoCoreClient } from "./demoClient";
import "./terminal.css";
const TerminalDock = lazy(() => import("./TerminalDock").then(module => ({ default: module.TerminalDock })));
import { ConversationReviewDocks, ReviewPanel } from "./ReviewPanel";
import { PhoneDocks, PhonePanel } from "./PhonePanel";
import { phoneCall, type DeviceState } from "./phoneUse";
import { ApprovalCard } from "./ApprovalCard";
import { TauriCoreClient } from "./tauriClient";
import { OrderedEventCursor } from "./orderedEvents";
import { PendingExecutorContext } from "./automaticContext";
import { RemoteConversationContext } from "./workspaceFileMenu";
import { QuotaSwitchNotice, latestTurnQuotaExhausted, quotaLooksExhausted } from "./QuotaSwitchNotice";
import { useConversationAttention } from "./conversationAttention";
import { ConversationSearch, revealTimelineItem } from "./ConversationSearch";
import { ConversationHistory } from "./ConversationHistory";
const MemoConversationHistory = memo(ConversationHistory);
import { QUOTA_CONTINUE_PROMPT, REVIEW_REPAIR_PROMPT, displayBackendText } from "./backendText";
import { sendSteering } from "./steering";
import { timelineItemRole } from "./timelinePresentation";
import { RequestEpoch, changeSelection } from "./requestEpoch";
import { formatResetTime, formatProviderBalance, providerBalanceLabel, balanceKey, quotaScopeLabel, quotaPlanLabel, quotaNativeResetLabel, nativeResetDisplay, nativeDateEndsPeriod, antigravityQuotaForModel, ringQuotaWindow, quotaColor, quotaIsStale, quotaWindowHasReset, quotaWindowLabel, remainingPercent } from "./quotaPresentation";
import { createQuotaRefresh, type AgentRefreshProgress } from "./quotaRefresh";
import { useLoadingVisibility } from "./useLoadingVisibility";
import { accountQuotaReading, quotaShowsLastReading } from "./quotaFallback";
import { currentAgentExecutor, readyAgentExecutors, readyAgentInstallations, installationsOnTarget, quotaBelongsTo, sameExecutor, executorKey as signInKey } from "./agentOptions";
import { useAgentAccounts } from "./agentAccounts";
import { AgentAccountsContext, agentPickerOptions } from "./agentPickerOptions";
import { ComposerQuotaBar } from "./ComposerQuotaBar";
import "./appStatusBar.css";
import { ComposerVoiceInput } from "./ComposerVoiceInput";
import { useVoiceDraft } from "./voiceDraft";
import { setQuotaDisplay, shownDetail, shownFigure, shownPercent, useQuotaDisplay, type QuotaDisplay } from "./quotaDisplay";



const defaultClient: CoreClient = "__TAURI_INTERNALS__" in window ? new TauriCoreClient() : new DemoCoreClient();
const appLogo = new URL("../src-tauri/icons/128x128.png", import.meta.url).href;
const LAST_CONVERSATION_KEY = "dogcodes.conversation.lastViewed.v1";

function executorKey(executor: ExecutorRef | null | undefined): string {
  return executor ? `${executor.providerId}:${executor.installationId ?? "default"}${executor.accountId ? `#${executor.accountId}` : ""}` : "";
}

function executorLabel(executor: ExecutorRef | null): string {
  if (!executor) return t("common.loading");
  return executor.installationId ? `${executor.providerId} (${executor.installationId.slice(0, 10)}…)` : executor.providerId;
}

function projectTarget(snapshot: BootstrapSnapshot | null | undefined, projectId: ProjectId | null | undefined): string | null {
  return snapshot?.projects.find(project => project.projectId === projectId)?.targetId ?? null;
}

function defaultExecutor(snapshot: BootstrapSnapshot, preferences: AgentPreferences, targetId: string | null = null): ExecutorRef {
  const installation = enabledAgents(readyAgentInstallations(installationsOnTarget(snapshot.installations, targetId)), item => item.providerId, preferences)[0];
  return installation ? { providerId: installation.providerId, installationId: installation.installationId } : { providerId: "fake", installationId: null };
}

function ToolActivity({ item, active }: { item: TimelineItem; active: boolean }) {
  const { t } = useI18n();
  const failed = item.kind === "tool.failed";
  const running = active && item.kind === "tool.started";
  return (
    <article className={`tool-activity${running ? " running activity-running" : failed ? "" : " completed"}`}>
      <ActivityIcon kind="tool" />
      <span className="activity-text">{item.text}</span>
      {!failed && <small><span className="activity-text">{t(running ? "app.toolRunning" : item.kind === "tool.started" ? "app.toolUnconfirmed" : "app.toolDone")}</span></small>}
    </article>
  );
}

type DeliveryTone = "delivered" | "queued" | "unconfirmed" | "failed";
const deliveryIcons: Record<DeliveryTone, ReactNode> = {
  delivered: <path d="m3.5 8.5 3 3 6-7" />,
  queued: <><circle cx="8" cy="8" r="5.5" /><path d="M8 5v3.2l2 1.3" /></>,
  unconfirmed: <><circle cx="8" cy="8" r="5.5" /><path d="M8 5v3.5M8 10.8v.2" /></>,
  failed: <><circle cx="8" cy="8" r="5.5" /><path d="m6 6 4 4m0-4-4 4" /></>,
};
/** How a message sent while the agent was working reached it, under the message bubble. */
function DeliveryNote({ tone, children }: { tone: DeliveryTone; children: ReactNode }) {
  return <small className={`message-delivery ${tone}`} role="status">
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{deliveryIcons[tone]}</svg>
    <span>{children}</span>
  </small>;
}

const TimelineEntry = memo(function TimelineEntry({ item, active = false }: { item: TimelineItem; active?: boolean }) {
  const { t, resolvedLanguage } = useI18n();
  const role = timelineItemRole(item.kind);
  const time = item.occurredAt ? new Date(item.occurredAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
  if (role === "tool") return <ToolActivity item={item} active={active} />;
  if (role === "user") {
    const name = item.providerId ? providerLabel(item.providerId, resolvedLanguage) : "Agent";
    let feedback: { tone: DeliveryTone; text: string } | null = null;
    if (item.kind === "followup_queued") feedback = { tone: "queued", text: t("composer.followupQueued", { name }) };
    else if (item.kind === "followup_failed") feedback = { tone: "failed", text: t("composer.followupFailed", { name }) };
    else if (item.kind === "steer_rejected") feedback = { tone: "failed", text: t("composer.steerRejected") };
    else if (item.kind === "steer_unconfirmed") feedback = { tone: "unconfirmed", text: t("composer.steerUnconfirmed") };
    else if (item.itemId.startsWith("steer-")) feedback = { tone: "delivered", text: item.providerId ? t("composer.steerSuccess", { name }) : t("composer.steerAccepted") };
    return (
      <article className="message user-message" data-tooltip={time ? t("app.userMessageTooltip", { time }) : undefined}>
        {item.text && <SentPrompt text={item.text === REVIEW_REPAIR_PROMPT ? t("backendText.reviewRepairPrompt") : item.text === QUOTA_CONTINUE_PROMPT ? t("backendText.quotaContinuePrompt") : item.text} />}
        <SentAttachments items={item.attachments} />
        {feedback && <DeliveryNote tone={feedback.tone}>{feedback.text}</DeliveryNote>}
      </article>
    );
  }
  if (role === "assistant") {
    return (
      <article className="message assistant-message" aria-label={`${providerLabel(item.providerId ?? "dogcodes")}${time ? " · " + time : ""}`}>
        {item.text ? <StreamingMarkdownMessage text={item.text} streaming={active} taskId={item.taskId} /> : <span className="typing">{t("app.generating")}</span>}
      </article>
    );
  }
  return (
    <article className={`message system-message ${item.kind}`}>
      <div className="avatar"><AgentIcon providerId={item.providerId ?? "dogcodes"} /></div>
      <div>
        <header><b>{providerLabel(item.providerId ?? "dogcodes")}</b><time>{time}</time></header>
        <p>{displayBackendText(item.text, resolvedLanguage)}</p>
      </div>
    </article>
  );
});

type ExecutorOption = {
  key: string;
  executor: ExecutorRef;
  quota: QuotaSnapshotView["quota"];
  /** Which managed account this is, shown beside the agent's name. */
  detail?: string | null;
  /** No reading yet, and the first read of its installation has not come back. */
  pending?: boolean;
};

type PreferencesSection = "language" | null;

function readPreference<T extends string>(key: string, fallback: T): T {
  if (typeof window === "undefined") return fallback;
  try {
    const value = window.localStorage.getItem(key);
    return value === null ? fallback : value as T;
  } catch {
    return fallback;
  }
}

function isEnglishLanguage(language: UiLanguage): boolean {
  return language === "en" || (language === "system" && typeof navigator !== "undefined" && navigator.language.startsWith("en"));
}

function isMacPlatform(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
}

function PreferencesIcon({ kind }: { kind: "transcript" | "language" | "theme" | "scale" | "quota" | "notifications" }) {
  return <svg className="preferences-icon" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "transcript" ? <path d="M3 5h14M3 10h9M3 15h12" /> : kind === "language" ? <>
      {/* 文 / A: translation glyph pair. */}
      <path d="M2.5 4.5h8M6.5 2.75V4.5M4.25 4.5c.7 2.9 2.6 5 5.25 6M8.75 4.5c-.6 3.2-2.7 5.6-6 6.9" />
      <path d="m10.5 17.25 3.25-7.5 3.25 7.5M11.6 14.75h4.3" />
    </> : kind === "notifications" ? <>
      <path d="M5 8.25a5 5 0 0 1 10 0c0 4.25 1.75 5.5 1.75 5.5H3.25S5 12.5 5 8.25Z" />
      <path d="M8.5 16.5a1.6 1.6 0 0 0 3 0" />
    </> : kind === "quota" ? <>
      {/* A gauge: a partly filled arc with its needle. */}
      <path d="M3.25 14.5a7 7 0 1 1 13.5 0" />
      <path d="m10 12.25 3-4.25" />
      <circle cx="10" cy="12.5" r=".9" fill="currentColor" stroke="none" />
    </> : kind === "theme" ? <>
      {/* Crescent moon with a small spark. */}
      <path d="M16.25 12.1A6.75 6.75 0 0 1 7.9 3.75a6.75 6.75 0 1 0 8.35 8.35Z" />
      <path d="M14.5 2.75v2.5M13.25 4h2.5" />
    </> : <>
      <circle cx="8.75" cy="8.75" r="5.5" />
      <path d="m12.75 12.75 4.25 4.25M6.5 8.75h4.5M8.75 6.5V11" />
    </>}
  </svg>;
}

function PreferencesMenu({
  client,
  open,
  section,
  language,
  theme,
  scale,
  notifications,
  onNotifications,
  onToggle,
  onSection,
  onLanguage,
  onTheme,
  mode,
  onMode,
  onQuotaDisplay,
  onScale,
  anchorRef,
  popoverRef,
}: {
  client: CoreClient;
  anchorRef: RefObject<HTMLElement | null>;
  popoverRef: RefObject<HTMLDivElement | null>;
  notifications: boolean;
  onNotifications: (enabled: boolean) => void;
  open: boolean;
  section: PreferencesSection;
  language: UiLanguage;
  theme: UiTheme;
  scale: number;
  onToggle: (section: Exclude<PreferencesSection, null>) => void;
  onSection: (section: PreferencesSection) => void;
  onLanguage: (value: UiLanguage) => void;
  onTheme: (value: UiTheme) => void;
  mode: TranscriptMode;
  onMode: (value: TranscriptMode) => void;
  onQuotaDisplay: (value: QuotaDisplay) => void;
  onScale: (value: ScaleAction) => void;
}) {
  const labels = getPreferenceLabels(language);
  const quotaDisplay = useQuotaDisplay();
  const modifier = isMacPlatform() ? "⌘" : "Ctrl";
  const [position, setPosition] = useState<{ left: number; bottom: number; width: number } | null>(null);
  // Float above the rail's gear in the document layer, wide enough for its rows.
  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const anchor = anchorRef.current?.getBoundingClientRect();
      if (!anchor) return;
      const margin = 12;
      const width = Math.min(Math.max(280 * scale / 100, anchor.width), window.innerWidth - margin * 2);
      const bottom = Math.max(margin, window.innerHeight - anchor.top + 6);
      setPosition({
        left: Math.max(margin, Math.min(anchor.left, window.innerWidth - width - margin)),
        bottom,
        width,
      });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open, anchorRef, scale]);
  const submenuRef = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    const menu = popoverRef.current;
    const submenu = submenuRef.current;
    const row = menu?.querySelector<HTMLElement>('[data-section][aria-expanded="true"]');
    if (!open || !menu || !submenu || !row) return;
    // Align the first option with its trigger. A tall language list can extend
    // above the parent menu, but must stay inside the window.
    const place = () => {
      const margin = 12;
      const parent = menu.getBoundingClientRect();
      const { width, height } = submenu.getBoundingClientRect();
      const inset = submenu.clientTop + (submenu.firstElementChild as HTMLElement).offsetTop;
      const top = row.getBoundingClientRect().top - inset;
      const right = parent.right - 1;
      const left = right + width + margin > window.innerWidth && parent.left >= width + margin
        ? parent.left - width + 1 : right;
      submenu.style.left = `${Math.max(margin, Math.min(left, window.innerWidth - width - margin))}px`;
      submenu.style.top = `${Math.max(margin, Math.min(top, window.innerHeight - height - margin))}px`;
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(menu);
    observer.observe(submenu);
    return () => observer.disconnect();
  }, [open, section, position, popoverRef]);
  const lastPointer = useRef<{ x: number; y: number } | null>(null);
  const pendingSection = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(pendingSection.current), []);
  useEffect(() => { if (!open) window.clearTimeout(pendingSection.current); }, [open]);
  if (!open || !position) return null;

  // Hovering a row opens its submenu. While the pointer travels diagonally toward
  // an open submenu it crosses sibling rows; switching then would yank the submenu
  // away, so wait until the pointer pauses or turns away before switching.
  const headingToSubmenu = (x: number, y: number) => {
    const from = lastPointer.current, rect = submenuRef.current?.getBoundingClientRect();
    if (!from || !rect || (from.x > rect.left && from.x < rect.right)) return false;
    const edge = from.x <= rect.left ? rect.left : rect.right;
    const slack = 6;
    const a = from, b = { x: edge, y: rect.top - slack }, c = { x: edge, y: rect.bottom + slack };
    const side = (p: { x: number; y: number }, q: { x: number; y: number }) => (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
    const d1 = side(a, b), d2 = side(b, c), d3 = side(c, a);
    return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
  };
  const trackPointer = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.pointerType === "touch") return;
    const x = event.clientX, y = event.clientY;
    const popover = event.currentTarget;
    let row = event.target as Element | null;
    while (row && row.parentElement !== popover) row = row.parentElement;
    if (row && row === submenuRef.current) window.clearTimeout(pendingSection.current);
    else if (row) {
      const next = ((row as HTMLElement).dataset.section ?? null) as PreferencesSection;
      window.clearTimeout(pendingSection.current);
      if (next !== section) {
        if (section && headingToSubmenu(x, y)) pendingSection.current = window.setTimeout(() => onSection(next), 300);
        else onSection(next);
      }
    }
    lastPointer.current = { x, y };
  };
  // A pointer click lands after hover already opened the row, so it must not toggle it shut.
  const openSection = (next: Exclude<PreferencesSection, null>) => (event: React.MouseEvent) => {
    window.clearTimeout(pendingSection.current);
    if (event.detail === 0) onToggle(next); else onSection(next);
  };

  const transcriptLabel = (key: string) => t("transcript." + key, undefined, resolveLanguage(language));
  const optionMenu = section === "language" ? (
    <div ref={submenuRef} className="preferences-submenu" role="menu" aria-label={labels.language}>
      {SUPPORTED_LANGUAGES.map((item) => (
        <button key={item.id} type="button" role="menuitemradio" aria-checked={language === item.id} onClick={() => onLanguage(item.id)}>
          <span>{item.nativeLabel}</span>{language === item.id && <span aria-hidden="true">✓</span>}
        </button>
      ))}
    </div>
  ) : null;

  return createPortal(
    <div ref={popoverRef} className="preferences-popover" role="menu" onPointerMove={trackPointer} style={position}>
      <button type="button" role="menuitem" data-section="language" aria-haspopup="menu" aria-expanded={section === "language"} className={section === "language" ? "selected" : ""} onClick={openSection("language")}>
        <PreferencesIcon kind="language" /><span>{labels.language}</span><span aria-hidden="true">›</span>
      </button>
      <div className="preferences-inline preferences-transcript" role="group" aria-label={transcriptLabel("label")}>
        <PreferencesIcon kind="transcript" /><span>{transcriptLabel("label")}</span>
        <span className="preferences-segments">
          {transcriptModes.map(value => (
            <button key={value} type="button" role="menuitemradio" aria-checked={mode === value} onClick={() => onMode(value)}>
              {transcriptLabel(value)}
            </button>
          ))}
        </span>
      </div>
      <div className="preferences-inline" role="group" aria-label={labels.theme}>
        <PreferencesIcon kind="theme" /><span>{labels.theme}</span>
        <span className="preferences-segments">
          {([
            ["system", labels.system],
            ["light", labels.light],
            ["dark", labels.dark],
          ] as const).map(([value, label]) => (
            <button key={value} type="button" role="menuitemradio" aria-label={label} data-tooltip={label} aria-checked={theme === value} onClick={() => onTheme(value)}>
              <ThemeOptionIcon kind={value} />
            </button>
          ))}
        </span>
      </div>
      <div className="preferences-inline" role="group" aria-label={labels.scale}>
        <PreferencesIcon kind="scale" /><span>{labels.scale}</span>
        <span className="preferences-segments preferences-stepper">
          <button type="button" role="menuitem" aria-label={labels.zoomOut} data-tooltip={`${labels.zoomOut} (${modifier} −)`} disabled={scale <= MIN_UI_SCALE} onClick={() => onScale("out")}>−</button>
          <button type="button" role="menuitem" aria-label={`${labels.actualSize} (${scale}%)`} data-tooltip={`${labels.actualSize} (${modifier} 0)`} disabled={scale === 100} onClick={() => onScale("reset")}>{scale}%</button>
          <button type="button" role="menuitem" aria-label={labels.zoomIn} data-tooltip={`${labels.zoomIn} (${modifier} +)`} disabled={scale >= MAX_UI_SCALE} onClick={() => onScale("in")}>+</button>
        </span>
      </div>
      <div className="preferences-inline" role="group" aria-label={labels.quotaDisplay}>
        <PreferencesIcon kind="quota" /><span>{labels.quotaDisplay}</span>
        <span className="preferences-segments">
          {([
            ["remaining", labels.remaining, labels.showRemaining],
            ["used", labels.used, labels.showUsed],
          ] as const).map(([value, label, hint]) => (
            <button key={value} type="button" role="menuitemradio" aria-label={hint} aria-checked={quotaDisplay === value} onClick={() => onQuotaDisplay(value)}>{label}</button>
          ))}
        </span>
      </div>
      {isTauri() && <button type="button" role="switch" aria-checked={notifications} aria-label={t("attention.notifications")} className="preferences-switch" onClick={() => onNotifications(!notifications)}>
        <PreferencesIcon kind="notifications" /><span>{t("attention.notifications")}</span><span className="preferences-switch-track" aria-hidden="true"><span /></span>
      </button>}
      <ComputerUseControl client={client} />
      {optionMenu}
    </div>,
    document.body,
  );
}

export function App({ client = defaultClient }: { client?: CoreClient } = {}) {
  const agentPreferences = useAgentPreferences();
  const agentAccounts = useAgentAccounts(client);
  useEffect(() => { traceStartup("app_mounted"); }, []);
  const modelCache = useMemo(() => new ModelCatalogCache((executor, model, taskId, refresh) => client.availableModels ? refresh ? client.availableModels(executor, model, taskId, true) : client.availableModels(executor, model, taskId) : Promise.resolve({models:[],defaultModel:null}), client.catalogRevision ? [] : undefined), [client]);
  const [welcomeOpen, setWelcomeOpen] = useState(() => {
    // Explicitly injected clients are embedded hosts; the default app owns first-run UX.
    if (client !== defaultClient) return false;
    try { return localStorage.getItem("dogcodes.welcome.completed.v1") !== "true"; } catch { return true; }
  });
  const closeWelcome = (executor?: ExecutorRef) => {
    // An explicit first conversation must win over a late last-session restore.
    if (executor && !agentPreferences.disabled.includes(executor.providerId)
      && snapshot?.installations.some(i => !i.targetId && i.status === "ready" && sameExecutor(i, executor))) {
      initialSelectionHandled.current = true;
      createConversation();
      setDraftExecutor(executor);
    }
    try { localStorage.setItem("dogcodes.welcome.completed.v1", "true"); } catch { /* Storage can be disabled. */ }
    setWelcomeOpen(false);
    void refresh();
    refreshQuotas.current();
  };
  const detectAgents = async (providerIds: string[]) => {
    // A failed scan leaves that agent listed as not installed; the others still update.
    await Promise.all(providerIds.map(id => client.scanAgent(id).catch(() => null)));
    await refresh();
    refreshQuotas.current();
  };
  const [botId,setBotId] = useState<string | null>(null);
  const [creatingBot,setCreatingBot] = useState<string | null>(null);
  const createBotTrigger = useRef<HTMLButtonElement>(null);
  const createBotRequest = useMemo(() => botRequest(client, creatingBot), [client, creatingBot]);
  const [botName,setBotName] = useState("DogCodes");
  const [worker, setWorker] = useState<{task:string; flow?:string; bot:string|null; open:boolean}>();
  const [botHeading,setBotHeading] = useState<HTMLDivElement | null>(null);
  const [botTools,setBotTools] = useState<HTMLDivElement | null>(null);
  const [botPage, setBotPage] = useState(0);
  const [deliveryFocus, setDeliveryFocus] = useState<{id:string}>();
  /** A message found by search, for its own bot only. */
  const [botReveal, setBotReveal] = useState<{ botId: string | null; thread: number; sequence: number }>();
  const [githubProject, setGithubProject] = useState<string>();
  const [activeView, setActiveView] = useState<"conversation" | "quota" | "remote" | "lan" | "lanProject" | "github" | "targets" | "workflow">("conversation");
  const shellElement = useRef<HTMLElement>(null);
  const lanNewConversation = useRef<(() => void) | null>(null);
  const [lanProject, setLanProject] = useState<LanProject>();
  const targetsOpened = useRef(false);
  if (activeView === "targets") targetsOpened.current = true;
  /** A host chosen in the project picker on the way to a project; `entry` is null for a new one. */
  const [hostFlow, setHostFlow] = useState<{ entry: TargetEntry | null } | null>(null);
  const [startupError, setStartupError] = useState(false);
  const [snapshot, setSnapshot] = useState<BootstrapSnapshot | null>(null);
  useLayoutEffect(() => snapshot ? bindProjectHosts(snapshot) : undefined, [snapshot]);
  const [selectedTaskId, setSelectedTaskId] = useState<TaskId | null>(null);
  const pendingApprovalResponses = usePendingApprovalResponses(selectedTaskId);
  const cancelGuard = useRef(false);
  const navigationTaskIds = useMemo(() => snapshot?.tasks.map(task => task.taskId) ?? [], [snapshot?.tasks]);
  const navigation = useConversationNavigation(selectedTaskId, navigationTaskIds);
  const [historyCollapsed, setHistoryCollapsed] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => readPreference<"true" | "false">("dogcodes.sidebar.collapsed", "false") === "true");
  const [draftProjectId, setDraftProjectId] = useState<ProjectId | null>(null);
  const [draftExecutor, setDraftExecutor] = useState<ExecutorRef | null>(null);
  const [timeline, setTimeline] = useState<TimelineItem[]>([]);
  const conversationCache = useRef(new Map<TaskId, { items: TimelineItem[]; dirty: boolean }>());
  const timelineStreams = useRef(new Map<TaskId, StreamingTimeline>());
  const streamVersions = useRef(new Map<TaskId, number>());
  const latestTask = useCallback((task: TaskSummary): TaskSummary => {
    const streamVersion = Math.max(task.streamVersion, streamVersions.current.get(task.taskId) ?? 0);
    return streamVersion === task.streamVersion ? task : { ...task, streamVersion };
  }, []);
  const [draft, setDraftValue] = useState("");
  const draftRevision = useRef(0), composerContext = useRef(0);
  const newDraftScope = useRef(`draft:${ulid()}`);
  const setDraft = useCallback((value: string | ((previous: string) => string)) => {
    draftRevision.current++;
    setDraftValue(value);
  }, []);
  const dictate = useVoiceDraft(draft, setDraft);
  const pendingSends = usePendingSubmissions(client);
  const unconfirmedSends = useUnconfirmedSubmissions();
  const blockingPending = (Array.isArray(pendingSends) ? pendingSends : pendingSends.records).filter(record => selectedTaskId
    ? record.task.taskId === selectedTaskId : record.scope === newDraftScope.current);
  const blockingUnconfirmed = unconfirmedSends.records.filter(record => selectedTaskId ? record.taskId === selectedTaskId : record.scope === newDraftScope.current);
  // A send whose outcome is unknown blocks a fresh send of the same draft until it is settled.
  const submissionPending = blockingPending.length > 0 || blockingUnconfirmed.length > 0;
  const attachments = useAttachments(client);
  const clearAttachments = attachments.clear;
  const [permissionSelection,setPermissionSelection] = useState<{key:string;mode:string|null}|null>(null);
  const [newSessionModel, setNewSessionModel] = useState<{ key: string; model: string | null; thinking: string | null } | null>(null);
  const submittedSelections = useRef(new Map<TaskId, typeof newSessionModel>());
  const [sending, setSending] = useState(false);
  const [pendingSubmission, setPendingSubmission] = useState<{scope: string; taskId: TaskId; providerId: string; operationId?: string; acceptedSequence?: number; message: TimelineItem} | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [terminalLoaded, setTerminalLoaded] = useState(false);
  const lanTask = activeView === "lanProject" && lanProject?.task ? lanTaskId(lanProject.key, lanProject.task.id) : null;
  const workspaceTask = lanTask ?? selectedTaskId;
  const [reviewOpen, setReviewOpen] = useConversationReview(workspaceTask);
  const { page: storedPage, select: selectWorkspace } = useWorkspacePage(workspaceTask);
  const workspacePage = !isTauri() && (storedPage === "phone" || storedPage === "browser") ? "changes" : storedPage;
  const closeWorkspace = useRef<(() => void) | null>(null);
  const sidebarWidth = useSidebarWidth();
  const reviewWidth = useReviewWidth(sidebarCollapsed ? 0 : sidebarWidth.width);
  const [reviewFileRequest, setReviewFileRequest] = useState<{ taskId: string; path: string; id: number } | null>(null);
  const reviewWindow = useReviewWindow(selectedTaskId, () => {
    selectWorkspace(rememberedPage(selectedTaskId));
    setReviewOpen(true);
  });
  useWorkspaceReceiver(reviewWindow.detached && activeView === "conversation" && !sending ? selectedTaskId : null, attachments.add);
  const [subagentItemId, setSubagentItemId] = useState<string | null>(null);
  const showAgentPage = useCallback((taskId: string, page: "phone" | "browser") => {
    if (taskId !== selectedTaskId || reviewOpen || reviewWindow.detached || subagentItemId) return;
    selectWorkspace(page);
    setReviewOpen(true);
  }, [reviewOpen, reviewWindow.detached, selectWorkspace, selectedTaskId, setReviewOpen, subagentItemId]);
  const openBrowserPanel = useCallback((id: string) => showAgentPage(id, "browser"), [showAgentPage]);
  const openPhonePanel = useCallback((id: string) => showAgentPage(id, "phone"), [showAgentPage]);
  const openSubagent = useCallback((id: string) => { setSubagentItemId(id); setReviewOpen(false); }, [setReviewOpen]);
  const [editingProject, setEditingProject] = useState<ProjectSummary | null>(null);
  const [projectDialogOpen, setProjectDialogOpen] = useState(false);
  const [projectFilter, setProjectFilterState] = useState<ProjectId | null>(loadProjectFilter);
  const setProjectFilter = useCallback((projectId: ProjectId | null) => { setProjectFilterState(projectId); saveProjectFilter(projectId); }, []);
  const creatingTask = sending && selectedTaskId === null;
  const [error, setError] = useState<string | null>(null);
  const switchBusy = useRef(false);
  const [nextExecutors, setNextExecutors] = useState<Record<string, ExecutorRef>>({});
  const [pendingApprovals, setPendingApprovals] = useState<PendingApproval[]>([]);
  const [quotaState, setQuotaState] = useState<{ taskId: TaskId | null; views: QuotaSnapshotView[] }>({ taskId: null, views: [] });
  // Keep account readings visible on the first render after a switch, but never
  // display the previous conversation's context or token usage in the new one.
  // Installations whose quota has been read at least once since launch, with or without a reading.
  const [quotaSettled, setQuotaSettled] = useState<ReadonlySet<string>>(() => new Set());
  const quotaViews = useMemo(() => quotaState.taskId === selectedTaskId
    ? quotaState.views : quotaState.views.map(accountQuotaReading), [quotaState, selectedTaskId]);
  const agentUpdates = useAgentUpdates(client, installationsOnTarget(snapshot?.installations ?? [], null), setSnapshot);
  const [approving, setApproving] = useState<string | null>(null);
  const [approvalError, setApprovalError] = useState<{ taskId: TaskId; approval: PendingApproval; message: string } | null>(null);
  const approvalBusy = useRef(false);
  const selectedTaskIdRef = useRef<TaskId | null>(null);
  const previousTasks = useRef<TaskSummary[]>([]);
  const initialSelectionHandled = useRef(false);
  const timelineEpoch = useRef(new RequestEpoch());
  const approvalEpoch = useRef(new RequestEpoch());
  const quotaEpoch = useRef(new RequestEpoch());
  const refreshQuotas = useRef<() => void>(() => {});
  const refreshModelCatalog = useRef<() => void>(() => {});
  const refreshAgentStatus = useRef<() => void>(() => {});
  const refreshSessionUsage = useRef<(id: string, provider: string) => void>(() => {});
  const recheckAgent = useRef<(id: string, provider: string) => Promise<void>>(async () => {});
  const [agentRefreshProgress, setAgentRefreshProgress] = useState<AgentRefreshProgress | null>(null);
  const [timelineLoading, setTimelineLoading] = useState(false);
  const [loadedTaskId, setLoadedTaskId] = useState<TaskId | null>(null);
  const [timelineError, setTimelineError] = useState<string | null>(null);
  const [preferencesOpen, setPreferencesOpen] = useState(false);
  const [preferencesSection, setPreferencesSection] = useState<PreferencesSection>(null);
  const [uiLanguage, setUiLanguage] = useState<UiLanguage>(() => readPreference("dogcodes.ui.language", "system"));
  const resolvedLang = resolveLanguage(uiLanguage);
  const fileDrop = useFileDrop({ lang: resolvedLang, disabled: sending, add: attachments.add, insertText: text => setDraft(previous => previous + text) });
  // App renders before its I18nProvider, so switch the shared language here too.
  setGlobalResolvedLanguage(resolvedLang);
  const native = "__TAURI_INTERNALS__" in window;
  useEffect(() => {
    if (!native) return;
    void invoke("desktop_close_labels", { labels: {
      title: t("backgroundService.closeTitle", undefined, resolvedLang),
      warning: t("backgroundService.closeWarning", undefined, resolvedLang),
      confirm: t("backgroundService.closeConfirm", undefined, resolvedLang),
      cancel: t("common.cancel", undefined, resolvedLang),
    } }).catch(() => {});
  }, [native, resolvedLang]);
  const labels = getPreferenceLabels(uiLanguage);
  const [transcriptMode, setTranscriptMode] = useState<TranscriptMode>(() => {
    const stored = readPreference<TranscriptMode>("dogcodes.ui.transcript", "standard");
    return transcriptModes.includes(stored) ? stored : "standard";
  });
  const [uiTheme, setUiTheme] = useState<UiTheme>(() => readPreference("dogcodes.ui.theme", "system"));
  const [uiScale, setUiScale] = useState(() => parseUiScale(readPreference("dogcodes.ui.scale", "100")));
  const preferencesRef = useRef<HTMLDivElement | null>(null);
  const preferencesPopoverRef = useRef<HTMLDivElement | null>(null);
  const newConversationButton = useRef<HTMLButtonElement | null>(null);
  const quotaButton = useRef<HTMLButtonElement | null>(null);
  // Written the way each platform's menus write it: ⌘N on macOS, Ctrl+N elsewhere.
  const shortcutLabel = (key: string) => isMacPlatform() ? `⌘${key}` : `Ctrl+${key}`;
  const shortcutKey = isMacPlatform() ? "Meta" : "Control";

  useEffect(() => {
    const navigate = (event: KeyboardEvent) => {
      const modifier = isMacPlatform() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      if (!modifier || event.altKey || event.shiftKey || event.isComposing || event.defaultPrevented) return;
      const key = event.key.toLowerCase();
      const target = key === "n" ? newConversationButton.current : key === "u" ? quotaButton.current : null;
      if (!target) return;
      event.preventDefault();
      // A shortcut must not dismiss a confirmation or bypass a disabled action.
      if (event.repeat || target.disabled || document.querySelector('dialog[open], [role="dialog"][aria-modal="true"], [role="alertdialog"][aria-modal="true"]')) return;
      target.click();
    };
    window.addEventListener("keydown", navigate, true);
    return () => window.removeEventListener("keydown", navigate, true);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.sidebarCollapsed = String(sidebarCollapsed);
    root.dataset.theme = uiTheme === "system" ? "" : uiTheme;
    root.style.setProperty("--ui-scale", String(uiScale / 100));
    const resolved = resolveLanguage(uiLanguage);
    root.lang = resolved;
    try {
      window.localStorage.setItem("dogcodes.ui.language", uiLanguage);
      window.localStorage.setItem("dogcodes.ui.theme", uiTheme);
      window.localStorage.setItem("dogcodes.ui.transcript", transcriptMode);
      window.localStorage.setItem("dogcodes.ui.scale", String(uiScale));
    } catch {
      // Preferences still apply for the current session when storage is unavailable.
    }
  }, [uiLanguage, uiTheme, uiScale, sidebarCollapsed, transcriptMode]);

  useEffect(() => {
    if (!preferencesOpen) return;
    const close = () => { setPreferencesOpen(false); setPreferencesSection(null); };
    const inside = (target: EventTarget | null) => target instanceof Node
      && (!!preferencesRef.current?.contains(target) || !!preferencesPopoverRef.current?.contains(target));
    // Capture phase: elements that stop propagation (drag regions, rows) still close it.
    const closeOnOutsidePointer = (event: PointerEvent) => { if (!inside(event.target)) close(); };
    // Keyboard focus moving elsewhere also ends the menu.
    const closeOnOutsideFocus = (event: FocusEvent) => { if (!inside(event.target)) close(); };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setPreferencesOpen(false);
      setPreferencesSection(null);
      preferencesRef.current?.querySelector<HTMLButtonElement>(".preferences-trigger")?.focus();
    };
    document.addEventListener("pointerdown", closeOnOutsidePointer, true);
    document.addEventListener("focusin", closeOnOutsideFocus);
    document.addEventListener("keydown", closeOnEscape);
    // Clicking outside the app window (or switching apps) blurs the window.
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("pointerdown", closeOnOutsidePointer, true);
      document.removeEventListener("focusin", closeOnOutsideFocus);
      document.removeEventListener("keydown", closeOnEscape);
      window.removeEventListener("blur", close);
    };
  }, [preferencesOpen]);

  useEffect(() => {
    const changeScale = (event: KeyboardEvent) => {
      const action = scaleShortcut(event);
      if (action) {
        event.preventDefault();
        setUiScale(current => adjustUiScale(current, action));
      }
    };
    window.addEventListener("keydown", changeScale, true);
    return () => window.removeEventListener("keydown", changeScale, true);
  }, []);

  const selectTask = useCallback((taskId: TaskId | null, recordVisit = true) => {
    // Keep the last saved conversation when opening an unsent draft.
    if (taskId) {
      try { window.localStorage.setItem(LAST_CONVERSATION_KEY, taskId); } catch { /* Storage can be disabled. */ }
    }
    if (taskId && recordVisit) navigation.record(taskId);
    changeSelection(selectedTaskIdRef.current, taskId, () => {
      composerContext.current++;
      selectedTaskIdRef.current = taskId;
      timelineEpoch.current.invalidate();
      approvalEpoch.current.invalidate();
      quotaEpoch.current.invalidate();
      const cached = taskId ? conversationCache.current.get(taskId) : undefined;
      setTimeline(cached?.items ?? []);
      if (cached) setLoadedTaskId(taskId);
      setPendingApprovals([]);
      setTimelineLoading(taskId !== null && !cached);
      setTimelineError(null);
      setSelectedTaskId(taskId);
    });
  }, [navigation.record]);

  const loadConversation = useCallback(async (taskId: TaskId, includeApprovals = true) => {
    const isCurrentTimeline = timelineEpoch.current.begin();
    const isCurrentApproval = includeApprovals ? approvalEpoch.current.begin() : () => false;
    let stream = timelineStreams.current.get(taskId);
    if (!stream) { stream = new StreamingTimeline(); timelineStreams.current.set(taskId, stream); }
    const read = client.timelineSnapshot ? stream.beginRead() : null;
    const timelineRequest = client.timelineSnapshot ? client.timelineSnapshot(taskId) : client.timeline(taskId).then(items => ({ items, lastSequence: 0 }));
    // Cursor and items come from one snapshot. Replay only events newer than it.
    await Promise.all([
      timelineRequest.then(result => {
        // Render messages immediately; mounted file cards load their own artifacts.
        if (!isCurrentTimeline()) return;
        const projected = read ? stream.replace(read, result) : { items: result.items, dirty: false };
        conversationCache.current.set(taskId, projected);
        setTimeline(projected.items);
        traceStartup("timeline_ready");
        setTimelineError(null);
      }).catch(() => {
        if (isCurrentTimeline()) setTimelineError(t("app.loadFailed"));
      }).finally(() => {
        if (read) stream.endRead(read);
        if (isCurrentTimeline()) { setLoadedTaskId(taskId); setTimelineLoading(false); }
      }),
      includeApprovals ? client.pendingApprovals(taskId).then(approvals => {
        if (isCurrentApproval()) setPendingApprovals(approvals);
      }).catch(() => { /* Keep the last known approvals on transient failure. */ }) : Promise.resolve(),
    ]);
  }, []);

  const refresh = useCallback(async () => {
    try {
      const next = await client.bootstrap();
      traceStartup("bootstrap_ready");
      const priorTasks = previousTasks.current;
      previousTasks.current = next.tasks;
      setSnapshot({ ...next, tasks: next.tasks.map(task => ({ ...task,
        streamVersion: Math.max(task.streamVersion, streamVersions.current.get(task.taskId) ?? 0) })) });
      const visibleIds = new Set(next.tasks.map(task => task.taskId));
      for (const id of conversationCache.current.keys()) {
        if (!visibleIds.has(id)) { conversationCache.current.delete(id); timelineStreams.current.delete(id); streamVersions.current.delete(id); }
      }
      const currentId = selectedTaskIdRef.current;
      if (currentId && !next.tasks.some(task => task.taskId === currentId)) {
        const deleted = priorTasks.find(task => task.taskId === currentId);
        const available = [...next.tasks].reverse();
        const replacement = available.find(task => task.projectId === deleted?.projectId) ?? available[0];
        if (!replacement && deleted) { setDraftProjectId(deleted.projectId); setDraftExecutor(deleted.preferredExecutor); }
        selectTask(replacement?.taskId ?? null);
        setActiveView("conversation"); setSubagentItemId(null);
      }
      setStartupError(false);
      if (!initialSelectionHandled.current) {
        initialSelectionHandled.current = true;
        const lastViewed = readPreference<string>(LAST_CONVERSATION_KEY, "");
        const restoredTask = next.tasks.find(task => task.taskId === lastViewed);
        selectTask(restoredTask?.taskId ?? next.tasks[0]?.taskId ?? null);
      }
    } catch {
      setStartupError(true);
      setError(t("app.updateUnavailable"));
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Quota snapshots change slowly; a 30s poll plus per-turn refreshes keep
  // the ring and panel honest without hammering the drivers.
  useEffect(() => {
    let active = true;
    setAgentRefreshProgress(null);
    const reader = createQuotaRefresh(client, selectedTaskId, view => {
      if (selectedTaskIdRef.current !== selectedTaskId) return;
      setQuotaState(previous => {
        const views = previous.taskId === selectedTaskId ? previous.views : previous.views.map(accountQuotaReading);
        const matches = (old: QuotaSnapshotView) => old.providerId === view.providerId && old.installationId === view.installationId && (old.accountId ?? null) === (view.accountId ?? null);
        return { taskId: selectedTaskId, views: views.some(matches) ? views.map(old => matches(old) ? view : old) : [...views, view] };
      });
    }, setAgentRefreshProgress, async installation => {
      const { providerId, installationId, version, status } = installation;
      await Promise.all([
        agentUpdates.check(installationId, true),
        status === "ready" && client.availableModels
          ? modelCache.get({ providerId, installationId }, version ?? null, true) : undefined,
      ]);
    }, installationId => setQuotaSettled(previous => previous.has(installationId) ? previous : new Set(previous).add(installationId)));
    refreshAgentStatus.current = () => { void reader.refreshNow().then(() => { if (active) void refresh(); }); };
    refreshSessionUsage.current = (id, provider) => { void reader.refreshInstallation(id, provider); };
    recheckAgent.current = (id, provider) => reader.recheckInstallation(id, provider).then(() => { if (active) return refresh(); });
    const load = () => { void reader.refresh().catch(() => {}); };
    refreshQuotas.current = load;
    let unlisten: (() => void) | undefined;
    void client.onQuotaProviderReady?.(load).then(stop => {
      if (active) { unlisten = stop; load(); } else stop();
    }).catch(() => {});
    load();
    const timer = setInterval(load, 30_000);
    return () => {
      active = false;
      reader.dispose();
      unlisten?.();
      refreshQuotas.current = () => {};
      refreshAgentStatus.current = () => {};
      refreshSessionUsage.current = () => {};
      recheckAgent.current = async () => {};
      quotaEpoch.current.invalidate();
      clearInterval(timer);
    };
  }, [selectedTaskId]);

  useEffect(() => {
    selectedTaskIdRef.current = selectedTaskId;
    if (!selectedTaskId) return;
    const cached = conversationCache.current.get(selectedTaskId);
    if (cached) {
      setTimeline(cached.items); setLoadedTaskId(selectedTaskId); setTimelineLoading(false); setTimelineError(null);
    } else { setTimeline([]); setTimelineLoading(true); }
    if (!cached || cached.dirty) void loadConversation(selectedTaskId);
    else {
      const isCurrent = approvalEpoch.current.begin();
      void client.pendingApprovals(selectedTaskId).then(items => { if (isCurrent()) setPendingApprovals(items); }).catch(() => {});
    }
    return () => {
      timelineEpoch.current.invalidate();
      approvalEpoch.current.invalidate();
    };
  }, [selectedTaskId, loadConversation]);

  const { attention, onEvent: onAttentionEvent, notifications, setNotifications } = useConversationAttention({ client, tasks: snapshot?.tasks, viewingTaskId: activeView === "conversation" ? selectedTaskId : null, onOpen: taskId => selectHistoryTask(taskId), onOpenWorkflow: id => {
    void client.workflow?.<string | null>({ type: "workflow_owner", id }).then(owner => {
      setCreatingBot(null); setBotId(owner); setDeliveryFocus({id}); setActiveView("workflow");
    }).catch(() => setActiveView("workflow"));
  } });
  const conversationRun = useMemo(() => snapshot?.tasks.find(task => task.taskId === selectedTaskId)?.activePrimaryRun, [snapshot?.tasks, selectedTaskId]);
  const awaitingApproval = pendingApprovals.some(approval => approval.turnId === conversationRun?.turnId);
  const conversationStatus = `${conversationRun?.turnId ?? ""}:${conversationRun?.state ?? ""}:${awaitingApproval}:${pendingSubmission?.taskId === selectedTaskId ? pendingSubmission.providerId : ""}`;

  const subscriptionReady = snapshot !== null;
  useEffect(() => {
    if (!subscriptionReady || !snapshot) return;
    let disposed = false;
    let unsubscribe: (() => void) | undefined;
    let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
    let processing = Promise.resolve();
    let projectionTimer: ReturnType<typeof setTimeout> | undefined;
    let projectionBusy = false, projectionDirty = false, globalDirty = false;
    let frameTimer: ReturnType<typeof setTimeout> | undefined;
    const pendingStreams = new Set<TaskId>();
    const requestFrame = () => {
      if (frameTimer || disposed) return;
      frameTimer = setTimeout(() => {
        frameTimer = undefined;
        if (disposed) return;
        for (const taskId of pendingStreams) {
          const stream = timelineStreams.current.get(taskId);
          if (!stream) continue;
          const result = stream.flush();
          const cached = conversationCache.current.get(taskId);
          if (cached) {
            if (result.items) cached.items = result.items;
            cached.dirty ||= result.dirty;
          }
          if (taskId === selectedTaskIdRef.current) {
            if (cached) setTimeline(cached.items);
            if (result.dirty) requestProjection(false);
          }
        }
        pendingStreams.clear();
      }, 16);
    };
    const requestProjection = (global = true) => {
      projectionDirty = true; globalDirty ||= global;
      if (projectionBusy || projectionTimer || disposed) return;
      projectionTimer = setTimeout(() => {
        const refreshGlobal = globalDirty;
        projectionTimer = undefined; projectionBusy = true; projectionDirty = false; globalDirty = false;
        void refreshFromProjection(refreshGlobal).catch(() => { if (!disposed) setError(t("app.updateFailed")); })
          .finally(() => { projectionBusy = false; if (projectionDirty && !disposed) requestProjection(false); });
      }, 40);
    };
    const cursor = new OrderedEventCursor(snapshot.lastSequence);
    const refreshFromProjection = async (global: boolean) => {
      if (global) await refresh();
      if (disposed) return;
      const taskId = selectedTaskIdRef.current;
      if (taskId) {
        if (global) refreshQuotas.current();
        await loadConversation(taskId, global);
      }
    };
    const applyEvent = (event: import("@dogcodes/protocol").EventEnvelope) => {
      if (event.eventType === "task.deleted") window.dispatchEvent(new Event("dogcodes:task-deleted"));
      onAttentionEvent(event);
      const taskId = event.stream.streamType === "task" ? event.stream.streamId as TaskId : null;
      if (taskId && event.eventType === "turn.queued" && event.causationId) {
        setPendingSubmission(current => current?.operationId === event.causationId
          ? { ...current, acceptedSequence: event.sequence, taskId } : current);
      }
      const failure = event.payload as { failureKind?: string };
      if (event.eventType === "turn.failed" && taskId === selectedTaskIdRef.current && failure?.failureKind === "model_unavailable") {
        refreshModelCatalog.current();
      }
      if (event.eventType === "turn.failed" && taskId && taskId === selectedTaskIdRef.current && ["selection_rejected", "selection_unverifiable"].includes(failure?.failureKind ?? "")) {
        const submitted = submittedSelections.current.get(taskId);
        setNewSessionModel(current => current === submitted ? null : current);
        submittedSelections.current.delete(taskId);
      }
      const stream = taskId ? timelineStreams.current.get(taskId) : undefined;
      const applied = client.timelineSnapshot && stream?.receive(event);
      const cached = taskId ? conversationCache.current.get(taskId) : undefined;
      if (taskId) streamVersions.current.set(taskId, Math.max(streamVersions.current.get(taskId) ?? 0, event.streamVersion));
      if (["usage.request_recorded", "turn.first_output", "turn.usage_recorded"].includes(event.eventType)) {
        if (cached) cached.dirty = true;
        return; // The terminal projection loads frozen statistics; no per-request global refresh.
      }
      if (client.timelineSnapshot && isTimelineDelta(event)) {
        if (!applied && cached) cached.dirty = true;
        if (taskId && stream) { pendingStreams.add(taskId); requestFrame(); }
        const data = (event.payload as { data?: { type?: string; status?: string } })?.data;
        // Clients without a dedicated live preview still read it from the snapshot.
        if (taskId === selectedTaskIdRef.current && (!applied || (!client.liveThoughtPreview && data?.type === "thought" && data.status === "running"))) requestProjection(false);
      } else {
        if (cached) cached.dirty = true;
        if (!client.timelineSnapshot) for (const entry of conversationCache.current.values()) entry.dirty = true;
        requestProjection();
      }
    };
    // A retryable stream error means the backend pump has stopped; the only
    // way to keep receiving ordered events is to subscribe again from the
    // last applied sequence. Duplicates are dropped by the cursor.
    const scheduleResubscribe = (delay: number) => {
      if (disposed) return;
      reconnectTimer = setTimeout(() => {
        if (disposed) return;
        unsubscribe?.();
        unsubscribe = undefined;
        void client.subscribe(cursor.lastSequence, handleMessage).then((stop) => {
          if (disposed) {
            stop();
            return;
          }
          unsubscribe = stop;
          setError(null);
        }).catch(() => scheduleResubscribe(Math.min(delay * 2, 8_000)));
      }, delay);
    };
    const handleMessage = (message: EventStreamMessage) => {
      processing = processing.then(async () => {
        if (disposed) return;
        if (message.type === "error") {
          setError(t("app.connectionInterrupted"));
          if (message.data.retryable) scheduleResubscribe(500);
          return;
        }
        if (message.type !== "event") return;
        const result = cursor.accept(message.data);
        if (result === "duplicate") return;
        if (result === "gap") {
          const missing = await client.syncEvents(cursor.lastSequence);
          for (const event of missing) {
            const recovered = cursor.accept(event);
            if (recovered === "gap") throw new Error(t("app.eventGap"));
            if (recovered === "applied") applyEvent(event);
          }
          const retried = cursor.accept(message.data);
          if (retried === "gap") throw new Error(t("app.eventGap"));
          if (retried === "applied") applyEvent(message.data);
        } else applyEvent(message.data);
      }).catch((cause) => {
        if (!disposed) setError(t("app.syncUnavailable"));
      });
    };

    void client.subscribe(cursor.lastSequence, handleMessage).then((stop) => {
      if (disposed) stop();
      else unsubscribe = stop;
    }).catch((cause) => {
      if (!disposed) setError(t("app.updatesUnavailable"));
    });
    return () => {
      disposed = true;
      if (reconnectTimer) clearTimeout(reconnectTimer);
      if (projectionTimer) clearTimeout(projectionTimer);
      if (frameTimer) clearTimeout(frameTimer);
      unsubscribe?.();
    };
    // Re-subscribe only when bootstrap changes from unavailable to available.
    // Projection refreshes must not reset the sequence cursor.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [subscriptionReady, refresh, loadConversation]);

  const selectedTask = useMemo(
    () => {
      // This draft summary is only a view model; its ID must never reach task APIs.
      if (!selectedTaskId && snapshot) {
        const project = snapshot.projects.find(project => project.projectId === draftProjectId)
          ?? snapshot.projects.find(project => project.displayName === SCRATCH_PROJECT_NAME) ?? snapshot.projects[0];
        if (!project) return null;
        const scoped = installationsOnTarget(snapshot.installations, project.targetId);
        const usableDraft = draftExecutor && !agentPreferences.disabled.includes(draftExecutor.providerId)
          && scoped.some(installation => installation.providerId === draftExecutor.providerId);
        return { taskId: "tsk_draft" as TaskId, projectId: project.projectId, title: UNTITLED_TASK_TITLE,
          preferredExecutor: currentAgentExecutor((usableDraft ? draftExecutor : defaultExecutor(snapshot, agentPreferences, project.targetId ?? null)), scoped), activePrimaryRun: null, streamVersion: 0 };
      }
      const task = snapshot?.tasks.find((item) => item.taskId === selectedTaskId);
      if (!task) return null;
      const preferredExecutor = nextExecutors[task.taskId] ?? task.preferredExecutor;
      // Reloaded tasks and Fast Refresh state can retain a replaced installation.
      // Resolve all composer controls together, while preserving an in-flight run.
      return { ...task, preferredExecutor: task.activePrimaryRun ? preferredExecutor
        : currentAgentExecutor(preferredExecutor, installationsOnTarget(snapshot!.installations, projectTarget(snapshot, task.projectId))) };
    },
    [selectedTaskId, snapshot, nextExecutors, draftProjectId, draftExecutor, agentPreferences],
  );

  useEffect(() => {
    if (!worker?.open || worker.task !== selectedTaskId || activeView !== "conversation") return;
    selectWorkspace("changes");
    setReviewOpen(true);
    setWorker({ ...worker, open:false });
  }, [worker, selectedTaskId, activeView, selectWorkspace, setReviewOpen]);
  const selectedProjectTarget = projectTarget(snapshot, selectedTask?.projectId);
  const phoneAvailable = isTauri() && Boolean(selectedTaskId);
  const workspaceOpen = reviewOpen && (!!lanTask || (activeView === "conversation" && !reviewWindow.detached));
  const phoneOpen = !lanTask && workspaceOpen && phoneAvailable && workspacePage === "phone";
  const phoneNotice = useRef<{ task: string; revision: number } | null>(null);
  const watchingPhone = phoneAvailable && activeView === "conversation";
  const activePhoneTurn = watchingPhone && Boolean(selectedTask?.activePrimaryRun);
  useEffect(() => {
    if (!watchingPhone || !selectedTaskId) return;
    const task = selectedTaskId;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refreshPhone() {
      try {
        const state = await phoneCall<DeviceState>(task, { type: "status" });
        if (!disposed) {
          const previous = phoneNotice.current;
          const last = previous?.task === task ? previous.revision : state.agentOpen;
          phoneNotice.current = { task, revision: state.agentOpen };
          if (state.selected && state.agentOpen > last) openPhonePanel(task);
        }
      } catch { /* Device support may be unavailable while the service restarts. */ }
      if (!disposed) timer = setTimeout(refreshPhone, activePhoneTurn ? 550 : 3000);
    }
    void refreshPhone();
    return () => { disposed = true; clearTimeout(timer); };
  }, [watchingPhone, selectedTaskId, activePhoneTurn, openPhonePanel]);

  const browserTask = activeView === "conversation" && isTauri() ? selectedTaskId : null;
  const browserOpen = !lanTask && workspaceOpen && !!browserTask && workspacePage === "browser";
  const pendingExecutors = useMemo(() => snapshot
    ? Object.fromEntries(Object.entries(nextExecutors).map(([taskId, executor]) => [taskId, currentAgentExecutor(executor, installationsOnTarget(snapshot.installations, projectTarget(snapshot, snapshot.tasks.find(task => task.taskId === taskId)?.projectId)))]))
    : {}, [nextExecutors, snapshot]);
  const executorOptions = useMemo(() => {
    const onTarget = installationsOnTarget(snapshot?.installations ?? [], selectedProjectTarget);
    const executors = enabledAgents(readyAgentExecutors(onTarget, agentAccounts.accounts.filter(account => account.ready)),
      item => item.providerId, agentPreferences);
    return agentPickerOptions(executors, agentAccounts, quotaViews, t("agentUi.defaultAccount", undefined, resolvedLang),
      t("agentUi.unnamedAccount", undefined, resolvedLang)).map(option => ({
        ...option, key: executorKey(option.executor),
        pending: !option.quota && !quotaSettled.has(option.executor.installationId ?? ""),
      }));
  }, [snapshot?.installations, selectedProjectTarget, quotaViews, quotaSettled, agentPreferences, agentAccounts, resolvedLang]);


  const selectedMapping = snapshot?.sessionMaps.find(mapping => mapping.taskId === selectedTask?.taskId
    && sameExecutor(mapping.executor, selectedTask?.preferredExecutor));
  const modelReadyIds = useModelReadyExecutors(client);
  useCatalogWarmup(client, modelCache, snapshot?.installations ?? [], modelReadyIds);
  const modelVersion = snapshot?.installations.find(i=>i.installationId===selectedTask?.preferredExecutor.installationId)?.version ?? null;
  const selectedModelReady = !client.modelReadyExecutors || modelReadyIds.includes(signInKey(selectedTask?.preferredExecutor));
  const modelSelectionKey = `${selectedTask?.taskId}:${signInKey(selectedTask?.preferredExecutor)}`;
  const pendingModel = newSessionModel?.key === modelSelectionKey ? newSessionModel : null;
  const activeModel = pendingModel ? pendingModel.model : selectedMapping?.model ?? null;
  const activeThinking = pendingModel ? pendingModel.thinking : selectedMapping?.thinking ?? null;
  const modelCatalog = useModelCatalog(modelCache, selectedTask?.preferredExecutor, modelVersion,
    selectedTaskId ?? undefined, activeModel, selectedModelReady, !!selectedTask?.activePrimaryRun);
  const { catalog: nativeModels, loading: modelLoading, error: modelError } = modelCatalog;
  const modelSelectionBlocked = !!client.availableModels && selectedTask?.preferredExecutor.providerId !== "fake"
    && (modelLoading || (!!modelError && !modelCatalog.hasCatalog) || !activeModel);
  useEffect(() => {
    const providerId = selectedTask?.preferredExecutor.providerId;
    if (activeModel || !providerId || providerId === "fake") return;
    // Seeds only conversations without a saved model: the Agent's last pick when still offered, else the first model.
    const initial = initialModelChoice(providerId, nativeModels.models);
    if (!initial) return;
    setNewSessionModel(current => current?.key === modelSelectionKey && current.model ? current
      : { key: modelSelectionKey, ...initial });
  }, [activeModel, modelSelectionKey, nativeModels.models, selectedTask?.preferredExecutor.providerId]);
  useEffect(() => { refreshModelCatalog.current = modelCatalog.refresh; }, [modelCatalog.refresh]);
  const permissionKey = selectedTask ? `${selectedTask.taskId}:${selectedTask.preferredExecutor.providerId}:${selectedTask.preferredExecutor.installationId}` : "";
  const permissionPicker = selectedTask ? <PermissionPicker key={permissionKey} version={modelVersion} client={client} executor={selectedTask.preferredExecutor} taskId={selectedTaskId ?? undefined}
    run={selectedTask.activePrimaryRun} disabled={sending} onChange={mode=>setPermissionSelection({key:permissionKey,mode})} /> : null;
  // Display legacy XHigh choices in the effort menu while keeping the saved native session selection.
  const displayedModelChoice = activeModel ? normalizeLegacyModelChoice(selectedTask?.preferredExecutor.providerId, nativeModels.models,
    { model: activeModel, thinking: activeThinking }) : null;
  // One control picks the agent, its model and the reasoning effort together.
  const modelPicker = selectedTask ? <ComposerModelPicker
    options={executorOptions} current={selectedTask.preferredExecutor}
    currentDetail={executorOptions.find(option => sameExecutor(option.executor, selectedTask.preferredExecutor))?.detail ?? null}
    catalog={nativeModels} model={displayedModelChoice?.model ?? activeModel} thinking={displayedModelChoice?.thinking ?? activeThinking}
    loading={modelLoading} refreshing={modelCatalog.refreshing} error={modelError} disabled={sending}
    modelCache={modelCache}
    versionOf={executor => snapshot?.installations.find(installation => installation.installationId === executor.installationId)?.version ?? null}
    onRetry={modelCatalog.refresh} onOpen={modelCatalog.check} refreshDisabled={!!selectedTask.activePrimaryRun}
    onSelectAgent={executor => switchAgent(executor)}
    onChoose={(executor, model, thinking) => {
      rememberModel(executor.providerId, model, thinking);
      if (sameExecutor(executor, selectedTask.preferredExecutor)) { setNewSessionModel({ key: modelSelectionKey, model, thinking }); return; }
      switchAgent(executor);
      setNewSessionModel({ key: `${selectedTask.taskId}:${signInKey(executor)}`, model, thinking });
    }} /> : null;

  const selectedQuota = useMemo(() => {
    if (!selectedTask) return null;
    const executor = selectedTask.preferredExecutor;
    const quota = (
      quotaViews.find(view => quotaBelongsTo(view, executor))?.quota ?? null
    );
    return executor.providerId === "antigravity" ? antigravityQuotaForModel(quota, activeModel) : quota;
  }, [quotaViews, selectedTask, activeModel]);
  const antigravityModels = useMemo(() => {
    const models: Record<string, string | null> = {};
    const taskId = selectedTask?.taskId;
    if (!taskId) return models;
    for (const mapping of snapshot?.sessionMaps ?? []) {
      if (mapping.taskId === taskId && mapping.executor.providerId === "antigravity" && mapping.executor.installationId)
        models[mapping.executor.installationId] = mapping.model;
    }
    const current = selectedTask?.preferredExecutor;
    if (current?.providerId === "antigravity" && current.installationId) models[current.installationId] = activeModel;
    return models;
  }, [snapshot?.sessionMaps, selectedTask, activeModel]);
  useEffect(() => {
    const executor = selectedTask?.preferredExecutor;
    if (!selectedTask?.activePrimaryRun || !executor?.installationId) return;
    const timer = setInterval(() => refreshSessionUsage.current(executor.installationId!, executor.providerId), 5_000);
    return () => clearInterval(timer);
  }, [selectedTask?.taskId, !!selectedTask?.activePrimaryRun, selectedTask?.preferredExecutor.installationId, selectedTask?.preferredExecutor.providerId]);
  // Acceptance assigns the real task ID before bootstrap can select it. Keep
  // the prompt attached to its draft throughout that handoff, including slow
  // refreshes, without carrying it into a later draft with a different scope.
  const selectedSubmission = pendingSubmission && (pendingSubmission.taskId === selectedTask?.taskId
    || (!selectedTaskId && pendingSubmission.scope === newDraftScope.current)) ? pendingSubmission : null;
  const submittedMessage = selectedSubmission ? timeline.find(item => item.taskId === selectedSubmission.taskId
    && item.kind === "user_message" && item.sequence === selectedSubmission.acceptedSequence) : undefined;
  // Keep the local prompt until the canonical timeline catches up, even if the
  // submit acknowledgement arrives before the subscription's projection refresh.
  const displayedTimeline = useMemo(() => selectedSubmission && !submittedMessage
    ? [...timeline, { ...selectedSubmission.message, taskId: selectedSubmission.taskId }]
    : timeline, [timeline, selectedSubmission, submittedMessage]);
  useEffect(() => {
    if (!sending && submittedMessage) setPendingSubmission(null);
  }, [sending, submittedMessage]);
  const visibleTimeline = useMemo(() => displayedTimeline.filter(item =>
    item.kind !== "handoff" && item.kind !== "reconciliation"), [displayedTimeline]);
  const latestUserMessageId = useMemo(() => {
    for (let index = displayedTimeline.length - 1; index >= 0; index -= 1) {
      if (displayedTimeline[index].kind === "user_message") return displayedTimeline[index].itemId;
    }
    return undefined;
  }, [displayedTimeline]);
  const withMentions = useMentionTimeline(selectedTaskId ?? newDraftScope.current, selectedTask?.taskId ?? "tsk_draft", visibleTimeline);
  const conversationReady = (displayedTimeline.length > 0 || withMentions.length > 0)
    && (!selectedTaskId || Boolean(selectedSubmission) || loadedTaskId === selectedTaskId);
  const conversationLoader = useLoadingVisibility(!conversationReady && !!selectedTaskId && (timelineLoading || loadedTaskId !== selectedTaskId));
  // A loader that has appeared stays briefly, so it never flashes just before the conversation.
  const showConversation = conversationReady && !conversationLoader.lingering;
  const pendingAgent: PendingAgent | undefined = conversationRun
    ? (!awaitingApproval && ["queued", "starting", "running"].includes(conversationRun.state)
      ? { providerId: conversationRun.executor.providerId, turnId: conversationRun.turnId, connecting: conversationRun.state !== "running" } : undefined)
    : selectedSubmission
      ? { providerId: selectedSubmission.providerId, turnId: submittedMessage?.turnId ?? undefined, connecting: true }
      : undefined;
  const selectedTurnQuotaExhausted = useMemo(
    () => latestTurnQuotaExhausted(timeline, selectedTask?.preferredExecutor.providerId),
    [selectedTask?.preferredExecutor.providerId, timeline],
  );
  const [quotaClock, setQuotaClock] = useState(0);
  useEffect(() => {
    // Re-evaluate the quota notice at reset/TTL boundaries even if native polling hangs.
    const now = Date.now();
    const deadlines = quotaViews.flatMap(view => view.quota ? [
      view.quota.staleAfterUnixMs,
      ...view.quota.windows.flatMap(window => window.resetsAtUnix == null ? [] : [window.resetsAtUnix * 1000]),
    ] : []).filter(deadline => Number.isFinite(deadline) && deadline > now);
    if (!deadlines.length) return;
    const timer = setTimeout(() => setQuotaClock(value => value + 1), Math.min(Math.min(...deadlines) - now + 1, 2_147_483_647));
    return () => clearTimeout(timer);
  }, [quotaViews, quotaClock]);
  const selectedInstallation = snapshot?.installations.find(
    (installation) => installation.installationId === selectedTask?.preferredExecutor.installationId,
  );

  const selectedProject = snapshot?.projects.find((project) => project.projectId === selectedTask?.projectId) ?? null;
  const workerDirectory = selectedTask && "workingDirectory" in selectedTask && !selectedProjectTarget &&
    selectedProject && selectedProject.displayName !== SCRATCH_PROJECT_NAME ? selectedTask.workingDirectory : null;
  const preferredExecutor = selectedTask?.preferredExecutor ?? (snapshot ? defaultExecutor(snapshot, agentPreferences, selectedProjectTarget) : null);
  const readyAgentCount = executorOptions.length;


  const createConversation = useCallback((projectId?: ProjectId) => {
    if (!snapshot || sending || switchBusy.current) return;
    newDraftScope.current = `draft:${ulid()}`;
    composerContext.current++;
    setDraftProjectId(projectId ?? snapshot.projects.find(project => project.displayName === SCRATCH_PROJECT_NAME)?.projectId ?? null);
    setDraftExecutor(selectedTask?.preferredExecutor ?? defaultExecutor(snapshot, agentPreferences, projectTarget(snapshot, projectId)));
    selectTask(null);
    setSubagentItemId(null);
    setError(null);
    if (!projectId) { setDraft(""); clearAttachments(); }
    setActiveView("conversation");
  }, [snapshot, sending, selectedTask?.preferredExecutor, agentPreferences, selectTask, clearAttachments]);
  const createProjectConversation = useCallback((project: ProjectSummary) => {
    if (sending || creatingTask || switchBusy.current) return;
    createConversation(project.projectId);
    setDraft("");
    clearAttachments();
  }, [sending, creatingTask, createConversation, clearAttachments]);

  // A filter on a project that is gone shows nothing; drop it once the projects are known.
  const filteredProject = snapshot?.projects.find(project => project.projectId === projectFilter) ?? null;
  useEffect(() => { if (snapshot && projectFilter && !filteredProject) setProjectFilter(null); }, [snapshot, projectFilter, filteredProject, setProjectFilter]);
  const listedTasks = useMemo(() => snapshot && filteredProject ? tasksInProject(snapshot.tasks, filteredProject.projectId) : snapshot?.tasks ?? [], [snapshot, filteredProject]);
  // A new conversation starts in the project being looked at: the filtered one, else that of the
  // open conversation, else in no project. The welcome page's project picker can still change it.
  const startConversation = useCallback(() => {
    if (activeView === "lanProject") {
      lanNewConversation.current?.();
      return;
    }
    const projectId = filteredProject?.projectId ?? selectedTask?.projectId;
    const project = snapshot?.projects.find(item => item.projectId === projectId && item.displayName !== SCRATCH_PROJECT_NAME);
    if (project) createProjectConversation(project); else createConversation();
  }, [activeView, filteredProject, selectedTask?.projectId, snapshot, createProjectConversation, createConversation]);
  const openProjectFolder = useCallback(() => {
    if (creatingTask || switchBusy.current) return;
    setProjectDialogOpen(true);
  }, [creatingTask]);
  const sidebarProjectMenu = useMemo(() => ({
    projects: snapshot?.projects ?? [],
    filter: filteredProject?.projectId ?? null,
    onFilter: setProjectFilter,
    onGithub: client.workflow ? (id:string)=>{setGithubProject(id); setActiveView("github")} : undefined,
    onOpenFolder: openProjectFolder,
    onChooseHost: isTauri() ? (entry: TargetEntry) => setHostFlow({ entry }) : undefined,
    onNewHost: isTauri() ? () => setHostFlow({ entry: null }) : undefined,
  }), [client.workflow,snapshot?.projects, filteredProject?.projectId, setProjectFilter, openProjectFolder]);
  const selectHistoryTask = useCallback((taskId: TaskId) => { selectTask(taskId); setActiveView("conversation"); }, [selectTask]);
  const [searchReveal, setSearchReveal] = useState<{ taskId: TaskId; itemId: string; turnId: string | null } | null>(null);
  const openSearchResult = useCallback((taskId: TaskId, message?: { itemId: string; turnId: string | null }) => {
    selectHistoryTask(taskId);
    setSubagentItemId(null);
    setSearchReveal(message ? { taskId, ...message } : null);
  }, [selectHistoryTask]);
  const openBotSearchResult = useCallback((chat: { botId: string | null; name: string; thread: number; sequence: number }) => {
    setCreatingBot(null); setDeliveryFocus(undefined); setBotId(chat.botId); setBotName(chat.name);
    setBotReveal({ botId: chat.botId, thread: chat.thread, sequence: chat.sequence });
    setActiveView("workflow");
  }, []);
  useEffect(() => {
    const show = (event: Event) => openBotSearchResult((event as CustomEvent).detail);
    window.addEventListener("dogcodes:open-bot-exchange", show);
    return () => window.removeEventListener("dogcodes:open-bot-exchange", show);
  }, [openBotSearchResult]);
  const [botCommand, setBotCommand] = useState<{ botId: string | null; kind: "chat" | "memory" }>();
  const runBotCommand = (bot: Identity, kind: "chat" | "memory") => {
    setBotReveal(undefined); setCreatingBot(null); setDeliveryFocus(undefined);
    setBotId(bot.id); setBotName(bot.name); setBotCommand({ botId: bot.id, kind }); setActiveView("workflow");
  };
  const finishBotReveal = useCallback(() => setBotReveal(undefined), []);
  useEffect(() => {
    if (!searchReveal || searchReveal.taskId !== selectedTaskId || loadedTaskId !== selectedTaskId) return;
    return revealTimelineItem(searchReveal.itemId, searchReveal.turnId, () => setSearchReveal(null));
  }, [searchReveal, selectedTaskId, loadedTaskId]);
  const activeReviewTasks = useMemo(() => snapshot?.companion.workspaces.filter(row => row.secondaryAgentCount > 0).map(row => row.taskId) ?? [], [snapshot?.companion.workspaces]);
  const deleteHistoryTask = useCallback(async (task: TaskSummary) => {
    const latest = (await client.bootstrap()).tasks.find(candidate => candidate.taskId === task.taskId);
    await client.deleteTask!(latestTask(latest ?? task));
    await refresh();
  }, [client, latestTask, refresh]);
  const renameHistoryTask = useCallback(async (task: TaskSummary, title: string) => {
    const latest = (await client.bootstrap()).tasks.find(candidate => candidate.taskId === task.taskId);
    if (!latest) throw new Error(t("app.taskMissing"));
    await client.renameTask!(latestTask(latest), title);
    await refresh();
  }, [client, latestTask, refresh]);

  useStuckSubmissionCleanup({ client, busy: sending, pending: blockingPending, unconfirmed: blockingUnconfirmed,
    onSettled: (result, operationId) => {
      setPendingSubmission(current => current?.operationId === operationId
        ? result.status === "submitted" ? { ...current, taskId: result.taskId, acceptedSequence: result.sequence } : null : current);
      void refresh();
      if (result.status === "submitted" && selectedTaskIdRef.current === result.taskId) void loadConversation(result.taskId);
    },
    onRestore: (prompt, origin) => {
      const same = selectedTaskIdRef.current ? origin.taskId === selectedTaskIdRef.current : origin.scope === newDraftScope.current;
      if (same) setDraft(current => current.trim() ? `${prompt}\n\n${current}` : prompt);
    },
    onError: cause => setError(userFacingError(cause, t("app.sendUnconfirmed"))),
  });

  const openFork = async (taskId: TaskId) => {
    const next = await client.bootstrap();
    if (!next.tasks.some(task => task.taskId === taskId)) throw new Error(t("app.forkOpenFailed"));
    previousTasks.current = next.tasks;
    setSnapshot(next);
    selectTask(taskId); setActiveView("conversation"); setSubagentItemId(null);
  };
  function openComposerPanel(panel: Panel) {
    if (panel === "terminal") {
      setTerminalLoaded(true); setTerminalOpen(true); return;
    }
    setSubagentItemId(null);
    selectWorkspace(panel === "commit" ? "changes" : panel);
    setReviewOpen(true);
    if (panel === "commit") requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>(".review-commit textarea")?.focus());
  }
  /** `fixedPrompt` is sent instead of the composer's text, which then stays as typed. */
  const submit = async (event: Pick<FormEvent, "preventDefault">, fixedPrompt?: string, composed?: string, handoff?: ExecutorRef) => {
    event.preventDefault();
    const prompt = fixedPrompt ?? composed ?? draft.trim(), attachmentIds = attachments.items.map(item => item.id);
    if (handoff && (selectedTask?.activePrimaryRun || !executorOptions.some(o => sameExecutor(o.executor, handoff)))) {
      setError(composerUnavailable()); return;
    }
    if (selectedTask?.activePrimaryRun && fixedPrompt === undefined) {
      const run = selectedTask.activePrimaryRun;
      if (!client.steerTurn || run.state !== "running" || cancelling ||
          sending || switchBusy.current || !prompt || attachments.pending || attachments.items.length) return;
      const task = selectedTask;
      const context = composerContext.current, revision = draftRevision.current;
      switchBusy.current = true;
      setSending(true);
      setError(null);
      try {
        await sendSteering(task.taskId, run.turnId, prompt, (id) => client.steerTurn!(task, prompt, id));
        if (composerContext.current === context && draftRevision.current === revision) setDraft("");
      } catch (cause) {
        if (composerContext.current === context) setError(userFacingError(cause, t("composer.steerUnconfirmed")));
      } finally {
        switchBusy.current = false;
        setSending(false);
      }
      return;
    }
    if (!selectedTask || submissionPending || (!prompt && !attachments.items.length) || attachments.pending > 0 || modelSelectionBlocked || sending || creatingTask || switchBusy.current || selectedTask.activePrimaryRun || agentPreferences.disabled.includes(selectedTask.preferredExecutor.providerId) || (agentPreferences.disabled.length > 0 && !executorOptions.length)) return;
    const originContext = composerContext.current;
    const scope = selectedTaskId ? `task:${selectedTaskId}` : newDraftScope.current;
    switchBusy.current = true;
    setSending(true);
    const optimisticId = `pending-${ulid()}`;
    setPendingSubmission({ scope, taskId: selectedTask.taskId, providerId: (handoff ?? selectedTask.preferredExecutor).providerId,
      message: { itemId: optimisticId, taskId: selectedTask.taskId, turnId: null,
        kind: "user_message", text: prompt, providerId: null, sequence: 0, occurredAt: new Date().toISOString(),
        attachments: attachments.items.map(pendingAttachment) } });
    if (fixedPrompt === undefined) setDraft("");
    const clearedRevision = draftRevision.current;
    setError(null);
    // Set once the service holds the original; recovery then owns its content.
    let durable = false;
    let activeContext = originContext;
    const operationId = `cmd_${ulid()}`;
    try {
      const prepared = await attachments.prepare();
      setPendingSubmission(current => current?.message.itemId === optimisticId
        ? { ...current, operationId, message: { ...current.message, attachments: prepared } } : current);
      let result: SubmissionResolution;
      try {
        result = await submissionOperations.start(client, { operationId, scope, taskId: selectedTaskId, projectId: selectedTask.projectId,
          target: handoff ?? selectedTask.preferredExecutor, input: { prompt, model: handoff ? null : activeModel, thinking: handoff ? null : activeThinking,
            permissionMode: !handoff && permissionSelection?.key === permissionKey ? permissionSelection.mode : null, attachments: prepared } });
      } catch (cause) {
        if (cause instanceof UnconfirmedSubmissionError) {
          // Outcome unknown: keep the original identity for verification and never
          // refill the composer, or a resend under a new id could run twice.
          durable = true;
          attachments.consume(attachmentIds);
          throw cause;
        }
        if (!(cause instanceof PendingSubmissionError)) throw cause;
        // A failed send ends here, unless the composer has moved on: then the
        // text has nowhere to return to until this conversation is opened again.
        const ended = composerContext.current === originContext && draftRevision.current === clearedRevision
          ? await submissionOperations.retire(client, cause.intent).catch(() => null) : null;
        if (ended?.status !== "submitted") {
          if (ended?.status === "invalidated") {
            // A conversation created for this send stays; retrying must reuse it.
            if (!selectedTaskId && (await client.bootstrap()).tasks.some(task => task.taskId === ended.taskId)) {
              await refresh();
              selectTask(ended.taskId);
              activeContext = composerContext.current;
              setDraft(composed ? draft : prompt);
              durable = true;
            }
          } else if (ended?.status !== "task_deleted") {
            durable = true;
            attachments.consume(attachmentIds);
            submittedSelections.current.set(cause.intent.task.taskId, pendingModel);
          }
          throw cause;
        }
        result = ended;
      }
      durable = true;
      // The service's original now owns only these attachments. Later selections stay.
      attachments.consume(attachmentIds);
      submittedSelections.current.set(result.taskId, pendingModel);
      setPendingSubmission(current => current?.operationId === operationId
        ? result.status === "submitted" ? { ...current, acceptedSequence: result.sequence, taskId: result.taskId } : null : current);
      await refresh();
      if (!selectedTaskId && result.status === "submitted") moveJobs(scope, result.taskId);
      if (!selectedTaskId && result.status === "submitted" && composerContext.current === originContext && draftRevision.current === clearedRevision) {
        selectTask(result.taskId);
        activeContext = composerContext.current;
      }
      if (composerContext.current === activeContext && draftRevision.current === clearedRevision) setNextExecutors(previous => {
        const next = { ...previous }; delete next[selectedTask.taskId]; return next;
      });
    } catch (cause) {
      setPendingSubmission(current => current?.message.itemId === optimisticId ? null : current);
      // Failed sends return to the input. While an original may still be accepted,
      // the cleanup owns its content and prevents a fresh resend.
      if (!durable && fixedPrompt === undefined && composerContext.current === originContext && draftRevision.current === clearedRevision) setDraft(composed ? draft : prompt);
      if (composerContext.current === activeContext) setError(cause instanceof UnconfirmedSubmissionError
        ? t("app.sendUnknown")
        : userFacingError(cause, t(durable ? "app.sendUnconfirmed" : "app.sendFailed")));
    } finally {
      setSending(false);
      switchBusy.current = false;
    }
  };

  const answerApproval = async (approval: PendingApproval, optionId: string, answer?: import("@dogcodes/protocol").QuestionAnswer) => {
    if (!selectedTask || approvalBusy.current) return;
    approvalBusy.current = true;
    setApproving(approval.approvalId);
    setApprovalError(null);
    setError(null);
    try {
      await approvalOperations.submit(client, latestTask(selectedTask), approval, optionId, answer);
      if (selectedTaskIdRef.current === selectedTask.taskId) {
        approvalEpoch.current.invalidate();
        setPendingApprovals(current => current.filter(item => item.approvalId !== approval.approvalId
          || item.turnId !== approval.turnId || item.requestedAtSequence !== approval.requestedAtSequence));
        void loadConversation(selectedTask.taskId);
      }
    } catch (cause) {
      if (selectedTaskIdRef.current === selectedTask.taskId) setApprovalError({ taskId: selectedTask.taskId, approval,
        message: userFacingError(cause, t("app.approvalUnconfirmed")) });
    } finally {
      approvalBusy.current = false;
      setApproving(null);
    }
  };

  const approvalPanel = pendingApprovals.length > 0 ? <div className="approval-dock" aria-label={t("app.pendingApprovals")}>
    {pendingApprovals.length > 1 && <p className="approval-count">{t("app.pendingApprovalCount", { count: pendingApprovals.length })}</p>}
    {pendingApprovals.map(approval => <ApprovalCard key={`${approval.turnId}:${approval.requestedAtSequence}:${approval.approvalId}`} approval={approval}
      busy={approving === approval.approvalId} disabled={(approving !== null && approving !== approval.approvalId)
        || !Array.isArray(pendingApprovalResponses) || pendingApprovalResponses.some(record => record.accepted
          && record.query.approvalId === approval.approvalId && record.query.turnId === approval.turnId && record.query.requestedAtSequence === approval.requestedAtSequence)}
      onRespond={(optionId, answer) => void answerApproval(approval, optionId, answer)} />)}
    {error && <p className="error" role="alert">{error}</p>}
  </div> : null;

  const cancelActiveTurn = async () => {
    if (!selectedTask?.activePrimaryRun || cancelling || cancelGuard.current) return;
    cancelGuard.current = true;
    setCancelling(true);
    setError(null);
    try {
      await cancelOperations.start(client, latestTask(selectedTask));
    } catch (cause) {
      if (selectedTaskIdRef.current === selectedTask.taskId) setError(userFacingError(cause, t("app.stopUnconfirmed")));
    } finally {
      cancelGuard.current = false;
      setCancelling(false);
    }
  };

  const switchAgent = (targetExecutor: ExecutorRef) => {
    if (!selectedTask || switchBusy.current || sending) return;
    setError(null);
    if (!selectedTaskId) setDraftExecutor(targetExecutor);
    else setNextExecutors(previous => ({ ...previous, [selectedTask.taskId]: targetExecutor }));
  };
  // A turn that ran out of quota resumes on the new agent once the switch has rendered.
  const [quotaResume, setQuotaResume] = useState<{ taskId: string; executor: ExecutorRef } | null>(null);
  const continueAfterQuota = (targetExecutor: ExecutorRef) => {
    if (!selectedTask || switchBusy.current || sending) return;
    switchAgent(targetExecutor);
    if (selectedTaskId && selectedTurnQuotaExhausted) setQuotaResume({ taskId: selectedTaskId, executor: targetExecutor });
  };
  useEffect(() => {
    if (!quotaResume) return;
    if (selectedTask?.taskId !== quotaResume.taskId) { setQuotaResume(null); return; }
    const executor = selectedTask.preferredExecutor;
    if (executor.providerId !== quotaResume.executor.providerId || executor.installationId !== quotaResume.executor.installationId) return;
    setQuotaResume(null);
    // Words the person already typed go out as the continuation; otherwise a plain request to carry on.
    void submit({ preventDefault() {} }, draft.trim() ? undefined : QUOTA_CONTINUE_PROMPT);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs once per requested resume.
  }, [quotaResume, selectedTask?.taskId, selectedTask?.preferredExecutor]);

  const toggleSidebar = () => {
    const next = !sidebarCollapsed;
    setSidebarCollapsed(next);
    setPreferencesOpen(false);
    try { localStorage.setItem("dogcodes.sidebar.collapsed", String(next)); } catch { /* Optional preference. */ }
  };
  const navigateConversation = (direction: -1 | 1) => {
    const taskId = navigation.move(direction);
    if (taskId) { selectTask(taskId, false); setActiveView("conversation"); }
  };
  const customTitleBar = isWindowsPlatform() && isTauri();
  const windowControls = <>
    {customTitleBar && <WindowsBrand logo={appLogo} />}
    <SidebarWindowControls collapsed={sidebarCollapsed} onToggle={toggleSidebar} canBack={navigation.canBack} canForward={navigation.canForward} onBack={() => navigateConversation(-1)} onForward={() => navigateConversation(1)} />
  </>;

  if (welcomeOpen) return <I18nProvider language={uiLanguage}>
    {customTitleBar && <WindowsCaptionButtons />}
    <AgentWelcome client={client} resume={!!selectedTaskId}
    onLanguage={setUiLanguage} theme={uiTheme} onTheme={setUiTheme}
    onDetected={(provider, detected) => setSnapshot(current => current ? { ...current,
      installations: [...current.installations.filter(i => i.providerId !== provider || i.targetId), ...detected.installations.filter(i => i.providerId === provider && !i.targetId)],
    } : detected)} onContinue={closeWelcome} renderIcon={id => <AgentIcon providerId={id} />} /></I18nProvider>;
  if (!snapshot) return startupError ? <StartupRecovery status="unavailable" onRetry={() => { setStartupError(false); setError(null); void refresh(); }} /> : <StartupShell />;
  if (!selectedTask) {
    return <StartupRecovery status="unavailable" onRetry={() => { selectTask(null); void refresh(); }} />;
  }

  const runningSendEnabled = Boolean(client.steerTurn && selectedTask.activePrimaryRun?.state === "running");
  const voiceScope = composerContext.current;
  const voiceInput = isTauri() ? <ComposerVoiceInput key={voiceScope} lang={resolvedLang}
    disabled={sending || attachments.pending > 0} onTranscript={(text, done) => {
      if (composerContext.current === voiceScope) dictate(text, done);
    }} /> : undefined;

  return (
    <I18nProvider language={uiLanguage}>
      <AgentAccountsContext.Provider value={agentAccounts}>
      <AgentQuotaContext.Provider value={quotaViews}>
      <ManageAgentsContext.Provider value={() => setActiveView("quota")}>
      <LanProvider enabled={isTauri()} selected={activeView === "lanProject" ? lanProject : undefined}
        open={project => { setProjectFilter(null); setLanProject(project); setActiveView("lanProject"); }}>
      <LanRequests lang={resolvedLang} />
      <main ref={shellElement} className={`app-shell${sidebarCollapsed ? " sidebar-collapsed" : ""}${workspaceOpen ? " review-expanded" : ""}`} style={{ "--sidebar-width": `${sidebarWidth.width}px`, "--review-width": `${reviewWidth.width}px` } as React.CSSProperties}>
        <aside id="app-sidebar" className="sidebar" hidden={sidebarCollapsed}>
        <header className="sidebar-titlebar" data-tauri-drag-region="deep">
          {!sidebarCollapsed && windowControls}
        </header>
        <div className="sidebar-body">
        <nav className="sidebar-rail" aria-label={t("nav.mainNav", undefined, resolvedLang)}>
          {([
            ["conversation", "chat", t("nav.conversations", undefined, resolvedLang), null],
            ["quota", "quota", t("nav.agentManagement", undefined, resolvedLang), "U"],
            ...(client.workflow ? [["github", "github", "GitHub", null] as const] : []),
            ["remote", "phone", t("remoteDevices.title", undefined, resolvedLang), null],
            ...(isTauri() ? [["lan", "lan", lanCopy(resolvedLang).title, null] as const] : []),
            ...(isTauri() ? [["targets", "server", t("executionTargets.title", undefined, resolvedLang), null] as const] : []),
          ] as const).map(([view, icon, label, shortcut]) => (
            <button key={view} ref={view === "quota" ? quotaButton : undefined} type="button" className={activeView === view ? "active" : ""}
              aria-current={activeView === view ? "page" : undefined} aria-keyshortcuts={shortcut ? `${shortcutKey}+${shortcut}` : undefined}
              data-tooltip={shortcut ? `${label} ${shortcutLabel(shortcut)}` : label} onClick={() => {if(view==="github")setGithubProject(undefined);setActiveView(view)}}>
              <SidebarNavIcon kind={icon} /><span className="sidebar-rail-label">{label}</span>
            </button>
          ))}
          <div className="sidebar-preferences" ref={preferencesRef}>
            <button
              className="preferences-trigger"
              data-tooltip={labels.title}
              type="button"
              aria-label={labels.open}
              aria-keyshortcuts="Control+0 Meta+0"
              aria-expanded={preferencesOpen}
              onClick={() => {
                setPreferencesOpen((open) => !open);
                setPreferencesSection(null);
              }}
            >
              <svg className="preferences-gear" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" /><circle cx="12" cy="12" r="3" /></svg>
            </button>
            <PreferencesMenu
              client={client}
              anchorRef={preferencesRef}
              popoverRef={preferencesPopoverRef}
              open={preferencesOpen}
              section={preferencesSection}
              language={uiLanguage}
              theme={uiTheme}
              scale={uiScale}
              notifications={notifications}
              onNotifications={setNotifications}
              onToggle={(next) => setPreferencesSection((current) => current === next ? null : next)}
              onSection={setPreferencesSection}
              onLanguage={(next) => { setUiLanguage(next); setPreferencesOpen(false); setPreferencesSection(null); }}
              mode={transcriptMode}
              onMode={setTranscriptMode}
              onTheme={setUiTheme}
              onQuotaDisplay={setQuotaDisplay}
              onScale={action => setUiScale(current => adjustUiScale(current, action))}
            />
          </div>
        </nav>
        <div className="sidebar-panel">
        <ConversationSearch includeLan={!filteredProject} client={client} tasks={listedTasks} projects={snapshot.projects} shortcutKey={shortcutKey} onOpen={openSearchResult} onOpenBot={openBotSearchResult} onReveal={() => { if (sidebarCollapsed) toggleSidebar(); }}>
        {client.workflow && <BotEntry client={client} createRef={createBotTrigger} active={activeView === "workflow"} name={botName} selected={botId} onName={setBotName}
          create={() => setCreatingBot(crypto.randomUUID())}
          openChat={bot => runBotCommand(bot, "chat")} openMemory={bot => runBotCommand(bot, "memory")}
          open={bot => { setBotReveal(undefined); setBotCommand(undefined); setCreatingBot(null); setBotId(bot.id); setBotName(bot.name); setBotPage(page => page + 1); setActiveView("workflow"); }} />}
        <div className="sidebar-project-actions" data-collapsed={historyCollapsed || undefined}>
          <button ref={newConversationButton} aria-keyshortcuts={`${shortcutKey}+N`} className="sidebar-new-conversation" type="button" aria-label={t("nav.newConversation", undefined, resolvedLang)}
            disabled={sending || creatingTask || (activeView !== "lanProject" && snapshot.projects.length === 0)} onClick={startConversation}>
            <SidebarNavIcon kind="compose" />
            <span>{t("nav.newConversation", undefined, resolvedLang)}</span>
            <kbd aria-hidden="true">{shortcutLabel("N")}</kbd>
          </button>
          <SidebarProjectMenu {...sidebarProjectMenu} mode="start" disabled={sending || creatingTask} onStart={project => {
            if (filteredProject && filteredProject.projectId !== project.projectId) setProjectFilter(project.projectId);
            createProjectConversation(project);
          }} />
          <button type="button" className="sidebar-history-toggle" aria-expanded={!historyCollapsed}
            aria-label={t(historyCollapsed ? "projectPicker.expandHistory" : "projectPicker.collapseHistory", undefined, resolvedLang)}
            data-tooltip={t(historyCollapsed ? "projectPicker.expandHistory" : "projectPicker.collapseHistory", undefined, resolvedLang)}
            onClick={() => setHistoryCollapsed(value => !value)}>
            {historyCollapsed && <SidebarProjectSummary projects={snapshot.projects} />}
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m5 8 5 5 5-5" /></svg>
          </button>
        </div>
        <MemoConversationHistory hidden={historyCollapsed} projectMenu={sidebarProjectMenu} onRevealProject={revealLocalProject} onCreateProjectConversation={createProjectConversation} createConversationDisabled={sending || creatingTask}
          onEditProject={client.updateProject ? setEditingProject : undefined} projects={snapshot.projects} tasks={snapshot.tasks} projectFilter={filteredProject?.projectId ?? null} selectedTaskId={selectedTaskId}
          activeReviewTasks={activeReviewTasks} selectionVisible={activeView === "conversation"} onDelete={client.deleteTask ? deleteHistoryTask : undefined}
          onRename={client.renameTask ? renameHistoryTask : undefined} onSelect={selectHistoryTask} attention={attention} />
        </ConversationSearch>
        </div>
        </div>
      </aside>

      {customTitleBar && <WindowsCaptionButtons />}
      {!sidebarCollapsed && <SidebarResizeHandle width={sidebarWidth.width} max={sidebarWidth.max} defaultWidth={sidebarWidth.defaultWidth} onResize={sidebarWidth.setWidth} />}
      <div className="conversation-column global-content">
        <header className="task-header" data-tauri-drag-region="deep">
          {sidebarCollapsed && <div className="collapsed-sidebar-controls">{windowControls}</div>}
          {activeView === "conversation" && worker && worker.task === selectedTaskId &&
            <button className="bot-return" data-tooltip={workerDirectory ?? undefined} onClick={()=>{
              setBotId(worker.bot);
              setDeliveryFocus(worker.flow ? {id:worker.flow} : undefined);
              setActiveView("workflow");
              setWorker(undefined);
            }}>‹ {assistantCopy(resolvedLang).back}</button>}
          {activeView === "workflow"
            ? <div className="task-heading bot-heading" ref={setBotHeading} />
            : activeView === "quota"
            ? <div className="task-heading"><h1>{t("agentManagement.title", undefined, resolvedLang)}</h1></div>
            : activeView === "remote"
            ? <div className="task-heading"><h1>{t("remoteDevices.title", undefined, resolvedLang)}</h1></div>
            : activeView === "github"
            ? <div className="task-heading"><h1>GitHub</h1></div>
            : activeView === "lanProject" && lanProject
            ? <LanTaskHeading project={lanProject} />
            : activeView === "lan"
            ? <div className="task-heading"><h1>{lanCopy(resolvedLang).title}</h1></div>
            : activeView === "targets"
            ? <div className="task-heading"><h1>{t("executionTargets.title", undefined, resolvedLang)}</h1></div>
            : <div className="task-heading"><h1>{taskDisplayTitle(selectedTask.title)}</h1><span>{selectedProject ? projectDisplayName(selectedProject.displayName) : t("header.temporaryWorkspace", undefined, resolvedLang)}</span></div>}
          <div className="task-tools">
            {activeView === "workflow" && <div className="bot-tools-slot" ref={setBotTools} />}
            {(activeView === "conversation" || lanTask) && <>
            <button className="panel-toggle" type="button" aria-label={t("header.toggleTerminal", undefined, resolvedLang)} aria-expanded={terminalOpen} data-tooltip={terminalOpen ? t("header.collapseTerminal", undefined, resolvedLang) : t("header.toggleTerminal", undefined, resolvedLang)} onClick={() => { setTerminalLoaded(true); setTerminalOpen(open => !open); }}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="3" /><path d="m7 8 3 3-3 3m6 1h4" /></svg>
            </button>
            <button className="panel-toggle" type="button" aria-label={t("header.toggleReview", undefined, resolvedLang)} disabled={!workspaceTask} aria-expanded={workspaceOpen} data-tooltip={!lanTask && reviewWindow.detached ? t("header.detachedReview", undefined, resolvedLang) : t("header.toggleReview", undefined, resolvedLang)} onClick={() => {
              if (!lanTask && reviewWindow.detached) void reviewWindow.dock();
              else if (workspaceOpen) closeWorkspace.current?.();
              else { setSubagentItemId(null); setReviewOpen(true); }
            }}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="3" /><path d="M15 3v18m-7-12 3 3-3 3" /></svg>
            </button>
            </>}
          </div>
        </header>
      {activeView === "conversation" && selectedProjectTarget && <TargetOfflineBanner targetId={selectedProjectTarget} autoConnect />}
      {selectedTaskId && <GitCredentialPrompt taskId={selectedTaskId} />}
      {isTauri() && <AppUpdateNotice running={Boolean(snapshot?.tasks.some(task => task.activePrimaryRun))} />}
      {activeView === "github" && client.workflow ? <GitHubDesk key={githubProject} client={client} project={githubProject} openBot={(id,workflow)=>{
        setBotReveal(undefined);setBotCommand(undefined);setCreatingBot(null);setBotId(id);setDeliveryFocus(workflow?{id:workflow}:undefined);setBotPage(page=>page+1);setActiveView("workflow");
      }}/> : activeView === "workflow" && client.workflow ? (
        <WorkflowAssistant key={botId ?? "default"} botId={botId} client={client} focus={deliveryFocus} onFocused={() => setDeliveryFocus(undefined)} reveal={botReveal?.botId === botId ? botReveal : undefined} onRevealed={finishBotReveal} command={botCommand?.botId === botId ? botCommand : undefined} onCommand={() => setBotCommand(undefined)} page={botPage} tools={botTools} heading={botHeading} onName={setBotName} onOpenFolder={openProjectFolder} projects={snapshot.projects.filter(p=>p.displayName!==SCRATCH_PROJECT_NAME)}
          tasks={snapshot.tasks}
          onOpenTask={(taskId,flow) => { void refresh().then(() => {
            setWorker({task:taskId,flow,bot:botId,open:true});
            selectHistoryTask(taskId as TaskId);
          }); }} />
      ) : activeView === "quota" ? (
        <QuotaCenter views={quotaViews} installations={installationsOnTarget(snapshot.installations, null)} agentUpdates={agentUpdates} refreshProgress={agentRefreshProgress} onRefresh={() => refreshAgentStatus.current()} onRecheck={(id, provider) => recheckAgent.current(id, provider)} onDetect={detectAgents} lang={resolvedLang} client={client} />
      ) : activeView === "lanProject" && lanProject ? (
        <LanConversation hub={client} openPanel={openComposerPanel} shell={shellElement} workspaceOpen={workspaceOpen} onOpenSubagent={() => setReviewOpen(false)} onReviewFile={path => {
          if (!lanTask) return;
          setReviewFileRequest(previous => ({ taskId: lanTask, path, id: (previous?.id ?? 0) + 1 }));
          selectWorkspace("changes"); setReviewOpen(true);
        }} newConversation={lanNewConversation} selected={lanProject} projects={snapshot.projects}
          onSelect={createConversation} onOpenFolder={openProjectFolder} mode={transcriptMode} />
      ) : activeView === "lan" ? <LanComputers lang={resolvedLang} projects={snapshot.projects} /> : activeView === "remote" ? <RemoteDevices lang={resolvedLang} /> : activeView === "targets" ? null : <section className={`workspace ${showConversation ? "has-history" : "empty-workspace"}`} {...fileDrop.target}>
        {showConversation && <ComputerUsePreviewOverlay taskId={selectedTask.taskId} turnId={selectedTask.activePrimaryRun?.state === "disconnected" ? undefined : selectedTask.activePrimaryRun?.turnId} />}
        {fileDrop.elements}

        <RemoteConversationContext.Provider value={!!selectedProjectTarget}><PendingExecutorContext.Provider value={pendingExecutors}><TranscriptModeContext.Provider value={transcriptMode}><ConversationTranscript transient={!selectedTaskId} taskId={showConversation ? selectedTask.taskId : null} revision={withMentions} status={conversationStatus} latestUserMessageId={latestUserMessageId} onForked={openFork} taskTitle={id => snapshot.tasks.find(task => task.taskId === id)?.title} onOpenTask={id => {
            selectTask(id); setActiveView("conversation"); setSubagentItemId(null);
          }} onReviewFile={path => {
            setReviewFileRequest(previous => ({ taskId: selectedTask.taskId, path, id: (previous?.id ?? 0) + 1 }));
            selectWorkspace("changes"); setSubagentItemId(null); setReviewOpen(true);
            if (!lanTask && reviewWindow.detached) void reviewWindow.dock();
          }} pendingAgent={pendingAgent} items={withMentions} client={client} activeTurnId={selectedTask.activePrimaryRun?.state === "disconnected" ? undefined : selectedTask.activePrimaryRun?.turnId} onSubagent={openSubagent} /></TranscriptModeContext.Provider></PendingExecutorContext.Provider></RemoteConversationContext.Provider>
        {!showConversation && selectedTaskId && conversationLoader.pending ? <ConversationLoading visible={conversationLoader.visible} />
        : !showConversation && timelineError ? <div className="conversation-loading"><InlineError onRetry={() => { setTimelineLoading(true); void loadConversation(selectedTask.taskId); }} retryLabel={t("welcome.retry", undefined, resolvedLang)}>{timelineError}</InlineError></div>
        : <ConversationStage history={showConversation} ready={readyAgentCount > 0} provider={selectedTask.preferredExecutor.providerId}
          approval={approvalPanel}
          notices={<>
            {timelineError && <InlineError onRetry={() => void loadConversation(selectedTask.taskId)} retryLabel={t("welcome.retry", undefined, resolvedLang)}>{timelineError}</InlineError>}
            {selectedTask.activePrimaryRun?.state === "disconnected" && <LoadingStatus>{t("app.runDisconnected")}</LoadingStatus>}
          </>}
          picker={!selectedTaskId && <ProjectPicker showLan projects={snapshot.projects} selectedProject={selectedProject}
            disabled={creatingTask || sending || Boolean(selectedTask.activePrimaryRun)}
            onSelect={projectId => { if (projectId !== selectedTask.projectId) void createConversation(projectId); }}
            onOpenFolder={() => void openProjectFolder()}
            onChooseHost={isTauri() ? entry => setHostFlow({ entry }) : undefined} onNewHost={isTauri() ? () => setHostFlow({ entry: null }) : undefined} />}>
          <ConversationComposer context={{
            startMentionThread: selectedTaskId ? undefined : async title => {
              const id = await client.createTask(selectedTask.projectId, title, selectedTask.preferredExecutor);
              await refresh();
              return id;
            },
            scope: selectedTaskId ?? newDraftScope.current, project: selectedProject, hasAttachments: attachments.items.length > 0,
            projects: snapshot.projects.filter(p => p.displayName !== SCRATCH_PROJECT_NAME), task: selectedTaskId,
            tasks: snapshot.tasks, timeline: displayedTimeline, client, agents: executorOptions, current: selectedTask.preferredExecutor,
            running: !!selectedTask.activePrimaryRun,
            features: isTauri() ? undefined : ["changes", "runs", "reviews", "fork"],
            fresh: text => { if (selectedProject) { createProjectConversation(selectedProject); setDraft(text); } }, start: startConversation, open: openComposerPanel, openTask: selectHistoryTask, onFork: openFork,
            switchAgent: executor => void switchAgent(executor),
          }} submit={(event, text, agent) => void submit(event, undefined, text, agent)} draft={draft} edit={setDraft} footer={{
            lang: resolvedLang, modelPicker, voiceInput, permissionPicker, submissionPending,
            modelSelectionPending: modelSelectionBlocked, selectedTask, selectedQuota,
            quotaDiagnosticCode: quotaViews.find(view => quotaBelongsTo(view, selectedTask.preferredExecutor))?.diagnostic,
            turnQuotaExhausted: selectedTurnQuotaExhausted, antigravityModels, executorOptions,
            selectedInstallationStatus: selectedInstallation?.status, sending: sending || attachments.pending > 0,
            cancelling, runningSendEnabled, steerHasAttachments: attachments.items.length > 0,
            draft: draft || (attachments.items.length ? t("app.attachment") : ""),
            onAddAttachment: fileDrop.choose,
            onSelect: executor => void switchAgent(executor), onCancel: () => void cancelActiveTurn(),
          }}>
            <QuotaSwitchNotice current={selectedTask.preferredExecutor} quota={selectedQuota} turnExhausted={selectedTurnQuotaExhausted} options={executorOptions} running={Boolean(selectedTask.activePrimaryRun)} lang={resolvedLang} onSwitch={continueAfterQuota} />
            {error && <p className="error" role="alert">{error}</p>}
            <AttachmentPreviews items={attachments.items} remove={attachments.remove} disabled={sending} />
            {attachments.error && <p className="error" role="alert">{attachments.error}</p>}
          </ConversationComposer>
        </ConversationStage>}
        <AttachmentUploadRecovery busy={sending} attachedIds={attachments.items.map(item => item.id)}/>
        {approvalError?.taskId === selectedTaskId && <p className="error" role="alert">{approvalError.message}</p>}
        {selectedTaskId && <ApprovalRecovery key={`approval:${selectedTaskId}`} client={client} taskId={selectedTaskId} busy={approving !== null}
          revision={`${selectedTask?.streamVersion ?? 0}:${pendingApprovals.map(approval => `${approval.turnId}/${approval.requestedAtSequence}/${approval.approvalId}`).join(",")}`} onAccepted={record => {
          setApprovalError(current => current?.taskId === record.query.taskId && current.approval.approvalId === record.query.approvalId
            && current.approval.turnId === record.query.turnId && current.approval.requestedAtSequence === record.query.requestedAtSequence ? null : current);
          void refresh(); void loadConversation(selectedTaskId);
        }}/>}
        {selectedTaskId && <CancelRecovery key={selectedTaskId} client={client} taskId={selectedTaskId} busy={cancelling}
          activeRunId={selectedTask ? selectedTask.activePrimaryRun?.runId ?? null : undefined} revision={selectedTask?.streamVersion ?? 0} onAccepted={() => { void refresh(); }}/>}
      </section>}
      {hostFlow && <HostProjectDialog entry={hostFlow.entry} onClose={() => setHostFlow(null)} onProjectReady={async projectId => { await refresh(); createConversation(projectId as ProjectId); }} />}
      {/* Stays mounted once opened, so the shells in its tabs keep their screens. */}
      {targetsOpened.current && <ExecutionTargets visible={activeView === "targets"} onProjectReady={async projectId => { await refresh(); createConversation(projectId as ProjectId); }} />}
      {terminalLoaded && lanTask && terminalOpen && <LanTerminal key={lanTask} onClose={() => setTerminalOpen(false)} />}
      {terminalLoaded && selectedProject && <Suspense fallback={activeView === "conversation" && terminalOpen ? <LoadingStatus>{t("app.loadingTerminal")}</LoadingStatus> : null}><TerminalDock
        key={workerDirectory ? selectedTaskId : selectedProject.projectId} projectId={selectedProject.projectId}
        taskId={workerDirectory ? selectedTaskId ?? undefined : undefined}
        directories={workerDirectory ? [workerDirectory] : [selectedProject.path, ...selectedProject.additionalDirectories]}
        open={activeView === "conversation" && terminalOpen} onClose={() => setTerminalOpen(false)}
        onEditProject={client.updateProject ? () => setEditingProject(selectedProject) : undefined} /></Suspense>}
      </div>

      {creatingBot && <BotSettings key={creatingBot} client={client} request={createBotRequest}
        returnFocus={createBotTrigger}
        onClose={saved => {
          if (saved) {
            setBotId(creatingBot);
            setBotName(saved.profile.name);
            setActiveView("workflow");
          }
          setCreatingBot(null);
        }} />}
      {editingProject && <ProjectDialog key={editingProject.projectId} client={client} project={editingProject}
        onClose={() => setEditingProject(null)} onReady={async () => { await refresh(); setEditingProject(null); }} />}
      {projectDialogOpen && <ProjectDialog
        client={client}
        onClose={() => setProjectDialogOpen(false)}
        onReady={async (projectId) => {
          await refresh();
          setProjectDialogOpen(false);
          createConversation(projectId);
        }}
      />}
      {activeView === "conversation" && !phoneOpen && !browserOpen && !reviewOpen && timeline.some(i => i.itemId === subagentItemId && i.taskId === selectedTask.taskId && activityOf(i)) && <SubagentPanel client={client} key={subagentItemId} item={timeline.find(i => i.itemId === subagentItemId)!} items={timeline} activeTurnId={selectedTask.activePrimaryRun?.state === "disconnected" ? undefined : selectedTask.activePrimaryRun?.turnId} onClose={() => setSubagentItemId(null)} />}
      {reviewWindow.error && <p className="review-window-error" role="alert">{reviewWindow.error}</p>}
      {workspaceOpen && <ReviewResizeHandle width={reviewWidth.width} max={reviewWidth.max} onResize={reviewWidth.setWidth} />}
      {lanTask && lanProject ? <WorkspaceShell task={lanTask} desktop open={workspaceOpen} page={workspacePage}
        select={selectWorkspace} closeRef={closeWorkspace} onClose={() => setReviewOpen(false)}>
        {workspaceOpen && (workspacePage === "browser" || workspacePage === "phone" ?
          <LanDevice key={lanTask + workspacePage} device={workspacePage} onClose={() => setReviewOpen(false)} /> :
          <LanWorkspace key={lanTask} project={lanProject} onClose={() => setReviewOpen(false)}
          file={reviewFileRequest?.taskId === lanTask ? reviewFileRequest : undefined} />)}
      </WorkspaceShell> : <WorkspaceShell task={selectedTaskId} desktop={isTauri()} open={workspaceOpen} page={workspacePage} select={selectWorkspace}
        closeRef={closeWorkspace} onClose={() => setReviewOpen(false)}
        onDetach={reviewWindow.available && !reviewWindow.opening ? view => void reviewWindow.detach(view) : undefined}>
      {isTauri() && <PhoneDocks tasks={snapshot.tasks.map(task => task.taskId)} selectedTaskId={selectedTaskId} open={phoneOpen}
        onManageTargets={() => setActiveView("targets")}
        onClose={() => setReviewOpen(false)} onBrowser={openBrowserPanel} onWorkspaceTab={(_, tab) => selectWorkspace(tab)}
        onAttach={sending ? undefined : files => void attachments.add(files)} />}
      <PendingExecutorContext.Provider value={pendingExecutors}>
        <ConversationReviewDocks workspaceNavigation onOpenConversation={taskId => { selectTask(taskId as TaskId); setActiveView("conversation"); setSubagentItemId(null); }} tasks={snapshot.tasks} targetOf={taskId => projectTarget(snapshot, snapshot.tasks.find(task => task.taskId === taskId)?.projectId)} selectedTaskId={selectedTaskId} onDetach={reviewWindow.available && !reviewWindow.opening ? view => void reviewWindow.detach(view) : undefined} open={workspaceOpen && !phoneOpen && !browserOpen} sidePanelOpen={phoneOpen || browserOpen} fileRequest={reviewFileRequest} onClose={() => setReviewOpen(false)}
          onEditProject={selectedProject && client.updateProject ? () => setEditingProject(selectedProject) : undefined} />
      </PendingExecutorContext.Provider>
      {browserTask && <BrowserPanel projectId={selectedTask?.projectId} timeline={timeline} key={browserTask} taskId={browserTask} open={browserOpen} remote={!!selectedProjectTarget}
        compactTabs={reviewWidth.width < 352 * uiScale / 100}
        running={Boolean(selectedTask.activePrimaryRun)} onAgentOpen={openBrowserPanel} onHide={() => setReviewOpen(false)}
        onAttach={sending ? undefined : files => void attachments.add(files)} />}

      </WorkspaceShell>}
    </main>
      </LanProvider>
      </ManageAgentsContext.Provider>
    {/* Window-wide status bar, VS Code style: every agent's remaining quota, at the left. */}
    <footer className="app-status-bar">
      <ComposerQuotaBar options={executorOptions} current={selectedTask.preferredExecutor}
        disabled={activeView === "lanProject" || Boolean(selectedTask.activePrimaryRun) || sending || creatingTask} refreshing={Boolean(agentRefreshProgress?.running)} lang={resolvedLang}
        onSelect={(executor) => void switchAgent(executor)} onRefresh={() => refreshAgentStatus.current()} />
    </footer>
    </AgentQuotaContext.Provider>
    </AgentAccountsContext.Provider>
    </I18nProvider>
  );
}

function ComposerProject({ projectName, projectPath }: { projectName?: string; projectPath?: string }) {
  const { t } = useI18n();
  return (
    <div className="composer-project" data-tooltip={projectPath}>
      <span aria-hidden="true">▱</span>
      <b>{projectName ? projectDisplayName(projectName) : t("header.temporaryWorkspace")}</b>
      {projectName !== SCRATCH_PROJECT_NAME && projectPath && <small>{projectPath}</small>}
    </div>
  );
}

/// Small radial indicator for the selected agent's most restrictive quota
/// window; hover reveals every window plus context usage and cache hit rate.
export function QuotaRing({ quota, providerId, diagnostic, turnQuotaExhausted = false, inline = false }: { quota: QuotaSnapshotView["quota"]; providerId?: string; diagnostic?: string | null; turnQuotaExhausted?: boolean; inline?: boolean }) {
  const { t } = useI18n();
  const [quotaOpen, setQuotaOpen] = useState(false);
  const mode = useQuotaDisplay();
  const quotaTitle = t(mode === "used" ? "agentUi.usedQuota" : "agentUi.remainingQuota");
  const windowFigure = (remaining: number | null) => remaining == null ? t("agentUi.usageUnknown") : remaining === 0 ? t("agentUi.usedUp") : `${shownDetail(remaining, mode)}%`;
  if (inline) return <AgentQuotaRing quota={quota} providerId={providerId ?? ""} composer />;
  const primary = ringQuotaWindow(quota?.windows ?? [], providerId);
  const primaryReset = primary ? quotaWindowHasReset(primary) : false;
  const remaining = primaryReset ? null : remainingPercent(primary?.usedPercent);
  if (!primary && quota?.balances?.length) {
    const rows = quota.balances.map(balance => [providerBalanceLabel(balance), formatProviderBalance(balance.amount, balance.currency)]);
    const label = rows.map(row => t("quota.labelValue", { label: row[0], value: row[1] })).join(t("quota.listSeparator"));
    return <span className="quota-balance-indicator" data-tooltip={t("agentUi.providerBalance")} data-tooltip-rows={JSON.stringify(rows)} aria-label={label}>
      {rows.length === 1 ? rows[0][1] : t("quota.balanceCount", { count: rows.length })}
    </span>;
  }
  const exhausted = providerId === "antigravity" ? remaining === 0 : quotaLooksExhausted(quota, turnQuotaExhausted);
  const color = exhausted ? "#d93025" : remaining === null ? "currentColor" : quotaColor(remaining);
  const radius = 8;
  const circumference = 2 * Math.PI * radius;
  const dash = (remaining === null ? 0 : shownPercent(remaining, mode) / 100) * circumference;
  const indicator = <>
      <svg width="18" height="18" viewBox="0 0 22 22" aria-hidden="true">
        <circle cx="11" cy="11" r={radius} fill="none" stroke="rgba(128,128,128,0.3)" strokeWidth="3" />
        <circle
          cx="11" cy="11" r={radius} fill="none"
          stroke={color} strokeWidth="3" strokeLinecap="round"
          strokeDasharray={`${dash} ${circumference}`}
          transform="rotate(-90 11 11)"
        />
      </svg>
      <span className="quota-ring-value" aria-hidden="true">
        {exhausted ? "!" : remaining === null ? "?" : `${shownFigure(remaining, mode)}%`}
      </span>
  </>;
  if (inline) {
    const rows: [string, string][] = [];
    if (providerId === "antigravity") rows.push([t("quota.ring"), t("quota.geminiFiveHours")]);
    const plan = quota?.planType && quota.planType !== "demo" ? quotaPlanLabel(quota) : null;
    if (plan) rows.push([t("quota.plan"), plan]);
    if (exhausted) rows.push([t("quota.status"), providerId === "antigravity" ? t("quota.geminiExhausted") : t("agentUi.exhausted")]);
    if (!quota?.windows.length && !quota?.balances?.length) rows.push([t("quota.status"), quotaDiagnostic(diagnostic)]);
    else if (quotaShowsLastReading(diagnostic)) rows.push([t("quota.status"), `${quotaDiagnostic(diagnostic)}${t("agentUi.previousReading")}`]);
    for (const balance of quota?.balances ?? []) rows.push([providerBalanceLabel(balance), formatProviderBalance(balance.amount, balance.currency)]);
    for (const window of quota?.windows ?? []) {
      const label = [quotaScopeLabel(window.scope), quotaWindowLabel(window.windowMinutes, window.id)].filter(Boolean).join(" · ");
      const balance = remainingPercent(window.usedPercent);
      rows.push([label, quotaWindowHasReset(window) ? t("agentUi.resetPending") : windowFigure(balance)]);
      const reset = window.resetsAtUnix ? formatResetTime(window.resetsAtUnix) : nativeResetDisplay(quota!, window);
      const ends = !window.resetsAtUnix && nativeDateEndsPeriod(window.id);
      if (reset) rows.push([ends ? `${label} · ${t("agentUi.periodEnds")}` : t("quota.windowReset", { window: label }), reset]);
    }
    if (quota) rows.push([t("quota.updated"), new Date(quota.collectedAtUnixMs).toLocaleTimeString()]);
    return <span className={`quota-ring${exhausted ? " exhausted" : ""}`} data-tooltip={quotaTitle} data-tooltip-rows={JSON.stringify(rows)}>
      {indicator}
    </span>;
  }
  return (
    <div onMouseEnter={() => setQuotaOpen(true)} onMouseLeave={() => setQuotaOpen(false)} onFocus={() => setQuotaOpen(true)} onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) setQuotaOpen(false); }} onKeyDown={event => { if (event.key === "Escape") setQuotaOpen(false); }} className={`quota-ring ${exhausted ? "exhausted" : ""}`} tabIndex={0} aria-label={exhausted ? t("quota.exhaustedDetails") : remaining === null ? t("quota.noReadingDetails") : t(mode === "used" ? "quota.usedDetails" : "quota.remainingDetails", { window: quotaWindowLabel(primary!.windowMinutes, primary!.id), percent: shownDetail(remaining, mode) })}>
      {indicator}
      <FloatingPopover open={quotaOpen} className="quota-popover" role="tooltip">
        <header>
          <b>{quotaTitle}</b>
          {providerId === "antigravity" && <small>{t("quota.labelValue", { label: t("quota.ring"), value: t("quota.geminiFiveHours") })}</small>}
          {quota?.planType && quota.planType !== "demo" && <small>{quotaPlanLabel(quota)}</small>}
          {primaryReset && <small className="quota-stale">{t("quota.resetWaiting")}</small>}
          {!!quota?.windows.length && quotaShowsLastReading(diagnostic) && <small className="quota-stale">{quotaDiagnostic(diagnostic)}{t("agentUi.previousReading")}</small>}
        </header>
        {exhausted && <p className="quota-exhausted">{t(providerId === "antigravity" ? "quota.geminiExhaustedSentence" : "quota.exhaustedSentence")}</p>}
        {!primary && quota?.windows.some((window) => window.scope) && <p>{t("quota.modelGroupUnknown")}</p>}
        {(!quota || (quota.windows.length === 0 && !quota.balances?.length)) && <p>{diagnostic ? quotaDiagnostic(diagnostic) : t("quota.noSubscriptionReading")}</p>}
        {quota?.balances?.map(balance => <div className="quota-row" key={balanceKey(balance)}><span>{providerBalanceLabel(balance)}</span><b>{formatProviderBalance(balance.amount, balance.currency)}</b></div>)}
        {quota?.windows.map((window) => {
          const remaining = remainingPercent(window.usedPercent);
          return (
            <div className="quota-row" key={window.id}>
              <span className="quota-window-label">{quotaScopeLabel(window.scope) ? `${quotaScopeLabel(window.scope)} · ` : ""}{quotaWindowLabel(window.windowMinutes, window.id)}</span>
              <b>{windowFigure(remaining)}</b>
              <small>
                {window.resetsAtUnix ? t("agentUi.resetAt", { time: formatResetTime(window.resetsAtUnix) }) : quotaNativeResetLabel(quota, window)}
              </small>
            </div>
          );
        })}
        {quota?.context && (
          <>
            <div className="quota-row">
              <span>{t("quota.context")}</span>
              <b>
                {(quota.context.usedTokens / 1000).toFixed(1)}k/
                {(quota.context.windowTokens / 1000).toFixed(0)}k
              </b>
              <small>
                {Math.round((quota.context.usedTokens / quota.context.windowTokens) * 100)}%
              </small>
            </div>
            {quota.context.cacheHitRatePercent != null && (
              <div className="quota-row">
                <span>{t("quota.cacheHit")}</span>
                <b>{quota.context.cacheHitRatePercent.toFixed(1)}%</b>
              </div>
            )}
          </>
        )}
        {quota && <div className="quota-source">{t("agentUi.updatedAt", { time: new Date(quota.collectedAtUnixMs).toLocaleTimeString() })}</div>}
      </FloatingPopover>
    </div>
  );
}

export { QuotaPanel, quotaDiagnostic };

export function QuotaCenter({
  views,
  installations,
  agentUpdates,
  refreshProgress,
  onRefresh,
  onRecheck,
  onDetect,
  lang: language,
  client,
}: {
  views: QuotaSnapshotView[];
  installations: InstallationSummary[];
  agentUpdates: AgentUpdateActions;
  refreshProgress: AgentRefreshProgress | null;
  /** Manages this computer's extra agent sign-ins when given. */
  client?: CoreClient;
  onRefresh: () => void;
  /** Checks one agent's sign-in again, as after its login was opened. */
  onRecheck?: (installationId: string, providerId: string) => Promise<void>;
  onDetect?: (providerIds: string[]) => Promise<void>;
  lang?: ResolvedLanguage;
}) {
  const { resolvedLanguage } = useI18n();
  const lang = language ?? resolvedLanguage;
  return (
    <I18nProvider language={lang}><section className="workspace quota-center agent-management" aria-label={t("agentManagement.title", undefined, lang)}>

      <div className="quota-center-content">
        <div className="quota-center-intro">
          <p className="agent-management-description">{t("agentManagement.description", undefined, lang)}</p>
          <AgentRefreshControl progress={refreshProgress} onRefresh={onRefresh} lang={lang} />
        </div>
        <QuotaPanel views={views} installations={installations} agentUpdates={agentUpdates} onDetect={onDetect} onRecheck={onRecheck} management
          summary={<>{t("agentManagement.quotaCalculation", undefined, lang)}<QuotaCollectedTime views={views} /></>}
          accounts={client ? (providerId, installationId) => <AgentAccountsSection client={client} providerId={providerId} installationId={installationId} views={views} lang={lang} /> : undefined} />
      </div>
    </section></I18nProvider>
  );
}

/**
 * The refresh button of Agent management. Progress shows in the button itself (a ring that fills,
 * the count, a bar along its edge); the outcome stays beside it in the same row, and a clean
 * success fades out on its own while a problem stays until the next refresh.
 */
function AgentRefreshControl({ progress, onRefresh, lang }: { progress: AgentRefreshProgress | null; onRefresh: () => void; lang: ResolvedLanguage }) {
  const running = progress?.running ?? false;
  const total = progress?.total ?? 0;
  const completed = Math.min(progress?.completed ?? 0, total);
  const ratio = running && total ? completed / total : 0;
  const outcome = !progress || running ? null
    : progress.failed ? { tone: "error", short: t("agentManagement.refreshFailedShort", undefined, lang), full: t("agentManagement.refreshFailed", undefined, lang) }
    : !total ? { tone: "muted", short: t("agentManagement.noRefreshableShort", undefined, lang), full: t("agentManagement.noRefreshable", undefined, lang) }
    : progress.unavailable ? { tone: "warning", short: t("agentManagement.refreshPartialShort", { count: progress.unavailable }, lang), full: t("agentUi.refreshPartial", { count: progress.unavailable }, lang) }
    : { tone: "success", short: t("agentManagement.refreshDone", { count: total }, lang), full: t("agentManagement.refreshSuccess", { count: total }, lang) };
  const [faded, setFaded] = useState(false);
  useEffect(() => {
    setFaded(false);
    if (outcome?.tone !== "success") return;
    const timer = window.setTimeout(() => setFaded(true), 4000);
    return () => window.clearTimeout(timer);
  }, [progress, outcome?.tone]);
  const spoken = running ? (total ? t("agentManagement.progress", { completed, total }, lang) : t("agentManagement.fetchingList", undefined, lang)) : outcome?.full ?? "";
  const circumference = 2 * Math.PI * 6;
  return <div className="agent-refresh">
    <p className="quota-refresh-status" role="status" data-tone={outcome?.tone} data-faded={faded || undefined} data-tooltip={outcome && outcome.short !== outcome.full ? outcome.full : undefined}>
      {outcome && <>
        <svg className="agent-refresh-outcome-icon" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          {outcome.tone === "success" ? <path d="m3.5 8.5 3 3 6-7" /> : outcome.tone === "muted" ? <><circle cx="8" cy="8" r="6" /><path d="M8 7.5v3.5M8 5h.01" /></> : <><circle cx="8" cy="8" r="6" /><path d="M8 4.8v3.8M8 11h.01" /></>}
        </svg>
        <span aria-hidden="true">{outcome.short}</span>
      </>}
      <span className="agent-refresh-spoken">{spoken}</span>
    </p>
    <button className="quota-refresh-button" type="button" disabled={running} onClick={onRefresh} aria-busy={running}
      style={running ? { "--refresh-progress": `${ratio * 100}%` } as React.CSSProperties : undefined} data-running={running || undefined}>
      {running
        ? <svg className="agent-refresh-ring" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" data-indeterminate={!total || undefined}>
            <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeOpacity=".2" strokeWidth="2" />
            <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" transform="rotate(-90 8 8)"
              strokeDasharray={circumference} strokeDashoffset={total ? circumference * (1 - ratio) : circumference * .7} />
          </svg>
        : <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M20 7v5h-5M4 17v-5h5M6 7a7 7 0 0 1 12-1l2 6M4 12l2 6a7 7 0 0 0 12-1" /></svg>}
      {running ? t("agentManagement.refreshing", undefined, lang) : t("agentManagement.refreshStatus", undefined, lang)}
      {running && total > 0 && <span className="agent-refresh-count" aria-hidden="true">{completed}/{total}</span>}
    </button>
  </div>;
}

function ConversationTranscript({ taskId, revision, status, latestUserMessageId, transient, earlier, ...content }:
  { earlier?: ReactNode } &
  Omit<ComponentProps<typeof ConversationPages>, "children"> & Omit<ComponentProps<typeof ConversationContent>, "renderEntry" | "renderAgent">) {
  const renderResponseAgent = (providerId: string) => <span role="img" aria-label={t("app.agentResponse", { agent: providerLabel(providerId) })} data-tooltip={providerLabel(providerId)}><AgentIcon providerId={providerId} size="small" /></span>;
  return <ConversationPages taskId={taskId} revision={revision} status={status} latestUserMessageId={latestUserMessageId} transient={transient}>
    {earlier}
    <ConversationContent {...content} renderAgent={renderResponseAgent}
      renderEntry={item => item.kind === "lan_mention" && "job" in item
        ? <MentionReply client={content.client} key={item.itemId} job={(item as MentionItem).job} origin={(item as MentionItem).origin} />
        : <TimelineEntry item={item} active={!!content.activeTurnId && item.turnId === content.activeTurnId} key={item.itemId} />} />
  </ConversationPages>;
}

function ConversationStage({ history, ready, provider, notices, picker, approval, children }: {
  history: boolean; ready: boolean; provider: string; notices?: ReactNode; picker?: ReactNode; approval?: ReactNode; children: ReactNode;
}) {
  const { t } = useI18n();
  if (history) return <div className="composer-dock">{notices}{approval ?? children}</div>;
  return <div className="welcome-stage">
    <img className="welcome-logo" src={appLogo} alt="" aria-hidden="true" draggable={false} />
    <h2>{t("welcome.greeting")}</h2>
    <p>{ready ? t("welcome.readyAgentSelected", { agent: providerLabel(provider) }) : t("welcome.noAgentAvailable")}</p>
    {approval ?? <div className="welcome-composer">
      {picker && <div className="welcome-project-bar">{picker}</div>}
      {children}
    </div>}
  </div>;
}

function ConversationComposer({ context, submit, draft, edit, disabled, footer, children }: {
  context: ComponentProps<typeof ComposerForm>["context"]; submit: ComponentProps<typeof ComposerForm>["submit"]; draft: string; edit: (text: string) => void;
  disabled?: boolean; footer: ComponentProps<typeof ComposerFooter>; children: ReactNode;
}) {
  return <ComposerForm context={context} submit={submit} draft={draft} edit={edit} disabled={disabled} before={children}>
    <ComposerFooter {...footer} />
  </ComposerForm>;
}

function LanDevice({ device, onClose }: { device: "phone" | "browser"; onClose: () => void }) {
  const lan = useLan()!;
  const runtime = lan.runtime!;
  const { t, resolvedLanguage } = useI18n();
  const copy = lanCopy(resolvedLanguage);
  const [revision, retry] = useState(0);
  const [local, setLocal] = useState(false);
  const [status, setStatus] = useState<"pending" | "ready" | "error">("pending");
  const machine = lan.selected!.machine;
  const current = lan.histories.get(runtime.scope.key)?.find(t => t.id === runtime.scope.task);
  useEffect(() => {
    let stopped = false;
    let release: (() => void) | undefined;
    setStatus("pending");
    async function connect() {
      if (local) {
        release = await runtime.useLocal(device);
        if (stopped) release();
      } else {
        const caps = await runtime.call<{ features: string[] }>("capabilities");
        if (!caps.features.includes(device)) throw new Error(device);
        if (!stopped) await runtime.call("devices", device);
      }
      if (!stopped) setStatus("ready");
    }
    void connect().catch(() => { if (!stopped) setStatus("error"); });
    return () => { stopped = true; release?.(); };
  }, [runtime, device, local, revision]);
  const select = (value: boolean) => { setStatus("pending"); setLocal(value); };
  return <>
    <div className="workspace-toolbar">
      <label>{copy.source} <SelectField compact value={local ? "local" : "host"}
        onChange={value => select(value === "local")}>
        <option value="host">{machine}</option><option value="local">{copy.local}</option>
      </SelectField></label>
      {local && status === "ready" && <small data-tooltip={copy.lendDevice}>{copy.sharingDevice}</small>}
    </div>
    {status === "pending" ? <LoadingStatus layout="panel">{local ? copy.connectDevice : copy.deviceWaiting}</LoadingStatus>
      : status === "error" ? <InlineError onRetry={() => retry(n => n + 1)} retryLabel={t("welcome.retry")}>{local ? copy.localUnavailable : copy.deviceDenied}</InlineError>
      : device === "phone" ? <PhonePanel taskId={runtime.id} onClose={onClose} />
      : <BrowserPanel projectId={runtime.scope.project} taskId={runtime.id} open remote running={!!current?.running} onAgentOpen={() => {}} onHide={onClose} />}
  </>;
}

function LanTerminal({ onClose }: { onClose: () => void }) {
  const runtime = useLan()!.runtime!;
  const api = useMemo(() => projectHost(runtime.id, runtime).terminal(), [runtime]);
  const [roots, setRoots] = useState<string[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void runtime.call<string[]>("roots").then(list => { if (active) setRoots(list); })
      .catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [runtime]);
  if (error) return <p role="alert">{error}</p>;
  return roots.length ? <Suspense fallback={null}><TerminalDock singleInitialShell projectId={runtime.scope.project} api={api}
    directories={roots} open onClose={onClose} /></Suspense> : null;
}

function LanWorkspace({ project, onClose, file }: { project: LanProject; onClose: () => void; file?: { path: string; id: number } }) {
  const lan = useLan()!;
  const runtime = lan.runtime!;
  const current = lan.histories.get(project.key)?.find(t => t.id === runtime.scope.task);
  return <ReviewPanel runtime={runtime} remote taskId={runtime.id} analysisClient={runtime.client} running={!!current?.running}
    onClose={onClose} visible requestedPath={file?.path} fileRequestId={file?.id} />;
}

type LanProps = {
  hub?: CoreClient; openPanel?: (panel: Panel) => void;
  shell?: RefObject<HTMLElement | null>; workspaceOpen?: boolean; onOpenSubagent?: () => void;
  onReviewFile?: (path: string) => void;
  selected: LanProject; projects: ProjectSummary[]; onSelect: (id: ProjectId) => void; onOpenFolder?: () => void;
  mode: TranscriptMode; newConversation: RefObject<(() => void) | null>;
};

export function LanTaskHeading({ project }: { project: LanProject }) {
  const { t } = useI18n();
  const lan = useLan()!;
  const task = project.task;
  const current = task && lan.histories.get(project.key)?.find(row => row.id === task.id && row.project === project.id);
  return <div className="task-heading">
    <h1><bdi>{task ? taskDisplayTitle(current?.title ?? task.title) : t("nav.newConversation")}</bdi></h1>
    <span><bdi>{project.name}</bdi> · <bdi>{project.machine}</bdi></span>
  </div>;
}

export function LanConversation(props: LanProps) {
  const { selected } = props;
  const lan = useLan()!;
  const current = lan.catalogs.get(selected.key)?.projects.find(p => p.id === selected.id);
  const project = current ? { ...current, task: selected.task } : selected;
  const link = lan.status?.enabled && lan.status.links.find(l => l.key === project.key);
  return <ConnectedConversation key={[project.key, link && link.revision, project.id, project.version, project.task?.id].join(":")}
    {...props} selected={project} />;
}

// Only this adapter knows about LAN calls. The transcript, welcome screen,
// project picker, model menu, composer and history rows are shared with local tasks.
function ConnectedConversation({ hub, openPanel, shell, workspaceOpen, onOpenSubagent, selected, projects, onSelect, onOpenFolder, mode, newConversation, onReviewFile }: LanProps) {
  const lan = useLan()!;
  const { t, resolvedLanguage: lang } = useI18n();
  const copy = lanCopy(lang);
  const openFork = async (id: TaskId) => {
    if (!lan.runtime) return;
    const target = await lan.runtime.call<{ id: string; name: string; version: number }>("forkTarget", id);
    lan.refresh();
    lan.open({ ...selected, ...target, task: { id, title: task.title, provider, version: 1, running: false, project: target.id } });
  };
  const session = useLanConversation(selected, copy);
  const runtime = lan.runtime;
  const [capabilities, setCapabilities] = useState<{ owner: typeof runtime; features: string[] }>();
  useEffect(() => {
    if (!runtime) return;
    let live = true;
    void runtime.call<{ features: string[] }>("capabilities").then(result => {
      if (live && Array.isArray(result?.features)) setCapabilities({ owner: runtime, features: result.features });
    }).catch(() => { if (live) setCapabilities({ owner: runtime, features: [] }); });
    return () => { live = false; };
  }, [runtime]);
  const attachmentInput = useRef<HTMLInputElement>(null);
  const [subagent, setSubagent] = useState<string>();
  useEffect(() => { if (workspaceOpen) setSubagent(undefined); }, [workspaceOpen]);
  const { conversation, task, provider, models, choice, draft, sending, error, allowed } = session;
  const history = !!selected.task;
  const dictation = useRef<string | null>(null);
  useImperativeHandle(newConversation, () => () => {
    if (sending || (!history && draft)) return;
    lan.open({ ...selected, task: undefined });
  });
  const loading = useLoadingVisibility(!error && (!session.preview || (allowed && history && !conversation)));
  const options = session.agents.map(providerId => {
    const executor = { providerId, installationId: null };
    return { executor, key: executorKey(executor), quota: session.quotas.get(providerId) ?? null };
  });
  const active = task.activePrimaryRun;
  const messages = useMemo(() => (conversation?.messages ?? [])
    .filter(item => item.kind === "user_message" || item.kind === "assistant_message" || item.kind === "turn_files" || item.kind === "activity")
    .map(item => ({ ...item, taskId: task.taskId, itemId: item.itemId.replace("tool:" + selected.task?.id + ":", "tool:" + task.taskId + ":"),
      attachments: (item.attachments ?? []).map((file, index) => ({ name: file.name, mimeType: file.mimeType, integrity: file.integrity,
        path: lanAttachmentPath(task.taskId, item.itemId, index) })) })), [task.taskId, conversation, selected.task?.id]);
  const withMentions = useMentionTimeline(session.scope, task.taskId, messages);
  const pendingAgent = active && !conversation?.waiting
    ? { providerId: active.executor.providerId, turnId: active.turnId, connecting: false }
    : sending || session.syncing ? { providerId: provider, connecting: true } : undefined;
  const unavailable = session.missing || !session.preview || (history && !conversation);
  const picker = <ProjectPicker showLan projects={projects} selectedProject={lanSummary(selected)}
    disabled={sending} onSelect={onSelect} onOpenFolder={onOpenFolder} />;
  if (unavailable || loading.lingering) return <section className="workspace">
    {error ? <div className="conversation-loading"><InlineError onRetry={session.missing ? lan.refresh : session.refresh}
      retryLabel={t("welcome.retry")}>{error}</InlineError></div>
      : <ConversationLoading visible={loading.visible} />}
  </section>;
  const child = messages.find(item => item.itemId === subagent && activityOf(item));
  const approvals = conversation?.approvals ?? [];
  return <section className={`workspace ${history ? "has-history" : "empty-workspace"}`}
    data-accepts-pasted-files="" onDragOver={event => event.preventDefault()}
    onDrop={event => { event.preventDefault(); session.addFiles(Array.from(event.dataTransfer.files)); }}
    onPaste={event => {
      const files = Array.from(event.clipboardData.files);
      if (files.length) {
        event.preventDefault(); session.addFiles(files);
        const text = event.clipboardData.getData("text/plain");
        if (text && !sending) session.edit(draft + text);
      }
    }}>
    <input ref={attachmentInput} type="file" multiple hidden onChange={event => { session.addFiles(Array.from(event.target.files ?? [])); event.target.value = ""; }} />
    <RemoteConversationContext.Provider value={true}><TranscriptModeContext.Provider value={mode}>
      <ConversationTranscript client={lan.runtime?.client} onReviewFile={onReviewFile}
        earlier={conversation?.before && <button type="button" className="page-button lan-older" disabled={session.paging} onClick={session.loadOlder}>{copy.older}</button>}
        onForked={openFork}
        taskId={history ? task.taskId : null} revision={withMentions} status={String(active?.turnId ?? (pendingAgent ? "connecting" : "")) + ":" + session.paging}
        items={withMentions} activeTurnId={active?.turnId} pendingAgent={pendingAgent}
        latestUserMessageId={[...messages].reverse().find(item => item.kind === "user_message")?.itemId} onSubagent={id => { onOpenSubagent?.(); setSubagent(id); }} />
    </TranscriptModeContext.Provider></RemoteConversationContext.Provider>
    {child && lan.runtime && shell?.current && !workspaceOpen && createPortal(<SubagentPanel client={lan.runtime.client} key={child.itemId} item={child} items={messages}
      activeTurnId={active?.turnId} onClose={() => setSubagent(undefined)} />, shell.current)}
    <ConversationStage history={history} ready={!!provider} provider={provider} picker={picker}
      approval={approvals.length > 0 ? <div className="approval-dock" aria-label={t("app.pendingApprovals")}>
        {approvals.map(a => <ApprovalCard key={a.turnId + ":" + a.requestedAtSequence} approval={a}
          busy={session.responding === a.approvalId} disabled={!!session.responding || session.offline}
          onRespond={(option, value) => void session.answer(a, option, value)} />)}
        {error && <p role="alert">{error}</p>}
      </div> : null}>
      <ConversationComposer draft={draft} edit={session.edit} disabled={sending}
        context={{
          scope: session.scope, remote: selected, project: lanSummary(selected), projects, hasAttachments: session.files.items.length > 0,
          task: history ? task.taskId : null, timeline: messages, client: lan.runtime?.client, hub,
          features: capabilities && capabilities.owner === runtime ? capabilities.features : [], running: !!active,
          agents: options, current: task.preferredExecutor, start: () => lan.open({ ...selected, task: undefined }),
          fresh: text => {
            const scope = JSON.parse(session.scope); scope[4] = null;
            lan.drafts.set(JSON.stringify(scope), { text }); lan.open({ ...selected, task: undefined });
          },
          openTask: id => {
            const target = lan.histories.get(selected.key)?.find(row => row.project === selected.id && row.id === id);
            if (target) lan.open({ ...selected, task: target });
          },
          open: openPanel, switchAgent: session.select, onFork: openFork,
        }}
        submit={(event, text, agent) => { event.preventDefault(); void session.send(text, agent?.providerId); }} footer={{
          lang, selectedTask: task, selectedQuota: session.quotas.get(provider) ?? null, turnQuotaExhausted: false,
          executorOptions: options, sending: sending || session.files.pending > 0, cancelling: session.cancelling, submissionPending: session.blocked,
          draft: draft || (session.files.items.length ? t("app.attachment") : ""), onAddAttachment: () => attachmentInput.current?.click(), onSelect: session.select, onCancel: session.cancel,
          permissionPicker: <span className="mode-chip" data-tooltip={copy.runOn + " " + selected.machine}><bdi>{selected.machine}</bdi></span>,
          modelPicker: <ComposerModelPicker options={options} modelCache={models.cache} showQuotaFallback onOpen={session.refreshQuota} current={provider ? task.preferredExecutor : undefined}
            catalog={models.catalog} model={choice?.provider === provider ? choice.model ?? null : null} thinking={choice?.provider === provider ? choice.thinking ?? null : null}
            loading={models.loading} error={models.failed ? copy.failed : null} disabled={sending || !!active}
            onRetry={models.retry} onSelectAgent={session.select} onChoose={session.select} />,
          voiceInput: isTauri() ? <ComposerVoiceInput lang={lang} disabled={sending} onTranscript={(text, done) => {
            dictation.current ??= draft;
            session.edit(dictation.current + text);
            if (done) dictation.current = null;
          }} /> : undefined,
        }}>
        <AttachmentPreviews items={session.files.items} remove={session.removeFile} disabled={sending} />
        {session.files.error && <p className="error" role="alert">{session.files.error}</p>}
        {error && <InlineError onRetry={session.retry ? () => session.send() : session.refresh}
          retryLabel={session.retry ? copy.retry : t("welcome.retry")}>{error}</InlineError>}
        {conversation?.waiting && !approvals.length && <p role="status">{copy.waiting}</p>}
        {conversation?.truncated && <p role="status">{copy.truncated}</p>}
      </ConversationComposer>
    </ConversationStage>
  </section>;
}

export function ComposerFooter({
  lang,
  permissionPicker,
  modelPicker,
  voiceInput,
  modelSelectionPending = false,
  submissionPending = false,
  selectedTask,
  selectedQuota,
  quotaDiagnosticCode,
  turnQuotaExhausted,
  antigravityModels,
  executorOptions,
  selectedInstallationStatus,
  sending,
  cancelling,
  runningSendEnabled = false,
  steerHasAttachments = false,
  draft,
  onSelect,
  onCancel,
  onAddAttachment,
}: {
  onAddAttachment?: () => void;
  lang?: ResolvedLanguage;
  permissionPicker?: ReactNode;
  modelPicker?: ReactNode;
  voiceInput?: ReactNode;
  modelSelectionPending?: boolean;
  submissionPending?: boolean;
  selectedTask: TaskSummary;
  selectedQuota: QuotaSnapshotView["quota"];
  quotaDiagnosticCode?: string | null;
  turnQuotaExhausted: boolean;
  antigravityModels?: Record<string, string | null>;
  executorOptions: ExecutorOption[];
  selectedInstallationStatus?: InstallationStatus;
  sending: boolean;
  cancelling: boolean;
  runningSendEnabled?: boolean;
  steerHasAttachments?: boolean;
  draft: string;
  onSelect: (executor: ExecutorRef) => void;
  onCancel: () => void;
}) {
  const currentReading = executorOptions.find(option => sameExecutor(option.executor, selectedTask.preferredExecutor));
  const preferences = useAgentPreferences();
  const agentDisabled = preferences.disabled.includes(selectedTask.preferredExecutor.providerId) || (preferences.disabled.length > 0 && !executorOptions.length);
  const showRunningSend = runningSendEnabled && !!draft.trim() && !steerHasAttachments && !sending && !cancelling;
  const runningSendLabel = t(selectedTask.activePrimaryRun?.supportsSteering ? "composer.steer" : "composer.send", undefined, lang);
  const run = !showRunningSend && selectedTask.activePrimaryRun;
  return (
    <ComposerControls lang={lang} onAddAttachment={onAddAttachment} attachDisabled={sending} voiceInput={voiceInput}
      permission={<Fragment key="permission-control">{permissionPicker ?? <span className="mode-chip">{t("composer.localExecution", undefined, lang)}</span>}</Fragment>}
      stop={run ? { disabled: cancelling || ["interrupting", "disconnected"].includes(run.state), waiting: cancelling || run.state === "interrupting", onStop: onCancel } : null}
      send={{
        waiting: sending,
        disabled: !showRunningSend && (!draft.trim() || sending || submissionPending || modelSelectionPending || agentDisabled),
        label: showRunningSend ? runningSendLabel : undefined,
        tooltip: showRunningSend ? runningSendLabel : agentDisabled ? t("composer.enableInManagement", undefined, lang) : undefined,
      }}>
      <ContextUsageRing quota={selectedQuota} providerId={selectedTask.preferredExecutor.providerId} />
      {modelPicker ? <Fragment key="model-control">{modelPicker}</Fragment> : <AgentPicker
        current={selectedTask.preferredExecutor}
        currentDetail={currentReading?.detail ?? null}
        options={executorOptions}
        onSelect={onSelect}
        lang={lang}
        antigravityModels={antigravityModels}
        quotaIndicator={<QuotaRing inline
          quota={currentReading ? currentReading.quota ?? null : selectedQuota}
          providerId={selectedTask.preferredExecutor.providerId}
          diagnostic={quotaDiagnosticCode}
          turnQuotaExhausted={turnQuotaExhausted}
        />}
      />}
    </ComposerControls>
  );
}

function AgentPicker({
  current,
  currentDetail,
  options,
  onSelect,
  quotaIndicator,
  antigravityModels,
  lang,
}: {
  current: ExecutorRef;
  currentDetail?: string | null;
  options: ExecutorOption[];
  onSelect: (executor: ExecutorRef) => void;
  quotaIndicator?: ReactNode;
  antigravityModels?: Record<string, string | null>;
  lang?: ResolvedLanguage;
}) {
  const [open, setOpen] = useState(false);
  const detailsRef = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const dismissOutside = (event: PointerEvent) => {
      const details = detailsRef.current;
      if (details?.open && !details.contains(event.target as Node)) details.open = false;
    };
    const dismissEscape = (event: KeyboardEvent) => {
      const details = detailsRef.current;
      if (event.key === "Escape" && details?.open) {
        details.open = false;
        details.querySelector("summary")?.focus();
      }
    };
    document.addEventListener("pointerdown", dismissOutside, true);
    document.addEventListener("keydown", dismissEscape);
    return () => {
      document.removeEventListener("pointerdown", dismissOutside, true);
      document.removeEventListener("keydown", dismissEscape);
    };
  }, []);
  return (
    <details className="agent-picker" ref={detailsRef} onToggle={event => setOpen(event.currentTarget.open)}>
      <summary aria-label={t("composer.selectAgent", undefined, lang)} data-tooltip={t("composer.currentAgent", { name: providerLabel(current.providerId) }, lang)}>
        <AgentIcon providerId={current.providerId} size="small" />
        <b className="composer-control-label">{providerLabel(current.providerId)}</b>
        {currentDetail && <span className="agent-account-detail">{currentDetail}</span>}
        {quotaIndicator}
      </summary>
      {open && <AgentPickerMenu options={options} selectedKey={executorKey(current)} antigravityModels={antigravityModels} title={t("composer.nextRoundAgent", undefined, lang)} label={t("app.agentList", undefined, lang)} onSelect={option => {
        detailsRef.current?.removeAttribute("open");
        if (option.key !== executorKey(current)) onSelect(option.executor);
        focusComposerInput(detailsRef.current);
      }}/>}

    </details>
  );
}
