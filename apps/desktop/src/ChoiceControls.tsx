import type { ComponentPropsWithoutRef, ReactNode } from "react";
import "./choiceControls.css";

/** Keep the platform picker, type-ahead, form validation and accessible labels. */
export function SelectField({ compact, className = "", ...props }: ComponentPropsWithoutRef<"select"> & { compact?: boolean }) {
  return <select {...props} className={`choice-select ${className}`.trim()} data-compact={compact || undefined} />;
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
