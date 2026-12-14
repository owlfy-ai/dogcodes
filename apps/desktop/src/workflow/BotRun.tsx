import { Fragment, useMemo, useState } from "react";
import type { ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { runCopy } from "../i18n/botRun";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import type { Item } from "./BotHome";
import type { Plan, Workflow, WorkflowRequest } from "./types";
import { analyzeWorkflow, pendingAction, type NodeInfo } from "./workflowGraph";
import "./BotRun.css";

const paths = {
  folder: "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
  branch: "M12 3v8M5 17v-3a3 3 0 0 1 3-3h8a3 3 0 0 1 3 3v3M2 17h6v5H2zM16 17h6v5h-6zM9 2h6v5H9z",
  inbox: "M3 13l3-9h12l3 9v6H3zM3 13h5l2 3h4l2-3h5",
  check: "m5 12 4 4 10-10",
  down: "m6 9 6 6 6-6",
  next: "m9 6 6 6-6 6",
  alert: "M12 6v7m0 4v.5",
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

// Endpoints are the centres of equal grid columns. Only draw real edges.
// Complex layouts use explicit per-node sources in the compact timeline.
function Links({
  from,
  to,
  live,
  tasks,
}: {
  from?: NodeInfo[];
  to?: NodeInfo[];
  live: boolean;
  tasks?: TaskSummary[];
}) {
  const sources = from ?? [null],
    targets = to ?? [null];
  return (
    <svg className="br-links" viewBox="0 0 1000 36" preserveAspectRatio="none" aria-hidden="true">
      {targets.map((target, j) => {
        const end = (1000 * (j + 0.5)) / targets.length;
        return (
          <g key={j}>
            {sources.map((source, i) => {
              if (source && target && !target.dependencies.includes(source.node.id)) return null;
              const start = (1000 * (i + 0.5)) / sources.length;
              const edge = target ?? source;
              const active = live && edge?.state === "running" && !pendingAction(edge.latest, tasks);
              const done = source ? source.state === "succeeded" : target?.state !== "waiting";
              const d = `M${start} 0 V5 C${start} 23 ${end} 13 ${end} 31`;
              return (
                <g key={i} data-state={active ? "running" : done ? "succeeded" : "waiting"}>
                  <path d={d} />
                  {active && <path d={d} className="br-current" />}
                </g>
              );
            })}
            <path className="br-arrow" d={`M${end - 5} 27 l5 5 5-5`} />
          </g>
        );
      })}
    </svg>
  );
}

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
  return (
    <div className="br-report">
      <button
        type="button"
        className="br-report-trigger"
        aria-expanded={expanded}
        disabled={!attempt}
        aria-label={(expanded ? c.collapse : d.viewReport) + " · " + providerLabel(provider, lang)}
        onClick={() => (expanded ? show(false) : void read())}
      >
        {!compact && (
          <>
            <AgentIcon providerId={provider} size="small" />
            <strong>{providerLabel(provider, lang)}</strong>
          </>
        )}
        <span>{expanded ? c.collapse : excerpt ? c.expand : d.viewReport}</span>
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
      {expanded && error && (
        <div role="alert">
          {error}{" "}
          <button type="button" onClick={() => void read()}>
            {d.retry}
          </button>
        </div>
      )}
    </div>
  );
}

interface RunProps {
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
  ready: boolean;
  authorize?: () => void;
  onAsk: (summarize?: boolean) => void;
  onOpen: () => void;
  onOpenTask: (id: string) => void;
  onRetry: (id: string) => void;
}
export function BotRun({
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
  ready,
  authorize,
  onAsk,
  onOpen,
  onOpenTask,
  onRetry,
}: RunProps) {
  const { resolvedLanguage: lang } = useI18n();
  const b = botCopy(lang),
    c = runCopy(lang),
    d = pickCopy(lang),
    a = assistantCopy(lang);
  const infos = useMemo(() => analyzeWorkflow({ plan, attempts: flow?.attempts ?? {} }), [plan, flow]);
  const stages: NodeInfo[][] = [];
  for (const info of infos) (stages[info.depth] ??= []).push(info);
  const output = infos.filter(
    ({ node }) => node.id === plan.deliverable || plan.additionalDeliverables?.includes(node.id)
  );
  const finished = infos.filter((i) => i.state === "succeeded").length;
  const live = flow?.status === "active";
  const needsInput = infos.some((info) => pendingAction(info.latest, tasks));
  const status = needsInput
    ? d.statusLabel.needs_attention
    : flow
    ? d.statusLabel[flow.status]
    : events.length
    ? b.started
    : authorize
    ? c.proposed
    : b.expired;
  const write = plan.nodes.some((n) => n.access === "write");
  const supervised = plan.nodes.some((n) => n.access === "supervised");
  const parallel = (size: number) => size > 1 && (plan.maxParallel ?? size) >= size;
  const timeline =
    stages.at(-1)?.length !== output.length ||
    stages.some(
      (stage, index) =>
        stage.length > 3 ||
        stage.some((n) =>
          n.dependencies.some((dep) => !stages[index - 1]?.some((prev) => prev.node.id === dep))
        )
    ) ||
    output.some((o) => o.depth !== stages.length - 1);
  const names = (ids: string[]) =>
    ids
      .map((id) => {
        const node = plan.nodes.find((n) => n.id === id);
        return node ? providerLabel(node.executor.providerId, lang) : id;
      })
      .join(" + ");
  const newest = events.slice().reverse();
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
  function renderNode(info: NodeInfo) {
    const { node, state, latest, dependencies } = info;
    const action = pendingAction(latest, tasks);
    const error =
      latest?.phase.state === "failed" || latest?.phase.state === "unknown" ? latest.phase.reason : null;
    const canRetry =
      error !== null &&
      latest &&
      latest.number < plan.maxAttempts &&
      (live || flow?.status === "needs_attention");
    const cancelled = !latest && flow?.status === "cancelled";
    const running = state === "running" && !action;
    const label = action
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
      latest?.inputs?.length ??
      inputs.filter((id) => infos.some((i) => i.node.id === id && i.state === "succeeded")).length;
    const kind = node.kind === "evaluate" && inputs.length > 1 ? c.merge : d.kind[node.kind];
    const upstream = info.blockedBy.length
      ? d.blockedBy.replace("{nodes}", names(info.blockedBy))
      : info.waitingOn.length && flow && !cancelled
      ? d.waitingOn.replace("{nodes}", names(info.waitingOn))
      : (node.inputs?.length ? c.from : c.after) + " " + names(dependencies);
    const provider = node.executor.providerId;
    const intermediate = state === "succeeded" && !output.includes(info);
    return (
      <div
        key={node.id}
        className="bot-assignment"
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
              {kind} · {d.accessLabel[node.access]}
              {dependencies.length > 0 && <> · {upstream}</>}
              <Icon name="down" />
            </span>
            {inputs.length > 1 && flow && (
              <span className="br-received">
                <Icon name="inbox" />
                {c.received(received, inputs.length)}
              </span>
            )}
            <span className="br-instruction">{node.instruction}</span>
          </summary>
          {node.model && (
            <div className="br-meta">
              {d.model} · {node.model}
            </div>
          )}
          {latest && (
            <div className="br-meta">
              {d.attemptN.replace("{n}", String(latest.number))} · {node.id}
            </div>
          )}
          {latest && (
            <button type="button" onClick={() => onOpenTask(latest.taskId)}>
              {d.openSession}
              <Icon name="next" />
            </button>
          )}
        </details>
        {intermediate && report(info, undefined, true)}
        {action && latest && (
          <button type="button" onClick={() => onOpenTask(latest.taskId)}>
            {d[action]}
            <Icon name="next" />
          </button>
        )}
        {error !== null && (
          <div className="br-error">
            {error}{" "}
            {canRetry && (
              <button type="button" disabled={busy} onClick={() => onRetry(node.id)}>
                {d.retry}
              </button>
            )}
          </div>
        )}
      </div>
    );
  }

  return (
    <section
      className="bot-dispatch"
      data-bot-run={id}
      tabIndex={-1}
      data-status={needsInput ? "needs_attention" : flow?.status ?? "proposal"}
      aria-label={plan.goal}
    >
      <header className="br-header">
        <div className="br-title">
          <strong>{plan.goal}</strong>
          <span className="br-status" role="status">
            <i />
            {status}
          </span>
        </div>
        <div className="br-project">
          <Icon name="folder" />
          <span data-tooltip={project?.path}>
            {project?.displayName ?? plan.projectId} · {project?.targetId ?? a.dev}
          </span>
          {flow ? (
            <span className="br-progress">
              <progress aria-label={c.status} max={infos.length} value={finished} />
              {c.progress(finished, infos.length)}
            </span>
          ) : (
            <span className="br-path">{project?.path}</span>
          )}
        </div>
      </header>
      <div
        className={"br-map" + (timeline ? " br-timeline" : "")}
        data-columns={Math.max(...stages.map((row) => row.length))}
      >
        <div className="br-hub">
          {planner ? <AgentIcon providerId={planner} size="small" /> : <Icon name="branch" />}
          {planner && providerLabel(planner, lang)} {c.planned}
          <span>
            {stages.length === 1 && parallel(infos.length) ? c.parallel(infos.length) : c.steps(infos.length)}
          </span>
        </div>
        {stages.map((row, i) => (
          <Fragment key={i}>
            {!timeline && <Links from={stages[i - 1]} to={row} live={live} tasks={tasks} />}
            <div className="br-stage">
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
        {!timeline && <Links from={stages.at(-1)} live={live} tasks={tasks} />}
        <div className="br-hub br-collect">
          <Icon name={flow?.status === "completed" ? "check" : "inbox"} />
          {flow?.status === "completed" ? b.final : output.length > 1 ? c.separate : c.collect}
          <span>
            {deliveries.length} / {output.length}
          </span>
        </div>
      </div>
      {!!deliveries.length && (
        <div className="br-reports">{deliveries.map(({ info, excerpt }) => report(info, excerpt))}</div>
      )}
      {flow && (
        <footer className="br-footer">
          <details className="br-history">
            <summary>
              {c.log}
              <Icon name="down" />
            </summary>
            {events.map(({ event, data, sequence, at }) => {
              const key = event === "workflow.settled" ? data.result : event.split(".")[1];
              const label = key && Object.hasOwn(b, key) ? b[key as keyof typeof b] : key;
              return (
                <div key={sequence}>
                  <time>{new Date(at).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" })}</time>
                  <span>
                    {data.node && names([data.node]) + " · "}
                    {label}
                    {data.attempt != null && " · " + d.attemptN.replace("{n}", String(data.attempt))}
                    {data.reason || data.instruction || data.text ? (
                      <p>{data.reason ?? data.instruction ?? data.text}</p>
                    ) : null}
                  </span>
                </div>
              );
            })}
            <button type="button" onClick={onOpen}>
              {c.details}
              <Icon name="next" />
            </button>
          </details>
          {flow.status === "completed" && output.length > 1 && (
            <button type="button" onClick={() => onAsk(true)}>
              {c.summary}
            </button>
          )}
          <button type="button" aria-pressed={linked} onClick={() => onAsk()}>
            <Icon name="chat" />
            {b.ask}
          </button>
        </footer>
      )}
      {authorize && (
        <div className="br-permission">
          <div>
            {write && <p>{b.editPermission}</p>}
            {supervised && <p>{a.privacy}</p>}
          </div>
          <button
            type="button"
            className="wf-primary"
            disabled={busy || !ready || !project}
            onClick={authorize}
          >
            {write ? b.allowEdit : b.allow}
            <Icon name="next" />
          </button>
        </div>
      )}
    </section>
  );
}
