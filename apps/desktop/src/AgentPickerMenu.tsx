import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { LoadingStatus } from "./LoadingStatus";
import { useContext } from "react";
import type { ExecutorRef, QuotaSnapshotView } from "@dogcodes/protocol";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { AgentQuotaContext, AgentQuotaRing } from "./AgentQuotaRing";
import { FloatingPopover } from "./FloatingPopover";
import { executorKey, quotaBelongsTo } from "./agentOptions";
import "./agentPicker.css";
import { translate as t } from "./i18n";
import { useQuotaDisplay } from "./quotaDisplay";

export const agentChoiceKey = executorKey;
export interface AgentPickerOption {
  key: string;
  executor: ExecutorRef;
  quota?: QuotaSnapshotView["quota"];
  /** Which managed account this is; absent for the agent's own login. */
  detail?: string | null;
}

/** The same menu for conversation, review, commit messages and run analysis.
 * Reading the context never starts a quota probe. Callers own selection effects.
 */
export function AgentPickerMenu({ options, selectedKey, onSelect, title, label, quotas, antigravityModels, loading = false, placement, role = "group" }: {
  options: AgentPickerOption[];
  selectedKey: string;
  onSelect: (option: AgentPickerOption) => void;
  title: string;
  label: string;
  quotas?: QuotaSnapshotView[];
  /** Selected model per Antigravity installation. Other providers ignore it. */
  antigravityModels?: Record<string, string | null>;
  loading?: boolean;
  placement?: "bottom";
  role?: "group" | "dialog";
}) {
  const cachedQuotas = useContext(AgentQuotaContext);
  const readings = quotas ?? cachedQuotas;
  const quotaMode = useQuotaDisplay();
  const visibleOptions = enabledAgents(options, option => option.executor.providerId, useAgentPreferences());
  const quotaOf = (option: AgentPickerOption) => option.quota !== undefined ? option.quota : readings.find(view => quotaBelongsTo(view, option.executor))?.quota ?? null;
  const showsWindows = !loading && visibleOptions.some(option => quotaOf(option)?.windows.length);
  return <FloatingPopover className="agent-picker-menu" data-agent-picker role={role} aria-label={label} placement={placement}>
    <header><span>{title}</span>{showsWindows && <span className="agent-picker-columns" aria-hidden="true"><span>{t(quotaMode === "used" ? "quota.columnUsed" : "quota.columnRemaining")}</span><span>{t("quota.columnReset")}</span></span>}</header>
    {loading ? <LoadingStatus>{t("agentPicker.loading")}</LoadingStatus> : visibleOptions.map(option => {
      const chosen = option.key === selectedKey;
            const quota = quotaOf(option);
      return <button type="button" key={option.key} aria-label={option.detail ? `${providerLabel(option.executor.providerId)} · ${option.detail}` : providerLabel(option.executor.providerId)} className={`agent-picker-option${chosen ? " active" : ""}`} aria-pressed={chosen} onClick={() => onSelect(option)}>
        <AgentIcon providerId={option.executor.providerId} size="small"/>
        <span className="agent-option-label"><b>{providerLabel(option.executor.providerId)}</b>{option.detail && <span className="agent-option-account" data-tooltip-overflow="">{option.detail}</span>}</span>
        <AgentQuotaRing quota={quota} providerId={option.executor.providerId} model={option.executor.providerId === "antigravity" ? antigravityModels?.[option.executor.installationId ?? ""] ?? null : null}/>
      </button>;
    })}
    {!loading && !visibleOptions.length && <p>{t("agentPicker.empty")}</p>}
  </FloatingPopover>;
}
