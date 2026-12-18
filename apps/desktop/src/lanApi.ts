import { invoke } from "@tauri-apps/api/core";
import type { LanCopy } from "./i18n/lan";

export type LanTurn = {
  model?: string; thinking?: string; operation: string; project: string; version: number; task?: string; expected?: number; provider: string; prompt: string;
};
export type Mode = "all" | "perProject";
export type TerminalPolicy = "ask" | "allow" | "deny";
export type Action =
  | { type: "deviceDecision"; id: string; allow: boolean; always: boolean }
  | { type: "releaseDevices"; key: string; revision: string }
  | { type: "terminalPolicy"; key: string; revision: string; policy: TerminalPolicy }
  | { type: "enable"; name: string } | { type: "disable" }
  | { type: "pair"; address: string } | { type: "reject"; id: string }
  | { type: "approve"; id: string; mode: Mode; terminal?: boolean }
  | { type: "decide"; id: string; allow: boolean }
  | { type: "revoke" | "forget"; key: string }
  | { type: "setMode"; key: string; revision: string; mode: Mode }
  | { type: "revokeProject"; key: string; revision: string; project: string };

export function lanCall<T>(call: Action | { type: "startup" | "status" } | { type: "catalog"; key: string; offset: number }
  | { type: "provide"; key: string; project: string; task: string; session: string; device: "browser" | "phone"; action: unknown }
  | { type: "runtime"; key: string; project: string; task: string; operation: { kind: string; args?: unknown } }
  | { type: "models"; key: string; project: string; provider: string }
  | { type: "history"; key: string; offset: number }
  | { type: "rename"; key: string; project: string; task: string; expected: number; title: string }
  | { type: "cancel"; key: string; project: string; task: string; run: string }
  | { type: "ask"; key: string; project: string; version: number }
  | { type: "send"; key: string; turn: LanTurn }
  | { type: "conversation"; key: string; project: string; task: string }
  | { type: "read"; key: string; project: string }) {
  return invoke<T>("core_lan_control", { call });
}
export function lanError(copy: LanCopy, error: string) {
  return Object.hasOwn(copy.errors, error) ? copy.errors[error as keyof typeof copy.errors] : copy.failed;
}
