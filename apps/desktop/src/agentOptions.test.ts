import { expect, it } from "vitest";
import type { InstallationSummary } from "@dogcodes/protocol";
import { currentAgentExecutor, defaultLoginEmail, installationsForTask, visibleAgentInstallations, readyAgentInstallations, readyAgentExecutors } from "./agentOptions";
const installation = (providerId: string, installationId: string, status = "ready") => ({ providerId, installationId, status }) as InstallationSummary;
it("uses the backend-selected installations and hides the internal driver", () => {
  const selected = [installation("claude-code", "ins_terminal"), installation("codex", "ins_codex", "broken"), installation("fake", "ins_fake")];
  expect(visibleAgentInstallations(selected).map(i => i.installationId)).toEqual(["ins_terminal", "ins_codex"]);
  expect(readyAgentInstallations(selected).map(i => i.installationId)).toEqual(["ins_terminal"]);
});
it("includes ready installations even before their model catalogs are available and excludes replaced installations", () => {
  const selected = [installation("claude-code", "ins_terminal"), installation("grok", "ins_grok")];
  const connected = [{ providerId: "claude-code", installationId: "ins_old", accountId: "acc_old" }];
  expect(readyAgentExecutors(selected, connected)).toEqual([
    { providerId: "claude-code", installationId: "ins_terminal" }, { providerId: "grok", installationId: "ins_grok" },
  ]);
});
it("keeps separate ready sign-ins even when the default login is unavailable", () => {
  const local = installation("claude-code", "ins_local");
  const accounts = ["acc_a", "acc_b"].map(accountId => ({ providerId: "claude-code", installationId: "ins_local", accountId }));
  expect(readyAgentExecutors([local], accounts)).toEqual([{ providerId: "claude-code", installationId: "ins_local" }, ...accounts]);
  expect(readyAgentExecutors([installation("claude-code", "ins_local", "broken")], accounts)).toEqual(accounts);
});
it("reconciles replaced or missing installation IDs without changing Agents", () => {
  const current = installation("grok", "ins_current");
  for (const installationId of [null, "ins_old"]) {
    expect(currentAgentExecutor({ providerId: "grok", installationId }, [current]))
      .toEqual({ providerId: "grok", installationId: "ins_current" });
  }
  const selected = { providerId: "grok", installationId: "ins_current" };
  expect(currentAgentExecutor(selected, [current])).toBe(selected);
  expect(currentAgentExecutor(selected, [installation("codex", "ins_codex")])).toBe(selected);
  expect(currentAgentExecutor(selected, [installation("grok", "ins_new", "broken")])).toBe(selected);
  expect(currentAgentExecutor(selected, [])).toBe(selected);
  expect(currentAgentExecutor(selected, [installation("grok", "ins_a"), installation("grok", "ins_b")])).toBe(selected);
});

it("offers only the agents on the machine holding the conversation's project", () => {
  const on = (installationId: string, targetId: string | null) => ({ installationId, targetId, providerId: "kimi" }) as unknown as InstallationSummary;
  const snapshot = {
    installations: [on("here", null), on("server", "tgt_1"), on("other", "tgt_2")],
    projects: [{ projectId: "prj_local", targetId: null }, { projectId: "prj_remote", targetId: "tgt_1" }],
    tasks: [{ taskId: "tsk_local", projectId: "prj_local" }, { taskId: "tsk_remote", projectId: "prj_remote" }],
  } as unknown as Parameters<typeof installationsForTask>[0];
  expect(installationsForTask(snapshot, "tsk_remote").map(item => item.installationId)).toEqual(["server"]);
  expect(installationsForTask(snapshot, "tsk_local").map(item => item.installationId)).toEqual(["here"]);
});

it("names Claude's default login only from its own reading, never the CLI's config file", () => {
  const logins = [{ providerId: "claude-code", email: "cli@example.com" }, { providerId: "codex", email: "codex@example.com" }];
  expect(defaultLoginEmail("claude-code", "desk@example.com", logins)).toBe("desk@example.com");
  // Claude Desktop's sign-in may be someone else than .claude.json says.
  expect(defaultLoginEmail("claude-code", null, logins)).toBeNull();
  expect(defaultLoginEmail("codex", undefined, logins)).toBe("codex@example.com");
});
