// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { AgentAccountsView, CoreClient, QuotaSnapshotView } from "@dogcodes/protocol";
import { AgentAccountsSection } from "./AgentAccountsSection";
import { publishAgentAccounts } from "./agentAccounts";

let root: Root, host: HTMLDivElement;
const button = (label: string) => [...document.querySelectorAll("button")].find(item => item.textContent === label)!;
const ACCOUNT = "acc_0123456789abcdef0123456789abcdef";

function fakeClient(initial: AgentAccountsView) {
  let view = initial;
  const client = {
    agentAccounts: vi.fn(async () => view),
    setAgentAccounts: vi.fn(async (accounts: { accounts: Array<{ accountId: string; providerId: string; label?: string | null }> }, _revision: number, _operationId: string) => {
      view = { revision: view.revision + 1, accounts: accounts.accounts.map(account => ({ email: null, organization: null, plan: null, signedIn: false, ready: false, label: null, ...account })) };
    }),
    refreshAgentAccounts: vi.fn(async () => view),
    openAgentLogin: vi.fn(async () => {}),
  };
  return client;
}

const render = (client: ReturnType<typeof fakeClient>, views: QuotaSnapshotView[] = []) => act(async () => root.render(
  <AgentAccountsSection client={client as unknown as CoreClient} providerId="codex" installationId="codex-local" views={views} lang="en" />));

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
  host = document.createElement("div"); document.body.append(host); root = createRoot(host);
});
afterEach(async () => { await act(async () => root.unmount()); host.remove(); publishAgentAccounts({ revision: 0, accounts: [] }); });

it("adds an account at the saved revision, keeps other agents' accounts and opens its sign-in", async () => {
  const other = { accountId: "acc_ffffffffffffffffffffffffffffffff", providerId: "claude-code", label: "Work", email: null, organization: null, plan: null, signedIn: true, ready: true };
  const client = fakeClient({ revision: 4, accounts: [other] });
  publishAgentAccounts({ revision: 4, accounts: [other] });
  await render(client);
  await act(async () => button("Add account").click());
  const [accounts, revision, operationId] = client.setAgentAccounts.mock.calls[0]!;
  expect(revision).toBe(4);
  expect(operationId).toMatch(/^cmd_/);
  expect(accounts.accounts[0]).toEqual({ accountId: other.accountId, providerId: "claude-code", label: "Work" });
  expect(accounts.accounts[1]).toMatchObject({ providerId: "codex" });
  expect(accounts.accounts[1]!.accountId).toMatch(/^acc_[0-9a-f]{32}$/);
  expect(client.openAgentLogin).toHaveBeenCalledWith("codex-local", accounts.accounts[1]!.accountId);
  // Only this agent's accounts are listed, waiting for the sign-in to finish.
  expect(host.querySelectorAll(".agent-account")).toHaveLength(1);
  expect(host.textContent).toContain("Check sign-in");
});

it("shows each account's own quota and removes an account after confirmation", async () => {
  const account = { accountId: ACCOUNT, providerId: "codex", label: null, email: "a@example.com", organization: null, plan: "plus", signedIn: true, ready: true };
  const client = fakeClient({ revision: 2, accounts: [account] });
  publishAgentAccounts({ revision: 2, accounts: [account] });
  const window = { id: "primary", usedPercent: 25, windowMinutes: 300, resetsAtUnix: null };
  await render(client, [
    { providerId: "codex", installationId: "codex-local", quota: { windows: [{ ...window, usedPercent: 90 }], collectedAtUnixMs: 1, confidence: "native" }, diagnostic: null },
    { providerId: "codex", installationId: "codex-local", accountId: ACCOUNT, quota: { windows: [window], collectedAtUnixMs: 1, confidence: "native" }, diagnostic: null },
  ] as QuotaSnapshotView[]);
  expect(host.textContent).toContain("a@example.com");
  expect(host.querySelector("[role=progressbar]")?.getAttribute("aria-valuenow")).toBe("75");
  await act(async () => button("Remove").click());
  await act(async () => [...document.querySelectorAll("dialog button")].find(item => item.textContent === "Remove")!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  expect(client.setAgentAccounts.mock.calls[0]![0]).toEqual({ accounts: [] });
  expect(host.querySelectorAll(".agent-account")).toHaveLength(0);
});
