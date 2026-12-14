import type { ExecutorRef } from "@dogcodes/protocol";

export type NodeKind = "research" | "propose" | "evaluate" | "plan" | "implement" | "test" | "review";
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
  delivery?: {base:string; maxReworks:number; candidates:boolean; checks:string[]};
  revision: number;
  projectId: string;
  projectVersion: number;
  targetId: string | null;
  parentTaskId: string | null;
  goal: string;
  deliverable: string;
  additionalDeliverables?: string[];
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
  delivery?: {
    head: string;
    directory: string;
    round: number;
    pending: string[];
    ready: boolean;
    adopted?: string;
    checking: boolean;
    feedback: string[];
    issue: string | null;
    revisions: {node:string; attempt:number; base:string; source:string; before:string; result:string; files:string[]}[];
    checks: {round:number; check:string; head:string; at:number; command:string; environment:string; definition:string; exit:number|null; output:string}[];
  };
  id: string;
  version: number;
  plan: Plan;
  actor: { kind: string; id?: string };
  status: WorkflowStatus;
  attempts: Record<string, Attempt[]>;
  updatedAt: number;
}
export type WorkflowControl = { action: "pause" | "resume" | "cancel" } | { action: "retry"; nodeId: string };
export interface MemoryEntry {
  id: string;
  projectId: string | null;
  kind: "note" | "alias";
  version: number;
  updatedAt: number;
  text: string;
}

export type WorkflowRequest = <T>(call: Record<string, unknown>) => Promise<T>;
