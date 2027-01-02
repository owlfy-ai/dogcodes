import { createPortal } from "react-dom";
import { useEffect, useRef, useState } from "react";
import type { ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { recoveryLabel } from "../i18n/botRun";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { LoadingStatus } from "../LoadingStatus";
import { WorkerQuestions } from "./WorkerQuestions";
import { RunControls, RunIcon } from "./BotRun";
import { BotIcon } from "./BotNavigation";
import { analyzeWorkflow, pendingAction } from "./workflowGraph";
import type { Workflow, WorkflowRequest } from "./types";
import { matchesTask } from "./taskSearch";
import { providerLabel } from "../agentPresentation";
import { deliveryCopy } from "../i18n/delivery";
import "./TaskCenter.css";

const order = ["attention", "ready", "active", "waiting", "paused", "completed", "cancelled"] as const;

function taskState(w: Workflow, tasks: TaskSummary[] | undefined, now: number) {
  const nodes = analyzeWorkflow(w);
  const pending = nodes.find((n) => pendingAction(n.latest, tasks));
  const action = pending && pendingAction(pending.latest, tasks);
  const working = nodes.filter((n) => n.state === "running");
  const focus = pending ?? working[0] ?? nodes.find((n) => n.state === "failed" || n.state === "unknown");
  const retry = nodes
    .map((n) => n.latest?.phase)
    .flatMap((p) => (p?.state === "failed" && p.retryAt ? [p.retryAt] : []));
  const scheduled = [w.clock?.nextAt, w.desk?.retryConsultAt, w.desk?.startAt, w.desk?.patrolAt, ...retry]
    .filter((at): at is number => at != null && at > now)
    .sort((a, b) => a - b)[0];
  function group(): (typeof order)[number] {
    if (w.status === "completed")
      return w.delivery?.ready && !w.delivery.adopted && !w.desk?.publication && !w.plan.supervision?.parent
        ? "ready"
        : "completed";
    if (w.status === "cancelled") return "cancelled";
    if (w.status === "needs_attention" || action) return "attention";
    if (w.status === "paused") return "paused";
    if (w.status === "active" && w.recovery?.retryAt != null) return "waiting";
    if (nodes.some((n) => n.state === "running") || w.delivery?.checking || w.status === "cancelling")
      return "active";
    if (
      (w.plan.upstream?.length && !w.acceptedInputs?.length) ||
      scheduled ||
      (w.plan.supervision?.watchPr && !w.desk?.observation && !Object.keys(w.attempts).length)
    )
      return "waiting";
    return "active";
  }
  const quotaWait =
    Boolean(
      w.desk?.retryConsultAt && w.desk.quotaBlocks?.some((block) => block.ticket === w.desk?.pending?.ticket),
    ) ||
    nodes.some(
      (n) =>
        n.latest?.phase.state === "failed" &&
        n.latest.phase.reason === "quota_exhausted" &&
        n.latest.phase.retryAt === scheduled,
    );
  return {
    group: group(),
    focus,
    parallel: working.length,
    action,
    scheduled,
    quotaWait,
    progress: nodes.filter((n) => n.state === "succeeded").length + " / " + nodes.length,
  };
}

export function TaskCenter({
  rows,
  projects,
  tasks,
  select,
  adjust,
  request,
  merge,
  loading,
  error,
  target,
}: {
  rows: Workflow[];
  projects: ProjectSummary[];
  tasks?: TaskSummary[];
  select: (id: string) => void;
  adjust?: (row: Workflow) => void;
  request: WorkflowRequest;
  merge: (rows: Workflow[]) => void;
  loading: boolean;
  error: string;
  target: HTMLElement;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const a = assistantCopy(lang),
    d = pickCopy(lang);
  const [open, setOpen] = useState(false);
  type Gate = { paused: boolean; version: number };
  const [gate, setGate] = useState<Gate>();
  const dispatchLabel = gate?.paused ? a.resumeDispatch : a.pauseDispatch;
  useEffect(() => setGate(undefined), [request]);
  useEffect(() => {
    if (!open) return;
    let alive = true;
    const load = () =>
      request<Gate>({ type: "dispatch_gate" })
        .then((v) => {
          if (alive && typeof v?.paused === "boolean")
            setGate((old) => (old && old.version > v.version ? old : v));
        })
        .catch(() => {
          if (alive) fail(a.controlFailed);
        });
    void load();
    const timer = window.setInterval(load, 5000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [open, request, a.controlFailed]);
  async function toggleDispatch() {
    if (!gate || busy) return;
    setBusy(true);
    fail("");
    try {
      setGate(await request<Gate>({ type: "dispatch_gate", paused: !gate.paused, version: gate.version }));
    } catch {
      fail(a.controlFailed);
    } finally {
      setBusy(false);
    }
  }
  function upstreamLabel(w: Workflow) {
    if (!w.plan.upstream?.length) return;
    if (w.acceptedInputs?.length) return a.inputsReceived;
    for (const s of w.plan.upstream) {
      const source = rows.find((r) => r.id === s.source);
      if (!source) continue;
      if (source.status === "cancelled" || source.status === "cancelling")
        return a.sourceStopped;
      if (source.plan.revision !== s.revision) return a.sourceChanged;
      if (source.status === "needs_attention") return a.sourceNeedsAttention;
    }
    return a.waitingForVerification;
  }
  const [query, search] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, fail] = useState("");
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLElement>(null);
  const spinner = useLoadingVisibility(loading && !error);
  const labels = {
    ...d.statusLabel,
    attention: d.statusLabel.needs_attention,
    ready: a.ready,
    waiting: a.waiting,
  };
  const [now, setNow] = useState(Date.now);
  const list = rows.map((w) => ({
    w,
    ...taskState(w, tasks, now),
    name: projects.find((p) => p.projectId === w.plan.projectId)?.displayName ?? "",
  }));
  const count = list.filter((item) => item.group === "attention" || item.group === "ready").length;
  const filtered = (open ? list : [])
    .filter(({ w, name, group }) =>
      matchesTask(query, [
        w.plan.goal,
        name,
        labels[group],
        ...w.plan.nodes.flatMap((n) => {
          const agent = w.attempts[n.id]?.at(-1)?.executor ?? n.executor;
          return [providerLabel(agent.providerId, lang), agent.providerId, d.kind[n.specialty ?? n.kind]];
        }),
      ]),
    )
    .sort(
      (a, b) =>
        order.indexOf(a.group) - order.indexOf(b.group) ||
        (a.group === "waiting" ? (a.scheduled ?? Infinity) - (b.scheduled ?? Infinity) : 0) ||
        b.w.updatedAt - a.w.updatedAt,
    );
  function close() {
    setOpen(false);
    button.current?.focus();
  }
  useEffect(() => {
    if (!open) return;
    const timer = window.setInterval(() => setNow(Date.now()), 15000);
    function outside(e: PointerEvent) {
      if (!panel.current?.contains(e.target as Node) && !button.current?.contains(e.target as Node))
        setOpen(false);
    }
    function escape(e: KeyboardEvent) {
      if (e.key === "Escape" && !e.defaultPrevented) close();
    }
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);
  async function control(w: Workflow, action: string) {
    setBusy(true);
    fail("");
    try {
      merge([
        await request<Workflow>({ type: "control", id: w.id, version: w.version, control: { action } }),
      ]);
    } catch {
      fail(a.controlFailed);
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <button
        className="bot-plain bot-tasks"
        ref={button}
        aria-expanded={open}
        data-tooltip={a.history}
        aria-label={a.history}
        onClick={() => {
          setNow(Date.now());
          search("");
          fail("");
          setOpen(!open);
        }}
      >
        <BotIcon name="tasks" />
        {count > 0 && <b>{count > 99 ? "99+" : count}</b>}
      </button>
      {open &&
        createPortal(
          <aside ref={panel} aria-label={a.history} className="bot-center">
            <header>
              <strong>{a.history}</strong>
              <div className="bot-center-actions">
                {gate && (
                  <button
                    className="bot-plain bot-dispatch-toggle"
                    disabled={busy}
                    onClick={toggleDispatch}
                    aria-label={dispatchLabel}
                    data-tooltip={dispatchLabel + "\n" + a.dispatchHint}
                  >
                    <RunIcon name={gate.paused ? "resume" : "pause"} />
                  </button>
                )}
                <button className="bot-plain" aria-label={a.dismiss} data-tooltip={a.dismiss} onClick={close}>
                  <BotIcon name="close" />
                </button>
              </div>
            </header>
            {gate?.paused && (
              <small className="bot-gate-note" role="status">
                {a.dispatchPaused}
              </small>
            )}
            <input
              autoFocus
              type="search"
              aria-label={a.find}
              placeholder={a.find}
              value={query}
              onChange={(e) => search(e.target.value)}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return;
                if (e.key === "Escape" && query) {
                  e.preventDefault();
                  search("");
                } else if ((e.key === "Enter" || e.key === "ArrowDown") && filtered.length) {
                  e.preventDefault();
                  const first = panel.current?.querySelector<HTMLButtonElement>(".bot-center-row");
                  if (e.key === "Enter") first?.click();
                  else first?.focus();
                }
              }}
            />
            {(error || failure) && <p role="alert">{error || failure}</p>}
            <div className="bot-center-list">
              {spinner.pending
                ? spinner.visible && <LoadingStatus layout="panel">{a.loading}</LoadingStatus>
                : !filtered.length && !error && <p>{query ? a.emptySearch : a.empty}</p>}
              {!spinner.pending &&
                order.map((group) => {
                  const items = filtered.filter((item) => item.group === group);
                  return (
                    items.length > 0 && (
                      <section key={group} data-group={group}>
                        <h3>
                          {labels[group]} <span>{items.length}</span>
                        </h3>
                        {items.map(({ w, name, action, scheduled, progress, quotaWait, focus, parallel }) => {
                          const actor = focus?.latest?.executor ?? focus?.node.executor;
                          const active = group === "active" || group === "attention";
                          const current =
                            active && actor && focus
                              ? providerLabel(actor.providerId, lang) +
                                " · " +
                                d.kind[focus.node.specialty ?? focus.node.kind] +
                                (!action && parallel > 1 ? " +" + (parallel - 1) : "")
                              : null;
                          const hint = recoveryLabel(lang, w) ?? (action
                            ? d[action]
                            : group === "waiting" && scheduled
                              ? new Date(scheduled).toLocaleString(lang)
                              : w.status === "cancelling"
                                ? d.statusLabel.cancelling
                                : w.delivery?.checking
                                  ? deliveryCopy(lang).checking
                                  : null);
                          return (
                            <article key={w.id}>
                              <button
                                className="bot-center-row"
                                onClick={() => {
                                  close();
                                  select(w.id);
                                }}
                              >
                                <strong data-tooltip={w.plan.goal} data-tooltip-overflow="">
                                  {w.plan.goal}
                                </strong>
                                <small>
                                  <span>
                                    {[
                                      name,
                                      group === "waiting" || w.acceptedInputs?.length
                                        ? upstreamLabel(w)
                                        : null,
                                      group === "waiting" && quotaWait && botCopy(lang).quotaWait,
                                      hint,
                                      w.status !== "cancelling" && !w.delivery?.checking && current,
                                    ]
                                      .filter(Boolean)
                                      .join(" · ")}
                                  </span>
                                  <span>{progress}</span>
                                </small>
                              </button>
                              {active && w.status === "active" && (
                                <WorkerQuestions id={w.id} request={request} active />
                              )}
                              <RunControls
                                key={w.version}
                                busy={busy}
                                status={w.status}
                                onAdjust={
                                  adjust &&
                                  (() => {
                                    close();
                                    adjust(w);
                                  })
                                }
                                onControl={(action) => void control(w, action)}
                              />
                            </article>
                          );
                        })}
                      </section>
                    )
                  );
                })}
            </div>
          </aside>,
          target,
        )}
    </>
  );
}
