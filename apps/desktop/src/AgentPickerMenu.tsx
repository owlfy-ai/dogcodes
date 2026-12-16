import { useRef, useState } from "react";
import type { QuotaSnapshotView } from "@dogcodes/protocol";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { LoadingStatus } from "./LoadingStatus";
import { agentLabel, ComposerPickerMenu, PickerAgentRail, PickerCheck } from "./ComposerPickerMenu";
import type { ComposerModelOption } from "./ComposerModelPicker";
import { PickerQuotaHeader, useModelPickerQuota } from "./ModelPickerQuota";
import { executorKey } from "./agentOptions";
import "./agentPicker.css";
import { useI18n } from "./i18n";
import { useAgentPickerOptions } from "./agentPickerOptions";

export const agentChoiceKey = executorKey;
export type AgentPickerOption = ComposerModelOption;

/** The same menu for conversation, review, commit messages and run analysis.
 * Reading the context never starts a quota probe. Callers own selection effects.
 */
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
  const body = useRef<HTMLDivElement>(null);
  const visible = enabledAgents(options, option => option.executor.providerId, useAgentPreferences());
  const metadata = useAgentPickerOptions(visible.map(o => o.executor), quotas);
  const agents = visible.map((option, index) => ({ ...metadata[index], ...option }));
  const quotaFor = useModelPickerQuota(agents, true);
  const readingFor = (option: AgentPickerOption) =>
    quotaFor(option.key, antigravityModels?.[option.executor.installationId ?? ""] ?? null);
  const needle = query.trim().toLowerCase();
  const matches = agents.filter(option => agentLabel(option).toLowerCase().includes(needle));
  const current = matches.find(o => o.key === preview) ?? (needle ? undefined : matches.find(o => o.key === selectedKey)) ?? matches[0];
  const reading = current && readingFor(current);
  return <ComposerPickerMenu agentOnly label={label} placeholder={title} placement={placement} role={role}
    query={query} onQuery={value => { setQuery(value); setPreview(""); }}
    onEnter={() => { if (!loading && needle && current) onSelect(current); }}
    onDown={() => body.current?.querySelector<HTMLButtonElement>("button")?.focus()}>
    <div className="composer-agent-list" ref={body}>
      {!loading && current && <header>
        <span data-tooltip-overflow="">{agentLabel(current)}</span>
        {reading?.rows.length ? <PickerQuotaHeader reading={reading} name={agentLabel(current)} />
          : <span className="model-quota-summary" data-tooltip={agentLabel(current)} data-tooltip-rows={reading?.tooltip}>
            {reading?.description || t("quota.noReading")}
          </span>}
      </header>}
      <PickerAgentRail agents={loading ? [] : matches} selectedKey={selectedKey} readingFor={readingFor}
        onSelect={onSelect} onPreview={setPreview}>
        {!needle && resetOption && <button type="button" className="composer-agent-reset" aria-pressed={!selectedKey}
          onClick={resetOption.select} onFocus={() => setPreview("")} onMouseEnter={() => setPreview("")}>
          <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
            <circle cx="10" cy="10" r="7.5" /><path d="m5 5 10 10" />
          </svg>
          {resetOption.label}{!selectedKey && <PickerCheck />}</button>}
        {loading ? <LoadingStatus>{t("agentPicker.loading")}</LoadingStatus>
          : !matches.length && <p className="model-message">{t(needle ? "historyBrowser.noResults" : "agentPicker.empty")}</p>}
      </PickerAgentRail>
    </div>
  </ComposerPickerMenu>;
}
