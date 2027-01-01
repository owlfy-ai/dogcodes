import { useEffortLabel } from "../ComposerModelPicker";
import { PageButton } from "../PageButton";
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import type { ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { ConfirmDialog } from "../AppDialog";
import { DropdownChevron } from "../DropdownChevron";
import { useI18n } from "../i18n";
import { continuationFailure, recoveryLabel, runCopy } from "../i18n/botRun";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy, stepIssue } from "../i18n/workflowDetail";
import { InlineError } from "../InlineError";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { permissionPresentation } from "../permissionPresentation";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { DeliveryPanel } from "./DeliveryPanel";
import type { Attempt, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import { analyzeWorkflow, pendingAction, stateOfPhase, type NodeInfo, type NodeState } from "./workflowGraph";
import "./WorkflowDetail.css";

export interface WorkflowDetailProps {
  request?: WorkflowRequest;
  workflow: Workflow;
  tasks?: TaskSummary[];
  projects?: ProjectSummary[];
  workflows?: Workflow[];
  projectName?: string;
  /** The way back to the page this one was opened from, shown above the title. */
  back?: ReactNode;
  onOpen?: (workflowId: string) => void;
  onControl: (action: WorkflowControl) => Promise<void>;
  onOpenTask: (taskId: string) => void;
  readReport: (nodeId: string, attempt: number) => Promise<string>;
}
type Read = () => Promise<string>;
interface Attention {
  info: NodeInfo;
  taskId: string;
  action: "question" | "approval" | "retry" | null;
  text: string | null;
}

const TONES: Record<NodeState, string | undefined> = {
  waiting: undefined,
  blocked: "warn",
  running: "live",
  succeeded: "ok",
  failed: "error",
  unknown: "warn",
  cancelled: undefined,
};
const STATUS_TONES: Record<Workflow["status"], string | undefined> = {
  active: "live",
  paused: undefined,
  needs_attention: "warn",
  cancelling: "warn",
  cancelled: undefined,
  completed: "ok",
};

const fill = (template: string, params: Record<string, string | number>) =>
  template.replace(/\{(\w+)\}/g, (all, key: string) => String(params[key] ?? all));
const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));
const issueOf = ({ phase }: Attempt) =>
  phase.state === "failed" || phase.state === "unknown" ? phase.reason : null;
const agentOf = (info: NodeInfo) => (info.latest?.executor ?? info.node.executor).providerId;

function formatTime(ms: number, locale: string) {
  const at = new Date(ms);
  return at.toLocaleString(locale, {
    ...(at.getFullYear() === new Date().getFullYear() ? {} : { year: "numeric" }),
    month: "short", day: "numeric", hour: "2-digit", minute: "2-digit",
  });
}

/** Mounted while a report is open, so closing it drops a read that is still running. */
function ReportText({ read }: { read: Read }) {
  const copy = pickCopy(useI18n().resolvedLanguage);
  const [text, setText] = useState<string>();
  const [error, setError] = useState("");
  const [round, retry] = useState(0);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    let gone = false;
    setError("");
    latest.current().then(
      (value) => { if (!gone) setText(value); },
      (reason: unknown) => { if (!gone) setError(fill(copy.reportError, { message: messageOf(reason) })); }
    );
    return () => { gone = true; };
  }, [round, copy]);
  const loading = useLoadingVisibility(text === undefined && !error);
  return (
    <div className="wd-report" aria-live="polite">
      {loading.pending
        ? loading.visible && <LoadingStatus layout="panel">{copy.loadingReport}</LoadingStatus>
        : error
        ? <InlineError onRetry={() => retry((n) => n + 1)}>{error}</InlineError>
        : text?.trim()
        ? <MarkdownMessage text={text} />
        : <p className="wd-quiet">{copy.emptyReport}</p>}
    </div>
  );
}

function Result({ info, name, initiallyOpen, read }: { info: NodeInfo; name: string; initiallyOpen: boolean; read: Read }) {
  const [open, setOpen] = useState(initiallyOpen);
  return (
    <div className="wd-result">
      <button type="button" className="wd-result-trigger" aria-expanded={open} onClick={() => setOpen(!open)}>
        <AgentIcon providerId={agentOf(info)} size="small" />
        <strong>{name}</strong>
        <DropdownChevron />
      </button>
      {open && <ReportText read={read} />}
    </div>
  );
}

function AttemptRow({ attempt, label, onOpenTask, read }: {
  attempt: Attempt; label?: string; onOpenTask: (id: string) => void; read: Read;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const copy = pickCopy(lang);
  const [open, setOpen] = useState(false);
  const state = stateOfPhase(attempt.phase);
  const issue = issueOf(attempt);
  return (
    <li className="wd-attempt">
      <div className="wd-attempt-line">
        {label && <>
          <strong>{label}</strong>
          <span className="page-status" data-tone={TONES[state]}>{copy.nodeState[state]}</span>
        </>}
        {issue && <span className="wd-quiet">{stepIssue(lang, issue)}</span>}
        <span className="wd-buttons">
          {attempt.phase.state !== "claimed" && (
            <PageButton icon="workspace" onClick={() => onOpenTask(attempt.taskId)}>
              {assistantCopy(lang).workspace}
            </PageButton>
          )}
          {state === "succeeded" && (
            <PageButton aria-expanded={open} onClick={() => setOpen(!open)}>
              {open ? copy.hideReport : copy.viewReport}
            </PageButton>
          )}
        </span>
      </div>
      {open && <ReportText read={read} />}
    </li>
  );
}

function Step({ info, names, delivers, projectTasks, onOpenTask, readReport }: {
  info: NodeInfo;
  names: (ids: string[]) => string;
  delivers: boolean;
  projectTasks?: TaskSummary[];
  onOpenTask: (id: string) => void;
  readReport: WorkflowDetailProps["readReport"];
}) {
  const { resolvedLanguage: lang } = useI18n();
  const copy = pickCopy(lang);
  const effortLabel = useEffortLabel();
  const { node, state, latest, attempts } = info;
  const provider = agentOf(info);
  const action = pendingAction(latest, projectTasks);
  const retryAt = latest?.phase.state === "failed" ? latest.phase.retryAt : null;
  const note = retryAt != null
    ? fill(copy.retryAt, { time: formatTime(retryAt, lang) })
    : info.blockedBy.length && !latest
    ? fill(copy.blockedBy, { nodes: names(info.blockedBy) })
    : null;
  const facts: [string, ReactNode][] = [
    [copy.dependencies, names(info.dependencies)],
    [copy.model, [node.model ?? copy.defaultModel, effortLabel(node.thinking ?? null, node.thinking ?? undefined)].filter(Boolean).join(" · ")],
    [copy.permission, copy.accessLabel[node.access] + " · " + permissionPresentation(node.executor.providerId, {
      id: node.permissionMode, dangerous: false, label: node.permissionMode, description: "",
    }).label],
    [copy.stepId, <code key="id">{node.id}</code>],
  ];
  return (
    <details className="wd-step" data-step={node.id}>
      <summary>
        <AgentIcon providerId={provider} size="medium" />
        <span className="wd-step-main">
          <span className="wd-step-name">
            <strong>{providerLabel(provider, lang)}</strong>
            <span>{copy.kind[node.specialty ?? node.kind]}</span>
            {delivers && <span className="page-badge">{copy.deliverable}</span>}
          </span>
          <span className="wd-step-text">{node.instruction}</span>
          {note && <span className="wd-step-note">{note}</span>}
        </span>
        <span className="page-status" data-tone={action ? "warn" : TONES[state]}>
          {action ? copy.statusLabel.needs_attention : copy.nodeState[state]}
        </span>
        <DropdownChevron />
      </summary>
      <div className="wd-step-body">
        <dl>
          {facts.map(([term, value]) => value && <div key={term}><dt>{term}</dt><dd>{value}</dd></div>)}
        </dl>
        {attempts.length > 0 && (
          <ol className="wd-attempts" aria-label={copy.attempts}>
            {[...attempts].reverse().map((attempt) => (
              <AttemptRow
                key={attempt.number}
                attempt={attempt}
                label={attempts.length > 1 ? fill(copy.attemptN, { n: attempt.number }) : undefined}
                onOpenTask={onOpenTask}
                read={() => readReport(node.id, attempt.number)}
              />
            ))}
          </ol>
        )}
      </div>
    </details>
  );
}

function stageTone(row: NodeInfo[]) {
  if (row.every((info) => info.state === "succeeded")) return "ok";
  if (row.some((info) => info.state === "running")) return "live";
  if (row.some((info) => TONES[info.state] === "error" || TONES[info.state] === "warn")) return "warn";
}

/** One run of a task. Another workflow starts afresh, so nothing of the last one lands on it. */
export function WorkflowDetail(props: WorkflowDetailProps) {
  return <Detail key={props.workflow.id} {...props} />;
}

function Detail({
  request, workflow, tasks, projects, workflows, projectName, back, onOpen, onControl, onOpenTask, readReport,
}: WorkflowDetailProps) {
  const { resolvedLanguage: lang } = useI18n();
  const copy = pickCopy(lang);
  const run = runCopy(lang);
  const headingId = useId();
  const { plan, status } = workflow;
  const [pending, setConfirm] = useState<{ control: WorkflowControl; version: number } | null>(null);
  const confirm = pending?.version === workflow.version ? pending.control : null;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const trigger = useRef<HTMLElement | null>(null);

  const infos = useMemo(() => analyzeWorkflow(workflow), [workflow]);
  const byId = new Map(infos.map((info) => [info.node.id, info]));
  const stages: NodeInfo[][] = [];
  for (const info of infos) (stages[info.depth] ??= []).push(info);
  const titleOf = (info: NodeInfo) => providerLabel(agentOf(info), lang) + " · " + copy.kind[info.node.specialty ?? info.node.kind];
  const names = (ids: string[]) =>
    [...new Set(ids.map((id) => (byId.has(id) ? titleOf(byId.get(id)!) : id)))].join(lang.startsWith("zh") ? "、" : ", ");
  const outputs = infos.filter(({ node }) => node.id === plan.deliverable || plan.additionalDeliverables?.includes(node.id));
  const finished = infos.filter((info) => info.state === "succeeded").length;

  const attention = infos.flatMap<Attention>((info) => {
    const { latest, state, node } = info;
    if (!latest) return [];
    const action = pendingAction(latest, tasks);
    if (action) return [{ info, taskId: latest.taskId, action, text: null }];
    if (state !== "failed" && state !== "unknown") return [];
    const used = latest.number - Math.max(workflow.clock?.offsets[node.id] ?? 0, workflow.continuedAfter?.[node.id] ?? 0);
    const retry = used < plan.maxAttempts && (status === "active" || status === "needs_attention");
    return [{ info, taskId: latest.taskId, action: retry ? "retry" : null, text: stepIssue(lang, issueOf(latest) ?? "") }];
  });
  const results = outputs.filter((info) => info.state === "succeeded");
  // Once a run stops, what came of it is what people open this page for.
  const settled = status === "completed" || status === "needs_attention" || status === "cancelled";

  function control(next: WorkflowControl) {
    setBusy(true);
    setError("");
    onControl(next)
      .catch((reason: unknown) => setError(next.action === "continue" ? continuationFailure(lang, reason) : fill(copy.controlError, { message: messageOf(reason) })))
      .finally(() => setBusy(false));
  }
  const ask = (next: WorkflowControl) => (event: { currentTarget: HTMLElement }) => {
    trigger.current = event.currentTarget;
    setConfirm({ control: next, version: workflow.version });
  };
  const confirmation = confirm && confirm.action !== "continue" && {
    pause: { title: copy.pauseTitle, body: copy.pauseBody, label: copy.pause, tone: "primary" as const, icon: "stop" as const },
    resume: { title: copy.resumeTitle, body: copy.resumeBody, label: copy.resume, tone: "primary" as const, icon: "refresh" as const },
    cancel: { title: copy.cancelTitle, body: copy.cancelBody, label: copy.cancel, tone: "danger" as const, icon: "cancel" as const },
    retry: { title: copy.retryTitle, body: copy.retryBody, label: copy.retry, tone: "primary" as const, icon: "refresh" as const },
  }[confirm.action];

  const outcome = (
    <>
      {results.length > 0 && (
        <section className="page-section" aria-label={copy.final}>
          <header className="page-section-header"><h3>{copy.final}</h3></header>
          <div className="page-list">
            {results.map((info) => (
              <Result
                key={info.node.id + "-" + info.latest!.number}
                info={info}
                name={titleOf(info)}
                initiallyOpen={status === "completed" && results.length === 1}
                read={() => readReport(info.node.id, info.latest!.number)}
              />
            ))}
          </div>
          {!plan.delivery && plan.nodes.some((node) => node.kind === "implement") && (
            <p className="page-note">{copy.unverified}</p>
          )}
        </section>
      )}
      {plan.delivery && (
        <section className="page-section" aria-label={copy.delivery}>
          <header className="page-section-header"><h3>{copy.delivery}</h3></header>
          <div className="bot-dispatch wd-delivery">
            <DeliveryPanel flow={workflow} plan={plan} projects={projects} workflows={workflows} onOpen={onOpen} request={request} />
          </div>
        </section>
      )}
    </>
  );

  return (
    <section className="workflow-detail" aria-labelledby={headingId} aria-busy={busy || undefined}>
      <header className="wf-page-header">
        {back}
        <div className="wf-page-heading">
          <h2 id={headingId}>{plan.goal}</h2>
          <div className="wd-buttons" role="group" aria-label={copy.controls}>
            {status === "cancelled" && (
              <PageButton icon="refresh" disabled={busy} onClick={() => control({ action: "continue" })}>{run.rerun}</PageButton>
            )}
            {(status === "active" || status === "paused" || status === "needs_attention") && (
              <PageButton icon="close" tone="danger" disabled={busy} onClick={ask({ action: "cancel" })}>
                {copy.cancel}
              </PageButton>
            )}
            {status === "active" && (
              <PageButton icon="pause" disabled={busy} onClick={ask({ action: "pause" })}>{copy.pause}</PageButton>
            )}
            {status === "paused" && (
              <PageButton icon="play" tone="primary" disabled={busy} onClick={ask({ action: "resume" })}>{copy.resume}</PageButton>
            )}
          </div>
        </div>
        <div className="wd-meta">
          <span className="page-status" data-tone={STATUS_TONES[status]} role="status">{recoveryLabel(lang, workflow) ?? copy.statusLabel[status]}</span>
          <span>{projectName ?? plan.projectId}</span>
          <span className="wd-progress">
            <progress aria-label={run.status} max={infos.length || 1} value={finished} />
            {run.progress(finished, infos.length)}
          </span>
          <span>{fill(copy.updatedAt, { time: formatTime(workflow.updatedAt, lang) })}</span>
        </div>
      </header>
      {error && <InlineError onDismiss={() => setError("")}>{error}</InlineError>}

      {attention.length > 0 && (
        <ul className="page-list wf-problems" aria-label={copy.statusLabel.needs_attention}>
          {attention.map(({ info, taskId, action, text }) => (
            <li className="page-row" key={info.node.id}>
              <AgentIcon providerId={agentOf(info)} size="medium" />
              <div className="page-row-main">
                <span className="page-row-title"><span>{titleOf(info)}</span></span>
                <span className="page-row-meta">{text ?? copy[action === "question" ? "waitingAnswer" : "waitingApproval"]}</span>
              </div>
              <div className="page-row-actions">
                {action === "retry" ? <>
                  <PageButton icon="workspace" onClick={() => onOpenTask(taskId)}>{assistantCopy(lang).workspace}</PageButton>
                  <PageButton icon="refresh" tone="primary" disabled={busy} onClick={ask({ action: "retry", nodeId: info.node.id })}>{copy.retry}</PageButton>
                </> : (
                  <PageButton icon="workspace" tone={action ? "primary" : undefined} onClick={() => onOpenTask(taskId)}>
                    {action ? copy[action] : assistantCopy(lang).workspace}
                  </PageButton>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}

      {settled && outcome}
      <section className="page-section" aria-label={copy.steps}>
        <header className="page-section-header">
          <h3>{copy.steps}</h3>
          <span className="page-count">{infos.length}</span>
        </header>
        <ol className="wd-stages">
          {stages.map((row, depth) => (
            <li key={depth} className="wd-stage" data-tone={stageTone(row)}>
              <span className="wd-stage-mark" aria-hidden="true">
                {stageTone(row) === "ok"
                  ? <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round"><path d="m6 12.5 4 4 8-9" /></svg>
                  : depth + 1}
              </span>
              <div>
                {row.length > 1 && <p className="wd-stage-note">
                  {plan.maxParallel >= row.length ? run.parallel(row.length) : run.split(row.length)}
                </p>}
                <div className="page-list">
                  {row.map((info) => (
                    <Step key={info.node.id} info={info} names={names} delivers={outputs.includes(info)}
                      projectTasks={tasks} onOpenTask={onOpenTask} readReport={readReport} />
                  ))}
                </div>
              </div>
            </li>
          ))}
        </ol>
      </section>
      {!settled && outcome}

      {confirm && confirmation && (
        <ConfirmDialog
          title={confirmation.title}
          tone={confirmation.tone}
          icon={confirmation.icon}
          confirmLabel={confirmation.label}
          busy={busy}
          returnFocus={trigger}
          onConfirm={() => {
            setConfirm(null);
            control(confirm);
          }}
          onCancel={() => setConfirm(null)}
        >
          <p>{confirmation.body}</p>
        </ConfirmDialog>
      )}
    </section>
  );
}
