import { Children, isValidElement, useEffect, useId, useLayoutEffect, useRef, useState,
  type ComponentPropsWithoutRef, type KeyboardEvent, type ReactNode } from "react";
import { FloatingPopover } from "./FloatingPopover";
import "./choiceControls.css";

type SelectProps = {
  children: ReactNode;
  value: string | number;
  onChange: (value: string) => void;
  className?: string;
  name?: string;
  disabled?: boolean;
  compact?: boolean;
  overlay?: boolean;
  "aria-label"?: string;
  "data-tooltip"?: string;
};

type OptionProps = ComponentPropsWithoutRef<"option"> & { "data-tooltip"?: string };

/** The trigger keeps focus while the listbox previews an uncommitted choice. */
export function SelectField({ children, value, onChange, disabled, compact, overlay, className = "", name,
  "aria-label": label, "data-tooltip": tooltip }: SelectProps) {
  const id = useId();
  const anchor = useRef<HTMLSpanElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const search = useRef({ text: "", time: 0 });
  const options = Children.toArray(children).flatMap(child => {
    if (!isValidElement<OptionProps>(child) || child.type !== "option") return [];
    const { value, children: contents, disabled, "data-tooltip": hint } = child.props;
    const text = Children.toArray(contents).join("");
    return [{ value: String(value ?? text), text, disabled, hint }];
  });
  const enabled = options.filter(option => !option.disabled);
  const selected = options.find(option => option.value === String(value)) ?? options[0];
  const current = enabled.find(option => option.value === cursor) ??
    enabled.find(option => option === selected) ?? enabled[0];
  const open = cursor !== null && !!current && !disabled;
  const activeId = id + "-" + options.indexOf(current);

  useEffect(() => {
    if (!open) { setCursor(null); return; }
    const outside = (event: PointerEvent) => {
      if (!anchor.current?.contains(event.target as Node)) setCursor(null);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, [open]);

  useLayoutEffect(() => {
    if (open) document.getElementById(activeId)?.scrollIntoView?.({ block: "nearest" });
  }, [open, activeId]);

  function commit(next: string) {
    setCursor(null);
    if (next !== String(value)) onChange(next);
  }

  function navigate(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.nativeEvent.isComposing || event.ctrlKey || event.metaKey || !current) return;
    const key = event.key;
    if (key === "Tab") { setCursor(null); return; }
    if (key === "Escape" && !open) return;
    const index = enabled.indexOf(current);
    let next = index;
    switch (key) {
      case "Escape": setCursor(null); break;
      case "Enter": case " ":
        if (!event.repeat) {
          if (open) commit(current.value);
          else setCursor(current.value);
        }
        break;
      case "ArrowDown": case "ArrowUp":
        if (open) next = (index + (key === "ArrowDown" ? 1 : -1) + enabled.length) % enabled.length;
        setCursor(enabled[next].value);
        break;
      case "Home": setCursor(enabled[0].value); break;
      case "End": setCursor(enabled[enabled.length - 1].value); break;
      default: {
        if (key.length !== 1 || event.altKey) return;
        const time = Date.now();
        const text = (open && time - search.current.time < 650 ? search.current.text : "") + key.toLocaleLowerCase();
        search.current = { time, text };
        const match = enabled.find(option => option.text.toLocaleLowerCase().startsWith(text));
        if (match) setCursor(match.value);
      }
    }
    event.preventDefault();
    event.stopPropagation();
  }

  return <span className="choice-anchor" ref={anchor}>
    <button type="button" role="combobox" ref={trigger} name={name} value={value}
      className={overlay ? "choice-overlay" : `choice-select ${className}`.trim()} data-compact={compact || undefined}
      aria-label={label} aria-expanded={open} aria-controls={open ? id : undefined}
      aria-activedescendant={open ? activeId : undefined} aria-haspopup="listbox"
      disabled={disabled || !enabled.length} data-tooltip={open ? undefined : tooltip}
      onKeyDown={navigate} onBlur={() => setCursor(null)}
      onMouseDown={event => {
        // WebKit otherwise blurs the open trigger before click and reopens the list.
        if (open && event.button === 0) event.preventDefault();
      }}
      onClick={event => {
        event.currentTarget.focus({ preventScroll: true });
        setCursor(open ? null : current?.value ?? null);
      }}>{selected?.text}</button>
    {open && <FloatingPopover id={id} role="listbox" aria-label={label} placement="bottom" align="start"
      className="project-picker-menu choice-menu" layout="column"
      style={{ width: `max(${trigger.current?.offsetWidth ?? 0}px, min(18rem, 80vw))` }}
      onMouseDown={event => event.preventDefault()} onClick={event => event.preventDefault()}>
      <div className="project-picker-list" data-popover-scroll="">
        {options.map((option, index) => <div key={option.value} id={id + "-" + index} role="option"
          aria-selected={option === selected} aria-disabled={option.disabled} data-value={option.value}
          data-active={option === current || undefined} data-tooltip={option.hint}
          onPointerMove={event => { if (!option.disabled && event.pointerType !== "touch") setCursor(option.value); }}
          onClick={() => { if (!option.disabled) commit(option.value); }}>
          <span>{option.text}</span>
          {option === selected && <span className="project-picker-check" aria-hidden="true">✓</span>}
        </div>)}
      </div>
    </FloatingPopover>}
  </span>;
}

export function SegmentedControl<T extends string>({ label, options, value, onChange, disabled, clearable }: {
  label: string;
  options: readonly { value: T; label: string }[];
  value?: T;
  onChange: (value: T) => void;
  disabled?: boolean;
  clearable?: () => void;
}) {
  const selected = options.findIndex(option => option.value === value);
  return <div className="choice-segments" role="radiogroup" aria-label={label}>
    {options.map((option, index) => <button type="button" key={option.value} role="radio"
      aria-checked={index === selected} disabled={disabled} tabIndex={index === Math.max(0, selected) ? 0 : -1}
      onClick={() => index === selected && clearable ? clearable() : onChange(option.value)}
      onKeyDown={event => {
        const last = options.length - 1;
        let next: number;
        switch (event.key) {
          case "ArrowLeft": case "ArrowUp": next = index === 0 ? last : index - 1; break;
          case "ArrowRight": case "ArrowDown": next = index === last ? 0 : index + 1; break;
          case "Home": next = 0; break;
          case "End": next = last; break;
          default: return;
        }
        event.preventDefault();
        event.stopPropagation();
        event.currentTarget.parentElement?.querySelectorAll("button")[next]?.focus();
        onChange(options[next].value);
      }}>{option.label}</button>)}
  </div>;
}

export function RadioOption({ children, description, ...input }: Omit<ComponentPropsWithoutRef<"input">, "type"> & { description?: ReactNode }) {
  return <label className="choice-radio">
    <input {...input} type="radio" />
    <span>{children}{description && <small>{description}</small>}</span>
  </label>;
}
