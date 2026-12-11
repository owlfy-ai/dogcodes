import { useEffect, useSyncExternalStore } from "react";
import type { AgentAccountView, AgentAccountsView, CoreClient, ExecutorRef } from "@dogcodes/protocol";

/** Agents whose sign-in lives in one directory chosen by an environment variable. */
export const ACCOUNT_PROVIDERS = ["claude-code", "codex", "grok"] as const;
export const supportsAccounts = (providerId: string) => (ACCOUNT_PROVIDERS as readonly string[]).includes(providerId);

const EMPTY: AgentAccountsView = { revision: 0, accounts: [] };
let current: AgentAccountsView = EMPTY;
let loading: Promise<void> | null = null;
let again = false;
const listeners = new Set<() => void>();

function publish(view: AgentAccountsView) {
  current = view;
  listeners.forEach(listener => listener());
}

/** One shared copy for the agent page and every agent menu. */
export function loadAgentAccounts(client: CoreClient): Promise<void> {
  if (!client.agentAccounts) return Promise.resolve();
  if (loading) {
    // Something changed after the read in flight began (an account driver became
    // ready at startup): read once more when it ends instead of keeping its stale answer.
    again = true;
    return loading;
  }
  const read = async () => {
    do {
      again = false;
      await client.agentAccounts!().then(publish, () => {});
    } while (again);
  };
  loading = read().finally(() => { loading = null; });
  return loading;
}

export function publishAgentAccounts(view: AgentAccountsView) { publish(view); }

export function useAgentAccounts(client: CoreClient): AgentAccountsView {
  const view = useSyncExternalStore(listener => { listeners.add(listener); return () => listeners.delete(listener); }, () => current);
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void loadAgentAccounts(client);
    // A driver becoming ready is when an account starts to accept work.
    void client.onQuotaProviderReady?.(() => void loadAgentAccounts(client)).then(unlisten => {
      if (active) stop = unlisten; else unlisten();
    }).catch(() => {});
    // A background service sends no readiness event, and account drivers start some
    // seconds after launch: re-read until every signed-in account runs, for a while.
    let ticks = 0;
    const timer = setInterval(() => {
      ticks++;
      const waiting = current.accounts.some(account => account.signedIn && !account.ready);
      if (ticks > 30 || (ticks > 3 && !waiting)) clearInterval(timer);
      else if (waiting || ticks <= 3) void loadAgentAccounts(client);
    }, 2000);
    return () => { active = false; stop?.(); clearInterval(timer); };
  }, [client]);
  return view;
}

/** The name an account goes by: the person's label, else who it is signed in as. */
export function accountName(account: Pick<AgentAccountView, "label" | "email"> | undefined): string | null {
  return account?.label?.trim() || account?.email || null;
}

export function accountOf(executor: ExecutorRef | null | undefined, view: AgentAccountsView): AgentAccountView | undefined {
  return executor?.accountId ? view.accounts.find(account => account.accountId === executor.accountId) : undefined;
}

/** `acc_` and 32 lowercase hex digits, as the service requires. */
export function newAccountId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return `acc_${Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("")}`;
}
