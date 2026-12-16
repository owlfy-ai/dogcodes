import { useEffect, useMemo, useState } from "react";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { useAgentPreferences, useEnabledAgents } from "../agentPreferences";
import { useAgentPickerOptions } from "../agentPickerOptions";
import { executorKey } from "../agentOptions";
import { ComposerModelPicker } from "../ComposerModelPicker";
import { ModelCatalogCache } from "../modelCatalogCache";
import { useModelCatalog } from "../useModelCatalog";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { botCopy } from "../i18n/bot";
import type { Settings } from "./BotSettings";
import type { WorkflowRequest } from "./types";

type Runtimes = { choices: ExecutorRef[]; automatic: ExecutorRef | null };
const noVersion = () => null;

export function useBotRuntimes(request: WorkflowRequest, client: CoreClient) {
  const [data, setData] = useState<Runtimes | null>(null);
  const preferences = useAgentPreferences();
  useEffect(() => {
    let revision = 0;
    const refresh = () => {
      const id = ++revision;
      void request<Runtimes>({ type: "bot", request: { action: "runtimes" } })
        .then((result) => {
          if (id === revision) setData(result ?? { choices: [], automatic: null });
        })
        .catch(() => {
          if (id === revision) setData({ choices: [], automatic: null });
        });
    };
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      revision++;
      window.removeEventListener("focus", refresh);
    };
  }, [request, preferences]);
  const enabled = useEnabledAgents(data?.choices ?? []);
  const cache = useMemo(
    () =>
      new ModelCatalogCache(
        (e, id, task, refresh) =>
          client.availableModels?.(e, id, task, refresh) ?? Promise.resolve({ models: [], defaultModel: null })
      ),
    [client]
  );
  const options = useAgentPickerOptions(enabled);
  return { enabled, options, cache, loading: data === null, automatic: enabled.find(e => executorKey(e) === executorKey(data?.automatic)) ?? null };
}

export function BotModelPicker({
  runtimes,
  profile,
  disabled,
  edit,
  choose,
}: {
  runtimes: ReturnType<typeof useBotRuntimes>;
  profile: Settings["profile"];
  disabled: boolean;
  /** Outside settings, a missing selection opens the editor. */
  edit?: () => void;
  choose: (profile: Settings["profile"]) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage);
  const { enabled, options, cache, automatic, loading } = runtimes;
  const [browse, setBrowse] = useState<ExecutorRef | null>(null);
  const selected = profile.executor ?? automatic;
  const target = browse ?? selected;
  const match = options.find(o => o.key === executorKey(target));
  const option = match ?? (!edit ? options[0] : undefined);
  const current = option?.executor;
  useEffect(() => {
    if (disabled || !match) setBrowse(null);
  }, [disabled, match?.key]);
  const same = !!current && !!selected && executorKey(current) === executorKey(selected);
  const model = same ? profile.model : null;
  const catalog = useModelCatalog(cache, current, null, undefined, model, !!current, disabled);
  if (!current)
    return (
      <button
        type="button"
        className="bot-mode bot-model"
        disabled={disabled || loading || !edit}
        onClick={edit}
        data-tooltip={enabled.length ? c.runtimeUnavailable : c.noAgent}
      >
        {loading ? c.settings : enabled.length ? c.chooseAccount : c.noAgentShort}
      </button>
    );
  const placeholder = !match ? c.chooseAccount : !profile.executor ? c.auto : undefined;
  const save = (executor: ExecutorRef | null, model: string | null, thinking: string | null) =>
    choose({
      ...profile, executor, model, thinking,
      ...(profile.backupExecutor && executorKey(profile.backupExecutor) === executorKey(executor ?? automatic)
        ? { backupExecutor: null } : {}),
    });
  return (
    <ComposerModelPicker
      options={options}
      current={current}
      currentDetail={option?.detail}
      triggerLabel={!edit && !browse ? placeholder : undefined}
      defaultLabel={assistantCopy(resolvedLanguage).defaultModel}
      resetOption={!edit && automatic ? { label: c.auto, active: !profile.executor, select: () => save(null, null, null) } : undefined}
      catalog={catalog.catalog}
      model={model}
      thinking={same ? profile.thinking ?? null : null}
      loading={catalog.loading}
      refreshing={catalog.refreshing}
      error={catalog.error}
      disabled={disabled}
      disableUnavailable
      modelCache={cache}
      versionOf={noVersion}
      onRetry={catalog.refresh}
      onOpen={catalog.check}
      onDismiss={() => setBrowse(null)}
      onSelectAgent={setBrowse}
      onChoose={save}
      onChooseDefault={(e) => save(e, null, null)}
    />
  );
}
