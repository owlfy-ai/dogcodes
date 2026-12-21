import type { ReactNode } from "react";
import { translate as t, type ResolvedLanguage } from "../i18n";
import { useComposerLabels } from "../useComposerLabels";

/**
 * The bottom row of every chat box: attachments on the left, then an optional
 * permission control; who answers, voice and send on the right.
 */
export function ComposerControls({ lang, onAddAttachment, attachDisabled = false, permission, children, voiceInput, stop, send }: {
  lang?: ResolvedLanguage;
  onAddAttachment?: () => void;
  attachDisabled?: boolean;
  permission?: ReactNode;
  /** Usage and model controls. */
  children: ReactNode;
  voiceInput?: ReactNode;
  /** Replaces the send button while a run can be stopped. */
  stop?: { disabled: boolean; waiting: boolean; onStop: () => void } | null;
  send: { disabled: boolean; waiting: boolean; label?: string; tooltip?: string };
}) {
  const footerRef = useComposerLabels();
  return (
    <footer ref={footerRef} className="composer-controls">
      <button className="composer-icon" type="button" aria-label={t("composer.addAttachment", undefined, lang)} data-tooltip={t("composer.addAttachment", undefined, lang)} disabled={attachDisabled || !onAddAttachment} onClick={onAddAttachment}><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 4v12M4 10h12" /></svg></button>
      {permission}
      <div className="spacer" />
      {children}
      {voiceInput}
      {stop ? (
        <button className="stop composer-submit" type="button" disabled={stop.disabled} onClick={stop.onStop} aria-label={t("composer.stop", undefined, lang)}>
          {stop.waiting ? "…" : <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="5" y="5" width="10" height="10" rx="1" fill="currentColor" stroke="none" /></svg>}
        </button>
      ) : (
        <button className="send composer-submit" type="submit" disabled={send.disabled}
          aria-label={send.label ?? t("composer.send", undefined, lang)}
          data-tooltip={send.tooltip ?? t("composer.tooltipShortcuts", undefined, lang)}>
          {send.waiting ? "…" : <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 16V4m-5 5 5-5 5 5" /></svg>}
        </button>
      )}
    </footer>
  );
}
