import { SelectField, RadioOption } from "../ChoiceControls";
import { lanCall } from "../lanApi";
import { useState } from "react";
import { ulid } from "ulid";
import type { ExecutorRef, ForkEnvironment, ForkRequest } from "@dogcodes/protocol";
import { AppDialog, DialogButton } from "../AppDialog";
import type { Delivery } from "./sendMentions";
import { executorKey } from "../agentOptions";
import { forkOperations } from "../forkOperations";
import { translate } from "../i18n";
import { cancel, commands, phrase, unavailable, type Command } from "../i18n/composer";
import { clean, fail, identity, material, peerProject, summary, type Binding, type Env, type Entry } from "./context";
import { markerPattern, markers, splitContext, withContext } from "./syntax";
import { LibraryDialog } from "./LibraryDialog";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { destination, dispatch, freeze, peers, ready, type Mode } from "./consult";

export type ActionProps = {
  ctx: Env;
  name: Command;
  args: string;
  close: () => void;
  edit: (text: string) => void;
  insert: (row: Entry) => void;
  manageMemory?: () => void;
};
export function ToolsDialog(props: ActionProps) {
  switch (props.name) {
    case "skills":
    case "memory":
      return <LibraryDialog {...props} />;
    case "fork":
      return <Fork {...props} />;
    default:
      return null;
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
        <label>{translate("fork.startTurn")}
          <SelectField value={id ?? ""} disabled={!turns.length || busy} onChange={e => set(e.target.value)}>
            {turns.map((turn, index) => <option key={turn.itemId} value={turn.turnId!}>
              #{turns.length - index} · {turn.text.slice(0, 80)}
            </option>)}
          </SelectField>
        </label>
        {(["workspace", "worktree"] as const).map(x => (
          <RadioOption key={x} name="fork-environment" value={x} checked={environment === x} disabled={busy}
            description={translate(x === "workspace" ? "fork.workspaceDescription" : "fork.worktreeDescription")}
            onChange={() => choose(x)}>
            {translate(x === "workspace" ? "fork.currentWorkspace" : "fork.newWorktree")}
          </RadioOption>
        ))}
        {(error || !id) && <div role="alert">{error || unavailable()}</div>}
      </div>
    </AppDialog>
  );
}
export async function runCommand(name: Command, args: string, selected: Binding[], delivery: Delivery) {
  const ctx = delivery.current();
  if (markers(args).length !== selected.length) return fail();
  const mode = name === "btw" ? "side" : name;
  let peer = peers(selected);
  const refs = selected.filter((b) => b.ref.kind !== "agent" && b.ref.kind !== "peer");
  const agents = selected.flatMap((b) => (b.ref.kind === "agent" ? [b.ref.executor] : []));
  if (peer && (!["compare", "review"].includes(mode) || refs.length || agents.length)) throw new Error(phrase.remoteScope());
  if (refs.some((b) => b.ref.kind === "bot")) throw new Error(phrase.oneTarget());
  const direct = mode === "handoff";
  if (!direct && ctx.hasAttachments) throw new Error(phrase.unsupportedAttachments());
  if (peer && !peer.task) {
    peerProject(ctx, peer);
    const { key, id, version } = peer;
    const { Project } = await lanCall<{ Project: { agents: string[] } }>({ type: "read", key, project: id });
    const enabled = enabledAgents(Project.agents, (id) => id, readAgentPreferences());
    const provider = peer.provider ?? enabled[0];
    if (!provider || !enabled.includes(provider)) return fail();
    peerProject(delivery.current(), peer);
    const { Composer } = await lanCall<{ Composer: { task: string } }>({
      type: "consultTask",
      key,
      project: id,
      version,
      provider,
    });
    peer = { ...peer, task: Composer.task };
    ctx.lan?.refresh();
  }
  const target = destination(delivery.current(), peer);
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
  const text = args.replace(markerPattern, "").trim();
  if (mode === "side" && !text) throw new Error(phrase.askQuestion());
  const body: string[] = [];
  const evidence = await Promise.all(refs.map((b) => material(ctx, b)));
  for (const [i, d] of evidence.entries())
    body.push(["file", "project"].includes(refs[i].ref.kind) ? d.text : d.title + "\n" + d.text);
  if (mode === "handoff" || mode === "side" || mode === "compact") {
    const chat = ctx.timeline.filter((i) => i.kind === "user_message" || i.kind === "assistant_message");
    const history =
      mode === "side"
        ? await summary(chat)
        : clean(
            chat
              .slice(-32)
              .map((i) => i.kind + ": " + clean(splitContext(i.text).message, 620))
              .join("\n"),
            7000
          );
    body.push(phrase.chatExcerpts() + "\n" + history);
  }
  if (mode === "handoff") {
    const sources = ["changes", "issue", "findings"] as const;
    for (const kind of sources) {
      if (refs.some((b) => b.ref.kind === kind)) {
        continue;
      }
      try {
        const data = await material(ctx, { ref: { kind }, token: "", scope: identity(ctx), label: kind, category: "context" });
        body.push(kind + "\n" + data.text);
      } catch {
        /* Missing evidence is never interpreted as a passing result. */
      }
    }
  }
  const prompt = direct
    ? withContext([phrase.handoffPrompt(), text].filter(Boolean).join("\n"), body.join("\n\n"))
    : [text, ...body].filter(Boolean).join("\n\n");
  if (new TextEncoder().encode(prompt).length > 32768) throw new Error(phrase.approachingLimit());
  if (direct) return delivery.send(prompt, mode === "handoff" ? choices[0] : undefined);
  if (mode === "compare" && (choices.length < 2 || new Set(choices.map(executorKey)).size !== choices.length))
    throw new Error(phrase.compareChoice());
  const snap = await freeze(target, mode as Mode);
  const latest = delivery.current();
  await dispatch(latest, destination(latest, peer), mode as Mode, snap, prompt, choices, delivery.current);
  delivery.clear();
}
