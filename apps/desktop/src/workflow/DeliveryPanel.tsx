import { TeamPanel } from "./TeamPanel";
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

function Screenshot({ id, head, round, tag, request }: {
  id: string;
  head: string;
  round: number;
  tag: string;
  request: WorkflowRequest;
}) {
  const c = deliveryCopy(useI18n().resolvedLanguage);
  const [image, setImage] = useState<string>();
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const label = `${c.evidence} · ${tag} · ${c.round(round)}`;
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
      {image && <img alt={label} src={`data:image/jpeg;base64,${image}`} />}
    </details>
  );
}

function Diff({ id, head, request }: { id: string; head: string; request: WorkflowRequest }) {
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
        {c.diffLabel} · <code>{head.slice(0, 8)}</code>
      </summary>
      {loading ? <LoadingStatus>{c.reading}</LoadingStatus> : <pre>{diff}</pre>}
    </details>
  );
}

function Adopt({ flow, head, request }: { flow: Workflow; head: string; request: WorkflowRequest }) {
  const c = deliveryCopy(useI18n().resolvedLanguage);
  const [confirm, setConfirm] = useState(false);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const [saved, setSaved] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const snapshot = flow.plan.delivery?.sourceHead;
  if (!flow.delivery?.ready || flow.delivery.adopted) return null;
  async function apply() {
    setPending(true);
    setFailed(false);
    try {
      await request<Workflow>({ type: "adopt_delivery", id: flow.id, version: flow.version, head });
      setSaved(true);
      setConfirm(false);
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="br-adopt">
      {saved ? (
        <strong>{c.adopted}</strong>
      ) : (
        <button type="button" ref={trigger} onClick={() => setConfirm(true)}>
          {c.adopt} · {head.slice(0, 8)}
        </button>
      )}
      {confirm && (
        <ConfirmDialog
          title={c.confirm}
          confirmLabel={c.adopt}
          busy={pending}
          returnFocus={trigger}
          onConfirm={() => void apply()}
          onCancel={() => setConfirm(false)}
        >
          <p>
            {flow.plan.goal} · <code>{head.slice(0, 8)}</code>
          </p>
          <p>{snapshot ? c.snapshotAdoption : c.adoption}</p>
          {failed && <p role="alert">{snapshot ? c.snapshotFailed : c.adoptionFailed}</p>}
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
    {failed && !origin && <p role="alert">{c.sendFailed}</p>}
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

export function DeliveryPanel({
  allowPublish,
  projects, workflows, onOpen,
  plan,
  flow,
  request,
}: {
  allowPublish?: boolean;
  plan: Plan;
  projects?:ProjectSummary[];
  workflows?:Workflow[];
  onOpen?:(id:string)=>void;
  flow?: Workflow;
  request?: WorkflowRequest;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const c = deliveryCopy(lang);
  const policy = plan.delivery;
  if (!policy) return null;
  const d = flow?.delivery;
  const candidates = policy.candidates;
  const scopes = [plan, ...(plan.supervision?.companions ?? []).map((scope) => scope.plan)];
  const previews = scopes
    .flatMap((scope) => {
      const runtime = scope.delivery?.uiRuntime;
      if (!runtime || scope.delivery?.candidates) return [];
      const tool = runtime === "electron" ? "Computer Use" :
        runtime === "android" || runtime === "ios" ? "Phone Use" : "Browser Use";
      const project = projects?.find((p) => p.projectId === scope.projectId);
      const reviewers = scope.nodes.filter((n) => n.kind === "review").map((n) => n.executor.providerId);
      return [<p key={scope.projectId}>
        {project?.displayName ?? scope.projectId} · {tool} · {c.runtimes[runtime]}
        {!!reviewers.length && <> → {reviewers.join(" + ")}</>}
      </p>];
    });
  const title = candidates ? c.compare : c.integrate;
  return (
    <section className="br-gate" aria-label={title}>
      <div className="br-gate-heading">
        <strong>{title}</strong>
        <code data-tooltip={policy.sourceHead ? policy.sourceHead + " → " + policy.base : policy.base}>
          {policy.sourceHead ? c.snapshot : policy.base.slice(0, 8)}
        </code>
        {!candidates && (
          <span>
            {c.rework} {d ? d.round - 1 : 0} / {policy.maxReworks}
          </span>
        )}
      </div>
      <TeamPanel plan={plan} flow={flow} projects={projects} workflows={workflows} onOpen={onOpen} request={request} />
      {previews.length > 0 && (
        <div className="br-team">
          <strong>{c.interaction}</strong>
          {previews}
          {!flow && <p>{c.disclosure}</p>}
        </div>
      )}
      {!flow && (
        <p>
          {scopes.some((scope) => scope.delivery?.sourceHead) ? c.snapshotScope : c.isolated}
          {!candidates && c.approval}
        </p>
      )}
      {!d?.ready && !candidates && (
        <div className="br-gate-commands">
          {policy.checks.map((check) => (
            <code key={check}>{commands[check] ?? deliveryIssue(lang, "missing_test_command")}</code>
          ))}
        </div>
      )}
      {!!d?.revisions.length && (
        <details>
          <summary>
            {c.contributions} · {d.revisions.length}
          </summary>
          {d.revisions.map((r) => (
            <div key={r.node + r.attempt}>
              <b>
                {r.node} · #{r.attempt}
              </b>{" "}
              <code>
                {r.base.slice(0, 8)} → {r.result.slice(0, 8)}
              </code>
              <p>{r.files.join(" · ") || c.noChanges}</p>
              {flow && request && <Diff request={request} id={flow.id} head={r.source} />}
              {candidates && flow && request && (
                <Adopt key={flow.version} flow={flow} head={r.source} request={request} />
              )}
            </div>
          ))}
        </details>
      )}
      {d?.checks.map((v) => (
        <details key={v.round + v.command}>
          <summary>
            <span className={v.exit === 0 ? "br-gate-ok" : "br-gate-issue"}>
              {v.exit === null ? c.unverified : v.exit === 0 ? c.passed : c.failed}
            </span>
            {" · "}
            {c.round(v.round)} · <code>{v.command}</code> · {v.head.slice(0, 8)}
          </summary>
          <small>
            {v.environment}{v.exit !== null && ` · exit ${v.exit}`} · {new Date(v.at).toLocaleString(lang)}
          </small>
          <pre>{v.output}</pre>
        </details>
      ))}
      {flow && request && d?.checks.flatMap((v) =>
        Object.entries(v.screenshots ?? {}).map(([tag, digest]) => (
          <Screenshot key={`${flow.id}-${v.round}-${v.head}-${tag}-${digest}`} request={request}
            id={flow.id} head={v.head} round={v.round} tag={tag} />
        ))
      )}
      {d?.feedback.map((feedback, i) => (
        <details key={i}>
          <summary>
            {c.feedback} · {i + 1}
          </summary>
          <pre>{feedback}</pre>
        </details>
      ))}
      {d?.checking && flow?.status === "active" && <LoadingStatus>{c.checking}</LoadingStatus>}
      {d?.issue && (
        <p className="br-gate-issue" role="alert">
          {deliveryIssue(lang, d.issue)}
        </p>
      )}
      {d?.ready && (
        <strong className="br-gate-ok" role="status">
          {deliveryLabel(lang, plan, d.adopted)}
        </strong>
      )}
      {d?.directory && (d.issue || d.ready) && (
        <code>{d.ready && !candidates ? d.directory + "/integration-" + d.head : d.directory}</code>
      )}
      {d && flow && request && !candidates && d.head !== policy.base && (
        <Diff key={d.head} id={flow.id} head={d.head} request={request} />
      )}
      {flow?.desk?.publication && request && <Published flow={flow} request={request} />}
      {allowPublish && !policy.sourceHead && flow && !flow.desk?.publication && request && d?.ready && !d.adopted && !candidates && flow.desk?.approved===d.head && (
        <Publish key={"publish-" + flow.version} flow={flow} head={d.head} request={request} />
      )}
      {flow && request && d && !candidates && (
        <Adopt key={flow.version} flow={flow} head={d.head} request={request} />
      )}
    </section>
  );
}
