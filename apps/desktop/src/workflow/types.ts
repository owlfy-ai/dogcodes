import type { ExecutorRef, PromptAttachment } from "@dogcodes/protocol";

export type Specialty = "product_design" | "ui_design" | "technical_design" | "frontend" | "backend" | "desktop" | "mobile";
export type NodeKind = "research" | "propose" | "evaluate" | "plan" | "implement" | "test" | "review";
export type WorkflowAccess = "read_only" | "supervised" | "write";
export interface WorkflowNode {
  pinned?: boolean;
  routing?: {candidates:number;active:number;successes:number;failures:number;remainingPercent:number|null;meanCostMicros:number|null;sameProject:boolean};
  devices?: ("browser" | "computer" | "phone")[];
  id: string;
  kind: NodeKind;
  specialty?: Specialty;
  instruction: string;
  executor: ExecutorRef;
  model: string | null;
  thinking?: string | null;
  permissionMode: string;
  access: WorkflowAccess;
  after: string[];
  inputs: string[];
}
export interface Plan {
  upstream?: {source:string;project:string;revision:number;node:string;condition:string}[];
  botId?: string;
  schedule?: {firstAt:string;everyMinutes:number;count:number};
  fullAccess?: boolean;
  supervision?: {
    takeoverExecutors?: ExecutorRef[]; executor: ExecutorRef; model: string | null; maxTurns:number; maxMinutes:number; stallMinutes:number; maxStarts:number;
    criteria:{label:string;kind:"behavior"|"explore"|"ui"|"contract"|"regression"}[];
    watchPr?:{repository:string; number:number; trigger:"feedback"|"green"|"settled"} | null;
    patrolMinutes?: number; patrolCount?: number;
    delayMinutes:number; companions:{id:string;plan:Plan}[]; parent?:string|null;
  };
  delivery?: {uiRuntime?:"static"|"node_start"|"next"|"vite"|"electron"|"android"|"ios";base:string; shadow?:"folder"|"unborn"; sourceHead?:string; maxReworks:number; candidates:boolean; checks:string[]};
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
  /** Files the user gave the Bot, passed on to every step. */
  attachments?: PromptAttachment[];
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
  resumeTree?: string;
  executor?: ExecutorRef;
  number: number;
  taskId: string;
  inputs: { nodeId: string; attempt: number; report: Report }[];
  createFingerprint: string;
  phase: Phase;
  binding: Binding | null;
  terminalSequence: number | null;
}
export type WorkflowStatus = "active" | "paused" | "needs_attention" | "cancelling" | "cancelled" | "completed";
interface Wake {
  coordinator?: ExecutorRef;
  ticket:number;
  revision:number;
  signal:{kind:string;task?:string;node?:string;to?:string;purpose?:string;text?:string;review?:boolean;tasks?:Record<string,string>};
}
export type MessageState = "queued" | "native" | "accepted" | "mailbox" | "handoff" | "expired" | "rejected" | "unconfirmed";
export interface Workflow {
  continuedAfter?: Record<string, number>;
  recovery?: { reason: string; retryAt: number | null; count: number };
  acceptedInputs?: {nodeId:string; attempt:number; report:{sha256:string}}[];
  clock?: {nextAt:number|null;slot:number;runs:number;offsets:Record<string,number>};
  messages?: {id:string;ticket:number|null;node:string;attempt:number;task:string|null;text:string;status:MessageState;at:number}[];
  desk?: {
    quotaBlocks?: {executor: ExecutorRef; at: number; until: number; ticket: number}[];
    publication?: {head:string;branch:string;repository?:string|null;pullRequest?:number|null};
    patrolAt?: number | null; patrols?: number; retryConsultAt?: number | null;
    consultError?: { model: string | null; reason: string };
    deadline:number; startAt:number; pending:Wake|null; attention:string|null; turns:number; approved:string|null;
    imports:{id:string; head:string; summary:string}[]; observation?:{state:string; details:string}|null;
    history:{at:number; wake:Wake; decision:{
      summary:string;action:string; owners:string[]; messages:Record<string,string>;
      evidence:{label:string;evidence:string}[]; edits:{id:string;before?:string;template:string; instruction:string}[];
    }}[];
  };
  delivery?: {
    head: string;
    directory: string;
    round: number;
    pending: string[];
    ready: boolean;
    adopted?: string;
    checking: boolean;
    reworkOwners?: string[];
    feedback: string[];
    issue: string | null;
    revisions: {node:string; attempt:number; base:string; source:string; before:string; result:string; files:string[]}[];
    checks: {screenshots?:Record<string,string>;cases?:string;round:number; check:string; head:string; at:number; command:string; environment:string; definition:string; exit:number|null; output:string}[];
  };
  id: string;
  version: number;
  plan: Plan;
  actor: { kind: string; id?: string };
  status: WorkflowStatus;
  attempts: Record<string, Attempt[]>;
  updatedAt: number;
}
export type WorkflowControl = { action: "continue" } | { action: "pause" | "resume" | "cancel" } | { action: "retry"; nodeId: string };
export interface MemoryEntry {
  meta?: { source: "inferred" | "manual" | "conversation" | "verified"; expiresAt: number | null; requestId?: string };
  id: string;
  projectId: string | null;
  kind: "note" | "alias";
  version: number;
  updatedAt: number;
  text: string;
}

export type WorkflowRequest = <T>(call: Record<string, unknown>) => Promise<T>;
