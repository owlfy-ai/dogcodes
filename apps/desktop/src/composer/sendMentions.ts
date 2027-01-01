import type { ExecutorRef } from "@dogcodes/protocol";
import { executorKey } from "../agentOptions";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { addJob, lanMention, moveJobs } from "./mentionJobs";
import { lanCall, lanError, type MentionAddress } from "../lanApi";
import { getGlobalResolvedLanguage } from "../i18n";
import { lanCopy } from "../i18n/lan";
import { phrase } from "../i18n/composer";
import {
  fail,
  identity,
  material,
  peerMachine,
  peerProject,
  remoteBotLabel,
  type Env,
  type Binding,
  type Ref,
} from "./context";
import { askBot, sharedPrompt } from "./BotCall";
import { markerPattern, markers, withContext } from "./syntax";

type Peer = Extract<Ref, { kind: "peer" | "machine" | "remoteBot" }>;
type Retry = { fingerprint: string; operation: string };
export type Delivery = {
  current: () => Env;
  send: (text: string, agent?: ExecutorRef) => void;
  clear: () => void;
  retry: { current: Retry | null };
};

async function sendPeer(delivery: Delivery, peer: Peer, prompt: string) {
  const { current, retry } = delivery;
  if (new TextEncoder().encode(prompt).length > 12000) throw new Error(phrase.approachingLimit());
  const copy = lanCopy(getGlobalResolvedLanguage());
  const { key, revision } = peer;
  if (!revision) return fail();
  let label: string, preferred: string | undefined, candidates: string[], target: MentionAddress["target"];
  if (peer.kind === "remoteBot") {
    label = remoteBotLabel(current(), peer);
    candidates = [];
    target = { kind: "bot", id: peer.id };
  } else if (peer.kind === "machine") {
    const host = peerMachine(current(), peer);
    label = host.name;
    candidates = host.agents;
    target = { kind: "machine" };
  } else {
    const selected = current();
    peerProject(selected, peer);
    if (!selected.lan?.catalogs.get(key)?.assistants) throw new Error(phrase.updatePeer());
    const { Project } = await lanCall<{ Project: { agents: string[] } }>({
      type: "read",
      key,
      project: peer.id,
    }).catch((e) => {
      throw new Error(lanError(copy, String(e)));
    });
    const project = peerProject(current(), peer);
    label = project.machine + " · " + project.name;
    candidates = Project.agents;
    preferred = peer.provider;
    target = { kind: "project", id: peer.id, version: peer.version };
  }
  const ctx = current();
  if (ctx.hasAttachments) return fail();
  const agents = enabledAgents(candidates, (id) => id, readAgentPreferences());
  const provider = preferred ?? agents.find((a) => a === ctx.current?.providerId) ?? agents[0];
  if (target.kind !== "bot" && (!provider || !agents.includes(provider))) throw new Error(copy.noAgents);
  const fingerprint = JSON.stringify([key, revision, target, prompt, provider]);
  const operation = retry.current?.fingerprint === fingerprint ? retry.current.operation : crypto.randomUUID();
  retry.current = { fingerprint, operation };
  const address = { key, revision, target, operation };
  const job = {
    ...address,
    ...(ctx.bot ? { projectId: ctx.project?.projectId ?? null } : {}),
    label,
    provider,
    after: ctx.botAfter ?? ctx.timeline.at(-1)?.sequence ?? 0,
    sent: new Date().toISOString(),
  };
  try {
    if (target.kind === "bot") {
      if ((await lanMention(address, { kind: "askBot", prompt })) !== "BotStarted") throw "Network";
    } else {
      const receipt = await lanMention<{ Sent: { task: string } }>(address, { kind: "start", prompt, provider });
      if (!receipt?.Sent?.task) throw "Network";
    }
  } catch (e) {
    if (String(e) !== "Network") retry.current = null;
    throw new Error(lanError(copy, String(e)));
  }
  retry.current = null;
  if (target.kind === "project") ctx.lan?.refreshHistory();
  // Record the original destination even if the user navigated away while
  // the request was in flight. Never redirect the newly active conversation.
  let thread;
  if (!ctx.task && ctx.startMentionThread) {
    thread = await ctx.startMentionThread("@" + label + " " + prompt.slice(0, 72)).catch(() => undefined);
  }
  if (thread) moveJobs(ctx.scope, thread);
  addJob(thread ?? ctx.scope, job);
  if (thread) {
    try {
      current().openTask?.(thread);
    } catch {
      /* another draft is active */
    }
  }
  delivery.clear();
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
  const targets = selected.filter((b) => ["agent", "peer", "machine", "remoteBot", "bot"].includes(b.ref.kind));
  if (targets.length > 1) throw new Error(phrase.oneTarget());
  const target = targets[0];
  const refs = selected.filter((b) => b !== target);
  const question = draft.replace(markerPattern, (t) => (t === target?.token ? "" : t)).trim();
  if (target && !question && !ctx.hasAttachments) throw new Error(phrase.directQuestion());
  if (target?.ref.kind === "peer" || target?.ref.kind === "machine" || target?.ref.kind === "remoteBot") {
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
    await askBot(latest, target, prompt, delivery);
    delivery.clear();
  } else {
    delivery.send(
      await sharedPrompt(latest, prompt),
      agent && executorKey(agent) !== executorKey(latest.current) ? agent : undefined
    );
  }
}
