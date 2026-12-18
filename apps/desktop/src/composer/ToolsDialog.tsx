import { lanCall } from "../lanApi";
import { useEffect, useRef, useState } from "react";
import { ulid } from "ulid";
import type { ExecutorRef, ForkEnvironment, ForkRequest } from "@dogcodes/protocol";
import { AppDialog, DialogButton } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { AuxiliaryModelPicker } from "../AuxiliaryModelPicker";
import { executorKey } from "../agentOptions";
import { forkOperations } from "../forkOperations";
import { translate } from "../i18n";
import { cancel, commands, proceed, phrase, unavailable, type Command } from "../i18n/composer";
import { clean, fail, identity, material, summary, type Binding, type Env, type Entry } from "./context";
import { markers } from "./syntax";
import { LibraryDialog } from "./LibraryDialog";
import { Verification } from "./Verification";
import { destination, dispatch, freeze, peers, ready, type Mode, type Destination } from "./consult";
import type { ReviewSnapshot } from "../reviewClient";

export type ActionProps = {
  ctx: Env;
  name: Command;
  args: string;
  selected: Binding[];
  close: () => void;
  edit: (text: string) => void;
  insert: (row: Entry) => void;
  send: (text: string, executor?: ExecutorRef) => void;
};
export function ToolsDialog(props: ActionProps) {
  switch (props.name) {
    case "skills":
    case "memory":
      return <LibraryDialog {...props} />;
    case "verify":
      return <Verification {...props} />;
    case "fork":
      return <Fork {...props} />;
    default:
      return <Action {...props} />;
  }
}
function Fork({ ctx, close, edit }: ActionProps) {
  const turns = ctx.timeline.filter((t) => t.turnId && t.kind === "user_message").reverse();
  const [id, set] = useState<string | null>(turns[0]?.turnId);
  const [environment, choose] = useState<ForkEnvironment>("workspace");
  const [busy, lock] = useState(false);
  const [error, warn] = useState("");
  async function fork() {
    if (!ctx.task || !ctx.client || !id || busy) return;
    lock(true);
    try {
      if (forkOperations.snapshot(ctx.task, id) !== "null") throw new Error(translate("fork.incomplete"));
      const request: ForkRequest = { taskId: ctx.task, turnId: id, newTaskId: `tsk_${ulid()}`, environment };
      const task = await forkOperations.send(ctx.client, request);
      edit("");
      await ctx.onFork?.(task);
      forkOperations.forget(request);
    } catch (e) {
      warn(String(e));
    } finally {
      lock(false);
    }
  }
  return (
    <AppDialog
      title={commands().fork}
      onCancel={close}
      actions={
        <>
          <DialogButton onClick={close} disabled={busy}>
            {cancel()}
          </DialogButton>
          <DialogButton tone="primary" onClick={() => void fork()} disabled={!id || busy}>
            {commands().fork}
          </DialogButton>
        </>
      }
    >
      <div className="composer-tool">
        <select value={id ?? ""} onChange={(e) => set(e.target.value)} aria-label={commands().fork}>
          {turns.map((t) => (
            <option key={t.itemId} value={t.turnId!}>
              {t.text.slice(0, 80)}
            </option>
          ))}
        </select>
        {(["workspace", "worktree"] as const).map((x) => (
          <label key={x}>
            <input type="radio" checked={environment === x} onChange={() => choose(x)} />
            {translate(x === "workspace" ? "fork.workspace" : "fork.worktree")}
          </label>
        ))}
        {(error || !id) && <div role="alert">{error || unavailable()}</div>}
      </div>
    </AppDialog>
  );
}
type Plan = {
  target: Destination;
  agents: ExecutorRef[];
  choices: ExecutorRef[];
  body: string;
  snap?: ReviewSnapshot;
  proof: string;
};
async function prepare({ ctx, args, selected, name }: ActionProps): Promise<Plan> {
  if (markers(args).length !== selected.length) return fail();
  const mode = name === "btw" ? "side" : name;
  const peer = peers(selected);
  const refs = selected.filter((b) => b.ref.kind !== "agent" && b.ref.kind !== "peer");
  const agents = selected.flatMap((b) => (b.ref.kind === "agent" ? [b.ref.executor] : []));
  if (peer && (!["compare", "review"].includes(mode) || refs.length || agents.length)) throw new Error(phrase.remoteScope());
  const target = destination(ctx, peer);
  const direct = mode === "handoff" || mode === "fix";
  const available = direct ? ctx.agents.map((e) => e.executor) : await ready(target);
  const named = peer
    ? selected.flatMap((b) =>
        b.ref.kind === "peer" && b.ref.provider ? [{ providerId: b.ref.provider, installationId: null }] : []
      )
    : agents;
  const wanted = named.map((e) => {
    const match = available.filter(
      (a) => executorKey(a) === executorKey(e) || (!e.installationId && e.providerId === a.providerId)
    );
    if (match.length !== 1) return fail();
    return match[0];
  });
  if (mode !== "compare" && wanted.length > 1) return fail();
  if (!available.length) throw new Error(phrase.noAnalyst());
  const fallback =
    available.find((e) =>
      mode === "handoff" ? e.providerId !== ctx.current?.providerId : e.providerId === ctx.current?.providerId
    ) ?? available[0];
  const choices = wanted.length ? wanted : [fallback];
  if (mode === "compare" && choices.length < 2) {
    const other = available.find((e) => e.providerId !== choices[0].providerId);
    if (other) choices.push(other);
  }
  const text = args.replace(/@【[^【】\r\n]+】/gu, "").trim();
  if (mode === "side" && !text) throw new Error(phrase.askQuestion());
  const body = [text];
  const evidence = await Promise.all(refs.map((b) => material(ctx, b)));
  for (const d of evidence) body.push(d.title + "\n" + d.text + (d.preview ? "\n" + d.preview : ""));
  if (mode === "handoff" || mode === "side" || mode === "compact") {
    const chat = ctx.timeline.filter((i) => i.kind === "user_message" || i.kind === "assistant_message");
    const history =
      mode === "side"
        ? await summary(chat)
        : clean(
            chat
              .slice(-32)
              .map((i) => i.kind + ": " + clean(i.text, 620))
              .join("\n"),
            7000
          );
    body.push(phrase.chatExcerpts() + "\n" + history);
  }
  if (mode === "fix" || mode === "handoff") {
    const sources = mode === "fix" ? (["findings", "issue"] as const) : (["changes", "issue", "findings"] as const);
    let count = 0;
    for (const kind of sources) {
      if (refs.some((b) => b.ref.kind === kind)) {
        count++;
        continue;
      }
      try {
        const data = await material(ctx, { ref: { kind }, token: "", scope: identity(ctx), label: kind, category: "context" });
        body.push(kind + "\n" + data.text);
        count++;
      } catch {
        /* Missing evidence is never interpreted as a passing result. */
      }
    }
    if (mode === "fix" && !count) throw new Error(phrase.noFixEvidence());
    body.unshift(mode === "fix" ? phrase.fixPrompt() : phrase.handoffPrompt());
  }
  const snap = direct ? undefined : await freeze(target, mode as Mode);
  return { target, agents: available, choices, body: body.filter(Boolean).join("\n\n"), snap, proof: JSON.stringify(evidence) };
}
function Action(props: ActionProps) {
  const { name, ctx, close, send, edit } = props;
  const [bindings, bind] = useState(props.selected);
  const empty = bindings.find((b) => b.ref.kind === "peer" && !b.ref.task);
  const [plan, set] = useState<Plan>();
  const [choices, choose] = useState<ExecutorRef[]>([]);
  const [menu, open] = useState(-1);
  const [text, change] = useState("");
  const [error, warn] = useState("");
  const [busy, lock] = useState(false);
  const live = useRef(false);
  useEffect(() => {
    live.current = true;
    let ok = true;
    if (empty)
      return () => {
        live.current = false;
      };
    void prepare({ ...props, selected: bindings })
      .then((p) => {
        if (ok) {
          set(p);
          choose(p.choices);
          change(p.body);
        }
      })
      .catch((e) => {
        if (ok) warn(String(e));
      });
    return () => {
      ok = false;
      live.current = false;
    };
  }, [bindings]);
  const mode = name === "btw" ? "side" : name;
  const invalid = mode === "compare" && (choices.length < 2 || new Set(choices.map(executorKey)).size !== choices.length);
  async function run() {
    if (!plan || busy || invalid) return;
    lock(true);
    warn("");
    try {
      const current = await Promise.all(
        props.selected.filter((b) => !["peer", "agent"].includes(b.ref.kind)).map((b) => material(ctx, b))
      );
      if (!live.current) return;
      if (JSON.stringify(current) !== plan.proof) return fail();
      if (mode === "handoff" || mode === "fix") {
        const again = await prepare(props);
        if (again.body !== plan.body || !live.current) return fail();
        send(text, mode === "handoff" ? choices[0] : undefined);
      } else {
        await dispatch(ctx, destination(ctx, plan.target.peer), mode as Mode, plan.snap!, text, choices);
        if (live.current) edit("");
      }
    } catch (e) {
      warn(String(e));
    } finally {
      lock(false);
    }
  }
  return (
    <AppDialog
      wide
      title={commands()[name]}
      onCancel={() => {
        if (!busy) close();
      }}
      actions={
        <>
          <DialogButton disabled={busy} onClick={close}>
            {cancel()}
          </DialogButton>
          <DialogButton
            tone="primary"
            disabled={
              !plan ||
              busy ||
              invalid ||
              (!text.trim() && mode !== "review" && mode !== "compare") ||
              new TextEncoder().encode(text).length > 32768
            }
            onClick={() => void run()}
          >
            {proceed()}
          </DialogButton>
        </>
      }
    >
      <div className="composer-tool">
        {empty && (
          <DialogButton
            disabled={busy}
            onClick={() =>
              void (async () => {
                lock(true);
                try {
                  const peer = peers(bindings);
                  if (!peer || !["review", "compare"].includes(mode) || bindings.some((b) => b.ref.kind !== "peer"))
                    return fail();
                  const { key, id, version } = peer;
                  if (
                    !ctx.lan?.status?.enabled ||
                    !ctx.lan.status.links.some((l) => l.key === key && l.revision === peer.revision)
                  )
                    return fail();
                  const { Project } = await lanCall<{ Project: { agents: string[] } }>({ type: "read", key, project: id });
                  const provider = peer.provider ?? Project.agents[0];
                  if (!provider) return fail();
                  const { Composer } = await lanCall<{ Composer: { task: string } }>({
                    type: "consultTask",
                    key,
                    project: id,
                    version,
                    provider,
                  });
                  warn("");
                  bind(bindings.map((b) => (b.ref.kind === "peer" ? { ...b, ref: { ...b.ref, task: Composer.task } } : b)));
                  ctx.lan.refresh();
                } catch (e) {
                  warn(String(e));
                } finally {
                  lock(false);
                }
              })()
            }
          >
            {phrase.createReviewChat() + " · " + empty.label}
          </DialogButton>
        )}
        {!empty && !plan && !error && <LoadingStatus layout="panel">{phrase.loading()}</LoadingStatus>}
        {plan && (
          <>
            <strong>{plan.target.name}</strong>
            {plan.snap && <small>{phrase.isolatedAnalysis()}</small>}
            {(mode === "compare" || mode === "review") && (
              <pre className="composer-review-data">
                {plan.snap?.roots.flatMap((r, i) => r.files.map((f) => "#" + (i + 1) + "/" + f.path)).join("\n")}
              </pre>
            )}
            {mode !== "fix" &&
              choices.map((executor, i) => (
                <div className="composer-agent-choice" key={i}>
                  <AuxiliaryModelPicker
                    executors={plan.agents}
                    choice={{ executor }}
                    taskId={plan.target.task}
                    label={commands().agent}
                    open={menu === i}
                    onOpenChange={(value) => open(value ? i : -1)}
                    onChoose={(v) => {
                      choose(choices.map((e, n) => (n === i ? v.executor : e)));
                      open(-1);
                    }}
                  />
                  {choices.length > 2 && (
                    <DialogButton onClick={() => choose(choices.filter((_, n) => n !== i))}>−</DialogButton>
                  )}
                </div>
              ))}
            {mode === "compare" && choices.length < Math.min(plan.agents.length, 8) && (
              <DialogButton
                onClick={() => {
                  const next = plan.agents.find((e) => !choices.some((c) => executorKey(e) === executorKey(c)));
                  if (next) choose([...choices, next]);
                }}
              >
                ＋ Agent
              </DialogButton>
            )}
            {invalid && <p>{phrase.compareChoice()}</p>}
            <textarea rows={6} aria-label={commands()[name]} value={text} onChange={(e) => change(e.target.value)} />
          </>
        )}
        {error && <div role="alert">{error}</div>}
      </div>
    </AppDialog>
  );
}
