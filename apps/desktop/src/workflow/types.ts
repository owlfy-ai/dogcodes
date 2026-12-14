import type { ExecutorRef } from "@dogcodes/protocol";

export type NodeKind = "research" | "propose" | "evaluate" | "plan" | "implement" | "review";
export type WorkflowAccess = "read_only" | "supervised" | "write";
export interface WorkflowNode {
  id: string;
  kind: NodeKind;
  instruction: string;
  executor: ExecutorRef;
  model: string | null;
  permissionMode: string;
  access: WorkflowAccess;
  after: string[];
  inputs: string[];
}
export interface Plan {
  revision: number;
  projectId: string;
  projectVersion: number;
  targetId: string | null;
  parentTaskId: string | null;
  goal: string;
  deliverable: string;
  maxParallel: number;
  maxAttempts: number;
  nodes: WorkflowNode[];
  memories: { id: string; version: number }[];
}
export interface Report {
  artifactId: string;
  sha256: string;
  bytes: number;
}
export interface Binding {
  turnId: string;
  runId: string;
  queuedSequence: number;
}
export type Phase =
  | { state: "claimed" }
  | { state: "created"; taskVersion: number; submitFingerprint: string }
  | { state: "running" }
  | { state: "succeeded"; report: Report }
  | { state: "failed"; reason: string; retryAt: number | null }
  | { state: "unknown"; reason: string }
  | { state: "cancelled" };
export interface Attempt {
  number: number;
  taskId: string;
  inputs: { nodeId: string; attempt: number; report: Report }[];
  createFingerprint: string;
  phase: Phase;
  binding: Binding | null;
  terminalSequence: number | null;
}
export type WorkflowStatus = "active" | "paused" | "needs_attention" | "cancelling" | "cancelled" | "completed";
export interface Workflow {
  id: string;
  version: number;
  plan: Plan;
  actor: { kind: string; id?: string };
  status: WorkflowStatus;
  attempts: Record<string, Attempt[]>;
  updatedAt: number;
}
export type WorkflowControl = { action: "pause" | "resume" | "cancel" } | { action: "retry"; nodeId: string };
export interface IntentNode {
  id: string;
  kind: NodeKind;
  agent: string;
  model?: string | null;
  inputs: string[];
  instruction: string;
}
export interface Preview {
  id: string;
  project: { match: "unique" | "suggestions" | "ambiguous" | "missing"; ids: string[] };
  intent: { projectMention: string | null; goal: string; nodes: IntentNode[] };
}

export interface MemoryEntry {
  id: string;
  projectId: string | null;
  kind: "note" | "alias";
  version: number;
  updatedAt: number;
  text: string;
}

export type WorkflowRequest = <T>(call: Record<string, unknown>) => Promise<T>;
