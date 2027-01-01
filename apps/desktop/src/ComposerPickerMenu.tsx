import type { ComponentProps, KeyboardEvent, ReactNode } from "react";
import type { ComposerModelOption } from "./ComposerModelPicker";
import { AgentMark } from "./AgentMark";
import { providerLabel } from "./agentPresentation";
import { FloatingPopover } from "./FloatingPopover";
import { PickerQuotaArc, PickerQuotaHeader, type PickerReading } from "./ModelPickerQuota";
import { useI18n } from "./i18n";
import "./composerModelPicker.css";

export function agentLabel(option: ComposerModelOption) {
  return [providerLabel(option.executor.providerId), option.detail].filter(Boolean).join(" · ");
}

export function PickerCheck() {
  return <svg className="composer-model-check" viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 8.5 3 3 6-7" /></svg>;
}

function preferredButton(options: HTMLButtonElement[]) {
  return options.find(button => button.classList.contains("focused"))
    ?? options.find(button => button.getAttribute("aria-pressed") === "true")
    ?? options.find(button => button.hasAttribute("data-default"))
    ?? options[0];
}

// Arrow keys only move focus. The picker owns the selection until confirmation.
function navigatePicker(event: KeyboardEvent<HTMLDivElement>) {
  const { key, target, currentTarget: menu } = event;
  if (event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey ||
      !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(key)) return;
  const search = target instanceof HTMLInputElement;
  if (search && (key === "ArrowUp" || (key !== "ArrowDown" && target.value))) return;
  const columns = [".composer-model-rail > button", ".composer-model-list > button.composer-model-option", ".composer-model-efforts > button"];
  const column = search ? 1 : columns.findIndex(selector => target instanceof HTMLButtonElement && target.matches(selector));
  if (column < 0) return;
  const buttons = (index: number) => Array.from(menu.querySelectorAll<HTMLButtonElement>(columns[index] + ":enabled"));
  let next: HTMLButtonElement | undefined;
  if (key === "ArrowLeft" || key === "ArrowRight") {
    const destination = column + (key === "ArrowRight" ? 1 : -1);
    if (!columns[destination]) return;
    // The native default row doesn't own the efforts displayed for a named model.
    if (destination === 2 && !search && !(target as HTMLElement).matches('[aria-expanded="true"]')) return;
    next = preferredButton(buttons(destination));
  } else if (search) {
    next = buttons(1)[0] ?? buttons(0)[0];
  } else {
    const options = buttons(column);
    const index = options.indexOf(target as HTMLButtonElement);
    if (index < 0) return;
    const offset = key === "ArrowUp" ? -1 : 1;
    next = options[(index + offset + options.length) % options.length];
  }
  if (!next) return;
  event.preventDefault();
  event.stopPropagation();
  next.focus();
}

export function ComposerPickerMenu({ label, placeholder, query, onQuery, onEnter, children, agentOnly, placement, role = "dialog" }: {
  label: string; placeholder: string; query: string; onQuery: (value: string) => void;
  onEnter: () => void; children: ReactNode;
  agentOnly?: boolean; placement?: "bottom"; role?: "group" | "dialog";
}) {
  return <FloatingPopover className="composer-model-menu" data-tooltip-hover-only="" data-agent-only={agentOnly || undefined}
    role={role} aria-label={label} placement={placement} layout="column" onKeyDown={navigatePicker}>
    <label className="composer-model-search">
      <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="8.75" cy="8.75" r="5.5" /><path d="m13 13 4 4" /></svg>
      <input autoFocus type="search" value={query} placeholder={placeholder} aria-label={placeholder}
        onChange={event => onQuery(event.target.value)}
        onKeyDown={event => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") {
            event.preventDefault();
            event.stopPropagation();
            onEnter();
          }
        }} />
    </label>
    {children}
  </FloatingPopover>;
}

export function PickerColumns({ children, allowEffort = false, ...rail }: ComponentProps<typeof PickerAgentRail> & { children: ReactNode; allowEffort?: boolean }) {
  return <div className="composer-model-body" data-effort={allowEffort}>
    <PickerAgentRail {...rail} />
    {children}
  </div>;
}

export function PickerListHeader({ name, reading, actions, quotaFallback }: {
  name: string; reading?: PickerReading; actions?: ReactNode; quotaFallback?: string;
}) {
  return <header>
    <span data-tooltip-overflow="">{name}</span>
    {actions}
    {reading?.rows.length ? <PickerQuotaHeader reading={reading} name={name} />
      : quotaFallback && <span className="model-quota-summary" data-tooltip={name} data-tooltip-rows={reading?.tooltip}>
        {reading?.description || quotaFallback}
      </span>}
  </header>;
}

function PickerAgentRail({ agents, selectedKey, readingFor, onSelect, onPreview, onNavigate }: {
  agents: ComposerModelOption[]; selectedKey: string;
  readingFor: (option: ComposerModelOption) => PickerReading | undefined;
  onSelect: (option: ComposerModelOption) => void;
  onPreview?: (key: string) => void;
  onNavigate?: (key: string) => void;
}) {
  const { t } = useI18n();
  const accountBadge = (option: ComposerModelOption) => {
    const initial = option.detail?.slice(0, 1).toUpperCase();
    if (!initial) return null;
    const siblings = agents.filter(a => a.executor.providerId === option.executor.providerId);
    return siblings.filter(a => a.detail?.slice(0, 1).toUpperCase() === initial).length > 1
      ? siblings.indexOf(option) + 1 : initial;
  };

  return <nav className="composer-model-rail" aria-label={t("composer.selectAgent")} data-popover-scroll=""
    onMouseLeave={() => onPreview?.("")}>
    {agents.map(option => {
      const active = option.key === selectedKey;
      const label = agentLabel(option);
      const reading = readingFor(option);
      return <button type="button" key={option.key} className={active ? "agent-picker-option active" : "agent-picker-option"}
        aria-label={label} aria-pressed={active} aria-description={reading?.description ?? t("quota.noReading")}
        data-tooltip={label} data-tooltip-rows={reading?.tooltip}
        onMouseEnter={() => onPreview?.(option.key)} onFocus={() => { onPreview?.(option.key); onNavigate?.(option.key); }} onClick={() => onSelect(option)}>
        <span className="composer-agent-mark">
          <PickerQuotaArc reading={reading} />
          <AgentMark providerId={option.executor.providerId} />
          {option.detail && <span className="composer-model-account" aria-hidden="true">{accountBadge(option)}</span>}
        </span>
      </button>;
    })}
  </nav>;
}
