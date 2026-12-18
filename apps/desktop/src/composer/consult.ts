import type { CoreClient, ExecutorRef, ProjectReviewRequest, TaskId, TurnReviewRun } from "@dogcodes/protocol";
import { ulid } from "ulid";
import { ProjectRuntime } from "../projectRuntime";
import { reviewClient, type ReviewSnapshot } from "../reviewClient";
import { reviewStartOperations } from "../reviewStartOperations";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { executorKey } from "../agentOptions";
import { lanCall } from "../lanApi";
import { fail, identity, query, type Env, type Ref, type Binding } from "./context";
import { phrase } from "../i18n/composer";

export type Peer = Extract<Ref, { kind: "peer" }>;
export type Mode = NonNullable<ProjectReviewRequest["consultation"]>["mode"];
export type Destination = { ctx: Env; task: TaskId; client: CoreClient; runtime?: ProjectRuntime; name: string; peer?: Peer };
export type Ticket = { id: string; mode: Mode; peer?: Peer; name: string; agent: string; task: TaskId; source: string };
const store = (ctx: Env) => "dogcodes.consultations." + identity(ctx);
export function tickets(ctx: Env): Ticket[] {
  try {
    return JSON.parse(localStorage.getItem(store(ctx)) ?? "[]");
  } catch {
    return [];
  }
}
export function save(ctx: Env, rows: Ticket[]) {
  localStorage.setItem(store(ctx), JSON.stringify(rows));
  window.dispatchEvent(new Event("dogcodes-consultation"));
}
export function peers(bindings: Binding[]) {
  const rows = bindings.flatMap((b) => (b.ref.kind === "peer" ? [b.ref] : []));
  const p = rows[0];
  if (
    rows.some(
      (row) =>
        row.key !== p.key || row.id !== p.id || row.version !== p.version || row.task !== p.task || row.revision !== p.revision
    )
  )
    return fail();
  return p;
}
export function destination(ctx: Env, peer?: Peer): Destination {
  if (peer) {
    const catalog = ctx.lan?.catalogs.get(peer.key);
    const link = ctx.lan?.status?.enabled && ctx.lan.status.links.find((l) => l.key === peer.key);
    const p = catalog?.projects.find((p) => p.id === peer.id && p.version === peer.version && p.allowed);
    if (!p || catalog?.error || !link || peer.revision !== link.revision) return fail();
    if (!peer.task) throw new Error(phrase.startTargetChat());
    const runtime = new ProjectRuntime({ key: p.key, project: p.id, task: peer.task }, p.target);
    return { ctx, runtime, client: runtime.client, peer, task: runtime.id, name: p.machine + " · " + p.name };
  }
  if (!ctx.client || !ctx.task) return fail();
  return {
    ctx,
    task: ctx.task,
    client: ctx.client,
    name: [ctx.remote?.machine, ctx.project?.displayName].filter(Boolean).join(" · "),
  };
}
export async function ready(target: Destination) {
  const peer = target.peer;
  const agents = peer
    ? (
        await lanCall<{ Composer: ExecutorRef[] }>({
          type: "composer",
          key: peer.key,
          query: {
            project: peer.id,
            version: peer.version,
            task: peer.task,
            action: { kind: "analysts" },
          },
        })
      ).Composer
    : await query<ExecutorRef[]>(target.ctx, { kind: "analysts" });
  return enabledAgents(agents, (e) => e.providerId, readAgentPreferences());
}
export async function freeze(target: Destination, mode: Mode) {
  const query = { taskId: target.task, mode: "uncommitted" as const };
  const snap = await (target.runtime ? target.runtime.review<ReviewSnapshot>("query", query) : reviewClient.query(query));
  if (snap.taskId !== target.task || snap.roots.some((r) => r.error)) return fail();
  if (mode === "review" && snap.roots.every((r) => !r.files.length)) throw new Error(phrase.noChangesToReview());
  return snap;
}
export const fingerprint = (snap: ReviewSnapshot) =>
  JSON.stringify(snap.roots.map((r) => [r.root.path, r.base, r.target, r.files]));
export async function dispatch(
  ctx: Env,
  target: Destination,
  mode: Mode,
  snap: ReviewSnapshot,
  question: string,
  chosen: ExecutorRef[]
) {
  const available = await ready(target);
  if (!chosen.length || chosen.some((e) => !available.some((a) => executorKey(a) === executorKey(e)))) return fail();
  if ((mode === "review" || mode === "compare") && fingerprint(snap) !== fingerprint(await freeze(target, mode))) return fail();
  const batch = chosen.map((executor) => {
    const request: ProjectReviewRequest = {
      taskId: target.task,
      turnId: null,
      kind: "code",
      runId: "run_" + ulid(),
      sourceSnapshot: "consult:" + snap.id,
      retryOf: null,
      executor,
      consultation: {
        mode,
        question,
        projectVersion: target.peer?.version ?? ctx.remote?.version ?? ctx.project?.streamVersion,
      },
    };
    const ticket: Ticket = {
      id: request.runId,
      task: request.taskId,
      source: snap.id,
      mode,
      peer: target.peer,
      name: target.name,
      agent: executor.providerId,
    };
    return { request, ticket };
  });
  save(ctx, [...batch.map((b) => b.ticket), ...tickets(ctx)]);
  // Each participant owns a separate recovery slot, including after a partial dispatch.
  await Promise.allSettled(batch.map(({ request }) => reviewStartOperations.send(target.client, request.runId, request)));
}
export async function readRun(ctx: Env, ticket: Ticket): Promise<TurnReviewRun | undefined> {
  const { client, task } = destination(ctx, ticket.peer);
  if (task !== ticket.task || !client.turnReviews) return fail();
  const pending = reviewStartOperations.read(task, ticket.id);
  if (pending) return (await reviewStartOperations.check(client, ticket.id, pending)) ?? undefined;
  return (await client.turnReviews(task)).find(
    (r) => r.request.runId === ticket.id && r.request.sourceSnapshot === "consult:" + ticket.source
  );
}
