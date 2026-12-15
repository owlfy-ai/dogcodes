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
          <p>{c.adoption}</p>
          {failed && <p role="alert">{c.adoptionFailed}</p>}
        </ConfirmDialog>
      )}
    </div>
  );
}

export function DeliveryPanel({
  projects, workflows, onOpen,
  plan,
  flow,
  request,
}: {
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
  const title = candidates ? c.compare : c.integrate;
  return (
    <section className="br-gate" aria-label={title}>
      <div className="br-gate-heading">
        <strong>{title}</strong>
        <code data-tooltip={policy.base}>{policy.base.slice(0, 8)}</code>
        {!candidates && (
          <span>
            {c.rework} {d ? d.round - 1 : 0} / {policy.maxReworks}
          </span>
        )}
      </div>
      <TeamPanel plan={plan} flow={flow} projects={projects} workflows={workflows} onOpen={onOpen} request={request} />
      {!flow && (
        <p>
          {c.isolated}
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
              {v.exit === 0 ? c.passed : c.failed}
            </span>
            {" · "}
            {c.round(v.round)} · <code>{v.command}</code> · {v.head.slice(0, 8)}
          </summary>
          <small>
            {v.environment} · exit {v.exit} · {new Date(v.at).toLocaleString(lang)}
          </small>
          <pre>{v.output}</pre>
        </details>
      ))}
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
      {flow && request && d && !candidates && (
        <Adopt key={flow.version} flow={flow} head={d.head} request={request} />
      )}
    </section>
  );
}
