import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ModelCatalog, ModelOption } from "@dogcodes/protocol";
import { availableAgentExecutors } from "./availableAgentExecutors";
import { enabledAgents, readAgentPreferences, useAgentPreferences, type AgentPreferences } from "./agentPreferences";
import { executorKey } from "./agentOptions";
import { ComposerModelPicker } from "./ComposerModelPicker";
import { ModelCatalogCache } from "./modelCatalogCache";
import { useModelCatalog } from "./useModelCatalog";
import { useAgentPickerOptions } from "./agentPickerOptions";
import { COMMIT_AGENT_KEY, readSummaryAgent, readSummaryModel, readSummaryThinking, saveSummaryModel, type SummaryExecutor } from "./CommitSummarySettings";
import { translate as t } from "./i18n";
import "./commitSummaryPicker.css";

/** What a commit message is generated with. A null model lets the Agent use its own default. */
export interface SummaryChoice { executor: SummaryExecutor; model: string | null; thinking?: string | null }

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
  if (saved && !preferences.disabled.includes(saved.providerId) && (!agents || visible.some(item => executorKey(item) === executorKey(saved))))
    return agents ? visible.find(item => executorKey(item) === executorKey(saved))! : saved;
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
  // Search and generation use this task's model catalog.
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
    const model = modelFor(executor, await cache.get(executor, null).catch(() => null));
    return { executor, model, thinking: readSummaryThinking(executor, model) };
  };
  const chooseAgent = (executor: SummaryExecutor) => {
    setSaved(executor); setAgentMenuState(false);
    try { localStorage.setItem(COMMIT_AGENT_KEY, JSON.stringify(executor)); } catch { /* Selection still works for this view. */ }
    const generate = generateOnPick.current; generateOnPick.current = false;
    return generate;
  };
  const chooseModel = (executor: SummaryExecutor, model: string, thinking: string | null) => {
    const generate = chooseAgent(executor);
    saveSummaryModel(executor, model, thinking);
    setRevision(n => n + 1);
    return generate;
  };
  const setAgentMenu = (open: boolean, generate = false) => {
    generateOnPick.current = open && generate;
    setAgentMenuState(open);
  };
  return { agents: agents ?? [], loadingAgents, selected, cache,
    agentMenu, resolve, chooseModel, setAgentMenu, close: () => setAgentMenu(false) };
}
export type CommitSummaryChoiceState = ReturnType<typeof useCommitSummaryChoice>;

/** The same Agent, model and effort control as the conversation composer. */
export function CommitSummaryPicker({ choice, disabled, reason, onGenerate }: {
  choice: CommitSummaryChoiceState; disabled: boolean; reason?: string;
  onGenerate?: (choice: SummaryChoice) => void;
}) {
  const { selected, agentMenu, cache } = choice;
  const [browse, setBrowse] = useState<SummaryExecutor>();
  const options = useAgentPickerOptions(enabledAgents(choice.agents, executor => executor.providerId, useAgentPreferences()));
  const current = options.find(option => option.key === executorKey(browse))?.executor ?? selected ?? options[0]?.executor;
  const catalog = useModelCatalog(cache, current, null, undefined, null, !!current, disabled);
  const model = current ? modelFor(current, catalog.hasCatalog ? catalog.catalog : null) : null;
  const choose = (executor: SummaryExecutor, model: string, thinking: string | null) => {
    if (choice.chooseModel(executor, model, thinking)) onGenerate?.({ executor, model, thinking });
  };
  return <div className="commit-summary-picker">
    <ComposerModelPicker options={options} current={current} model={model}
      thinking={current ? readSummaryThinking(current, model) : null}
      currentDetail={options.find(option => option.key === executorKey(current))?.detail}
      label={t("review.selectCommitAgent")} triggerLabel={!selected ? t("gitCommit.selectAgent") : undefined}
      triggerTooltip={reason || undefined} placement="bottom" returnToComposer={false}
      open={agentMenu} onOpenChange={choice.setAgentMenu} loadingOptions={choice.loadingAgents}
      catalog={catalog.catalog} loading={catalog.loading} refreshing={catalog.refreshing}
      modelCache={cache} versionOf={() => null} error={catalog.error} disabled={disabled}
      onRetry={catalog.refresh} onOpen={catalog.check}
      onDismiss={() => setBrowse(undefined)} onSelectAgent={setBrowse} onChoose={choose}
    />
  </div>;
}
