import { useState } from "react";
import type { QuotaSnapshotView } from "@dogcodes/protocol";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { LoadingStatus } from "./LoadingStatus";
import { agentLabel, ComposerPickerMenu, PickerCheck, PickerColumns, PickerListHeader } from "./ComposerPickerMenu";
import type { ComposerModelOption } from "./ComposerModelPicker";
import { useModelPickerQuota } from "./ModelPickerQuota";
import { executorKey } from "./agentOptions";
import "./agentPicker.css";
import { useI18n } from "./i18n";
import { useAgentPickerOptions } from "./agentPickerOptions";

export const agentChoiceKey = executorKey;
export type AgentPickerOption = ComposerModelOption;

/** Reuse the composer's Agent rail when the action only needs an executor. */
export function AgentPickerMenu({ options, selectedKey, onSelect, title, label, quotas, antigravityModels, loading = false, placement, resetOption, role = "group" }: {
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
  resetOption?: { label: string; select: () => void };
  role?: "group" | "dialog";
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [preview, setPreview] = useState("");
  const visible = enabledAgents(options, option => option.executor.providerId, useAgentPreferences());
  const metadata = useAgentPickerOptions(visible.map(o => o.executor), quotas);
  const agents = visible.map((option, index) => ({ ...metadata[index], ...option }));
  const quotaFor = useModelPickerQuota(agents, true);
  const readingFor = (option: AgentPickerOption) =>
    quotaFor(option.key, antigravityModels?.[option.executor.installationId ?? ""] ?? null);
  const needle = query.trim().toLowerCase();
  const matches = agents.filter(option => agentLabel(option).toLowerCase().includes(needle));
  const current = matches.find(o => o.key === preview) ?? (needle ? undefined : matches.find(o => o.key === selectedKey)) ?? matches[0];
  const pending = loading && !agents.length;
  return <ComposerPickerMenu agentOnly label={label} placeholder={title} placement={placement} role={role}
    query={query} onQuery={value => { setQuery(value); setPreview(""); }}
    onEnter={() => { if (needle && current) onSelect(current); }}>
    <PickerColumns agents={matches} selectedKey={selectedKey} readingFor={readingFor} onSelect={onSelect} onPreview={setPreview}>
      <div className="composer-model-list" data-popover-scroll="">
        {current && <PickerListHeader name={agentLabel(current)} reading={readingFor(current)} quotaFallback={t("quota.noReading")} />}
        {!needle && resetOption && <button type="button" className="composer-model-option" aria-pressed={!selectedKey} onClick={resetOption.select}>
          {resetOption.label}{!selectedKey && <PickerCheck />}
        </button>}
        {pending ? <LoadingStatus>{t("agentPicker.loading")}</LoadingStatus>
          : !matches.length && <p className="model-message">{t(needle ? "historyBrowser.noResults" : "agentPicker.empty")}</p>}
      </div>
    </PickerColumns>
  </ComposerPickerMenu>;
}
