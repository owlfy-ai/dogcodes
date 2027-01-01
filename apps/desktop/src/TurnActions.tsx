import { ReviewStartRecovery, usePendingReview } from "./ReviewStartRecovery";
import { ReviewStartPending, reviewStartOperations } from "./reviewStartOperations";
import { useEnabledAgents } from "./agentPreferences";
import { useEffect, useRef, useState } from "react";
import { ulid } from "ulid";
import type { BootstrapSnapshot, CoreClient, ExecutorRef, HistoricalReviewKind, ReviewKind, TaskId, TimelineItem, TurnReviewRequest, TurnReviewRun } from "@dogcodes/protocol";
import { reviewFindingPath } from "./reviewTarget";
import { ReviewResult } from "./ReviewResult";
import { ReviewFailure } from "./reviewFailure";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { installationsForTask, readyAgentExecutors } from "./agentOptions";
import { ActionIcon, ReviewAgentPicker, useReviewChoice, reviewLabels } from "./ReviewActions";
import "./turnActions.css";
import { TurnForkAction } from "./TurnForkAction";
import { TurnStatistics } from "./TurnStatistics";
import { userFacingError } from "./userFacingError";
import { DropdownRefreshIcon } from "./DropdownRefreshIcon";
import { TurnReviewMenu } from "./TurnReviewMenu";
import { LoadingStatus } from "./LoadingStatus";
import { translate as t } from "./i18n";

// Translation keys under turnActions.review.* and turnActions.state.*.
const labels: Record<HistoricalReviewKind, string> = { code: "code", tests: "tests", requirements: "requirements", impact: "impact", security: "security", performance: "performance" };
const supportedKind = (kind: HistoricalReviewKind): kind is ReviewKind => kind === "code" || kind === "security" || kind === "performance";
const states = { queued: "queued", running: "running", cancelling: "cancelling", completed: "completed", failed: "failed", cancelled: "cancelled", interrupted: "interrupted" };
const active = (r: TurnReviewRun) => ["queued", "running", "cancelling"].includes(r.status);
const stopped = (r: TurnReviewRun) => r.status === "failed" || r.status === "interrupted";
const executorCache = new WeakMap<CoreClient, { at: number; promise: Promise<[BootstrapSnapshot, ExecutorRef[]]> }>();
function availableReviewExecutors(client: CoreClient, taskId: string, refresh = false): Promise<ExecutorRef[]> {
  const ready = client.modelReadyExecutors ?? client.reviewExecutors;
  if (!ready) return Promise.resolve([]);
  const cached = executorCache.get(client);
  const promise = !refresh && cached && Date.now() - cached.at < 1000 ? cached.promise : Promise.all([client.bootstrap(), ready.call(client)]);
  if (promise !== cached?.promise) executorCache.set(client, { at: Date.now(), promise });
  return promise.then(([snapshot, connected]) => readyAgentExecutors(installationsForTask(snapshot, taskId), connected));
}
const cache = new WeakMap<CoreClient, Map<TaskId, { at: number; promise: Promise<TurnReviewRun[]> }>>();
function reviews(client: CoreClient, taskId: TaskId, force = false) {
  let entries = cache.get(client); if (!entries) { entries = new Map(); cache.set(client, entries); }
  const old = entries.get(taskId); if (!force && old && Date.now() - old.at < 1000) return old.promise;
  const promise = client.turnReviews!(taskId); entries.set(taskId, { at: Date.now(), promise });
  return promise;
}
export function TurnActions({ client, items, hasChanges = false, turnId, completedAt, startedAt, onReviewFile, onForked }: {
  client: CoreClient; items: TimelineItem[]; hasChanges?: boolean; turnId: string; completedAt: string; startedAt: string; onReviewFile?: (path: string) => void; onForked?: (taskId: TaskId) => Promise<void> | void;
}) {
  const taskId = items[0].taskId;
  const [discoveredAgents, setExecutors] = useState<ExecutorRef[]>([]);
  const executors = useEnabledAgents(discoveredAgents);
  const { choice, executor, choose } = useReviewChoice(executors);
  const [runs, setRuns] = useState<TurnReviewRun[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [agentMenu, setAgentMenu] = useState(false);
  const [draft, setDraft] = useState<{ kind: ReviewKind; retryOf: string | null } | null>(null);
  const [loadingAgents, setLoadingAgents] = useState(false);
  const [agentError, setAgentError] = useState(false);
  const [cancelling, setCancelling] = useState<string | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const mounted = useRef(true);
  const scope = `turn:${turnId}`;
  const pending = usePendingReview(taskId, scope);
  const freshRuns = useRef(new Set<string>());
  const busyRef = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const needAgents = !!draft || runs.some(run => run.report?.findings.length);
  useEffect(() => {
    if (!needAgents) return;
    let valid = true;
    setLoadingAgents(true);
    setAgentError(false);
    void availableReviewExecutors(client, taskId, !!draft).then(list => {
      if (valid) setExecutors(list);
    }).catch(() => {
      if (valid) { setExecutors([]); setAgentError(true); }
    }).finally(() => { if (valid) setLoadingAgents(false); });
    return () => { valid = false; };
  }, [client, taskId, draft, needAgents]);
  useEffect(() => {
    if (draft) card.current?.focus();
  }, [draft]);
  function configure(kind: ReviewKind, retryOf: string | null = null) {
    setAgentMenu(false);
    setLoadingAgents(true);
    setDraft({ kind, retryOf });
  }
  function dismiss() {
    setAgentMenu(false);
    setDraft(null);
    trigger.current?.focus();
  }
  useEffect(() => {
    if (!client.turnReviews || busy || cancelling) return;
    let valid = true; let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      try { const list = (await reviews(client, taskId)).filter(r => r.request.turnId === turnId); if (!valid) return; setRuns(list); setError(previous => previous === t("turnActions.statusFailed") ? "" : previous); timer = setTimeout(load, list.some(active) ? 1500 : 10000); }
      catch { if (valid) { setError(t("turnActions.statusFailed")); timer = setTimeout(load, 5000); } }
    };
    void load(); return () => { valid = false; clearTimeout(timer); };
  }, [client, taskId, turnId, busy, cancelling]);
  async function start(kind: ReviewKind, retryOf: string | null = null) {
    if (!hasChanges || !executor || !client.startTurnReview || busyRef.current || pending || loadingAgents || inProgress(kind)) return;
    busyRef.current = true; setBusy(true); setError("");
    const request: TurnReviewRequest = { taskId, turnId, runId: `run_${ulid()}`, executor, ...(choice?.model ? { model: choice.model, thinking: choice.thinking } : {}), kind, retryOf, recheckOf: runs.find(run => run.request.runId === retryOf)?.request.recheckOf ?? null };
    try {
      const run = await reviewStartOperations.send(client, scope, request);
      received(run);
    } catch (e) {
      if (!mounted.current) return;
      if (e instanceof ReviewStartPending) dismiss();
      else setError(userFacingError(e, t("turnActions.startFailed")));
    } finally { busyRef.current = false; if (mounted.current) setBusy(false); }
  }
  function received(run: TurnReviewRun) {
    cache.get(client)?.delete(taskId);
    if (!mounted.current) return;
    freshRuns.current.add(run.request.runId);
    setRuns(old => [run, ...old.filter(value => value.request.runId !== run.request.runId)]);
    setDraft(null); setError("");
  }
  async function cancel(run: TurnReviewRun) {
    if (cancelling || !client.cancelTurnReview) return;
    setError(""); setCancelling(run.request.runId);
    try {
      await client.cancelTurnReview(taskId, run.request.runId);
      cache.get(client)?.delete(taskId);
    } catch (e) { setError(userFacingError(e, t("turnActions.cancelFailed"))); }
    finally { setCancelling(null); }
  }
  async function copy() {
    const final = [...items].reverse().find(i => i.kind === "assistant_message" || (i.kind === "activity" && (() => { try { return JSON.parse(i.text).type === "message"; } catch { return false; } })()));
    if (!final) return;
    try { await navigator.clipboard.writeText(final.kind === "activity" ? JSON.parse(final.text).text : final.text); setCopied(true); }
    catch { setError(t("turnActions.copyFailed")); }
  }
  const inProgress = (kind: ReviewKind) => runs.some(run => active(run) && run.request.kind === kind);
  const blocked = busy || !!pending;
  const disabledReason = !client.startTurnReview ? t("turnActions.desktopOnly") :
    agentError ? t("turnActions.agentsFailed") : !executor ? t("projectRun.noAgent") : "";
  return <div className="turn-actions-section">
    <div className="turn-actions" aria-label={t("turnActions.label")}>
      <div className="turn-actions-left">
        <button type="button" className="turn-action" aria-label={t("turnActions.copyReply")} data-tooltip={t(copied ? "markdown.copy.copied" : "turnActions.copy")} onClick={() => void copy()}><ActionIcon name="copy"/></button>
        <TurnStatistics items={items} turnId={turnId} startedAt={startedAt} completedAt={completedAt}/>
        {hasChanges && <TurnReviewMenu trigger={trigger} disabled={blocked} unavailable={inProgress} onChoose={configure}/>}
        <TurnForkAction client={client} taskId={taskId} turnId={turnId} onForked={onForked}/>
        <time dateTime={completedAt} data-tooltip={t("turnActions.timing", { start: new Date(startedAt).toLocaleString(), end: new Date(completedAt).toLocaleString(), seconds: Math.max(0, Math.round((Date.parse(completedAt)-Date.parse(startedAt))/1000)) })}>{new Date(completedAt).toLocaleString(undefined, { month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit" })}</time>
      </div>
    </div>
    {hasChanges && draft && <div className="turn-review-draft" ref={card} tabIndex={-1} role="group" aria-label={reviewLabels[draft.kind]}
      onKeyDown={event => {
        if (event.key === "Escape" && !agentMenu && !busy) { event.preventDefault(); event.stopPropagation(); dismiss(); }
      }}>
      <div className="turn-review-heading">
        <ActionIcon name={draft.kind}/><strong>{reviewLabels[draft.kind]}</strong>
        <span>{t("turnActions.currentCode")}</span>
        <button type="button" className="turn-action" disabled={busy} aria-label={t("common.close")} data-tooltip={t("common.close")} onClick={dismiss}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"/></svg>
        </button>
      </div>
      <div className="turn-review-setup">
        {busy ? <LoadingStatus>{t("reviewRecovery.starting")}</LoadingStatus> :
          loadingAgents ? <LoadingStatus>{t("reviewActions.agentList")}</LoadingStatus> :
          disabledReason ? <span role="status">{disabledReason}</span> :
          <ReviewAgentPicker showSelection client={client} taskId={taskId} executors={executors} choice={choice} open={agentMenu} onOpenChange={setAgentMenu} onSelect={choose}/>}
        {!busy && !loadingAgents && disabledReason && client.startTurnReview &&
          <button type="button" className="turn-action turn-review-icon" aria-label={t("common.retry")} data-tooltip={t("common.retry")}
            onClick={() => configure(draft.kind, draft.retryOf)}><DropdownRefreshIcon refreshing={false}/></button>}
        <button type="button" className="turn-review-start" disabled={blocked || loadingAgents || !!disabledReason || inProgress(draft.kind)}
          onClick={() => void start(draft.kind, draft.retryOf)}>
          <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4 3.5a1 1 0 0 1 1.5-.87l7.5 4.5a1 1 0 0 1 0 1.74l-7.5 4.5A1 1 0 0 1 4 12.5z"/></svg>
          {t("turnActions.startReview")}
        </button>
      </div>
    </div>}
    {copied && <span role="status" className="turn-action-feedback">{t("markdown.copy.copied")}</span>}
    <ReviewFailure error={error}/>
    <ReviewStartRecovery client={client} taskId={taskId} scope={scope} busy={busy} onRecovered={received}/>
    {[...runs].sort((a, b) => b.createdAt.localeCompare(a.createdAt)).map(run => {
      const { kind, runId, executor: reviewer, model } = run.request;
      const status = cancelling === runId ? "cancelling" : run.status;
      const running = active(run);
      // Keep live controls and past reports available even if the snapshot is gone.
      if (!hasChanges && !running && !run.report && run.status !== "completed") return null;
      const actionLabel = t(running ? "turnActions.cancelReview" : stopped(run) ? "reviewFailure.retry" : "turnActions.recheck");
      return <details className="turn-review-result" key={runId} data-status={status}
        open={freshRuns.current.has(runId) || running || stopped(run) ? true : undefined}>
        <summary>
          <ActionIcon name={kind}/><strong>{t(`turnActions.review.${labels[kind]}`)}</strong>
          <span className="turn-review-author"><AgentIcon providerId={reviewer.providerId}/><span>{providerLabel(reviewer.providerId)}{model && ` · ${model}`}</span></span>
          <span className="turn-review-status" role="status">{t(`turnActions.state.${states[status]}`)}</span>
          <svg className="turn-review-chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>
        </summary>
        <ReviewResult client={client} run={run} executor={executor}
          onReviewFinding={onReviewFile ? finding => onReviewFile(reviewFindingPath(finding)) : undefined}/>
        <footer>
          <small><time dateTime={run.createdAt} data-tooltip={new Date(run.createdAt).toLocaleString()}>{new Date(run.createdAt).toLocaleString(undefined, {month:"numeric", day:"numeric", hour:"2-digit", minute:"2-digit"})}</time> · {t(run.workspaceReview ? "turnActions.currentCode" : "turnActions.historicalReview")}</small>
          {running ? client.cancelTurnReview && <button type="button" className="turn-action turn-review-icon turn-review-stop"
            aria-label={actionLabel} data-tooltip={actionLabel} disabled={!!cancelling || status === "cancelling"} onClick={() => void cancel(run)}>
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <circle cx="10" cy="10" r="8" fill="none" stroke="currentColor" strokeWidth="1.5"/>
              <rect x="6.75" y="6.75" width="6.5" height="6.5" rx="1.25" fill="currentColor"/>
            </svg>
          </button> : hasChanges && supportedKind(kind) && <button type="button" className="turn-action turn-review-icon"
            aria-label={actionLabel} data-tooltip={actionLabel} aria-description={t("turnActions.recheckTooltip")}
            disabled={blocked || inProgress(kind)} onClick={() => configure(kind, run.workspaceReview ? runId : null)}>
            <DropdownRefreshIcon refreshing={false}/>
          </button>}
        </footer>
      </details>;
    })}
  </div>;
}
