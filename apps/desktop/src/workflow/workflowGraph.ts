import type { TaskSummary } from "@dogcodes/protocol";
import type { Workflow } from "./types";

type WorkflowNode = Workflow["plan"]["nodes"][number];
type WorkflowAttempt = Workflow["attempts"][string][number];
type WorkflowPhase = WorkflowAttempt["phase"];

/** Display state of one node, derived from its latest attempt (or from its dependencies when it has none). */
export type NodeState = "waiting" | "blocked" | "running" | "succeeded" | "failed" | "unknown" | "cancelled";

export interface NodeInfo {
  node: WorkflowNode;
  attempts: WorkflowAttempt[];
  latest: WorkflowAttempt | undefined;
  state: NodeState;
  /** Dependencies (after + inputs) that have not succeeded yet, still in progress or not started. */
  waitingOn: string[];
  /** Dependencies that ended without success, so this node cannot start. */
  blockedBy: string[];
  dependencies: string[];
  dependents: string[];
  depth: number;
}

const TERMINAL_FAILURE: readonly NodeState[] = ["failed", "unknown", "cancelled"];
export function stateOfPhase(phase: WorkflowPhase): NodeState {
  switch (phase.state) {
    case "succeeded":
      return "succeeded";
    case "failed":
      return phase.retryAt != null ? "waiting" : "failed";
    case "unknown":
      return "unknown";
    case "cancelled":
      return "cancelled";
    default:
      return "running";
  }
}

/** Builds the dependency depth, per-node state and blocking facts from the workflow snapshot. */
export function analyzeWorkflow(workflow: Pick<Workflow, "plan" | "attempts" | "delivery" | "clock" | "continuedAfter">): NodeInfo[] {
  const nodes = workflow.plan.nodes;
  const byId = new Map<string, WorkflowNode>(nodes.map((node) => [node.id, node]));
  const attemptsOf = (id: string): WorkflowAttempt[] => workflow.attempts[id] ?? [];
  const latestOf = (id: string): WorkflowAttempt | undefined => {
    if (workflow.delivery?.pending.includes(id) || Math.max(workflow.clock?.offsets[id] ?? 0, workflow.continuedAfter?.[id] ?? 0) >= attemptsOf(id).length) return undefined;
    const list = attemptsOf(id);
    return list.length > 0 ? list[list.length - 1] : undefined;
  };
  const stateOfNode = (id: string): NodeState | undefined => {
    const latest = latestOf(id);
    return latest ? stateOfPhase(latest.phase) : undefined;
  };
  const dependenciesOf = (node: WorkflowNode): string[] =>
    [...new Set([...(node.after ?? []), ...(node.inputs ?? [])])].filter((id) => byId.has(id));

  const dependents = new Map<string, string[]>();
  for (const node of nodes) {
    for (const dep of dependenciesOf(node)) {
      dependents.set(dep, [...(dependents.get(dep) ?? []), node.id]);
    }
  }

  // The visiting set guards against a malformed cyclic plan; a cycle never recurses forever.
  const depthMemo = new Map<string, number>();
  const depthOf = (id: string, visiting = new Set<string>()): number => {
    const cached = depthMemo.get(id);
    if (cached !== undefined) return cached;
    const node = byId.get(id);
    if (!node || visiting.has(id)) return 0;
    visiting.add(id);
    const depth = dependenciesOf(node).reduce((max, dep) => Math.max(max, depthOf(dep, visiting) + 1), 0);
    visiting.delete(id);
    depthMemo.set(id, depth);
    return depth;
  };

  return nodes.map((node) => {
    const dependencies = dependenciesOf(node);
    const attempts = attemptsOf(node.id);
    const latest = latestOf(node.id);
    const waitingOn: string[] = [];
    const blockedBy: string[] = [];
    for (const dep of dependencies) {
      const depState = stateOfNode(dep);
      if (depState === "succeeded") continue;
      if (depState && TERMINAL_FAILURE.includes(depState)) blockedBy.push(dep);
      else waitingOn.push(dep);
    }
    const state: NodeState = latest ? stateOfPhase(latest.phase) : blockedBy.length > 0 ? "blocked" : "waiting";
    return {
      node,
      attempts,
      latest,
      state,
      waitingOn,
      blockedBy,
      dependencies,
      dependents: dependents.get(node.id) ?? [],
      depth: depthOf(node.id),
    };
  });
}

// A claim reserves a task ID before a workspace or conversation exists.
export function hasConversation(attempt: WorkflowAttempt, tasks?: TaskSummary[]) {
  return !!attempt.binding || ["created", "running", "succeeded"].includes(attempt.phase.state)
    || !!tasks?.some((task) => task.taskId === attempt.taskId);
}

export function workspaceTask(info: NodeInfo, tasks?: TaskSummary[]) {
  if (!info.latest) return undefined;
  for (let i = info.attempts.length - 1; i >= 0; i--) {
    const attempt = info.attempts[i];
    if (hasConversation(attempt, tasks)) return attempt.taskId;
  }
  return undefined;
}

export function canRetryStep(flow: Workflow, info: NodeInfo) {
  const { latest, node } = info;
  if (!latest || (latest.phase.state !== "failed" && latest.phase.state !== "unknown")) return false;
  if (flow.status !== "active" && flow.status !== "needs_attention") return false;
  const offset = Math.max(flow.clock?.offsets[node.id] ?? 0, flow.continuedAfter?.[node.id] ?? 0);
  let used = 0;
  for (const a of [...info.attempts].reverse()) {
    if (a.number <= offset || a.phase.state === "succeeded") break;
    if (!!a.binding === !!latest.binding && (a.phase.state === "failed" || a.phase.state === "unknown")) used++;
  }
  const retryDriver = !latest.binding && latest.phase.state === "failed"
    && latest.phase.reason === "executor_unavailable" && latest.phase.retryAt == null && latest.number < 65535;
  if ((!retryDriver && used >= flow.plan.maxAttempts) || flow.delivery?.issue || flow.recovery?.retryAt != null) return false;
  const desk = flow.desk;
  if (!desk?.attention && !desk?.pending) return true;
  const wake = desk.pending;
  const last = desk.history.at(-1);
  return !!desk.attention && wake?.signal.kind === "failed" && wake.signal.node === node.id
    && wake.signal.task === latest.taskId && last?.wake.ticket === wake.ticket
    && last.decision.action === "ask_user" && last.decision.summary === desk.attention;
}

export function pendingAction(latest: WorkflowAttempt | undefined, tasks?: TaskSummary[]): "question" | "approval" | undefined {
  if (!latest?.binding || latest.phase.state !== "running") return;
  const run = tasks?.find((t) => t.taskId === latest.taskId)?.activePrimaryRun;
  if (!run || run.runId !== latest.binding.runId || run.turnId !== latest.binding.turnId) return;
  if (run.state === "waiting_for_input") return "question";
  if (run.state === "waiting_for_approval") return "approval";
}
