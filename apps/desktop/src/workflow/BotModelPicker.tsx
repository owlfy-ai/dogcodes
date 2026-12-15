import { useEffect, useMemo, useState } from "react";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { useAgentPreferences, useEnabledAgents } from "../agentPreferences";
import { executorKey } from "../agentOptions";
import { ComposerModelPicker } from "../ComposerModelPicker";
import { ModelCatalogCache } from "../modelCatalogCache";
import { useModelCatalog } from "../useModelCatalog";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import type { Settings } from "./BotSettings";
import type { WorkflowRequest } from "./types";

type Runtimes = { choices: ExecutorRef[]; automatic: ExecutorRef | null };
const noVersion = () => null;

export function useBotRuntimes(request: WorkflowRequest) {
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
  return { enabled, loading: data === null, automatic: data?.automatic ?? null };
}

export function BotModelPicker({
  client,
  request,
  profile,
  disabled,
  edit,
  choose,
}: {
  client: CoreClient;
  request: WorkflowRequest;
  profile: Settings["profile"];
  disabled: boolean;
  edit: () => void;
  choose: (profile: Settings["profile"]) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage);
  const { enabled, automatic, loading } = useBotRuntimes(request);
  const [browse, setBrowse] = useState<ExecutorRef | null>(null);
  const selected = profile.executor ?? automatic;
  const target = browse ?? selected;
  const current = enabled.find((e) => target && executorKey(e) === executorKey(target));
  useEffect(() => {
    if (disabled || !current) setBrowse(null);
  }, [disabled, current]);
  const same = !!current && !!selected && executorKey(current) === executorKey(selected);
  const model = same ? profile.model : null;
  const cache = useMemo(
    () =>
      new ModelCatalogCache(
        (e, id, task, refresh) =>
          client.availableModels?.(e, id, task, refresh) ?? Promise.resolve({ models: [], defaultModel: null })
      ),
    [client]
  );
  const catalog = useModelCatalog(cache, current, null, undefined, model, !!current, disabled);
  if (!current)
    return (
      <button
        type="button"
        className="bot-mode bot-model"
        disabled={disabled || loading}
        onClick={edit}
        data-tooltip={enabled.length ? c.runtimeUnavailable : c.noAgent}
      >
        {loading ? c.settings : enabled.length ? c.runtimeUnavailable : c.noAgent}
      </button>
    );
  const save = (executor: ExecutorRef, model: string | null, thinking: string | null) =>
    choose({
      ...profile, executor, model, thinking,
      ...(profile.backupExecutor && executorKey(profile.backupExecutor) === executorKey(executor)
        ? { backupExecutor: null } : {}),
    });
  return (
    <ComposerModelPicker
      options={enabled.map((executor) => ({ key: executorKey(executor), executor, detail: executor.accountId }))}
      current={current}
      currentDetail={current.accountId}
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
