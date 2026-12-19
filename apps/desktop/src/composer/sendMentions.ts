import type { ExecutorRef } from "@dogcodes/protocol";
import { executorKey } from "../agentOptions";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { lanCall, lanError, type LanTurn } from "../lanApi";
import { getGlobalResolvedLanguage } from "../i18n";
import { lanCopy } from "../i18n/lan";
import { phrase } from "../i18n/composer";
import { fail, identity, material, peerProject, type Env, type Binding, type Ref } from "./context";
import { askBot } from "./BotCall";
import { markerPattern, markers, withContext } from "./syntax";

type Peer = Extract<Ref, { kind: "peer" }>;
type Retry = { key: string; revision?: string; turn: LanTurn };
export type Delivery = {
  current: () => Env;
  send: (text: string, agent?: ExecutorRef) => void;
  clear: () => void;
  retry: { current: Retry | null };
};

async function sendPeer(delivery: Delivery, peer: Peer, prompt: string) {
  const { current, retry } = delivery;
  peerProject(current(), peer);
  if (new TextEncoder().encode(prompt).length > 12000) throw new Error(phrase.approachingLimit());
  const { Project } = await lanCall<{ Project: { chat: boolean; agents: string[] } }>({
    type: "read",
    key: peer.key,
    project: peer.id,
  });
  const ctx = current();
  const project = peerProject(ctx, peer);
  if (!Project.chat || ctx.hasAttachments) return fail();
  const agents = enabledAgents(Project.agents, (id) => id, readAgentPreferences());
  const provider = peer.provider ?? agents.find((a) => a === ctx.current?.providerId) ?? agents[0];
  if (!provider || !agents.includes(provider)) return fail();
  // Always start a new chat. A history row used to locate a review snapshot
  // must never become the recipient of an unrelated user message.
  const prior = retry.current;
  const turn: LanTurn =
    prior &&
    prior.key === peer.key &&
    prior.revision === peer.revision &&
    prior.turn.project === peer.id &&
    prior.turn.version === peer.version &&
    prior.turn.provider === provider &&
    prior.turn.prompt === prompt
      ? prior.turn
      : { operation: crypto.randomUUID(), project: peer.id, version: peer.version, provider, prompt };
  retry.current = { key: peer.key, revision: peer.revision, turn };
  let task: string;
  try {
    const receipt = await lanCall<{ Sent: { task: string } }>({ type: "send", key: peer.key, turn });
    task = receipt.Sent.task;
  } catch (e) {
    if (String(e) !== "Network") retry.current = null;
    throw new Error(lanError(lanCopy(getGlobalResolvedLanguage()), String(e)));
  }
  retry.current = null;
  ctx.lan!.refreshHistory();
  const latest = current();
  peerProject(latest, peer);
  delivery.clear();
  latest.lan!.open({
    ...project,
    task: { id: task, project: project.id, title: prompt.slice(0, 72), provider, version: 1, running: true },
  });
}

export async function sendMentions(draft: string, selected: Binding[], delivery: Delivery) {
  const ctx = delivery.current();
  const byToken = new Map(selected.map((b) => [b.token, b]));
  const tokens = markers(draft);
  if (
    tokens.length !== selected.length ||
    tokens.some((t) => !byToken.has(t)) ||
    selected.some((b) => b.scope !== identity(ctx))
  )
    return fail();
  const targets = selected.filter((b) => ["agent", "peer", "bot"].includes(b.ref.kind));
  if (targets.length > 1) throw new Error(phrase.oneTarget());
  const target = targets[0];
  const refs = selected.filter((b) => b !== target);
  const question = draft.replace(markerPattern, (t) => (t === target?.token ? "" : t)).trim();
  if (target && !question && !ctx.hasAttachments) throw new Error(phrase.directQuestion());
  if (target?.ref.kind === "peer") {
    if (refs.length || ctx.hasAttachments) throw new Error(phrase.remoteOnly());
    return sendPeer(delivery, target.ref, question);
  }
  const agent = target?.ref.kind === "agent" ? target.ref.executor : undefined;
  if (agent && (ctx.bot || !ctx.agents.some((a) => executorKey(a.executor) === executorKey(agent)))) return fail();
  if (target?.ref.kind === "bot" && (ctx.remote || ctx.hasAttachments)) throw new Error(phrase.unsupportedAttachments());
  const data = await Promise.all(refs.map((b) => material(agent ? { ...ctx, current: agent } : ctx, b)));
  const inline = new Map<string, string>();
  const evidence: string[] = [];
  for (const [i, b] of refs.entries()) {
    const d = data[i];
    if (b.ref.kind === "project" || b.ref.kind === "file") {
      inline.set(b.token, d.text);
    } else {
      const label = b.ref.kind === "skill" ? d.text.split(" ")[0] : "@" + b.label;
      inline.set(b.token, label);
      evidence.push(d.title + "\n" + d.text);
    }
  }
  const prompt = withContext(
    question.replace(markerPattern, (token) => inline.get(token) ?? fail()),
    evidence.join("\n\n")
  );
  const latest = delivery.current();
  if (target?.ref.kind === "bot") {
    await askBot(latest, target, prompt, delivery.current);
    delivery.clear();
  } else {
    delivery.send(prompt, agent && executorKey(agent) !== executorKey(latest.current) ? agent : undefined);
  }
}
