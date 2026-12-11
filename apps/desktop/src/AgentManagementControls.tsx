import { t, useI18n } from "./i18n";
import type { DragEvent, KeyboardEvent, PointerEvent } from "react";
import { providerLabel } from "./agentPresentation";
import { moveAgent, setAgentEnabled, useAgentPreferencesWriteState } from "./agentPreferences";

export const AGENT_DRAG_TYPE = "application/x-dogcodes-agent";
type DragProps = {
  providerId: string; order: string[];
  onDragStart: (event: DragEvent<HTMLElement>) => void; onDragEnd: () => void;
  /** Called after a keyboard move with the agent's new 0-based position, so it can be announced. */
  onMoved?: (providerId: string, position: number) => void;
};

/** The grip that reorders an agent by dragging, or by arrow keys while focused. */
export function AgentDragHandle({ providerId, order, onDragStart, onDragEnd, onMoved }: DragProps) {
  const { resolvedLanguage: lang } = useI18n();
  const settings = useAgentPreferencesWriteState();
  const saving = settings.busy || settings.unconfirmed;
  const move = (event: KeyboardEvent) => {
    const step = event.key === "ArrowUp" || event.key === "ArrowLeft" ? -1 : event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : 0;
    if (!step || saving) return;
    event.preventDefault();
    const position = order.indexOf(providerId) + step;
    const target = order[position];
    if (!target) return;
    moveAgent(providerId, target, order);
    onMoved?.(providerId, position);
  };
  // WebKit (the macOS app's webview) never starts a drag from a <button>. Pressing the grip
  // makes its whole row ([data-drag-root]) draggable instead, until the press or drag ends.
  const arm = (event: PointerEvent<HTMLButtonElement>) => {
    if (saving || event.button !== 0) return;
    const root = event.currentTarget.closest<HTMLElement>("[data-drag-root]");
    if (!root) return;
    root.draggable = true;
    const disarm = () => { root.draggable = false; window.removeEventListener("pointerup", disarm); root.removeEventListener("dragend", disarm); };
    window.addEventListener("pointerup", disarm);
    root.addEventListener("dragend", disarm);
  };
  return <button type="button" className="agent-drag-handle" disabled={saving} onPointerDown={arm}
    draggable={false} onDragStart={onDragStart} onDragEnd={onDragEnd} onKeyDown={move}
    aria-keyshortcuts="ArrowUp ArrowDown ArrowLeft ArrowRight" aria-label={t("agentUi.reorder", { name: providerLabel(providerId, lang) }, lang)} data-tooltip={t("agentUi.dragReorder", undefined, lang)}>
    <svg viewBox="0 0 16 20" width="14" height="18" fill="currentColor" aria-hidden="true"><circle cx="5" cy="4" r="1.3"/><circle cx="11" cy="4" r="1.3"/><circle cx="5" cy="10" r="1.3"/><circle cx="11" cy="10" r="1.3"/><circle cx="5" cy="16" r="1.3"/><circle cx="11" cy="16" r="1.3"/></svg>
  </button>;
}

/** Whether the agent is offered in pickers: its state as text and a switch. */
export function AgentEnabledToggle({ providerId, enabled }: { providerId: string; enabled: boolean }) {
  const { resolvedLanguage: lang } = useI18n();
  return <div className="agent-enabled-toggle">
    <span className="agent-enabled-label">{enabled ? t("agentUi.enabled", undefined, lang) : t("agentUi.disabled", undefined, lang)}</span>
    <button type="button" role="switch" className="agent-enabled-switch" aria-label={t("agentUi.enableAgent", { name: providerLabel(providerId, lang) }, lang)} aria-checked={enabled}
      data-tooltip={enabled ? t("agentUi.disableHint", undefined, lang) : t("agentUi.enableHint", undefined, lang)}
      onClick={() => setAgentEnabled(providerId, !enabled)}><span /></button>
  </div>;
}

export function AgentManagementControls({ enabled, ...drag }: DragProps & { enabled: boolean }) {
  return <div className="agent-management-controls">
    <AgentDragHandle {...drag} />
    <AgentEnabledToggle providerId={drag.providerId} enabled={enabled} />
  </div>;
}
