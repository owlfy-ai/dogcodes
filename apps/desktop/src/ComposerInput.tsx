import type { Ref, TextareaHTMLAttributes } from "react";
import { translate as t } from "./i18n";

export function ComposerInput({
  draft,
  setDraft,
  placeholder,
  label,
  disabled,
  inputRef,
  events,
}: {
  events?: TextareaHTMLAttributes<HTMLTextAreaElement>;
  placeholder?: string;
  label?: string;
  disabled?: boolean;
  inputRef?: Ref<HTMLTextAreaElement>;
  draft: string;
  setDraft: (value: string) => void;
}) {
  return (
    <textarea
      {...events}
      ref={inputRef}
      aria-label={label}
      disabled={disabled}
      value={draft}
      onChange={(event) => {
        setDraft(event.target.value);
        events?.onChange?.(event);
      }}
      onKeyDown={(event) => {
        events?.onKeyDown?.(event);
        if (
          event.defaultPrevented ||
          event.key !== "Enter" ||
          event.nativeEvent.isComposing ||
          event.nativeEvent.keyCode === 229
        )
          return;
        if (event.ctrlKey) {
          event.preventDefault();
          const input = event.currentTarget;
          const start = input.selectionStart;
          const end = input.selectionEnd;
          setDraft(input.value.slice(0, start) + "\n" + input.value.slice(end));
          requestAnimationFrame(() => input.setSelectionRange(start + 1, start + 1));
        } else if (!event.shiftKey && !event.altKey && !event.metaKey) {
          event.preventDefault();
          if (!event.repeat) event.currentTarget.form?.requestSubmit();
        }
      }}
      placeholder={placeholder ?? t("composer.placeholder")}
      rows={4}
      autoFocus
    />
  );
}
