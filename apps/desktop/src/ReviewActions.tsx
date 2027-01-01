import { useState } from "react";
import type { CoreClient, ExecutorRef, ReviewKind, TaskId } from "@dogcodes/protocol";
import { AuxiliaryModelPicker, type AgentModelChoice } from "./AuxiliaryModelPicker";
import { auxiliaryModelCache } from "./modelCatalogCache";
import { executorKey } from "./agentOptions";
import "./reviewActions.css";
import { translate as t } from "./i18n";

// Getters so every read follows the current UI language.
export const reviewLabels = {
  get code() { return t("turnActions.review.code"); },
  get security() { return t("turnActions.review.security"); },
  get performance() { return t("turnActions.review.performance"); },
};
export const reviewKinds = ["code", "security", "performance"] as const;

export function ActionIcon({ name }: { name: string }) {
  const paths: Record<string, string> = {
    fork: "M3 10h6l7-7 M11 3h5v5 M9 10l7 7 M11 17h5v-5",
    copy: "M7 6h9v12H7z M4 14V3h9",
    diff: "M4 3h12v15H4z M7 8h6 M7 13h6 M10 10v6", code: "m6 5-4 5 4 5 M14 5l4 5-4 5 M12 3 8 17",
    security: "M10 2 3 5v5c0 4 7 8 7 8s7-4 7-8V5z M7 10l2 2 4-4",
    performance: "M3 16a8 8 0 1 1 14 0 M10 12l4-5 M5 13h1 M14 13h1 M10 5v1",
    more: "M3 10h1 M9 10h1 M15 10h1",
  };
  return <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={paths[name] ?? paths.more}/></svg>;
}

export function ReviewActionButton({ kind, disabled, tooltip, onClick }: {
  kind: ReviewKind; disabled: boolean; tooltip: string; onClick: () => void;
}) {
  return <button type="button" className="turn-action" aria-label={reviewLabels[kind]} data-tooltip={tooltip} disabled={disabled} onClick={onClick}><ActionIcon name={kind}/></button>;
}

const reviewerKey = "dogcodes.review.executor";
const reviewModelKey = "dogcodes.review.model";

export function useReviewChoice(executors: ExecutorRef[]) {
  const [saved, setSaved] = useState(() => {
    try {
      const key = localStorage.getItem(reviewerKey) ?? "";
      const model = JSON.parse(localStorage.getItem(reviewModelKey) ?? "null");
      return { key, model: model?.key === key && typeof model.model === "string" ? model.model as string : undefined,
        thinking: model?.key === key && typeof model.thinking === "string" ? model.thinking as string : undefined };
    } catch { return { key: "", model: undefined, thinking: undefined }; }
  });
  const exact = executors.find(executor => executorKey(executor) === saved.key);
  const executor = exact ?? executors.find(executor => executor.providerId === saved.key.split(":")[0]) ?? executors[0];
  const choice = !executor ? undefined : exact ? { executor, model: saved.model, thinking: saved.thinking } : { executor };
  const choose = ({ executor, model, thinking }: AgentModelChoice) => {
    const key = executorKey(executor);
    setSaved({ key, model: model ?? undefined, thinking: thinking ?? undefined });
    try {
      localStorage.setItem(reviewerKey, key);
      localStorage.setItem(reviewModelKey, JSON.stringify({ key, model, thinking }));
    } catch { /* Optional preference. */ }
  };
  return { choice, executor, choose };
}

export function ReviewAgentPicker({ client, taskId, executors, choice, open, onOpenChange, onSelect, showSelection = false, label = t("reviewActions.selectAgent") }: {
  client: CoreClient; taskId: TaskId; executors: ExecutorRef[]; choice?: AgentModelChoice;
  showSelection?: boolean;
  open: boolean; onOpenChange: (open: boolean) => void; onSelect: (choice: AgentModelChoice) => void; label?: string;
}) {
  return <div className="turn-review-agent" data-selection={showSelection || undefined}>
    <AuxiliaryModelPicker allowDefault={showSelection} taskId={taskId} cache={auxiliaryModelCache(client)} executors={executors} choice={choice}
      label={label} open={open} onOpenChange={onOpenChange} onChoose={onSelect} />
  </div>;
}
