import { useEffect, useRef, useState } from "react";
import type { ExecutorRef } from "@dogcodes/protocol";
import { AgentPickerMenu, type AgentPickerOption } from "../AgentPickerMenu";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { executorKey } from "../agentOptions";
import { DropdownChevron } from "../DropdownChevron";

export function AgentField({ options, value, onChange, label, fallback }: {
  options: AgentPickerOption[];
  value?: ExecutorRef | null;
  onChange: (value: ExecutorRef | null) => void;
  label: string;
  fallback: string;
}) {
  const [open, setOpen] = useState(false);
  const picker = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const selected = value ? executorKey(value) : "";
  const detail = options.find(o => o.key === selected)?.detail;
  const name = value ? [providerLabel(value.providerId), detail].filter(Boolean).join(" · ") : fallback;
  function choose(next: ExecutorRef | null) {
    setOpen(false);
    if ((next ? executorKey(next) : "") !== selected) onChange(next);
    trigger.current?.focus();
  }
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!picker.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);
  return (
    <div className="be-field" ref={picker}
      onBlur={event => { if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}
      onKeyDown={event => {
        if (!open) return;
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          setOpen(false);
          trigger.current?.focus();
        }
      }}>
      <span>{label}</span>
      <button type="button" className="be-choice composer-model-trigger" aria-haspopup="dialog" ref={trigger} aria-label={label + " · " + name}
        aria-expanded={open} onClick={() => setOpen(!open)}>
        {value && <AgentIcon providerId={value.providerId} size="small" />}
        <span data-tooltip={name} data-tooltip-overflow="">{name}</span>
        <DropdownChevron />
      </button>
      {open && <AgentPickerMenu
        options={options}
        selectedKey={selected} onSelect={o => choose(o.executor)}
        resetOption={{ label: fallback, select: () => choose(null) }}
        title={label} label={label} role="dialog" placement="bottom"
      />}
    </div>
  );
}
