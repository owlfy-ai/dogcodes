import type { ComponentProps, ReactNode } from "react";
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

export function ComposerPickerMenu({ label, placeholder, query, onQuery, onEnter, children, agentOnly, placement, role = "dialog" }: {
  label: string; placeholder: string; query: string; onQuery: (value: string) => void;
  onEnter: () => void; children: ReactNode;
  agentOnly?: boolean; placement?: "bottom"; role?: "group" | "dialog";
}) {
  return <FloatingPopover className="composer-model-menu" data-agent-only={agentOnly || undefined}
    role={role} aria-label={label} placement={placement} layout="column">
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
          } else if (event.key === "ArrowDown") {
            event.preventDefault();
            event.stopPropagation();
            const menu = event.currentTarget.closest(".composer-model-menu");
            (menu?.querySelector<HTMLButtonElement>(".composer-model-list > button.composer-model-option:not(:disabled)")
              ?? menu?.querySelector<HTMLButtonElement>(".composer-model-rail > button:not(:disabled)"))?.focus();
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

function PickerAgentRail({ agents, selectedKey, readingFor, onSelect, onPreview }: {
  agents: ComposerModelOption[]; selectedKey: string;
  readingFor: (option: ComposerModelOption) => PickerReading | undefined;
  onSelect: (option: ComposerModelOption) => void;
  onPreview?: (key: string) => void;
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
    onMouseLeave={() => onPreview?.("")}
    onKeyDown={event => {
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      const buttons = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)"));
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (index < 0) return;
      event.preventDefault();
      event.stopPropagation();
      buttons[(index + (event.key === "ArrowUp" ? -1 : 1) + buttons.length) % buttons.length]?.focus();
    }}>
    {agents.map(option => {
      const active = option.key === selectedKey;
      const label = agentLabel(option);
      const reading = readingFor(option);
      return <button type="button" key={option.key} className={active ? "agent-picker-option active" : "agent-picker-option"}
        aria-label={label} aria-pressed={active} aria-description={reading?.description ?? t("quota.noReading")}
        data-tooltip={label} data-tooltip-rows={reading?.tooltip}
        onMouseEnter={() => onPreview?.(option.key)} onFocus={() => onPreview?.(option.key)} onClick={() => onSelect(option)}>
        <span className="composer-agent-mark">
          <PickerQuotaArc reading={reading} />
          <AgentMark providerId={option.executor.providerId} />
          {option.detail && <span className="composer-model-account" aria-hidden="true">{accountBadge(option)}</span>}
        </span>
      </button>;
    })}
  </nav>;
}
