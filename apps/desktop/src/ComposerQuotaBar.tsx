import type { ExecutorRef, QuotaSnapshotView } from "@dogcodes/protocol";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { t, type ResolvedLanguage } from "./i18n";
import { composerQuotaWindows, pickerWindowLabel, quotaIsLow, quotaWindowHasReset, remainingPercent } from "./quotaPresentation";
import { executorKey } from "./agentOptions";
import "./composerQuotaBar.css";
import { shownFigure, useQuotaDisplay } from "./quotaDisplay";

export type QuotaBarOption = { key: string; executor: ExecutorRef; quota: QuotaSnapshotView["quota"]; detail?: string | null };

/** The tightest remaining window an agent offers, as in its picker row. */
export function quotaBarReading(option: QuotaBarOption, lang: ResolvedLanguage) {
  const windows = composerQuotaWindows(option.quota?.windows ?? [], option.executor.providerId)
    .filter(window => !quotaWindowHasReset(window))
    .map(window => ({ window, remaining: remainingPercent(window.usedPercent) }))
    .filter((reading): reading is { window: typeof reading.window; remaining: number } => reading.remaining !== null);
  if (!windows.length) return null;
  const tightest = windows.reduce((low, next) => next.remaining < low.remaining ? next : low);
  return { remaining: tightest.remaining, label: pickerWindowLabel(tightest.window, option.executor.providerId, lang) };
}

/** One icon and number per agent in the picker, under the message box. */
export function ComposerQuotaBar({ options, current, disabled, refreshing = false, lang, onSelect, onRefresh }: {
  options: QuotaBarOption[];
  current: ExecutorRef;
  disabled: boolean;
  refreshing?: boolean;
  lang: ResolvedLanguage;
  onSelect: (executor: ExecutorRef) => void;
  onRefresh: () => void;
}) {
  const mode = useQuotaDisplay();
  const percent = (remaining: number) => shownFigure(remaining, mode);
  const currentKey = executorKey(current);
  const read = options.map(option => ({ option, reading: quotaBarReading(option, lang) }));
  const shown = read.filter(item => item.reading);
  // Balance-only agents carry no percentage; agents without any reading are named in the warning.
  const missing = read.filter(item => !item.reading && !item.option.quota?.balances?.length)
    .map(item => [providerLabel(item.option.executor.providerId, lang), item.option.detail].filter(Boolean).join(" · "));
  if (!options.length) return null;
  const missingLabel = t("agentUi.quotaBarMissing", { agents: missing.join("、") }, lang);
  return <nav className="composer-quota-bar" aria-label={t("agentUi.quotaBarLabel", undefined, lang)}>
    {shown.length > 0 && <span className="composer-quota-caption">{t(mode === "used" ? "agentUi.used" : "agentUi.remaining", undefined, lang)}</span>}
    {shown.map(({ option, reading }) => {
      const agent = [providerLabel(option.executor.providerId, lang), option.detail].filter(Boolean).join(" · ");
      const label = t(mode === "used" ? "agentUi.quotaBarItemUsed" : "agentUi.quotaBarItem", { agent, window: reading!.label, percent: `${percent(reading!.remaining)}%` }, lang);
      const selected = executorKey(option.executor) === currentKey;
      return <button type="button" key={option.key} className="composer-quota-item" data-selected={selected || undefined}
        data-low={quotaIsLow(reading!.remaining) || undefined} data-tooltip={label} aria-label={label} aria-pressed={selected}
        disabled={disabled && !selected} onClick={() => { if (!selected) onSelect(option.executor); }}>
        <AgentIcon providerId={option.executor.providerId} size="small" />
        <span className="composer-quota-value">{percent(reading!.remaining)}<small>%</small></span>
      </button>;
    })}
    {missing.length > 0 && <span className="composer-quota-missing" role="img" data-tooltip={missingLabel} aria-label={missingLabel}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.2 14.2 13H1.8L8 2.2Z" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" /><path d="M8 6.4v3.2M8 11.3v.1" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" /></svg>
    </span>}
    <button type="button" className="composer-quota-refresh" onClick={onRefresh} disabled={refreshing} data-refreshing={refreshing || undefined}
      data-tooltip={t("agentUi.quotaBarRefresh", undefined, lang)} aria-label={t("agentUi.quotaBarRefresh", undefined, lang)}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13.2 6.4A5.4 5.4 0 0 0 3.3 4.6M2.8 9.6a5.4 5.4 0 0 0 9.9 1.8" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" /><path d="M3.1 2.2v2.6h2.6M12.9 13.8v-2.6h-2.6" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" /></svg>
    </button>
  </nav>;
}
