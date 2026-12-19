import type { TaskSummary } from "@dogcodes/protocol";
import { providerLabel } from "../agentPresentation";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy, type Copy } from "../i18n/workflowDetail";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { ConfirmDialog } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { useI18n } from "../i18n";
import { useLoadingVisibility } from "../useLoadingVisibility";
import type { Workflow, WorkflowControl } from "./types";
import { analyzeWorkflow, pendingAction, stateOfPhase, type NodeInfo, type NodeState } from "./workflowGraph";
import { DeliveryPanel } from "./DeliveryPanel";
import "./WorkflowDetail.css";

type WorkflowNode = Workflow["plan"]["nodes"][number];
type WorkflowAttempt = Workflow["attempts"][string][number];

export interface WorkflowDetailProps {
  request?: import("./types").WorkflowRequest;
  workflow: Workflow;
  tasks?: TaskSummary[];
  projectName?: string;
  onControl: (action: WorkflowControl) => Promise<void>;
  onOpenTask: (taskId: string) => void;
  readReport: (nodeId: string, attempt: number) => Promise<string>;
}

interface ReportTarget {
  nodeId: string;
  attempt: number;
}

type ReportState =
  | { target: ReportTarget; status: "loading" }
  | { target: ReportTarget; status: "ready"; text: string }
  | { target: ReportTarget; status: "error"; message: string };

const ATTENTION: readonly NodeState[] = ["failed", "unknown", "blocked", "running"];

function fill(template: string, params: Record<string, string | number>): string {
  return template.replace(/\{(\w+)\}/g, (_, key: string) => (key in params ? String(params[key]) : `{${key}}`));
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

const STATE_GLYPH: Record<NodeState, string> = {
  waiting: "○",
  blocked: "⊘",
  running: "●",
  succeeded: "✓",
  failed: "✕",
  unknown: "?",
  cancelled: "⊘",
};

function reasonOf(attempt: WorkflowAttempt): string | null {
  const phase = attempt.phase;
  return phase.state === "failed" || phase.state === "unknown" ? phase.reason : null;
}

function retryAtOf(attempt: WorkflowAttempt): number | null {
  const phase = attempt.phase;
  return phase.state === "failed" && phase.retryAt != null ? phase.retryAt : null;
}

function executorLabel(executor: WorkflowNode["executor"]): string {
  return [String(executor.providerId), executor.installationId].filter(Boolean).join(" · ");
}

function problemText(info: NodeInfo, copy: Copy): string {
  if (info.state === "blocked") return fill(copy.blockedBy, { nodes: info.blockedBy.join(", ") });
  const reason = info.latest ? reasonOf(info.latest) : null;
  return reason ? `${copy.nodeState[info.state]} — ${reason}` : copy.nodeState[info.state];
}

function formatTime(ms: number, locale: string): string {
  try {
    return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(new Date(ms));
  } catch {
    return new Date(ms).toISOString();
  }
}

export function WorkflowDetail({
  request,
  workflow,
  tasks,
  projectName,
  onControl,
  onOpenTask,
  readReport,
}: WorkflowDetailProps) {
  const { resolvedLanguage } = useI18n();
  const copy = pickCopy(resolvedLanguage);
  const headingId = useId();
  const reportHeadingId = useId();
  const detailHeadingId = useId();

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [pending, setConfirm] = useState<{ control: WorkflowControl; version: number } | null>(null);
  const confirm = pending?.version === workflow.version ? pending.control : null;
  const [busy, setBusy] = useState<string | null>(null);
  const [controlError, setControlError] = useState<string | null>(null);
  const [report, setReport] = useState<ReportState | null>(null);

  // Bumped whenever results of an older request must be ignored: workflow switch, unmount, close.
  const controlGeneration = useRef(0);
  const reportRequest = useRef(0);
  const controlTrigger = useRef<HTMLElement | null>(null);

  const infos = useMemo(() => analyzeWorkflow(workflow), [workflow]);
  const infoById = useMemo(() => new Map(infos.map((info) => [info.node.id, info])), [infos]);
  const stages = useMemo(() => {
    const maxDepth = infos.reduce((max, info) => Math.max(max, info.depth), 0);
    return Array.from({ length: maxDepth + 1 }, (_, depth) => infos.filter((info) => info.depth === depth));
  }, [infos]);
  const running = infos.filter((info) => info.state === "running").length;
  const leaves = infos.filter((info) => info.dependents.length === 0);
  const problems = infos.filter(
    (info) => info.state === "failed" || info.state === "unknown" || info.state === "blocked"
  );

  const selected = infoById.get(selectedId ?? "") ?? infos.find((info) => ATTENTION.includes(info.state)) ?? infos[0];

  const reportLoading = useLoadingVisibility(report?.status === "loading");

  useEffect(() => {
    // Results that belong to the previous workflow must not land on this one.
    controlGeneration.current += 1;
    reportRequest.current += 1;
    setSelectedId(null);
    setConfirm(null);
    setBusy(null);
    setControlError(null);
    setReport(null);
  }, [workflow.id]);

  useEffect(
    () => () => {
      controlGeneration.current += 1;
      reportRequest.current += 1;
    },
    []
  );

  const status = workflow.status;
  const canPause = status === "active";
  const canResume = status === "paused";
  const canCancel = status === "active" || status === "paused" || status === "needs_attention";
  const canRetry = (info: NodeInfo) =>
    (info.state === "failed" || info.state === "unknown") &&
    info.attempts.length < workflow.plan.maxAttempts &&
    (status === "active" || status === "needs_attention");
  const isBusy = busy !== null;

  const runControl = (control: WorkflowControl) => {
    const key = control.action === "retry" ? `retry:${control.nodeId}` : control.action;
    const generation = controlGeneration.current;
    setBusy(key);
    setControlError(null);
    onControl(control).then(
      () => {
        if (generation === controlGeneration.current) setBusy(null);
      },
      (error: unknown) => {
        if (generation !== controlGeneration.current) return;
        setBusy(null);
        setControlError(fill(copy.controlError, { message: errorMessage(error) }));
      }
    );
  };

  const openControl = (control: WorkflowControl, trigger: HTMLElement) => {
    controlTrigger.current = trigger;
    setConfirm({ control, version: workflow.version });
  };

  const openReport = (target: ReportTarget) => {
    const request = ++reportRequest.current;
    setReport({ target, status: "loading" });
    readReport(target.nodeId, target.attempt).then(
      (text) => {
        if (request === reportRequest.current) setReport({ target, status: "ready", text });
      },
      (error: unknown) => {
        if (request === reportRequest.current) setReport({ target, status: "error", message: errorMessage(error) });
      }
    );
  };

  const closeReport = () => {
    reportRequest.current += 1;
    setReport(null);
  };

  const isReportTarget = (nodeId: string, attempt: number) =>
    report?.target.nodeId === nodeId && report.target.attempt === attempt;

  const confirmCopy =
    confirm?.action === "pause"
      ? {
          title: copy.pauseTitle,
          body: copy.pauseBody,
          label: copy.pauseConfirm,
          tone: "primary" as const,
          icon: "stop" as const,
        }
      : confirm?.action === "resume"
      ? {
          title: copy.resumeTitle,
          body: copy.resumeBody,
          label: copy.resumeConfirm,
          tone: "primary" as const,
          icon: "refresh" as const,
        }
      : confirm?.action === "cancel"
      ? {
          title: copy.cancelTitle,
          body: copy.cancelBody,
          label: copy.cancelConfirm,
          tone: "danger" as const,
          icon: "cancel" as const,
        }
      : confirm?.action === "retry"
      ? {
          title: copy.retry + " · " + confirm.nodeId,
          body: copy.retryBody,
          label: copy.retry,
          tone: "primary" as const,
          icon: "refresh" as const,
        }
      : null;

  const waiting = infos.flatMap(({ latest, node }) => {
    const action = pendingAction(latest, tasks);
    return action && latest ? [{ node, taskId: latest.taskId, label: copy[action] }] : [];
  });
  const hasControls = canPause || canResume || canCancel;

  return (
    <section className="workflow-detail" aria-labelledby={headingId} aria-busy={isBusy || undefined}>
      <header className="wf-header">
        <div className="wf-title-row">
          <h2 id={headingId}>{copy.title}</h2>
          <span className={`wf-status wf-status--${status}`}>{copy.statusLabel[status]}</span>
        </div>
        <dl className="wf-meta">
          <div>
            <dt>{copy.project}</dt>
            <dd>{projectName ?? workflow.plan.projectId}</dd>
          </div>
          <div>
            <dt>{copy.goal}</dt>
            <dd>{workflow.plan.goal}</dd>
          </div>
          <div>
            <dt>{copy.deliverable}</dt>
            <dd>{[...(workflow.plan.additionalDeliverables ?? []), workflow.plan.deliverable].join(" · ")}</dd>
          </div>
        </dl>
        <p className="wf-muted">
          <span>{fill(copy.running, { n: running, max: workflow.plan.maxParallel })}</span>
          <span aria-hidden="true"> · </span>
          <span>{fill(copy.updatedAt, { time: formatTime(workflow.updatedAt, resolvedLanguage) })}</span>
        </p>
      </header>

      {hasControls && (
        <div className="wf-controls" role="toolbar" aria-label={copy.controls}>
          {canPause && (
            <button
              type="button"
              className="wf-button"
              disabled={isBusy}
              onClick={(event) => openControl({ action: "pause" }, event.currentTarget)}
            >
              {copy.pause}
            </button>
          )}
          {canResume && (
            <button
              type="button"
              className="wf-button"
              disabled={isBusy}
              onClick={(event) => openControl({ action: "resume" }, event.currentTarget)}
            >
              {copy.resume}
            </button>
          )}
          {canCancel && (
            <button
              type="button"
              className="wf-button wf-button--danger"
              disabled={isBusy}
              onClick={(event) => openControl({ action: "cancel" }, event.currentTarget)}
            >
              {copy.cancel}
            </button>
          )}
        </div>
      )}
      {controlError && (
        <p className="wf-error" role="alert">
          {controlError}
        </p>
      )}

      <section className="wf-problems" aria-label={copy.problems}>
        <h3>{copy.problems}</h3>
        {waiting.map(({ node, taskId, label }) => (
          <button className="wf-button" key={taskId} onClick={() => onOpenTask(taskId)}>
            {node.id} · {providerLabel(node.executor.providerId)} · {label}
          </button>
        ))}
        {problems.length === 0 ? (
          !waiting.length && <p className="wf-muted">{copy.noProblems}</p>
        ) : (
          <ul>
            {problems.map((info) => (
              <li key={info.node.id} className={`wf-problem wf-problem--${info.state}`}>
                <button type="button" className="wf-link" onClick={() => setSelectedId(info.node.id)}>
                  <code>{info.node.id}</code>
                </button>
                <span>{problemText(info, copy)}</span>
              </li>
            ))}
          </ul>
        )}
      </section>

      {infos.length === 0 ? (
        <p className="wf-muted">{copy.noNodes}</p>
      ) : (
        <section className="wf-topology" aria-label={copy.topology}>
          <h3>{copy.topology}</h3>
          <ol className="wf-stages">
            {stages.map((stage, depth) => (
              <li key={depth} className="wf-stage">
                <h4>{fill(copy.stage, { n: depth + 1 })}</h4>
                <ul>
                  {stage.map((info) => {
                    const isSelected = selected?.node.id === info.node.id;
                    return (
                      <li key={info.node.id}>
                        <button
                          type="button"
                          className={`wf-node wf-node--${info.state}`}
                          aria-pressed={isSelected}
                          onClick={() => setSelectedId(info.node.id)}
                        >
                          <span className="wf-node-head">
                            <code>{info.node.id}</code>
                            <span className="wf-state">
                              <span aria-hidden="true">{STATE_GLYPH[info.state]}</span>
                              {copy.nodeState[info.state]}
                            </span>
                          </span>
                          <span className="wf-node-kind">
                            {providerLabel(info.node.executor.providerId)} · {copy.kind[info.node.kind]} ·{" "}
                            {copy.accessLabel[info.node.access]}
                          </span>
                          {info.dependencies.length > 0 && (
                            <span className="wf-node-deps">
                              {fill(copy.dependsOn, { nodes: info.dependencies.join(", ") })}
                            </span>
                          )}
                          {info.blockedBy.length > 0 && (
                            <span className="wf-node-hint">
                              {fill(copy.blockedBy, { nodes: info.blockedBy.join(", ") })}
                            </span>
                          )}
                          {info.waitingOn.length > 0 && info.state === "waiting" && (
                            <span className="wf-node-deps">
                              {fill(copy.waitingOn, { nodes: info.waitingOn.join(", ") })}
                            </span>
                          )}
                          {info.attempts.length > 0 && (
                            <span className="wf-node-deps">
                              {fill(copy.attemptCount, { n: info.attempts.length })}
                            </span>
                          )}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </li>
            ))}
          </ol>
        </section>
      )}

      {selected && (
        <section className="wf-detail-panel" aria-labelledby={detailHeadingId}>
          <header className="wf-detail-head">
            <h3 id={detailHeadingId}>
              {copy.detail} · <code>{selected.node.id}</code>
            </h3>
            <span className="wf-state">
              <span aria-hidden="true">{STATE_GLYPH[selected.state]}</span>
              {copy.nodeState[selected.state]}
            </span>
          </header>
          <dl className="wf-meta">
            <div>
              <dt>{copy.instruction}</dt>
              <dd className="wf-instruction">{selected.node.instruction}</dd>
            </div>
            <div>
              <dt>{copy.executor}</dt>
              <dd>{executorLabel(selected.node.executor)}</dd>
            </div>
            <div>
              <dt>{copy.model}</dt>
              <dd>{selected.node.model ?? copy.none}</dd>
            </div>
            <div>
              <dt>{copy.permission}</dt>
              <dd>{selected.node.permissionMode}</dd>
            </div>
            <div>
              <dt>{copy.access}</dt>
              <dd>{copy.accessLabel[selected.node.access]}</dd>
            </div>
            <div>
              <dt>{copy.dependencies}</dt>
              <dd>{selected.dependencies.join(", ") || copy.none}</dd>
            </div>
            <div>
              <dt>{copy.inputs}</dt>
              <dd>{selected.node.inputs.join(", ") || copy.none}</dd>
            </div>
          </dl>
          {selected.latest?.inputs.map((input) => (
            <button
              key={input.nodeId}
              className="wf-button"
              onClick={() => openReport({ nodeId: input.nodeId, attempt: input.attempt })}
            >
              {input.nodeId} · {fill(copy.attemptN, { n: input.attempt })} · {input.report.sha256.slice(0, 10)}
            </button>
          ))}
          {selected.latest && reasonOf(selected.latest) && (
            <p className="wf-error">
              {copy.reason}: {reasonOf(selected.latest)}
            </p>
          )}
          {selected.latest && retryAtOf(selected.latest) !== null && (
            <p className="wf-muted">
              {fill(copy.retryAt, { time: formatTime(retryAtOf(selected.latest)!, resolvedLanguage) })}
            </p>
          )}
          {canRetry(selected) && (
            <button
              type="button"
              className="wf-button"
              disabled={isBusy}
              onClick={(event) => openControl({ action: "retry", nodeId: selected.node.id }, event.currentTarget)}
            >
              {copy.retry} · {selected.node.id}
            </button>
          )}

          <h4>{copy.attempts}</h4>
          {selected.attempts.length === 0 ? (
            <p className="wf-muted">{copy.noAttempts}</p>
          ) : (
            <ol className="wf-attempts">
              {[...selected.attempts].reverse().map((attempt) => {
                const succeeded = attempt.phase.state === "succeeded";
                const reportOpen = succeeded && isReportTarget(selected.node.id, attempt.number);
                return (
                  <li key={attempt.number} className="wf-attempt">
                    <span className="wf-attempt-title">{fill(copy.attemptN, { n: attempt.number })}</span>
                    <span className="wf-state">{copy.nodeState[stateOfPhase(attempt.phase)]}</span>
                    <span className="wf-attempt-actions">
                      <button type="button" className="wf-button" onClick={() => onOpenTask(attempt.taskId)}>
                        {assistantCopy(resolvedLanguage).workspace}
                      </button>
                      {succeeded && (
                        <button
                          type="button"
                          className="wf-button"
                          aria-pressed={reportOpen}
                          onClick={() => openReport({ nodeId: selected.node.id, attempt: attempt.number })}
                        >
                          {copy.viewReport}
                        </button>
                      )}
                    </span>
                  </li>
                );
              })}
            </ol>
          )}
        </section>
      )}

      {report && (
        <section className="wf-report" aria-labelledby={reportHeadingId}>
          <header className="wf-report-head">
            <h3 id={reportHeadingId}>
              {copy.report} · {fill(copy.reportOf, { node: report.target.nodeId, n: report.target.attempt })}
            </h3>
            <button type="button" className="wf-button" onClick={closeReport}>
              {copy.close}
            </button>
          </header>
          <div aria-live="polite">
            {reportLoading.pending ? (
              reportLoading.visible ? (
                <LoadingStatus layout="panel">{copy.loadingReport}</LoadingStatus>
              ) : null
            ) : report.status === "error" ? (
              <p className="wf-error" role="alert">
                {fill(copy.reportError, { message: report.message })}
              </p>
            ) : report.status === "ready" ? (
              report.text.trim() ? (
                <pre className="wf-report-text" tabIndex={0} aria-label={copy.report}>
                  {report.text}
                </pre>
              ) : (
                <p className="wf-muted">{copy.emptyReport}</p>
              )
            ) : null}
          </div>
        </section>
      )}

      <section className="wf-final" aria-label={copy.final}>
        <h3>{copy.final}</h3>
        {workflow.plan.delivery ? <DeliveryPanel flow={workflow} plan={workflow.plan} request={request}/> : workflow.plan.nodes.some((n) => n.kind === "implement") && (
          <p className="wf-notice">{copy.unverified}</p>
        )}
        {leaves.length === 0 ? (
          <p className="wf-muted">{copy.finalNone}</p>
        ) : (
          <ul>
            {leaves.map((info) => {
              const latestSucceeded = info.latest?.phase.state === "succeeded" ? info.latest : undefined;
              return (
                <li key={info.node.id} className="wf-final-item">
                  <code>{info.node.id}</code>
                  {latestSucceeded ? (
                    <button
                      type="button"
                      className="wf-button wf-button--primary"
                      onClick={() => openReport({ nodeId: info.node.id, attempt: latestSucceeded.number })}
                    >
                      {copy.viewFinal}
                    </button>
                  ) : (
                    <span className="wf-muted">{copy.nodeState[info.state]}</span>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </section>

      {confirm && confirmCopy && (
        <ConfirmDialog
          title={confirmCopy.title}
          tone={confirmCopy.tone}
          icon={confirmCopy.icon}
          confirmLabel={confirmCopy.label}
          busy={isBusy}
          returnFocus={controlTrigger}
          onConfirm={() => {
            setConfirm(null);
            runControl(confirm);
          }}
          onCancel={() => setConfirm(null)}
        >
          <p>{confirmCopy.body}</p>
        </ConfirmDialog>
      )}
    </section>
  );
}
