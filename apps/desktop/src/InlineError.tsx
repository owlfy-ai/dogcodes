import type { ReactNode } from "react";
import "./inlineError.css";
import { DropdownRefreshIcon } from "./DropdownRefreshIcon";
import { translate as t } from "./i18n";

/** Shared inline failure row. Pass text already cleaned by `userFacingError`; never raw exceptions. */
export function InlineError({ children, onRetry, retryDisabled, retryLabel = t("common.retry"), onDismiss, role = "alert", className = "" }: {
  children: ReactNode;
  onRetry?: () => void;
  retryLabel?: string;
  retryDisabled?: boolean;
  /** Shows a close button, for a failure that stays until it is read. */
  onDismiss?: () => void;
  role?: "alert" | "status";
  className?: string;
}) {
  return <p className={`inline-error ${className}`.trim()} role={role}>
    {onRetry && <button type="button" className="inline-error-retry" disabled={retryDisabled}
      aria-label={retryLabel} data-tooltip={retryLabel} onClick={onRetry}>
      <DropdownRefreshIcon refreshing={false} />
    </button>}
    <span className="inline-error-text">{children}</span>
    {onDismiss && <button type="button" className="inline-error-dismiss" aria-label={t("common.close")} data-tooltip={t("common.close")} onClick={onDismiss}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" aria-hidden="true"><path d="m7 7 10 10M17 7 7 17" /></svg>
    </button>}
  </p>;
}
