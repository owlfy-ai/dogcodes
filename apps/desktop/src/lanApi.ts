import { invoke } from "@tauri-apps/api/core";
import type { LanCopy } from "./i18n/lan";

export type LanTurn = {
  operation: string; project: string; version: number; task?: string; expected?: number; provider: string; prompt: string;
};
export type Action =
  | { type: "enable"; name: string } | { type: "disable" }
  | { type: "pair"; address: string } | { type: "approve" | "reject"; id: string }
  | { type: "revoke" | "forget" | "shareAll"; key: string }
  | { type: "chatAccess"; key: string; revision: string; enabled: boolean }
  | { type: "messages"; key: string; enabled: boolean };

export function lanCall<T>(call: Action | { type: "status" } | { type: "catalog"; key: string; offset: number }
  | { type: "ask"; key: string }
  | { type: "send"; key: string; turn: LanTurn }
  | { type: "conversation"; key: string; project: string; task: string }
  | { type: "read"; key: string; project: string; task?: string }) {
  return invoke<T>("core_lan_control", { call });
}
export function lanError(copy: LanCopy, error: string) {
  return Object.hasOwn(copy.errors, error) ? copy.errors[error as keyof typeof copy.errors] : copy.failed;
}
