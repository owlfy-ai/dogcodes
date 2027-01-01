import { useState } from "react";
import type { ExecutorRef, TaskId } from "@dogcodes/protocol";
import { useAgentPickerOptions } from "./agentPickerOptions";
import { executorKey, sameExecutor } from "./agentOptions";
import { ComposerModelPicker } from "./ComposerModelPicker";
import { ModelCatalogCache } from "./modelCatalogCache";
import { useModelCatalog } from "./useModelCatalog";

export interface AgentModelChoice {
  executor: ExecutorRef;
  model?: string | null;
  thinking?: string | null;
}

const empty = { models: [], defaultModel: null };
const emptyCache = new ModelCatalogCache(async () => empty, []);
export function AuxiliaryModelPicker({ executors, choice, onChoose, taskId, cache, open, onOpenChange, label, disabled, placement, allowDefault = false }: {
  executors: ExecutorRef[];
  choice?: AgentModelChoice;
  onChoose: (choice: AgentModelChoice) => void;
  taskId: TaskId;
  cache?: ModelCatalogCache;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  label: string;
  disabled?: boolean;
  placement?: "bottom";
  allowDefault?: boolean;
}) {
  const options = useAgentPickerOptions(executors);
  const [browse, setBrowse] = useState<ExecutorRef>();
  const current = executors.find(executor => sameExecutor(executor, browse)) ?? choice?.executor ?? executors[0];
  const selection = sameExecutor(current, choice?.executor) ? choice : undefined;
  const model = selection?.model ?? null;
  const catalog = useModelCatalog(cache ?? emptyCache, current, null, taskId, model, !!cache && (open || !!model), !!disabled);
  return <ComposerModelPicker options={options} current={current} currentDetail={options.find(option => option.key === executorKey(current))?.detail}
    label={label} placement={placement} open={open} onOpenChange={onOpenChange} returnToComposer={false} showQuotaFallback
    model={model} thinking={selection?.thinking ?? null} catalog={catalog.catalog}
    loading={!!cache && catalog.loading} refreshing={catalog.refreshing} error={catalog.error} disabled={!!disabled}
    modelCache={cache} versionOf={() => null} onRetry={catalog.refresh} onOpen={catalog.check} refreshDisabled={!cache}
    onChooseDefault={allowDefault ? executor => onChoose({ executor }) : undefined}
    defaultSelected={!!selection && !model}
    onDismiss={() => setBrowse(undefined)} disableUnavailable closeOnAgentSelect={!cache}
    onSelectAgent={executor => { if (cache) setBrowse(executor); else onChoose({ executor }); }}
    onChoose={(executor, model, thinking) => onChoose({ executor, model, thinking })} />;
}
