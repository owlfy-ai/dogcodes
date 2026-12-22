import type { PermissionCatalog } from "@dogcodes/protocol";
import { translate } from "./i18n";

type Mode = PermissionCatalog["modes"][number];
// One kind per meaning; each kind has exactly one icon and one label.
// ask: approve each protected action. onRequest: routine work runs, risky work asks.
// edit: file edits allowed, the rest asks. deny: pre-approved actions only, never asks.
// bypass: approvals skipped, hard limits remain. full: no approvals and no sandbox/guardrails.
export type PermissionKind = "ask" | "onRequest" | "edit" | "plan" | "read" | "auto" | "deny" | "bypass" | "full" | "configured";
type Known = [PermissionKind, description: string];

// IDs belong to each provider: notably Kimi's auto and yolo have different
// meanings from similarly named modes in other agents.
const providerModes: Record<string, Record<string, Known>> = {
  codex: { "read-only": ["read", "codexReadOnly"], default: ["onRequest", "codexDefault"], "full-access": ["full", "codexFullAccess"] },
  "claude-code": {
    plan: ["plan", "claudePlan"], default: ["ask", "claudeDefault"], acceptEdits: ["edit", "claudeAcceptEdits"],
    auto: ["auto", "claudeAuto"], dontAsk: ["deny", "claudeDontAsk"], bypassPermissions: ["bypass", "claudeBypass"],
  },
  codebuddy: {
    default: ["ask", "codebuddyDefault"], acceptEdits: ["edit", "codebuddyAcceptEdits"], plan: ["plan", "codebuddyPlan"],
    auto: ["auto", "codebuddyAuto"], dontAsk: ["deny", "codebuddyDontAsk"],
    bypassPermissions: ["bypass", "codebuddyBypass"], fullAccess: ["full", "codebuddyFullAccess"],
  },
  grok: { ask: ["ask", "grokAsk"], auto: ["auto", "grokAuto"], "always-approve": ["bypass", "grokAlwaysApprove"] },
  zcode: {
    build: ["ask", "zcodeBuild"], edit: ["edit", "zcodeEdit"], plan: ["plan", "zcodePlan"],
    guarded: ["auto", "zcodeAuto"], yolo: ["bypass", "zcodeYolo"],
  },
  kimi: { default: ["ask", "kimiDefault"], yolo: ["onRequest", "kimiYolo"], plan: ["plan", "kimiPlan"], auto: ["bypass", "kimiAuto"] },
  kiro: { off: ["ask", "kiroOff"], on: ["bypass", "kiroOn"] },
  opencode: { build: ["configured", "opencodeBuild"], plan: ["plan", "opencodePlan"] },
  antigravity: {
    "desktop-approvals": ["ask", "antigravityApprovals"], "accept-edits": ["edit", "antigravityAcceptEdits"],
    plan: ["plan", "antigravityPlan"], auto: ["auto", "antigravityAuto"],
    "dangerously-skip-permissions": ["bypass", "antigravitySkip"],
  },
  pi: { native: ["full", "piNative"], inspect: ["read", "piInspect"] },
  "minimax-code": {
    // Ask only confirms sensitive actions; routine workspace work runs (verified with 0.8.5).
    default: ["onRequest", "minimaxAsk"], auto: ["auto", "minimaxAuto"], bypassPermissions: ["bypass", "minimaxFullAccess"],
  },
};
// WorkBuddy is CodeBuddy's CLI signed in to a WorkBuddy account: the same modes.
providerModes.workbuddy = providerModes.codebuddy;

// Kinds for modes other ACP agents report natively; their own text is kept.
const nativeKinds: Record<string, PermissionKind> = {
  promptUnmatched: "ask", onRequest: "onRequest", denyUnmatched: "deny", allowAll: "bypass",
  default: "ask", ask: "ask", acceptEdits: "edit", edit: "edit", plan: "plan", "read-only": "read", readOnly: "read",
  auto: "auto", dontAsk: "deny", build: "configured", configured: "configured",
  bypassPermissions: "bypass", "always-approve": "bypass", "auto-approve": "bypass", "allow-all": "bypass",
  "dangerously-skip-permissions": "bypass", yolo: "bypass", "full-access": "full", fullAccess: "full", "danger-full-access": "full",
};

// The ID to use for a mode saved before its agent renamed it. Without this a
// saved choice falls back to the catalog default, which may skip approvals.
export function currentModeId(providerId: string, id: string | null): string | null {
  return providerId === "zcode" && id === "auto" ? "guarded" : id;
}

// The mode to select for a saved choice. One the agent no longer offers must not
// turn into a default that skips approvals, so it falls back to asking.
export function selectedModeId(providerId: string, catalog: PermissionCatalog, stored: string | null): string | null {
  const usable = catalog.modes.filter(mode => !mode.unverified);
  const id = currentModeId(providerId, stored);
  if (!id) return catalog.defaultModeId;
  if (usable.some(mode => mode.id === id)) return id;
  const supervised = usable.filter(mode => !mode.dangerous);
  const kind = (wanted: PermissionKind) => supervised.find(mode => permissionKind(providerId, mode) === wanted);
  return (supervised.find(mode => mode.id === catalog.defaultModeId) ?? kind("ask") ?? kind("onRequest") ?? supervised[0])?.id ?? catalog.defaultModeId;
}

function known(providerId: string, mode?: Mode): Known | undefined {
  const provider = providerId === "claude" ? "claude-code" : providerId;
  if (!mode) return undefined;
  if (mode.id === "configured") return ["configured", "configured"];
  return providerModes[provider]?.[currentModeId(provider, mode.id) ?? mode.id];
}

export function permissionKind(providerId: string, mode?: Mode): PermissionKind {
  if (!mode || mode.unverified) return "configured";
  return known(providerId, mode)?.[0] ?? nativeKinds[mode.id] ?? (mode.dangerous ? "bypass" : "configured");
}

// Known modes are translated by id. A mode an agent reports itself keeps that
// agent's own text.
export function permissionPresentation(providerId: string, mode: Mode): Mode {
  if (mode.unverified) return { ...mode, description: [translate("permissionPicker.unverified"), mode.description].filter(Boolean).join("\n") };
  const entry = known(providerId, mode);
  if (!entry) return mode;
  const [kind, description] = entry;
  return {
    ...mode,
    label: translate(`permissionPicker.mode.${kind}`),
    description: translate(`permissionPicker.description.${description}`),
  };
}
