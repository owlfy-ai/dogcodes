import type { AttachmentUploadRequest } from "@dogcodes/protocol";
import type { UploadStep } from "./lanAttachments";
import { invoke } from "@tauri-apps/api/core";
import type { LanCopy } from "./i18n/lan";

export type LanTurn = {
  attachments?: AttachmentUploadRequest[];
  model?: string; thinking?: string; operation: string; project: string; version: number; task?: string; expected?: number; provider: string; prompt: string;
};
export type MentionAddress = {
  key: string;
  revision: string;
  operation: string;
  target: { kind: "machine" } | { kind: "project"; id: string; version: number };
};
export type MentionAction = { kind: "start"; provider: string; prompt: string } | { kind: "result" | "cancel" };
export type Mode = "all" | "perProject";
export type TerminalPolicy = "ask" | "allow" | "deny";
export type Action =
  | { type: "trust"; key: string; revision: string; trusted: boolean }
  | { type: "delegate"; key: string; revision: string; allow: boolean }
  | { type: "shareSsh"; key: string; revision: string; project: string; target: string; version: number }
  | { type: "deviceDecision"; id: string; allow: boolean; always: boolean }
  | { type: "releaseDevices"; key: string; revision: string }
  | { type: "terminalPolicy"; key: string; revision: string; policy: TerminalPolicy }
  | { type: "enable"; name: string } | { type: "disable" }
  | { type: "pair"; address: string } | { type: "reject"; id: string }
  | { type: "approve"; id: string; mode: Mode; trusted?: boolean }
  | { type: "decide"; id: string; allow: boolean }
  | { type: "revoke" | "forget"; key: string }
  | { type: "setMode"; key: string; revision: string; mode: Mode }
  | { type: "revokeProject"; key: string; revision: string; project: string };

export function lanCall<T>(call: Action | {
  type: "mention"; key: string; revision: string;
  request: Pick<MentionAddress, "target" | "operation"> & { action: MentionAction }
} | {type:"consultTask";key:string;project:string;version:number;provider:string} | { type: "composer"; key:string; query: Record<string,unknown> } | { type: "startup" | "status" } | { type: "catalog"; key: string; offset: number }
  | { type: "provide"; key: string; project: string; task: string; session: string; device: "browser" | "phone"; action: unknown }
  | { type: "runtime"; key: string; project: string; task: string; operation: { kind: string; args?: unknown } }
  | { type: "transfer"; key: string; project: string; version: number; transfer: { file: AttachmentUploadRequest; step: UploadStep } }
  | { type: "quota"; project: string; key: string; provider: string; task?: string }
  | { type: "models"; key: string; project: string; provider: string }
  | { type: "history"; key: string; offset: number }
  | { type: "rename"; key: string; project: string; task: string; expected: number; title: string }
  | { type: "cancel"; key: string; project: string; task: string; run: string }
  | { type: "ask"; key: string; project: string; version: number }
  | { type: "send"; check?: boolean; key: string; turn: LanTurn }
  | { type: "conversation"; before?: string; key: string; project: string; task: string }
  | { type: "read"; key: string; project: string }) {
  return invoke<T>("core_lan_control", { call });
}
export function lanError(copy: LanCopy, error: string) {
  return Object.hasOwn(copy.errors, error) ? copy.errors[error as keyof typeof copy.errors] : copy.failed;
}
