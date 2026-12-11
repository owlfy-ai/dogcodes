import { describe, expect, it } from "vitest";
import type { AgentAccountsView, CoreClient } from "@dogcodes/protocol";
import { loadAgentAccounts, publishAgentAccounts } from "./agentAccounts";

describe("agent accounts store", () => {
  it("reads again when a change arrives while a read is in flight", async () => {
    publishAgentAccounts({ revision: 0, accounts: [] });
    const answers: AgentAccountsView[] = [
      { revision: 1, accounts: [{ accountId: "acc_1", providerId: "claude-code", signedIn: true, ready: false }] } as AgentAccountsView,
      { revision: 1, accounts: [{ accountId: "acc_1", providerId: "claude-code", signedIn: true, ready: true }] } as AgentAccountsView,
    ];
    let release!: () => void;
    const gate = new Promise<void>(resolve => { release = resolve; });
    let calls = 0;
    const client = { agentAccounts: async () => { const answer = answers[calls++]!; if (calls === 1) await gate; return answer; } } as unknown as CoreClient;
    const first = loadAgentAccounts(client);
    // The account's driver becomes ready while the first read is still running.
    const second = loadAgentAccounts(client);
    release();
    await Promise.all([first, second]);
    expect(calls).toBe(2);
    // A later read starts fresh rather than being folded into a finished one.
    await loadAgentAccounts({ agentAccounts: async () => { calls++; return answers[1]!; } } as unknown as CoreClient);
    expect(calls).toBe(3);
  });
});
