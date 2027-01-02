import { useState } from "react";
import type { ProjectSummary } from "@dogcodes/protocol";
import { providerLabel } from "../agentPresentation";
import { sameExecutor } from "../agentOptions";
import { displayBackendText } from "../backendText";
import { useI18n, type ResolvedLanguage } from "../i18n";
import { teamLabel } from "../i18n/team";
import { pickCopy } from "../i18n/workflowDetail";
import { LoadingStatus } from "../LoadingStatus";
import type { Plan, Workflow, WorkflowRequest } from "./types";

const recoverable = new Set([
  "browser_unavailable",
  "computer_unavailable",
  "phone_unavailable",
  "explorer_needs_user",
  "baseline_failure",
  "rework_limit",
  "browser_disabled",
  "test_timeout",
  "test_interrupted",
  "test_runner_unavailable",
  "dependency_setup_failed",
  "missing_test_evidence",
  "review_unverified",
  "project_changed",
  "workspace_changed",
  "workspace_permission_denied",
]);
const terminal = new Set([
  "coordination_budget",
  "worker_budget",
  "coordination_deadline",
  "companion_cancelled",
  "pr_head_changed",
  "pr_closed",
  "pr_incomplete",
]);

/** What people call a step: who runs it and what it is for. */
export function stepName(plan: Plan, id: string, lang: ResolvedLanguage) {
  const node = plan.nodes.find((n) => n.id === id);
  return node ? providerLabel(node.executor.providerId, lang) + " · " + pickCopy(lang).kind[node.specialty ?? node.kind] : id;
}

function coordinatorProblem(flow: Workflow, lang: ResolvedLanguage, code: string) {
  const policy = flow.plan.supervision;
  const desk = flow.desk;
  const executor = desk?.pending?.coordinator ?? policy?.executor;
  const failure = desk?.consultError;
  const selected = sameExecutor(executor, policy?.executor) ? policy?.model : null;
  const model = failure?.model || selected || pickCopy(lang).defaultModel;
  const reason = code === "coordinator_unavailable" && failure ? failure.reason : code;
  return <>
    {executor && <span className="br-coordinator-name">{teamLabel(lang, "coordinator")} · {providerLabel(executor.providerId, lang)} · {model}</span>}
    {displayBackendText(teamLabel(lang, reason), lang)}
  </>;
}

/** The question or check a stopped task needs answered. */
export function Respond({ flow, request }: { flow: Workflow; request: WorkflowRequest }) {
  const { resolvedLanguage: lang } = useI18n();
  const t = (key: string) => teamLabel(lang, key);
  const [reply, setReply] = useState("");
  const [fixture, setFixture] = useState({account:"test-demo",dataset:"test-demo",search:"00000000000"});
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const question = flow.desk?.attention;
  const check = flow.delivery?.issue;
  const active = flow.status === "needs_attention";
  async function send(type: "answer" | "recheck" | "resume_test") {
    if (busy) return;
    setBusy(true);
    setFailed(false);
    try {
      await request({
        type,
        id: flow.id,
        version: flow.version,
        ...(type === "resume_test" ? {profile: {projectId:flow.plan.projectId, ...fixture}} : {}),
        ...(type === "answer" ? { reply: reply.trim() } : {}),
      });
      setReply("");
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }
  if (flow.status === "active" && flow.desk?.retryConsultAt && flow.desk.consultError) {
    return <div className="br-team-answer" role="status">
      <div>{coordinatorProblem(flow, lang, "coordinator_unavailable")}</div>
      <span>{t("retryConsult")} · {new Date(flow.desk.retryConsultAt).toLocaleString(lang)}</span>
    </div>;
  }
  if (!active || (!question && !recoverable.has(check ?? ""))) return null;
  return (
    <div className="br-team-answer br-adopt">
      {question ? (
        <>
          <strong role="alert">
            {["coordinator_unavailable", "coordinator_quota_exhausted", "decision_invalid"].includes(question)
              ? coordinatorProblem(flow, lang, question) : t(question)}
          </strong>
          {!terminal.has(question) &&
            flow.desk &&
            flow.desk.turns < (flow.plan.supervision?.maxTurns ?? 0) &&
            flow.desk.deadline > Date.now() && (
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (reply.trim()) void send("answer");
                }}
              >
                <input
                  aria-label={t("response")}
                  placeholder={t("response")}
                  value={reply}
                  maxLength={1024}
                  disabled={busy}
                  onChange={(e) => setReply(e.target.value)}
                />
                <button type="submit" disabled={busy || !reply.trim()}>
                  {t("reply")}
                </button>
              </form>
            )}
        </>
      ) : check === "explorer_needs_user" ? (
        <div>
          <p>{t("sessionHint")}</p>
          <button type="button" disabled={busy} onClick={() => void send("recheck")}>{t("continueTest")}</button>
          <details>
            <summary>{t("useFixture")}</summary>
            <p>{t("fixtureHint")}</p>
            <form onSubmit={e=>{e.preventDefault(); void send("resume_test");}}>
              {(["account","dataset","search"] as const).map(field =>
                <label key={field}>{t(field)}
                  <input required disabled={busy} value={fixture[field]} maxLength={field==="search"?16:32}
                    pattern={field==="search"?"[0-9]{1,16}":"test-[a-zA-Z0-9\\-]{1,27}"}
                    autoComplete="off" onChange={e=>setFixture({...fixture,[field]:e.target.value})} />
                </label>)}
              <button type="submit" disabled={busy}>{t("applyFixture")}</button>
            </form>
          </details>
        </div>
      ) : (
        <button type="button" disabled={busy} onClick={() => void send("recheck")}>
          {t(check === "rework_limit" ? "resumeRound" : "recheck")}
        </button>
      )}
      {failed && <p role="alert">{t("failedAction")}</p>}
    </div>
  );
}

export function TeamLimits({ plan, flow }: { plan: Plan; flow?: Workflow }) {
  const { resolvedLanguage: lang } = useI18n();
  const t = (key: string) => teamLabel(lang, key);
  const s = plan.supervision;
  const desk = flow?.desk;
  if (!s) return null;
  const starts = Object.entries(flow?.attempts ?? {}).reduce((n, [id, history]) => {
    const released = flow?.continuedAfter?.[id] ?? 0;
    return n + history.filter((a) => a.number > released || a.phase.state !== "cancelled").length;
  }, 0);
  return (
    <>
      <div className="br-gate-heading">
        <strong>
          {t("team")} · {providerLabel(s.executor.providerId, lang)} {s.model}
        </strong>
        <span>
          {t("revision")} {plan.revision}
        </span>
      </div>
      <p>
        {t("budget")} · {desk?.turns ?? 0}/{s.maxTurns} {t("turns")} · {starts}/{s.maxStarts} {t("starts")} ·{" "}
        {s.maxMinutes} {t("minutes")}
      </p>
    </>
  );
}

export function TeamPanel({
  plan,
  flow,
  projects,
  workflows,
  request,
  onOpen,
}: {
  plan: Plan;
  flow?: Workflow;
  projects?: ProjectSummary[];
  workflows?: Workflow[];
  request?: WorkflowRequest;
  onOpen?: (id: string) => void;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const t = (key: string) => teamLabel(lang, key);
  const s = plan.supervision;
  const desk = flow?.desk;
  const answer = flow && request && <Respond flow={flow} request={request} />;
  if (!s) return answer ?? null;
  if (!plan.delivery) {
    if (desk?.retryConsultAt && desk.consultError) return answer ?? null;
    if (!desk?.attention && (!desk?.pending?.signal?.kind || flow?.status !== "active" || desk.retryConsultAt)) return null;
    return <div className="br-gate">
      {desk.attention ? answer : desk.pending && <LoadingStatus>{t(desk.pending.signal.kind)}</LoadingStatus>}
    </div>;
  }
  const pr = s.watchPr;
  const proof =
    flow?.delivery?.ready && desk?.approved === flow.delivery.head
      ? desk?.history.at(-1)?.decision.evidence
      : undefined;
  return (
    <div className="br-team">
      {!!s.patrolCount && <p>{t("patrol")} · {desk?.patrols ?? 0}/{s.patrolCount} · {s.patrolMinutes} {t("minutes")}
        {desk?.patrolAt && <> · {new Date(desk.patrolAt).toLocaleString(lang)}</>}</p>}
      {!!desk?.retryConsultAt && !desk.consultError && <p>{t("retryConsult")} · {new Date(desk.retryConsultAt).toLocaleString(lang)}</p>}
      {s.criteria.some(c => c.kind === "explore") && s.companions.some(c => c.plan.delivery?.uiRuntime === "node_start") && <p>{t("scenario")}</p>}
      {s.delayMinutes > 0 && (
        <p>
          {desk
            ? t("scheduled") + " · " + new Date(desk.startAt).toLocaleString(lang)
            : t("delay") + " · " + s.delayMinutes + " " + t("minutes")}
        </p>
      )}
      {pr && (
        <details>
          <summary>
            {pr.repository} #{pr.number}
            <span>{t(pr.trigger)} · {t(desk?.observation?.state ?? "waiting")}</span>
          </summary>
          <p>{t("pull")}</p>
          {desk?.observation?.details && <pre>{desk.observation.details}</pre>}
        </details>
      )}
      {s.companions.length > 0 && <p>{t("linked")}</p>}
      {s.companions.map(({ id, plan: child }) => {
        const project = projects?.find((p) => p.projectId === child.projectId);
        const linked = workflows?.find((w) => w.id === id);
        const result = desk?.imports.find((r) => r.id === id);
        return (
          <div key={id} className="br-team-link">
            <div className="br-team-head">
              <strong>{project?.displayName ?? child.projectId}</strong>
              {linked && onOpen && (
                <button type="button" onClick={() => onOpen(id)}>
                  {t(linked.status)}
                </button>
              )}
            </div>
            <p>{child.goal}</p>
            <details>
              <summary>
                {[...new Set(child.nodes.map((n) => providerLabel(n.executor.providerId, lang)))].join(" · ")}
              </summary>
              <code>{[project?.path, child.delivery?.base.slice(0, 8)].filter(Boolean).join(" · ")}</code>
              {child.nodes.map((n) => (
                <p key={n.id}>
                  <strong>{stepName(child, n.id, lang)}</strong> {n.instruction}
                </p>
              ))}
              {!!child.supervision?.criteria.length && (
                <ul>{child.supervision.criteria.map((c) => <li key={c.label}>{c.label}</li>)}</ul>
              )}
            </details>
            {result && (
              <p className="br-gate-ok">
                {result.summary} <code>{result.head.slice(0, 8)}</code>
              </p>
            )}
          </div>
        );
      })}
      {flow && s.criteria.length > 0 && (
        <details open={!!proof}>
          <summary>
            {t("criteria")}<span>{s.criteria.length}</span>
          </summary>
          <ol className="br-team-list">
            {s.criteria.map((c) => {
              const evidence = proof?.find((p) => p.label === c.label);
              return (
                <li key={c.label} data-met={evidence ? true : undefined}>
                  <strong>{c.label}</strong>
                  <p>{t(c.kind)}</p>
                  {evidence && <p className="br-gate-ok">{evidence.evidence}</p>}
                </li>
              );
            })}
          </ol>
        </details>
      )}
      {desk && desk.history.length > 0 && (
        <details>
          <summary>
            {t("decisions")}<span>{desk.history.at(-1)?.decision.summary}</span>
          </summary>
          <ol className="br-team-list">{desk.history.map(({ wake, at, decision: r }) => (
            <li key={wake.ticket}>
              <strong>{r.summary}</strong>
              <small>
                {[
                  new Date(at).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }),
                  t(wake.signal.kind),
                  ...(wake.signal.node ? [wake.signal.node] : r.owners).map((id) => stepName(plan, id, lang)),
                ].join(" · ")}
              </small>
              {wake.signal.text && <p>{wake.signal.text}</p>}
              {r.edits.map((e) => (
                <p key={e.id}>
                  {t(e.before ? "insert" : "replace")} · {stepName(plan, e.id, lang)}{lang.startsWith("zh") ? "：" : ": "}
                  {e.instruction}
                </p>
              ))}
              {Object.entries(r.messages).map(([node, body]) => (
                <p key={node}>
                  {stepName(plan, node, lang)}{lang.startsWith("zh") ? "：" : ": "}{body}
                </p>
              ))}
            </li>
          ))}</ol>
        </details>
      )}
      {desk?.pending && !desk.attention && !desk.retryConsultAt && flow?.status === "active" && (
        <LoadingStatus>{t(desk.pending.signal.kind)}</LoadingStatus>
      )}
      {answer}
    </div>
  );
}
