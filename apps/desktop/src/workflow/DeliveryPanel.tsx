import { ReviewImage, ReviewPatch, useCandidateReview, type Review } from "./CandidateReview";
import { TeamLimits, TeamPanel, stepName } from "./TeamPanel";
import { providerLabel } from "../agentPresentation";
import type {ProjectSummary} from "@dogcodes/protocol";
import { ConfirmDialog } from "../AppDialog";
import { useRef, useState } from "react";
import { LoadingStatus } from "../LoadingStatus";
import { useI18n } from "../i18n";
import type { Plan, Workflow, WorkflowRequest } from "./types";
import { deliveryIssue, deliveryLabel, deliveryCopy } from "../i18n/delivery";
import "./DeliveryPanel.css";

const commands: Record<string, string> = {
  flutter: "flutter test --no-pub --concurrency=2 --reporter json",
  web_build: "npm run build",
  acceptance: "DogCodes acceptance",
  go_verbose: "go test -v ./...",
  pytest_verbose: "python3 -m pytest -v",
  unittest_verbose: "python3 -m unittest discover -s tests -v",
  npm_ci: "npm ci --ignore-scripts --no-audit --no-fund",
  pnpm_ci: "pnpm install --frozen-lockfile --ignore-scripts",
  electron_tsc: "node node_modules/typescript/bin/tsc -p tsconfig.electron.json",
  node_modules: "node --test tests/*.test.mjs",
  node: "node --test",
  npm: "npm test",
  pnpm: "pnpm test",
  yarn: "yarn test",
  bun: "bun test",
  cargo: "cargo test --workspace --locked",
  go: "go test ./...",
  pytest: "python3 -m pytest",
  unittest: "python3 -m unittest discover -s tests",
};

function Screenshot({ id, head, round, tag, name, request, digest, review }: {
  digest:string; review?:Review;
  id: string;
  head: string;
  round: number;
  tag: string;
  name: string;
  request: WorkflowRequest;
}) {
  const c = deliveryCopy(useI18n().resolvedLanguage);
  const [image, setImage] = useState<string>();
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const label = `${c.evidence} · ${name} · ${c.round(round)}`;
  return (
    <details className="br-screenshot" onToggle={(e) => {
      if (!e.currentTarget.open || loading || image) return;
      setLoading(true);
      setFailed(false);
      void request<string>({ type: "screenshot", id, head, round, tag })
        .then(setImage)
        .catch(() => setFailed(true))
        .finally(() => setLoading(false));
    }}>
      <summary>{label} · <code>{head.slice(0, 8)}</code></summary>
      {loading && <LoadingStatus>{c.evidence}</LoadingStatus>}
      {failed && <p role="alert">{c.imageFailed}</p>}
      {image && (review ? <ReviewImage image={image} label={label} tag={tag} digest={digest} review={review}/> :
        <img alt={label} src={`data:image/jpeg;base64,${image}`} />)}
    </details>
  );
}

function Diff({ id, head, request, review }: { review?: Review; id: string; head: string; request: WorkflowRequest }) {
  const { resolvedLanguage: lang } = useI18n();
  const c = deliveryCopy(lang);
  const [diff, setDiff] = useState<string>();
  const [loading, setLoading] = useState(false);
  return (
    <details
      onToggle={(e) => {
        if (!e.currentTarget.open || diff !== undefined || loading) return;
        setLoading(true);
        void request<string>({ type: "delivery_diff", id, head })
          .then(setDiff)
          .catch(() => setDiff(c.diffFailed))
          .finally(() => setLoading(false));
      }}
    >
      <summary>
        {c.diffLabel}<span><code>{head.slice(0, 8)}</code></span>
      </summary>
      {loading ? <LoadingStatus>{c.reading}</LoadingStatus> : diff !== undefined && <ReviewPatch review={review} diff={diff}/>}
    </details>
  );
}

function Adopt({ flow, head, request, projects }: { flow: Workflow; head: string; request: WorkflowRequest; projects?: ProjectSummary[] }) {
  const c = deliveryCopy(useI18n().resolvedLanguage);
  const [confirm, setConfirm] = useState(false);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState("");
  const [saved, setSaved] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const [group, setGroup] = useState(false);
  const imports = flow.desk?.imports ?? [];
  const snapshot = flow.plan.delivery?.sourceHead || flow.plan.delivery?.shadow;
  if (!flow.delivery?.ready || (flow.delivery.adopted && flow.delivery.adopted !== head)) return null;
  const undo = flow.delivery.adopted === head;
  const label = undo ? c.undo : c.adopt;
  async function apply() {
    setPending(true);
    setFailed("");
    try {
      await request<Workflow>({ type: undo ? "undo_adoption" : group ? "adopt_group" : "adopt_delivery", id: flow.id, version: flow.version, head });
      setSaved(true);
      setConfirm(false);
    } catch (error) {
      setFailed(String(error).includes("rollback_conflict")
        ? c.rollbackConflict : undo ? c.undoFailed : snapshot ? c.snapshotFailed : c.adoptionFailed);
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="br-adopt">
      {saved ? (
        <strong>{undo ? c.undone : c.adopted}</strong>
      ) : (
        <button type="button" className={undo ? undefined : "wf-primary"} ref={trigger} onClick={() => setConfirm(true)}>
          {label}
        </button>
      )}
      {confirm && (
        <ConfirmDialog
          title={undo ? c.undoConfirm : c.confirm}
          tone={undo ? "danger" : "primary"}
          confirmLabel={label}
          busy={pending}
          returnFocus={trigger}
          onConfirm={() => void apply()}
          onCancel={() => setConfirm(false)}
        >
          <p>
            {flow.plan.goal} · <code>{head.slice(0, 8)}</code>
          </p>
          <p>{undo ? c.undoHint : snapshot ? c.snapshotAdoption : c.adoption}</p>
          <div className="br-confirm-diff"><Diff id={flow.id} head={head} request={request} /></div>
          {!undo && !!imports.length && <>
            <label><input type="checkbox" checked={group} disabled={pending} onChange={e => setGroup(e.target.checked)} /> {c.adoptGroup}</label>
            {group && imports.map(child => {
              const plan = flow.plan.supervision?.companions.find(row => row.id === child.id)?.plan;
              const project = projects?.find(row => row.projectId === plan?.projectId);
              return <div key={child.id}>
                {project && <strong>{project.displayName} · </strong>}
                {plan?.goal} · <code>{child.head.slice(0,8)}</code>
                <Diff id={child.id} head={child.head} request={request} />
              </div>;
            })}
          </>}
          {failed && <p role="alert">{failed}</p>}
        </ConfirmDialog>
      )}
    </div>
  );
}

function Published({flow, request}: {flow: Workflow; request: WorkflowRequest}) {
  const c = deliveryCopy(useI18n().resolvedLanguage);
  const [progress, setProgress] = useState("");
  const [loading, setLoading] = useState(false);
  const receipt = flow.desk?.publication;
  if (!receipt) return null;
  async function refresh() {
    setLoading(true);
    try {
      const result = await request<{state: string; details: string}>({type: "publication_status", id: flow.id});
      setProgress(result.state + " · " + result.details);
    } catch {
      setProgress(c.ciFailed);
    } finally {
      setLoading(false);
    }
  }
  return (
    <div className="br-adopt">
      <strong>{c.sent} · {receipt.branch}</strong>
      {receipt.pullRequest && <button type="button" disabled={loading} onClick={() => void refresh()}>
        {loading ? <LoadingStatus>{c.ci}</LoadingStatus> : receipt.repository + " #" + receipt.pullRequest + " · " + c.ci}
      </button>}
      {progress && <pre>{progress}</pre>}
    </div>
  );
}

function Publish({flow,head,request}:{flow:Workflow;head:string;request:WorkflowRequest}) {
  const c=deliveryCopy(useI18n().resolvedLanguage);
  const [origin,setOrigin]=useState("");
  const [draft,setDraft]=useState(false);
  const [busy,setBusy]=useState(false);
  const [failed,setFailed]=useState(false);
  const [branch,setBranch]=useState("");
  const trigger=useRef<HTMLButtonElement>(null);
  async function send(confirm:boolean){
    if(busy)return;
    setBusy(true);
    setFailed(false);
    try{
      const target={id:flow.id,version:flow.version,head};
      if(confirm && origin){
        setBranch(await request<string>({type:"publish_candidate",...target,origin,openPr:draft}));
        setOrigin("");
      }else{
        setDraft(false);
        setOrigin(await request<string>({type:"publication_target",...target}));
      }
    }catch{setFailed(true)}finally{setBusy(false)}
  }
  return <div className="br-adopt">
    {branch ? <strong>{c.sent} · {branch}</strong> :
      <button ref={trigger} disabled={busy} onClick={()=>void send(false)}>{busy ? <LoadingStatus>{c.sending}</LoadingStatus> : c.publish}</button>}
    {failed && !origin && <p role="alert">{c.noTarget}</p>}
    {origin && <ConfirmDialog title={c.publish} confirmLabel={c.publish} busy={busy} returnFocus={trigger}
      onConfirm={()=>void send(true)} onCancel={()=>{setOrigin("");setFailed(false)}}>
      <p>{c.sendWarning}</p>
      <p><code>{origin}</code></p>
      <p><code>codex/dogcodes-{flow.id}</code> · <code>{head}</code></p>
      {/^(https:\/\/github[.]com\/|git@github[.]com:|ssh:\/\/git@github[.]com\/)/.test(origin) &&
        <label><input type="checkbox" checked={draft} disabled={busy} onChange={e=>setDraft(e.target.checked)}/>{c.draft}</label>}
      {failed && <p role="alert">{c.sendFailed}</p>}
    </ConfirmDialog>}
  </div>
}

/** Where a delivery stands and what can be done with it. `brief` leaves the state to the card around it. */
export function DeliveryOutcome({ plan, flow, projects, request, brief }: {
  plan: Plan; flow: Workflow; projects?: ProjectSummary[]; request?: WorkflowRequest; brief?: boolean;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const c = deliveryCopy(lang);
  const policy = plan.delivery;
  const d = flow.delivery;
  if (!policy || !d) return null;
  const reworks = policy.candidates ? 0 : d.round - 1;
  const checking = d.checking && flow.status === "active";
  if (!d.issue && !d.ready && !checking && !reworks) return null;
  return (
    <div className="br-outcome">
      {d.issue ? (
        <strong className="br-gate-issue" role="alert">{deliveryIssue(lang, d.issue)}</strong>
      ) : d.ready ? (
        !brief && <strong className="br-gate-ok" role="status">{deliveryLabel(lang, plan, d.adopted)}</strong>
      ) : checking && <LoadingStatus>{c.checking}</LoadingStatus>}
      {reworks > 0 && <span>{c.rework} {reworks} / {policy.maxReworks}</span>}
      {request && !policy.candidates && (
        <div className="br-actions">
          {!!plan.supervision?.criteria.length && flow.actor.kind !== "paired_device" && !policy.sourceHead && !policy.shadow &&
            !flow.desk?.publication && d.ready && !d.adopted && flow.desk?.approved === d.head && (
            <Publish key={"publish-" + flow.version} flow={flow} head={d.head} request={request} />
          )}
          <Adopt projects={projects} key={flow.version} flow={flow} head={d.head} request={request} />
        </div>
      )}
    </div>
  );
}

export function DeliveryPanel(props:DeliveryProps) {
  return <VersionPanel key={[props.flow?.id,props.flow?.status==="completed" ? props.flow.version : ""].join("/")} {...props}/>;
}
type DeliveryProps = {
  plan: Plan;
  projects?:ProjectSummary[];
  workflows?:Workflow[];
  onOpen?:(id:string)=>void;
  flow?: Workflow;
  request?: WorkflowRequest;
};
function VersionPanel({
  projects, workflows, onOpen,
  plan,
  flow,
  request,
}: DeliveryProps) {
  const { review,footer }=useCandidateReview(flow, request);
  const { resolvedLanguage: lang } = useI18n();
  const c = deliveryCopy(lang);
  const policy = plan.delivery;
  if (!policy) return null;
  const d = flow?.delivery;
  const candidates = policy.candidates;
  const current = d?.checks.filter(v => v.head === d.head && v.round === d.round) ?? [];
  const checks = new Map(current.map(v => [v.check, v.exit]));
  const passing = policy.checks.filter(name => checks.get(name) === 0).length;
  const scopes = [plan, ...(plan.supervision?.companions ?? []).map((scope) => scope.plan)];
  const previews = scopes.flatMap((scope) => {
    const runtime = scope.delivery?.uiRuntime;
    if (!runtime || scope.delivery?.candidates) return [];
    const mobile = runtime === "android" || runtime === "ios";
    const target = runtime === "electron" ? c.targets.desktop : mobile ? c.targets[runtime] : c.targets.browser;
    const tool = runtime === "electron" ? "Computer Use" : mobile ? "Phone Use" : "Browser Use";
    const name = projects?.find((p) => p.projectId === scope.projectId)?.displayName ?? scope.goal;
    const reviewers = new Set(scope.nodes.filter((n) => n.kind === "review")
      .map((n) => providerLabel(n.executor.providerId, lang)));
    const explore = scope.supervision?.criteria.some((item) => item.kind === "explore") ?? false;
    return [{ id: scope.projectId, name, tool, target, runtime, explore, reviewers: [...reviewers].join(" + ") }];
  });
  const criteria = plan.supervision?.criteria ?? [];
  const title = candidates ? c.compare : c.integrate;
  const technical = (
    <details className="br-technical">
      <summary>{c.details}</summary>
      <div className="br-technical-content">
        <div className="br-gate-heading">
          <strong>{title}</strong>
          <code data-tooltip={policy.sourceHead ? policy.sourceHead + " → " + policy.base : policy.base}>
            {policy.sourceHead || policy.shadow ? c.snapshot : policy.base.slice(0, 8)}
          </code>
          {!candidates && <span>{c.rework} {d ? d.round - 1 : 0} / {policy.maxReworks}</span>}
        </div>
        {d?.directory && (d.issue || d.ready) && (
          <code>{d.ready && !candidates ? d.directory + "/integration-" + d.head : d.directory}</code>
        )}
        <TeamLimits plan={plan} flow={flow} />
        {previews.map(({ id, name, tool, runtime, reviewers }) => (
          <p key={id}>
            {name} · {tool} · {c.runtimes[runtime]}
            {reviewers && <> → {reviewers}</>}
          </p>
        ))}
        {!d?.ready && !candidates && (
          <div className="br-gate-commands">
            {policy.checks.map((check) => (
              <code key={check}>{commands[check] ?? deliveryIssue(lang, "missing_test_command")}</code>
            ))}
          </div>
        )}
      </div>
    </details>
  );
  return (
    <section className="br-gate" aria-label={title}>
      {!flow && (
        <div className="br-terms">
          <strong>{candidates ? c.compare : c.files}</strong>
          <p>
            {scopes.some((scope) => scope.delivery?.shadow) ? c.folderScope :
              scopes.some((scope) => scope.delivery?.sourceHead) ? c.snapshotScope : c.isolated}
            {!candidates && c.approval}
          </p>
          {previews.length > 0 && (
            <>
              <strong>{c.interaction}</strong>
              <div>
                {previews.map(({ id, name, target, reviewers, explore }) => (
                  <p key={id}>
                    {scopes.length > 1 && <b>{name} · </b>}
                    {c.disclosure(target, reviewers, explore)}
                  </p>
                ))}
              </div>
            </>
          )}
        </div>
      )}
      {flow && <DeliveryOutcome plan={plan} flow={flow} projects={projects} request={request} />}
      {flow?.desk?.publication && request && <Published flow={flow} request={request} />}
      {!flow && <div className="br-options">
        {criteria.length > 0 && (
          <details className="br-criteria">
            <summary>{c.criteria(criteria.length)}</summary>
            <ol>
              {criteria.map((item, i) => <li key={i}>{item.label}</li>)}
            </ol>
          </details>
        )}
        {technical}
      </div>}
      <TeamPanel plan={plan} flow={flow} projects={projects} workflows={workflows} onOpen={onOpen} request={request} />
      {flow && <div className="br-rows">
        {d && flow && request && !candidates && d.head !== policy.base && (
          <Diff review={review} key={d.head} id={flow.id} head={d.head} request={request} />
        )}
        {flow && request && d?.checks.flatMap((v) =>
          Object.entries(v.screenshots ?? {}).map(([tag, digest]) => (
            <Screenshot key={`${flow.id}-${v.round}-${v.head}-${tag}-${digest}`} request={request}
              id={flow.id} head={v.head} round={v.round} tag={tag} digest={digest}
              name={criteria[Number(tag.slice(2)) - 1]?.label ?? tag}
              review={v.head===d.head && v.round===d.round ? review : undefined} />
          ))
        )}
        {!!d?.checks.length && (
          <details className="br-checks">
            <summary>
              {c.checkHistory}
              {!!checks.size && !!policy.checks.length && !candidates && <span>{c.passedCount(passing, policy.checks.length)}</span>}
            </summary>
            {d.checks.slice().reverse().map((v) => (
              <details key={[v.round, v.head, v.command, v.at].join("-")}>
                <summary>
                  <span className={v.exit === 0 ? "br-gate-ok" : "br-gate-issue"}>
                    {v.exit === null ? c.unverified : v.exit === 0 ? c.passed : c.failed}
                  </span>
                  <code>{v.command}</code>
                  <span>{c.round(v.round)}</span>
                </summary>
                <small>
                  {v.head.slice(0, 8)} · {v.environment}{v.exit !== null && ` · exit ${v.exit}`} · {new Date(v.at).toLocaleString(lang)}
                </small>
                <pre>{v.output}</pre>
              </details>
            ))}
          </details>
        )}
        {!!d?.revisions.length && (
          <details>
            <summary>
              {c.contributions}<span>{d.revisions.length}</span>
            </summary>
            {d.revisions.map((r) => (
              <div key={r.node + r.attempt}>
                <p>
                  <strong>{stepName(plan, r.node, lang)}{r.attempt > 1 && " #" + r.attempt}</strong>{" "}
                  <code>{r.base.slice(0, 8)} → {r.result.slice(0, 8)}</code>
                </p>
                {r.files.length ? <ul>{r.files.map((file) => <li key={file}><code>{file}</code></li>)}</ul> : <p>{c.noChanges}</p>}
                {flow && request && <Diff request={request} id={flow.id} head={r.source} />}
                {candidates && flow && request && (
                  <Adopt projects={projects} key={flow.version} flow={flow} head={r.source} request={request} />
                )}
              </div>
            ))}
          </details>
        )}
        {d?.feedback.map((feedback, i) => (
          <details key={i}>
            <summary>
              {c.feedback}{d.feedback.length > 1 && <span>{i + 1} / {d.feedback.length}</span>}
            </summary>
            <pre>{feedback}</pre>
          </details>
        ))}
        {technical}
      </div>}
      {footer}
    </section>
  );
}
