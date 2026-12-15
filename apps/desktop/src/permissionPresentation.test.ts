import { expect, it } from "vitest";
import { permissionKind, permissionPresentation } from "./permissionPresentation";

it("presents MiniMax Code's policies by what they actually confirm", () => {
  const mode = (id: string, dangerous = false) => ({ id, label: id, description: "", dangerous });
  // MiniMax Code's Ask confirms only sensitive actions; Auto asks only at high risk.
  expect(permissionKind("minimax-code", mode("default"))).toBe("onRequest");
  expect(permissionKind("minimax-code", mode("auto"))).toBe("auto");
  expect(permissionKind("minimax-code", mode("bypassPermissions", true))).toBe("bypass");
  expect(permissionPresentation("minimax-code", mode("default")).description).toContain("敏感操作");
});

it("keeps Muse approval modes distinct and preserves its native descriptions", () => {
  for (const [id, kind] of Object.entries({ promptUnmatched: "ask", onRequest: "onRequest", denyUnmatched: "deny", allowAll: "bypass" })) {
    const mode = { id, label: id, description: "Muse policy", dangerous: id === "allowAll" };
    expect(permissionKind("muse", mode)).toBe(kind);
    expect(permissionPresentation("muse", mode)).toEqual(mode);
  }
});

it("presents WorkBuddy's modes exactly as CodeBuddy's, since it is the same CLI", () => {
  for (const id of ["default", "acceptEdits", "plan", "auto", "dontAsk", "bypassPermissions", "fullAccess"]) {
    const mode = { id, label: id, description: "native", dangerous: false };
    expect(permissionKind("workbuddy", mode)).toBe(permissionKind("codebuddy", mode));
    expect(permissionPresentation("workbuddy", mode)).toEqual(permissionPresentation("codebuddy", mode));
  }
});
