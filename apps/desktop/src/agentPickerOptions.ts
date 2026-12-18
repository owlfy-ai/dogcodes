import { createContext, useContext } from "react";
import type { AgentAccountsView, ExecutorRef, QuotaSnapshotView } from "@dogcodes/protocol";
import { accountName, accountOf } from "./agentAccounts";
import { defaultLoginEmail, executorKey, quotaBelongsTo } from "./agentOptions";
import { AgentQuotaContext } from "./AgentQuotaRing";
import { useI18n } from "./i18n";

export const AgentAccountsContext = createContext<AgentAccountsView>({ accounts: [], revision: 0 });

/** Callers own eligibility (host, task, supported drivers). Only decorate their exact sign-ins. */
export function agentPickerOptions(executors: ExecutorRef[], accounts: AgentAccountsView, views: QuotaSnapshotView[],
  defaultLabel: string, unnamedLabel: string) {
  return executors.map(executor => {
    const quota = views.find(view => quotaBelongsTo(view, executor))?.quota ?? null;
    const siblings = executors.filter(e => e.providerId === executor.providerId);
    const email = quota?.account?.email;
    let detail: string | null = null;
    if (executor.accountId) {
      detail = accountName(accountOf(executor, accounts)) || email ||
        [unnamedLabel, siblings.filter(e => e.accountId).indexOf(executor) + 1].join(" ");
    } else if (siblings.length > 1) {
      const defaults = siblings.filter(e => !e.accountId);
      detail = defaults.length > 1 ? email || [defaultLabel, defaults.indexOf(executor) + 1].join(" ")
        : defaultLoginEmail(executor.providerId, email, accounts.defaultLogins) ?? defaultLabel;
    }
    return { key: executorKey(executor), executor, detail, quota };
  });
}

export function useAgentPickerOptions(executors: ExecutorRef[], quotas?: QuotaSnapshotView[]) {
  const { t } = useI18n();
  const readings = useContext(AgentQuotaContext);
  return agentPickerOptions(executors, useContext(AgentAccountsContext), quotas ?? readings,
    t("agentUi.defaultAccount"), t("agentUi.unnamedAccount"));
}
