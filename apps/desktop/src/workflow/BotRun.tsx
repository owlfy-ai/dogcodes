import { useEffortLabel } from "../ComposerModelPicker";
import { InlineError } from "../InlineError";
import { Fragment, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { permissionKind } from "../permissionPresentation";
import { executorKey } from "../agentOptions";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { t, useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { recoveryLabel, runCopy } from "../i18n/botRun";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy, stepIssue } from "../i18n/workflowDetail";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import type { Item } from "./BotHome";
import type { Plan, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import { analyzeWorkflow, canRetryStep, pendingAction, workspaceTask, type NodeInfo } from "./workflowGraph";
import { latestRework, ReworkLinks } from "./ReworkLinks";
import { RunLinks, routeWorkflow } from "./RunLinks";
import { RunHistorySummary } from "./RunHistorySummary";
import { Respond, TeamPanel } from "./TeamPanel";
import { DeliveryOutcome, DeliveryPanel } from "./DeliveryPanel";
import { deliveryCopy, deliveryIssue, deliveryLabel } from "../i18n/delivery";
import "./BotRun.css";

const paths = {
  folder: "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
  branch: "M12 3v8M5 17v-3a3 3 0 0 1 3-3h8a3 3 0 0 1 3 3v3M2 17h6v5H2zM16 17h6v5h-6zM9 2h6v5H9z",
  inbox: "M3 13l3-9h12l3 9v6H3zM3 13h5l2 3h4l2-3h5",
  check: "m5 12 4 4 10-10",
  dismiss: "M6 6l12 12M18 6 6 18",
  down: "m6 9 6 6 6-6",
  next: "m9 6 6 6-6 6",
  alert: "M12 6v7m0 4v.5",
  rerun: "M3 11a9 9 0 1 1 2.6 7.4M3 4v7h7",
  pause: "M8 5v14M16 5v14",
  resume: "M6 4l13 8-13 8Z",
  cancel: "M6 5h12a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Z",
  chat: "M20 14a3 3 0 0 1-3 3H10l-6 4V6a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3Z",
};
function Icon({ name }: { name: keyof typeof paths }) {
  return (
    <svg
      className="br-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}

export { Icon as RunIcon };

function Report({
  info,
  excerpt,
  compact,
  id,
  request,
}: {
  info: NodeInfo;
  excerpt?: string;
  compact?: boolean;
  id: string;
  request: WorkflowRequest;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const c = runCopy(lang),
    d = pickCopy(lang);
  const [expanded, show] = useState(false);
  const [full, setFull] = useState<string>();
  const [error, setError] = useState("");
  const [loading, load] = useState(false);
  const attempt = info.latest;
  const provider = info.node.executor.providerId;
  async function read() {
    if (!attempt) return;
    show(true);
    if (loading) return;
    if (full !== undefined) return;
    load(true);
    setError("");
    try {
      setFull(await request<string>({ type: "report", id, nodeId: info.node.id, attempt: attempt.number }));
    } catch (e) {
      setError(d.reportError.replace("{message}", e instanceof Error ? e.message : String(e)));
    } finally {
      load(false);
    }
  }
  const visible = expanded && full !== undefined ? full || d.emptyReport : excerpt;
  const label = error ? d.retry : expanded ? c.collapse : excerpt ? c.expand : d.viewReport;
  return (
    <div className="br-report">
      <button
        type="button"
        className="br-report-trigger"
        aria-expanded={expanded && !error}
        disabled={!attempt}
        aria-label={(error ? d.retry : expanded ? c.collapse : d.viewReport) + " · " + providerLabel(provider, lang)}
        onClick={() => (expanded && !error ? show(false) : void read())}
      >
        {!compact && (
          <>
            <AgentIcon providerId={provider} size="small" />
            <strong>{providerLabel(provider, lang)}</strong>
          </>
        )}
        <span>{label}</span>
        <Icon name="down" />
      </button>
      {visible && (
        <div
          className={expanded && full !== undefined ? "br-full" : "br-preview"}
          inert={!expanded || full === undefined}
        >
          <MarkdownMessage text={visible} />
        </div>
      )}
      {expanded && loading && <LoadingStatus>{d.loadingReport}</LoadingStatus>}
      {expanded && error && <div role="alert">{error}</div>}
    </div>
  );
}

/** Steps shown in the brief before the rest fold into a count. */
const CHIPS = 8;

// A research-only worker can use supervised access when its driver has no
// read-only mode. Never collapse grants, device use or multi-project work.
function isSimpleResearch(plan: Plan) {
  const [node] = plan.nodes;
  const supervision = plan.supervision;
  return plan.nodes.length === 1 && node.kind === "research" &&
    (node.access === "read_only" || node.access === "supervised") &&
    !node.devices?.length && !plan.fullAccess && !plan.delivery && !plan.schedule &&
    !supervision?.companions?.length && !supervision?.parent && !supervision?.criteria?.length &&
    !supervision?.watchPr && !supervision?.patrolMinutes && !supervision?.delayMinutes;
}

type RunAction = Exclude<WorkflowControl["action"], "retry" | "continue">;

export function RunControls({
  status,
  busy,
  onAdjust,
  onControl,
}: {
  onAdjust?: () => void;
  status: Workflow["status"];
  busy: boolean;
  onControl: (action: RunAction) => void;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const c = runCopy(lang);
  const d = pickCopy(lang);
  const [action, setAction] = useState<RunAction | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  // The task center hides the controls until the confirmation has unmounted.
  useLayoutEffect(() => {
    if (!action) {
      trigger.current?.focus({ preventScroll: true });
      trigger.current = null;
    }
  }, [action]);
  const toggle = status === "active" ? "pause" : status === "paused" ? "resume" : null;
  if (!toggle && status !== "needs_attention") return null;
  const dismiss = () => {
    setAction(null);
  };
  const name = (kind: RunAction) => (kind === "cancel" ? c.stop : d[kind]);
  const confirmLabel = action === "cancel" ? c.confirmStop : action === "pause" ? c.confirmPause : c.confirmResume;
  const dismissLabel = assistantCopy(lang).dismiss;
  const adjustLabel = botCopy(lang).adjust;
  const button = (kind: RunAction) => (
    <button
      type="button"
      className={"br-" + kind}
      aria-label={name(kind)}
      data-tooltip={name(kind)}
      disabled={busy}
      aria-expanded={action === kind}
      onClick={(event) => {
        trigger.current = event.currentTarget;
        setAction(action === kind ? null : kind);
      }}
    >
      <Icon name={kind} />
    </button>
  );
  return (
    <>
      <div className="br-controls" role="group" aria-label={botCopy(lang).control}>
        {onAdjust && status === "active" && (
          <button type="button" className="br-adjust" disabled={busy} onClick={onAdjust}
            aria-label={adjustLabel} data-tooltip={adjustLabel}>
            <Icon name="chat" />
          </button>
        )}
        {toggle && button(toggle)}
        {button("cancel")}
      </div>
      {action && (
        <div
          className="br-confirm"
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              dismiss();
            }
          }}
        >
          <span role="status">{d[`${action}Body`]}</span>
          <button type="button" autoFocus disabled={busy} onClick={dismiss}
            aria-label={dismissLabel} data-tooltip={dismissLabel}>
            <Icon name="dismiss" />
          </button>
          <button
            type="button"
            className={"br-" + action}
            aria-label={confirmLabel}
            data-tooltip={confirmLabel}
            disabled={busy}
            onClick={() => {
              trigger.current = null;
              setAction(null);
              onControl(action);
            }}
          >
            <Icon name="check" />
          </button>
        </div>
      )}
    </>
  );
}

type ApprovalNote = {node:string;attempt:number;at:number;state:"pending"|"resolved"|"expired"};
interface RunProps {
  projects?:ProjectSummary[];
  workflows?:Workflow[];
  openProjectRun?:(id:string)=>void;
  id: string;
  plan: Plan;
  flow?: Workflow;
  project?: ProjectSummary;
  planner?: string;
  events: Item[];
  tasks?: TaskSummary[];
  request: WorkflowRequest;
  linked: boolean;
  busy: boolean;
  /** The turn that planned this task is still being finished. */
  starting?: boolean;
  ready: boolean;
  registerDirectory?: boolean;
  /** The Bot starts this plan itself, so nothing has to be approved here. */
  automatic?: boolean;
  /** Offered when the plan needs the user to start it, or did not start. */
  authorize?: () => void;
  onAsk: (summarize?: boolean) => void;
  onOpen: () => void;
  onOpenTask: (id: string) => void;
  onControl: (action: RunAction | "continue") => void;
  controlIssue?: { nodeId?: string; message: string };
  onRetry: (id: string) => void;
}
export function BotRun({
  projects,workflows,openProjectRun,
  id,
  plan,
  flow,
  project,
  planner,
  events,
  tasks,
  request,
  linked,
  busy,
  starting,
  ready,
  registerDirectory,
  automatic,
  authorize,
  onAsk,
  onOpen,
  onOpenTask,
  onControl,
  controlIssue,
  onRetry,
}: RunProps) {
  const { resolvedLanguage: lang } = useI18n();
  const b = botCopy(lang),
    c = runCopy(lang),
    d = pickCopy(lang),
    a = assistantCopy(lang);
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const [historyOpen, setHistoryOpen] = useState(false);
  const [approvals, setApprovals] = useState<ApprovalNote[] | null>([]);
  const loadHistory = useRef(request);
  loadHistory.current = request;
  useEffect(() => {
    if (!historyOpen || !flow?.id) return;
    let disposed = false;
    void loadHistory.current<ApprovalNote[]>({type:"approval_history",id:flow.id})
      .then(rows => { if (!disposed) setApprovals(Array.isArray(rows) ? rows : []); })
      .catch(() => { if (!disposed) setApprovals(null); });
    return () => { disposed = true; };
  }, [historyOpen, flow?.id, flow?.version]);
  const effortLabel = useEffortLabel();
  const infos = useMemo(() => analyzeWorkflow({ plan, delivery: flow?.delivery, attempts: flow?.attempts ?? {}, clock: flow?.clock, continuedAfter: flow?.continuedAfter }), [plan, flow]);
  const repair = latestRework(flow);
  const stages: NodeInfo[][] = [];
  for (const info of infos) (stages[info.depth] ??= []).push(info);
  const output = infos.filter(
    ({ node }) => node.id === plan.deliverable || plan.additionalDeliverables?.includes(node.id)
  );
  const finished = infos.filter((i) => i.state === "succeeded").length;
  const live = flow?.status === "active";
  const desk = flow?.desk;
  const primary = plan.supervision?.executor;
  const coordinating = desk?.pending?.coordinator ?? desk?.history.at(-1)?.wake?.coordinator;
  const latestBlock = desk?.quotaBlocks?.at(-1);
  const retryTime = (at: number) => {
    const date = new Date(at);
    return date.toLocaleString(lang, {
      ...(date.toDateString() === new Date().toDateString() ? {} : { month: "numeric", day: "numeric" }),
      hour: "2-digit", minute: "2-digit",
    });
  };
  const primaryActive = primary && coordinating && executorKey(coordinating) === executorKey(primary);
  const pendingReset = live && latestBlock && desk?.pending?.ticket === latestBlock.ticket &&
    desk.retryConsultAt && desk.retryConsultAt > latestBlock.at
    ? desk.retryConsultAt : null;
  const lastDecision = desk?.history.at(-1);
  const restored = latestBlock && lastDecision?.wake.coordinator && primary &&
    lastDecision.at >= latestBlock.at && executorKey(lastDecision.wake.coordinator) === executorKey(primary);
  const coordinatorLabel = latestBlock && primary && flow?.status !== "cancelled"
    ? pendingReset
      ? b.quotaWait + " · " + retryTime(pendingReset)
      : desk?.attention === "coordinator_quota_exhausted"
      ? t("agentUi.exhausted", undefined, lang)
      : !coordinating ? null
      : primaryActive
      ? providerLabel(primary.providerId, lang) + " · " + (restored ? b.switchedBack : b.coordinatingAgain)
      : b.coordinatorLabel + " · " + b.handoff(providerLabel(primary.providerId, lang), providerLabel(coordinating.providerId, lang))
    : null;
  const hubProvider = coordinatorLabel ? (coordinating ?? latestBlock?.executor)?.providerId : planner;
  const needsInput = infos.some((info) => pendingAction(info.latest, tasks));
  const recoveryStatus = recoveryLabel(lang, flow);
  const status = needsInput
    ? d.statusLabel.needs_attention
    : recoveryStatus ? recoveryStatus
    : flow?.delivery?.ready ? deliveryLabel(lang,plan,flow.delivery.adopted)
    : flow
    ? d.statusLabel[flow.status]
    : events.length
    ? b.started
    : authorize
    ? automatic ? c.startFailed : c.proposed
    : automatic && starting
    ? c.starting
    : b.expired;
  const scopes = [plan, ...(plan.supervision?.companions ?? []).map((child) => child.plan)];
  const write = scopes.some((scope) => scope.nodes.some((node) => node.access === "write"));
  const supervised = scopes.some((scope) => scope.nodes.some((node) => node.access === "supervised"));
  const deviceGrants = scopes.flatMap((scope) => {
    const title = projects?.find((p) => p.projectId === scope.projectId)?.displayName ?? scope.goal;
    const grants = new Map<string, Set<string>>();
    for (const node of scope.nodes) {
      if (!node.devices?.length) continue;
      const agent = providerLabel(node.executor.providerId, lang);
      const devices = grants.get(agent) ?? new Set<string>();
      for (const device of node.devices) devices.add(c.devices[device]);
      grants.set(agent, devices);
    }
    return Array.from(grants, ([agent, devices]) =>
      (scopes.length > 1 ? title + " · " : "") + c.deviceGrant(agent, [...devices].join(lang.startsWith("zh") ? "、" : ", "))
    );
  });
  const parallel = (size: number) => size > 1 && (plan.maxParallel ?? size) >= size;
  const { gaps, rails } = routeWorkflow(stages, output);
  const layered = stages.length > 1;
  const sequence = (depth: number) => String(depth + 1).padStart(2, "0");
  const byId = new Map(infos.map((info) => [info.node.id, info]));
  const names = (ids: string[]) =>
    ids
      .map((id) => {
        const node = byId.get(id)?.node;
        return node ? providerLabel(node.executor.providerId, lang) : id;
      })
      .join(" + ");
  const newest = events.slice().reverse();
  const synthesis = newest.find(e => e.event === "bot.summary")?.data.text;
  const deliveries = output.flatMap((info) => {
    const event = newest.find(
      (row) =>
        row.data.node === info.node.id &&
        row.data.result === "succeeded" &&
        (row.data.attempt == null || !info.latest || row.data.attempt === info.latest.number)
    );
    return info.state === "succeeded" || (!info.latest && event?.data.excerpt)
      ? [{ info, excerpt: event?.data.excerpt }]
      : [];
  });
  function report(info: NodeInfo, excerpt?: string, compact = false) {
    return (
      flow && (
        <Report
          key={info.node.id + "-" + info.latest?.number}
          info={info}
          excerpt={excerpt}
          compact={compact}
          id={flow.id}
          request={request}
        />
      )
    );
  }
  function executionLog() {
    const blocks = desk?.quotaBlocks;
    const log: (Item | { at: number; key: string; note: string })[] = events.filter(e=>e.event!=="workflow.message" && e.event!=="bot.summary");
    for (const m of flow?.messages ?? []) {
      const signal = desk?.history.find(h=>h.wake.ticket===m.ticket)?.wake.signal;
      const from = m.ticket === null ? c.mailUser : signal?.to===m.node && signal.node ? names([signal.node]) : b.coordinatorLabel;
      log.push({key:m.id, at:m.at, note:from+" → "+names([m.node])+" · "+d.attemptN.replace("{n}",String(m.attempt))+" · "+c.mail[m.status]});
    }
    if (!desk || !blocks?.length || !primary) return log.sort((a,b)=>a.at-b.at);
    for (const block of blocks) {
      log.push({
        key: "quota-" + block.ticket,
        at: block.at,
        note: [b.coordinatorLabel, providerLabel(block.executor.providerId, lang), t("agentUi.exhausted", undefined, lang)].join(" · "),
      });
    }
    let previous = primary;
    let lastTicket = 0;
    for (const { at, wake } of desk.history) {
      const current = wake.coordinator;
      if (!current || at < blocks[0].at) continue;
      const switched = executorKey(current) !== executorKey(previous);
      const resumed = blocks.some((block) => block.ticket > lastTicket && block.ticket < wake.ticket);
      if (switched || resumed) {
        const note = executorKey(current) === executorKey(primary)
          ? b.switchedBack + " · " + providerLabel(current.providerId, lang)
          : b.coordinatorLabel + " · " + b.handoff(providerLabel(previous.providerId, lang), providerLabel(current.providerId, lang));
        log.push({ key: "coordinator-" + wake.ticket, at, note });
      }
      previous = current;
      lastTicket = wake.ticket;
    }
    return log.sort((a, b) => a.at - b.at);
  }

  /** What a step is waiting for or failed on, shared by the brief and the full view. */
  function troubleOf(info: NodeInfo) {
    const { latest } = info;
    const action = pendingAction(latest, tasks);
    const waiting = latest?.phase.state === "failed" ? latest.phase.retryAt : null;
    const error = waiting == null && (latest?.phase.state === "failed" || latest?.phase.state === "unknown")
      ? latest.phase.reason : null;
    const canRetry = error !== null && !!flow && canRetryStep(flow, info);
    return { action, waiting, error, canRetry };
  }
  function resumesAt({ latest }: NodeInfo, at: number) {
    const quota = latest?.phase.state === "failed" && latest.phase.reason === "quota_exhausted";
    const reason = latest?.phase.state === "failed" ? latest.phase.reason : undefined;
    const cause = quota ? b.quotaWait : reason ? stepIssue(lang, reason) : "";
    return [cause, b.resumeAt + " " + retryTime(at)].filter(Boolean).join(" · ");
  }

  function renderChip(info: NodeInfo) {
    const { node, latest } = info;
    const { action, waiting, error } = troubleOf(info);
    const state = action || waiting != null ? "attention" : !latest && flow?.status === "cancelled" ? "cancelled" : info.state;
    const provider = (latest?.executor ?? node.executor).providerId;
    const label = action
      ? d.statusLabel.needs_attention
      : waiting != null
      ? resumesAt(info, waiting)
      : error === "user_stopped"
      ? c.stopped
      : flow ? d.nodeState[state === "attention" ? info.state : state] : "";
    const name = [providerLabel(provider, lang), d.kind[node.specialty ?? node.kind], label].filter(Boolean).join(" · ");
    const instruction = node.instruction.length > 160 ? node.instruction.slice(0, 160) + "…" : node.instruction;
    const content = <>
      <AgentIcon providerId={provider} size="small" />
      {d.kind[node.specialty ?? node.kind]}
      {state === "succeeded" ? <Icon name="check" /> : state === "attention" || error ? <Icon name="alert" /> : <i />}
    </>;
    const shared = { className: "br-chip", "data-chip": node.id, "data-state": state, "data-tooltip": name + "\n" + instruction, "aria-label": name };
    const task = workspaceTask(info, tasks);
    return task
      ? <button type="button" key={node.id} {...shared} onClick={() => onOpenTask(task)}>{content}</button>
      : <span key={node.id} role="img" {...shared}>{content}</span>;
  }

  function renderAlert(info: NodeInfo) {
    const { node, latest } = info;
    const { action, waiting, error, canRetry } = troubleOf(info);
    if (flow?.status === "cancelled" || !latest || (!action && error === null && (waiting == null || !live))) return null;
    if (error === "user_stopped" && !canRetry) return null;
    const provider = (latest.executor ?? node.executor).providerId;
    return (
      <li key={node.id} data-alert={node.id}>
        <Icon name="alert" />
        <span>
          <strong>{providerLabel(provider, lang)} · {d.kind[node.specialty ?? node.kind]}</strong>{" "}
          {action ? d[action === "question" ? "waitingAnswer" : "waitingApproval"]
            : waiting != null ? resumesAt(info, waiting)
            : controlIssue?.nodeId === node.id ? controlIssue.message
            : error === "user_stopped" ? c.stopNote : stepIssue(lang, error!)}
        </span>
        {action ? <button type="button" onClick={() => onOpenTask(latest.taskId)}>{d[action]}</button>
          : canRetry && <button type="button" disabled={busy} onClick={() => onRetry(node.id)}>{d.retry}</button>}
      </li>
    );
  }

  function renderNode(info: NodeInfo) {
    const { node, state, latest, dependencies } = info;
    const task = workspaceTask(info, tasks);
    const { action, waiting, error, canRetry } = troubleOf(info);
    const cancelled = !latest && flow?.status === "cancelled";
    const running = state === "running" && !action;
    const label = error === "user_stopped" ? c.stopped : action
      ? d.statusLabel.needs_attention
      : cancelled
      ? d.nodeState.cancelled
      : !flow
      ? ""
      : !latest && !dependencies.length && live
      ? c.queued
      : running && latest?.phase.state !== "running"
      ? c.preparing
      : d.nodeState[state];
    const inputs = node.inputs ?? [];
    const received =
      latest?.inputs?.length ?? inputs.filter((id) => byId.get(id)?.state === "succeeded").length;
    const kind = node.kind === "evaluate" && inputs.length > 1 ? c.merge : d.kind[node.specialty ?? node.kind];
    const sources = dependencies.map((id) => byId.get(id)!);
    const carried = sources.filter((source) => source.depth < info.depth - 1);
    const direct = sources.filter((source) => source.depth === info.depth - 1).map((source) => source.node.id);
    const reports = direct.filter((id) => inputs.includes(id));
    const order = direct.filter((id) => !inputs.includes(id));
    const upstream = info.blockedBy.length
      ? d.blockedBy.replace("{nodes}", names(info.blockedBy))
      : info.waitingOn.length && flow && !cancelled
      ? d.waitingOn.replace("{nodes}", names(info.waitingOn))
      : [reports.length && c.from + " " + names(reports), order.length && c.after + " " + names(order)]
          .filter(Boolean)
          .join(" · ");
    const provider = node.executor.providerId;
    const unrestricted = plan.fullAccess && ["full", "bypass"].includes(permissionKind(provider, {
      id: node.permissionMode, dangerous: false, label: "", description: "",
    }));
    const previous = info.attempts.at(-2);
    const depleted = previous?.phase.state === "failed" && previous.phase.reason === "quota_exhausted"
      ? previous.executor?.providerId
      : undefined;
    const change = desk?.history.slice().reverse().find(h => h.decision.edits?.some(e => e.id === node.id));
    const added = change?.decision.edits.some(e => e.id === node.id && (e.before || (!plan.delivery && plan.additionalDeliverables?.includes(e.id) && e.template !== e.id)));
    const intermediate = state === "succeeded" && !output.includes(info);
    return (
      <div
        key={node.id}
        className="bot-assignment"
        data-node={node.id}
        data-state={action ? "attention" : cancelled ? "cancelled" : state}
      >
        <details className="br-node">
          <summary>
            <span className="br-agent">
              <AgentIcon providerId={provider} size="small" />
              <strong>{providerLabel(provider, lang)}</strong>
              {label && (
                <span className="br-state">
                  <i>
                    {state === "succeeded" ? (
                      <Icon name="check" />
                    ) : error || action ? (
                      <Icon name="alert" />
                    ) : null}
                  </i>
                  {label}
                </span>
              )}
            </span>
            <span className="br-meta">
              <span>
                {layered && <b className="br-level">{sequence(info.depth)}</b>}
                {kind} · {unrestricted ? b.fullAccess : node.devices?.length && node.access === "read_only" ? c.fileReadOnly : d.accessLabel[node.access]}
                {!!node.devices?.length && <> · {node.devices.map((device) => c.devices[device]).join(" + ")}</>}
                {change && <span className="br-change" data-tooltip={change.decision.summary}>
                  {added ? c.addedStep : c.changedStep}
                </span>}
                {upstream && <> · {upstream}</>}
                {latest?.resumeTree && <span className="br-switch"> · {c.resumed}</span>}
                {previous?.phase.state === "failed" && previous.phase.reason === "interrupted" && (
                  <span className="br-switch"> · {c.retrying}</span>
                )}
                {depleted && depleted === provider && (running || state === "succeeded") && (
                  <> · <span className="br-switch">{b.resumedStep}</span></>
                )}
                {depleted && depleted !== provider && waiting == null && (
                  <> · <span className="br-switch" data-tooltip={t("agentUi.exhausted", undefined, lang)}>
                    {b.tookOver} {providerLabel(depleted, lang)}
                  </span></>
                )}
              </span>
              <Icon name="down" />
            </span>
            {waiting != null && live && (
              <span className="br-meta">
                {resumesAt(info, waiting)}
              </span>
            )}
            {carried.length > 0 && (
              <span className="br-via">
                {carried.map(({ node: source, depth }) => (
                  <span key={source.id}>
                    {inputs.includes(source.id) ? c.carry : c.after} {sequence(depth)} ·{" "}
                    {providerLabel(source.executor.providerId, lang)} {d.kind[source.specialty ?? source.kind]}
                  </span>
                ))}
              </span>
            )}
            {inputs.length > 1 && flow && (
              <span className="br-received">
                <Icon name="inbox" />
                {c.received(received, inputs.length)}
              </span>
            )}
            <span className="br-instruction">{node.instruction}</span>
            {flow?.messages?.filter(m=>m.node===node.id && m.ticket===null && ["unconfirmed","expired","rejected"].includes(m.status)).slice(-1).map(m=>
              <span className="br-gate-issue" key={m.id}>{c.mail[m.status]}</span>
            )}
          </summary>
          {flow?.messages?.filter(m=>m.node===node.id).map(m=>(
            <div className="br-meta" key={m.id}>
              {m.ticket===null ? c.mailUser : b.coordinatorLabel} · {d.attemptN.replace("{n}",String(m.attempt))} · {c.mail[m.status]}
              <p>{m.text}</p>
            </div>
          ))}
          {node.model && (
            <div className="br-meta">
              {d.model} · {[node.model, effortLabel(node.thinking ?? null, node.thinking ?? undefined)].filter(Boolean).join(" · ")}
            </div>
          )}
          {latest && (
            <div className="br-meta">
              {d.attemptN.replace("{n}", String(latest.number))} · {node.id}
            </div>
          )}
        </details>
        {task && !action && (
          <button type="button" className="br-workspace" onClick={() => onOpenTask(task)}>
            {assistantCopy(lang).workspace}<Icon name="next" />
          </button>
        )}
        {repair?.owners.includes(node.id) && (
          <details className="br-rework" key={repair.round}>
            <summary>
              <strong>↶ {c.rework(repair.round)}</strong>
              <span>{repair.reason}</span>
              <Icon name="down" />
            </summary>
            <p>{repair.user ? assistantCopy(lang).notes : repair.sources.length ? names(repair.sources) : c.acceptance} → {providerLabel(provider, lang)}</p>
            <p>{repair.reason}</p>
          </details>
        )}
        {intermediate && report(info, undefined, true)}
        {action && latest && (
          <button type="button" onClick={() => onOpenTask(latest.taskId)}>
            {d[action]}
            <Icon name="next" />
          </button>
        )}
        {error !== null && (error !== "user_stopped" || canRetry) && (
          <InlineError className="br-error" role="status"
            onRetry={canRetry ? () => onRetry(node.id) : undefined} retryDisabled={busy} retryLabel={d.retry}>
            {controlIssue?.nodeId === node.id ? controlIssue.message : error === "user_stopped" ? c.stopNote : stepIssue(lang, error)}
          </InlineError>
        )}
      </div>
    );
  }

  const alerts = open ? [] : infos.map(renderAlert).filter(Boolean);
  if (!open && pendingReset) alerts.push(
    <li key="coordinator"><Icon name="alert" /><span><strong>{b.coordinatorLabel}</strong> {coordinatorLabel}</span></li>
  );
  const shownSteps = infos.length > CHIPS ? CHIPS - 1 : infos.length;
  let drawn = 0;
  const strip = stages.map((row) => {
    const visible = row.slice(0, Math.max(0, shownSteps - drawn));
    drawn += visible.length;
    return visible;
  }).filter((row) => row.length);
  const outcome = !open && flow?.delivery && (flow.delivery.issue || flow.delivery.ready);
  const research = (flow || (automatic && starting)) && isSimpleResearch(plan) && !authorize && !needsInput &&
    !flow?.delivery && !pendingReset && !desk?.attention && flow?.status !== "needs_attention" &&
    !["failed", "unknown"].includes(infos[0].state) ? infos[0] : undefined;
  const researcher = research && (research.latest?.executor ?? research.node.executor).providerId;
  const researcherName = researcher && providerLabel(researcher, lang);
  const researchTask = research && workspaceTask(research, tasks);
  const researchStatus = flow?.status === "completed" ? c.researched
    : recoveryStatus ? recoveryStatus
    : live ? (finished ? c.synthesizing : c.researching) : c.research + " · " + status;

  return (
    <>
    <section
      className={research ? "bot-dispatch br-research" : "bot-dispatch"}
      data-bot-run={id}
      tabIndex={-1}
      data-status={needsInput ? "needs_attention" : flow?.status ?? "proposal"}
      aria-label={plan.goal}
    >
      <header className="br-bar">
        <button type="button" className="br-toggle" aria-expanded={open} aria-controls={detailsId}
          aria-label={researcherName ? researcherName + " · " + researchStatus : undefined}
          data-tooltip={researcherName && !open ? researcherName + " · " + plan.goal : undefined}
          onClick={() => setOpen(!open)}>
          {researcher ? <>
            <AgentIcon providerId={researcher} size="small" />
            <strong>{researcherName}</strong>
            <span role="status">{researchStatus}</span>
            {flow?.status === "completed" ? <Icon name="check" /> : <i className="br-dot" aria-hidden="true" />}
          </> : <>
            <i className="br-dot" aria-hidden="true" />
            <strong>{plan.goal}</strong>
          </>}
        </button>
        {flow?.status === "cancelled" && (
          <button type="button" className="br-rerun" disabled={busy || !ready}
            onClick={() => onControl("continue")} data-tooltip={c.rerunHint}>
            <Icon name="rerun" />{c.rerun}
          </button>
        )}
        {!research && <span className="br-status" role="status">{status}</span>}
        {flow && infos.length > 1 && (
          <span className="br-count" aria-label={c.progress(finished, infos.length)}>{finished}/{infos.length}</span>
        )}
        {/* Discard an open confirmation if a newer snapshot arrives. */}
        {flow && <RunControls key={flow.version} status={flow.status} busy={busy || !ready} onControl={onControl} />}
        <Icon name="down" />
      </header>
      {!open && !research && <div className="br-strip" role="group" aria-label={d.steps}>
        {strip.map((row, i) => (
          <Fragment key={i}>
            {i > 0 && <Icon name="next" />}
            {row.map(renderChip)}
          </Fragment>
        ))}
        {infos.length > shownSteps && (
          <button type="button" className="br-chip" aria-label={c.steps(infos.length)} onClick={() => setOpen(true)}>
            +{infos.length - shownSteps}
          </button>
        )}
      </div>}
      {controlIssue && !controlIssue.nodeId && <InlineError className="br-error">{controlIssue.message}</InlineError>}
      {alerts.length > 0 && <ul className="br-alerts">{alerts}</ul>}
      {outcome && flow && (
        <div className="br-brief">
          <DeliveryOutcome brief plan={plan} flow={flow} projects={projects} request={request} />
          {plan.delivery?.candidates && flow.delivery?.ready && (
            <button type="button" onClick={() => setOpen(true)}>{deliveryCopy(lang).contributions}</button>
          )}
        </div>
      )}
      {!open && flow && <Respond flow={flow} request={request} />}
      <div id={detailsId} className="br-details" hidden={!open}>
        {open && <>
          <div className="br-about">
            <p>{plan.goal}</p>
            {plan.schedule && <div className="br-project">
              <span>{b.scheduled} · {flow?.clock?.runs ?? 0}/{plan.schedule.count}
              {" · "}{plan.schedule.everyMinutes}{b.interval}</span>
              {(!flow || flow.clock?.nextAt != null) && <time>
                {b.nextRun}{new Date(flow?.clock?.nextAt ?? plan.schedule.firstAt).toLocaleString(lang)}
              </time>}
            </div>}
            <div className="br-project">
              <Icon name="folder" />
              <span data-tooltip={project?.path}>
                {project?.displayName ?? plan.projectId} · {project?.targetId ?? a.dev}
              </span>
              {!flow && <span className="br-path">{project?.path}</span>}
              {researchTask && (
                <button type="button" onClick={() => onOpenTask(researchTask)}>
                  {a.workspace}<Icon name="next" />
                </button>
              )}
            </div>
          </div>
          {!research && <div className="br-map" data-dense={stages.length >= 4 || undefined}>
            {repair && <ReworkLinks repair={repair} />}
            <div className="br-hub">
              {hubProvider ? <AgentIcon providerId={hubProvider} size="small" /> : <Icon name="branch" />}
              {coordinatorLabel ?? <>{planner && providerLabel(planner, lang)} {c.planned}</>}
              <span>
                {layered && stages.length !== infos.length && c.stages(stages.length) + " · "}
                {!layered && parallel(infos.length) ? c.parallel(infos.length) : c.steps(infos.length)}
              </span>
            </div>
            {stages.map((row, i) => (
              <Fragment key={i}>
                <RunLinks routes={gaps[i]} depth={i} live={live} tasks={tasks} />
                <div className="br-stage" data-stage={i + 1} data-count={Math.min(row.length, 4)}>
                  <RunLinks routes={rails[i]} depth={i} live={live} tasks={tasks} rail />
                  {row.length > 1 && stages.length > 1 && (
                    <span className="br-group">
                      <Icon name="branch" />
                      {parallel(row.length) ? c.parallel(row.length) : c.split(row.length)}
                    </span>
                  )}
                  {row.map(renderNode)}
                </div>
              </Fragment>
            ))}
            <RunLinks routes={gaps[stages.length]} depth={stages.length} live={live} tasks={tasks} />
            <div className="br-hub br-collect">
              <Icon name={flow?.status === "completed" ? "check" : "inbox"} />
              {flow?.status === "completed" ? b.final : output.length > 1 ? c.separate : c.collect}
              <span>
                {deliveries.length} / {output.length}
              </span>
            </div>
          </div>}
        </>}
      </div>
      {(open || authorize) && plan.delivery && <DeliveryPanel projects={projects} workflows={workflows} onOpen={openProjectRun} plan={plan} flow={flow} request={request} />}
      {open && !plan.delivery && plan.supervision && flow && (
        <TeamPanel plan={plan} flow={flow} request={request} />
      )}
      {!!deliveries.length && (!research || open) && (
        <div className="br-reports">
          {deliveries.map(({ info, excerpt }) => report(info, synthesis || deliveries.length > 1 ? undefined : excerpt))}
        </div>
      )}
      {open && flow && (
        <footer className="br-footer">
          <details className="br-history" onToggle={e => setHistoryOpen(e.currentTarget.open)}>
            <summary>
              {c.log}
              <Icon name="down" />
            </summary>
            {historyOpen && <RunHistorySummary key={flow.id} flow={flow} request={request} />}
            {approvals === null && <div>{c.historyError}</div>}
            {approvals?.map(({at,node,attempt,state}, i) => {
              const agent = flow.attempts[node]?.find(a => a.number === attempt)?.executor;
              return <div key={i}>
                <time>{new Date(at).toLocaleTimeString(lang, {hour:"2-digit",minute:"2-digit"})}</time>
                <span>{agent ? providerLabel(agent.providerId,lang) : names([node])} · {node} · {d.attemptN.replace("{n}",String(attempt))} · {c.approvalState[state]}</span>
              </div>;
            })}
            {executionLog().map((entry) => {
              if ("note" in entry) {
                return <div key={entry.key}>
                  <time>{new Date(entry.at).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" })}</time>
                  <span>{entry.note}</span>
                </div>;
              }
              const { event, data, sequence, at } = entry;
              const actual = data.node && data.attempt != null
                ? flow.attempts[data.node]?.find((a) => a.number === data.attempt)?.executor
                : undefined;
              const key = event === "workflow.settled" ? data.result : event.split(".")[1];
              const label = key && Object.hasOwn(b, key) ? b[key as keyof typeof b] : key;
              return (
                <div key={sequence}>
                  <time>{new Date(at).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" })}</time>
                  <span>
                    {data.node && (actual ? providerLabel(actual.providerId, lang) : names([data.node])) + " · "}
                    {typeof label === "string" ? label : key}
                    {data.attempt != null && " · " + d.attemptN.replace("{n}", String(data.attempt))}
                    {data.reason || data.instruction || data.text ? (
                      <p>{key === "blocked" ? deliveryIssue(lang, data.reason) : data.reason ? stepIssue(lang, data.reason) : data.instruction ?? data.text}</p>
                    ) : null}
                  </span>
                </div>
              );
            })}
          </details>
          {flow.status === "completed" && !synthesis && output.length > 1 && (
            <button type="button" onClick={() => onAsk(true)}>
              {c.summary}
            </button>
          )}
          <button type="button" aria-pressed={linked} onClick={() => onAsk()}>
            <Icon name="chat" />
            {flow.status === "active" ? b.adjust : b.ask}
          </button>
          <button type="button" onClick={onOpen}>
            {c.details}
            <Icon name="next" />
          </button>
        </footer>
      )}
      {authorize && (
        <div className="br-permission">
          <div>
            {registerDirectory && <p>{b.registerDirectory} {project?.path}</p>}
            {plan.fullAccess ? (
              <p className="br-full"><strong>{b.fullAccess}</strong> · {b.fullWarning}</p>
            ) : automatic && <p>{c.startHint}</p>}
            {deviceGrants.length > 0 && (
              <div className="br-device-grants">
                {deviceGrants.map((grant, i) => <p key={i}>{grant}</p>)}
              </div>
            )}
            {write && !plan.delivery && <p>{b.editPermission}</p>}
            {supervised && !plan.fullAccess && <p className="br-supervised">{write ? c.supervised : a.privacy}</p>}
          </div>
          <button
            type="button"
            className="wf-primary"
            disabled={busy || !ready || !project}
            onClick={authorize}
          >
            {automatic ? c.start : plan.fullAccess ? b.allowFull : write ? b.allowEdit : b.allow}
            <Icon name="next" />
          </button>
        </div>
      )}
    </section>
    {synthesis && <div className="br-synthesis"><MarkdownMessage text={synthesis} /></div>}
    </>
  );
}
