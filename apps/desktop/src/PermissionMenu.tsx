import { useEffect, useRef, type ReactNode } from "react";
import type { PermissionCatalog } from "@dogcodes/protocol";
import { FloatingPopover } from "./FloatingPopover";
import { DropdownChevron } from "./DropdownChevron";
import { PermissionIcon } from "./PermissionIcon";
import { focusComposerInput } from "./composerFocus";
import "./permissions.css";

type Mode = PermissionCatalog["modes"][number];

/** The permission control of a chat box: a trigger showing the mode in force and a menu to change it. */
export function PermissionMenu({ providerId, title, label, tooltip, summary, mode, modes, selected, open, setOpen, disabled, fixed = false, header, children, hint, onSelect }: {
  providerId: string;
  title: string;
  label: string;
  /** Accessible name of the trigger. */
  summary: string;
  tooltip: string;
  /** The mode in force, which sets the trigger's icon. */
  mode?: Mode;
  modes: Mode[];
  selected: string | null;
  open: boolean;
  setOpen: (open: boolean) => void;
  disabled: boolean;
  /** Nothing to choose: the trigger only reports the policy. */
  fixed?: boolean;
  header?: ReactNode;
  /** Errors and empty states, above the modes. */
  children?: ReactNode;
  hint: ReactNode;
  onSelect: (id: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const close = useRef(setOpen); close.current = setOpen;
  const focusTrigger = () => host.current?.querySelector<HTMLButtonElement>("button")?.focus();
  useEffect(() => {
    if (!open) return;
    host.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
    const click = (event: PointerEvent) => { if (!host.current?.contains(event.target as Node)) close.current(false); };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape") { close.current(false); focusTrigger(); } };
    document.addEventListener("pointerdown", click); document.addEventListener("keydown", escape);
    return () => { document.removeEventListener("pointerdown", click); document.removeEventListener("keydown", escape); };
  }, [open]);
  const select = (id: string) => {
    if (disabled) return;
    onSelect(id); setOpen(false);
    if (!focusComposerInput(host.current)) focusTrigger();
  };
  return <div className="permission-picker" data-provider={providerId} ref={host}>
    <button type="button" className="permission-trigger" disabled={disabled} aria-disabled={fixed || undefined} data-fixed={fixed || undefined}
      data-tooltip={tooltip} aria-label={summary} aria-expanded={fixed ? undefined : open} aria-haspopup={fixed ? undefined : "menu"}
      onClick={() => { if (!fixed) setOpen(!open); }}>
      <PermissionIcon providerId={providerId} mode={mode} /> <span className="composer-control-label">{label}</span> {!fixed && <DropdownChevron />}
    </button>
    {open && <FloatingPopover className="permission-menu" role="menu" aria-label={title} onKeyDown={event => {
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      const items = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]:not(:disabled)'));
      const index = items.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : (index + (event.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
      items[next]?.focus();
    }}>
      <div className="permission-menu-header"><span>{title}</span>{header}</div>
      {children}
      {modes.map(item => <button type="button" role="menuitemradio" disabled={disabled || item.unverified} aria-checked={selected === item.id} key={item.id} onClick={() => select(item.id)}>
        <PermissionIcon providerId={providerId} mode={item} />
        <span><strong>{item.label}</strong>{item.description && <small>{item.description}</small>}</span>
        <span aria-hidden="true">{selected === item.id ? "✓" : ""}</span>
      </button>)}
      <div className="permission-hint">{hint}</div>
    </FloatingPopover>}
  </div>;
}
