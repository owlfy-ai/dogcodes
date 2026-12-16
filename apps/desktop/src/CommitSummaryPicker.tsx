import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ModelCatalog, ModelOption } from "@dogcodes/protocol";
import { availableAgentExecutors } from "./availableAgentExecutors";
import { enabledAgents, readAgentPreferences, useAgentPreferences, type AgentPreferences } from "./agentPreferences";
import { AgentPickerMenu, agentChoiceKey } from "./AgentPickerMenu";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { ComposerModelPicker } from "./ComposerModelPicker";
import { ModelCatalogCache } from "./modelCatalogCache";
import { useModelCatalog } from "./useModelCatalog";
import { useAgentPickerOptions } from "./agentPickerOptions";
import { COMMIT_AGENT_KEY, readSummaryAgent, readSummaryModel, saveSummaryModel, type SummaryExecutor } from "./CommitSummarySettings";
import { translate as t } from "./i18n";
import "./commitSummaryPicker.css";

/** What a commit message is generated with. A null model lets the Agent use its own default. */
export interface SummaryChoice { executor: SummaryExecutor; model: string | null }

const usableModels = (catalog: ModelCatalog | null | undefined): ModelOption[] =>
  Array.isArray(catalog?.models) ? catalog.models.filter(option => !option.unavailableReason) : [];
// A saved model still offered wins; otherwise the first listed model.
function modelFor(executor: SummaryExecutor, catalog: ModelCatalog | null | undefined): string | null {
  const models = usableModels(catalog), stored = readSummaryModel(executor);
  if (stored && (!catalog || models.some(option => option.id === stored))) return stored;
  return models[0]?.id ?? null;
}
function agentFor(agents: SummaryExecutor[] | null, saved: SummaryExecutor | null, preferences: AgentPreferences, fallbackProviderId?: string) {
  const visible = agents ? enabledAgents(agents, item => item.providerId, preferences) : [];
  if (saved && !preferences.disabled.includes(saved.providerId) && (!agents || visible.some(item => agentChoiceKey(item) === agentChoiceKey(saved))))
    return agents ? visible.find(item => agentChoiceKey(item) === agentChoiceKey(saved))! : saved;
  if (fallbackProviderId === undefined || !agents) return null;
  return visible.find(item => item.providerId === fallbackProviderId) ?? visible[0] ?? null;
}

/** Agent and model selection for commit messages, shared by every place that writes one.
 * Without `fallbackProviderId` nothing is picked until the user chooses an Agent. */
export function useCommitSummaryChoice(taskId: string, options: { fallbackProviderId?: string; enabled?: boolean; onError?: (cause: unknown) => void } = {}) {
  const { fallbackProviderId, enabled = true } = options;
  const preferences = useAgentPreferences();
  const [agents, setAgents] = useState<SummaryExecutor[] | null>(null);
  const [loadingAgents, setLoadingAgents] = useState(false);
  const [saved, setSaved] = useState(readSummaryAgent);
  const [agentMenu, setAgentMenuState] = useState(false);
  // Summaries only accept an Agent and model. Both search and generation use this task's catalog.
  const cache = useMemo(() => new ModelCatalogCache(async (executor, _, __, refresh) => {
    const catalog = await invoke<ModelCatalog>("core_available_models", { executor, selectedModel: null, taskId, refresh: !!refresh });
    return { defaultModel: catalog?.defaultModel ?? null, models: usableModels(catalog) };
  }, []), [taskId]);
  const [, setRevision] = useState(0);
  const agentsRequest = useRef<Promise<SummaryExecutor[]> | null>(null);
  const generateOnPick = useRef(false);
  const onError = useRef(options.onError); onError.current = options.onError;
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  const loadAgents = (fresh = false) => {
    if (agentsRequest.current && !fresh) return agentsRequest.current;
    setLoadingAgents(true);
    const request = availableAgentExecutors(taskId).then(items => { if (mounted.current && agentsRequest.current === request) setAgents(items); return items; })
      .finally(() => { if (mounted.current && agentsRequest.current === request) setLoadingAgents(false); });
    request.catch(() => { if (agentsRequest.current === request) agentsRequest.current = null; });
    agentsRequest.current = request;
    return request;
  };
  const selected = agentFor(agents, saved, preferences, fallbackProviderId);
  useEffect(() => {
    agentsRequest.current = null;
    setAgents(null);
    setAgentMenuState(false);
  }, [taskId]);

  useEffect(() => { if (enabled && fallbackProviderId !== undefined) void loadAgents().catch(cause => onError.current?.(cause)); }, [taskId, enabled]);
  useEffect(() => {
    if (!agentMenu) { generateOnPick.current = false; return; }
    void loadAgents(true).catch(cause => onError.current?.(cause));
  }, [agentMenu]);

  /** The Agent and model to use now, or null when the user must pick an Agent first. */
  const resolve = async (): Promise<SummaryChoice | null> => {
    const items = agents ?? await loadAgents();
    const executor = agentFor(items, readSummaryAgent(), readAgentPreferences(), fallbackProviderId);
    if (!executor) return null;
    return { executor, model: modelFor(executor, await cache.get(executor, null).catch(() => null)) };
  };
  const chooseAgent = (executor: SummaryExecutor) => {
    setSaved(executor); setAgentMenuState(false);
    try { localStorage.setItem(COMMIT_AGENT_KEY, JSON.stringify(executor)); } catch { /* Selection still works for this view. */ }
    const generate = generateOnPick.current; generateOnPick.current = false;
    return generate;
  };
  const chooseModel = (executor: SummaryExecutor, id: string | null) => {
    chooseAgent(executor);
    saveSummaryModel(executor, id);
    setRevision(n => n + 1);
  };
  const setAgentMenu = (open: boolean, generate = false) => {
    generateOnPick.current = open && generate;
    setAgentMenuState(open);
  };
  const refreshAgents = () => { void loadAgents(true).catch(cause => onError.current?.(cause)); };
  return { agents: agents ?? [], loadingAgents, selected, cache, refreshAgents,
    agentMenu, resolve, chooseAgent, chooseModel, setAgentMenu, close: () => setAgentMenu(false) };
}
export type CommitSummaryChoiceState = ReturnType<typeof useCommitSummaryChoice>;

/** First-time Generate only needs an Agent. Subsequent changes use the conversation picker. */
export function CommitSummaryPicker({ choice, disabled, reason, onGenerate }: {
  choice: CommitSummaryChoiceState; disabled: boolean; reason?: string;
  onGenerate?: (choice: SummaryChoice) => void;
}) {
  const root = useRef<HTMLDivElement>(null), agentTrigger = useRef<HTMLButtonElement>(null);
  const { selected, agentMenu, cache } = choice;
  const [browse, setBrowse] = useState<SummaryExecutor | null>(null);
  const options = useAgentPickerOptions(enabledAgents(choice.agents, e => e.providerId, useAgentPreferences()));
  const current = options.find(o => o.key === agentChoiceKey(browse))?.executor ?? selected;
  const catalog = useModelCatalog(cache, current ?? undefined, null, undefined, null, !!current, disabled);
  const model = current ? modelFor(current, catalog.hasCatalog ? catalog.catalog : null) : null;
  useEffect(() => {
    if (!agentMenu) return;
    const outside = (event: PointerEvent) => { if (!root.current?.contains(event.target as Node)) choice.close(); };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); choice.close(); agentTrigger.current?.focus(); } };
    document.addEventListener("pointerdown", outside); document.addEventListener("keydown", escape, true);
    return () => { document.removeEventListener("pointerdown", outside); document.removeEventListener("keydown", escape, true); };
  }, [agentMenu]);
  useEffect(() => { if (disabled) { choice.close(); setBrowse(null); } }, [disabled]);
  const agentName = selected ? providerLabel(selected.providerId) : t("gitCommit.selectAgent");
  const chevron = <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true"><path d="m4.5 6.5 3.5 3.5 3.5-3.5" /></svg>;
  return <div className="commit-summary-picker" ref={root}>
    {current && selected && !agentMenu ? <ComposerModelPicker
      options={options} current={current} model={model} thinking={null} allowEffort={false}
      currentDetail={options.find(o => o.key === agentChoiceKey(current))?.detail}
      catalog={catalog.catalog} loading={catalog.loading} refreshing={catalog.refreshing}
      modelCache={cache} versionOf={() => null} error={catalog.error} disabled={disabled}
      onRetry={catalog.refresh} onOpen={() => { choice.refreshAgents(); catalog.check(); }}
      onDismiss={() => setBrowse(null)} onSelectAgent={setBrowse} onChoose={choice.chooseModel}
      onChooseDefault={!catalog.loading && !catalog.catalog.models.length ? executor => choice.chooseModel(executor, null) : undefined}
    /> : <button ref={agentTrigger} type="button" className="commit-summary-choice commit-summary-agent" aria-label={t("review.selectCommitAgent")} data-tooltip={reason || t("gitCommit.agentTooltip", { agent: agentName })}
      aria-expanded={agentMenu} aria-haspopup="dialog" disabled={disabled} onClick={() => choice.setAgentMenu(!agentMenu)}>
      {selected && <AgentIcon providerId={selected.providerId} size="small"/>}
      <span>{agentName}</span>{chevron}
    </button>}
    {agentMenu && <AgentPickerMenu options={options}
      selectedKey={agentChoiceKey(selected)} title={t("gitCommit.chooseAgent")} label={t("gitCommit.agentListLabel")} role="dialog" placement="bottom" loading={choice.loadingAgents}
      onSelect={option => {
        if (choice.chooseAgent(option.executor) && onGenerate) void choice.resolve().then(resolved => { if (resolved) onGenerate(resolved); });
        else agentTrigger.current?.focus();
      }}/>}
  </div>;
}
