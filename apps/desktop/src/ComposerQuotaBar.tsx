import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ExecutorRef, QuotaSnapshotView } from "@dogcodes/protocol";
import { FloatingPopover } from "./FloatingPopover";
import { QuotaSummary } from "./QuotaPanel";
import { quotaPlanLabel } from "./quotaPresentation";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { t, type ResolvedLanguage } from "./i18n";
import { composerQuotaWindows, formatCredits, pickerWindowLabel, quotaIsLow, quotaWindowHasReset, remainingPercent } from "./quotaPresentation";
import { executorKey } from "./agentOptions";
import "./composerQuotaBar.css";
import { shownFigure, useQuotaDisplay } from "./quotaDisplay";

export type QuotaBarOption = {
  key: string; executor: ExecutorRef; quota: QuotaSnapshotView["quota"]; detail?: string | null;
  /** No reading yet, and the first read has not come back: the agent holds its place with a placeholder. */
  pending?: boolean;
};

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

type BarItem = { option: QuotaBarOption; reading: ReturnType<typeof quotaBarReading>; pending?: boolean };

/**
 * The row while a refresh runs: the agents shown when it began, in their order, each with
 * its new reading once one arrives and a placeholder until then; agents that join the
 * row meanwhile come at the end.
 */
function holdInPlace(held: BarItem[], read: BarItem[], live: BarItem[]): BarItem[] {
  const now = new Map(read.map(item => [item.option.key, item]));
  const rows = held.map(item => {
    const current = now.get(item.option.key);
    return current?.reading && current.option.quota !== item.option.quota
      ? { option: current.option, reading: current.reading }
      : { option: current?.option ?? item.option, reading: item.reading, pending: true };
  });
  const keys = new Set(held.map(item => item.option.key));
  return [...rows, ...live.filter(item => !keys.has(item.option.key))];
}

// Agents that report only a balance have no figure in the row. Remembering them keeps a
// placeholder from standing in for them at launch, only to vanish when their reading comes.
const balanceOnlyStorage = "dogcodes.quotaBar.balanceOnly.v1";
function storedBalanceOnly(): Set<string> {
  try { return new Set(JSON.parse(localStorage.getItem(balanceOnlyStorage) ?? "[]")); } catch { return new Set(); }
}
function useBalanceOnly(read: BarItem[]): ReadonlySet<string> {
  const known = useRef<Set<string> | null>(null);
  known.current ??= storedBalanceOnly();
  useEffect(() => {
    const set = known.current!;
    let changed = false;
    for (const { option, reading } of read) {
      if (!option.quota) continue;
      const only = !reading && !!option.quota.balances?.length;
      if (only === set.has(option.key)) continue;
      if (only) set.add(option.key); else set.delete(option.key);
      changed = true;
    }
    if (changed) try { localStorage.setItem(balanceOnlyStorage, JSON.stringify([...set])); } catch { /* Storage can be disabled. */ }
  });
  return known.current;
}

/** Credits and earned resets beside an agent's figure, as Codex reports them. */
function barExtras(quota: QuotaBarOption["quota"], lang: ResolvedLanguage) {
  const credits = quota?.credits;
  const resets = quota?.resetCredits?.available ?? 0;
  return {
    credits: credits?.unlimited ? t("agentUi.creditsUnlimited", undefined, lang)
      : credits?.balance != null ? t("agentUi.quotaBarCredits", { count: formatCredits(credits.balance, lang) }, lang) : null,
    resets: resets > 0 ? t("agentUi.quotaBarResets", { count: resets }, lang) : null,
  };
}

/** One icon and number per agent in the picker, in the window's status bar. */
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
  const read: BarItem[] = options.map(option => ({ option, reading: quotaBarReading(option, lang) }));
  const balanceOnly = useBalanceOnly(read);
  // Every enabled agent holds its place, in the Agent page's order, from launch on:
  // one whose first reading has not come back yet shows a placeholder.
  const live = read.flatMap(item => item.reading ? [item]
    : item.option.pending && !balanceOnly.has(item.option.key) ? [{ ...item, pending: true }] : []);
  // A refresh keeps the row as it was: every agent stays in its place, and one whose
  // new reading has not come in yet holds a placeholder the width of its last figure.
  const lastShown = useRef<BarItem[]>([]);
  const held = useRef<BarItem[] | null>(null);
  if (!refreshing) held.current = null;
  else held.current ??= lastShown.current;
  useLayoutEffect(() => { if (!refreshing) lastShown.current = live; });
  const shown = held.current ? holdInPlace(held.current, read, live) : live;
  const keep = new Set(shown.map(item => item.option.key));
  // Balance-only agents carry no percentage; agents without any reading are named in the warning.
  const missing = read.filter(item => !item.reading && !item.option.pending && !keep.has(item.option.key) && !item.option.quota?.balances?.length)
    .map(item => [providerLabel(item.option.executor.providerId, lang), item.option.detail].filter(Boolean).join(" · "));
  if (!options.length && !shown.length) return null;
  const missingLabel = t("agentUi.quotaBarMissing", { agents: missing.join("、") }, lang);
  return <nav className="composer-quota-bar" aria-label={t("agentUi.quotaBarLabel", undefined, lang)}>
    {shown.length > 0 && <span className="composer-quota-caption">{t(mode === "used" ? "agentUi.used" : "agentUi.remaining", undefined, lang)}</span>}
    {shown.map(({ option, reading, pending }) => {
      const agent = [providerLabel(option.executor.providerId, lang), option.detail].filter(Boolean).join(" · ");
      const extras = pending ? null : barExtras(option.quota, lang);
      const label = pending || !reading ? t("agentUi.quotaBarItemPending", { agent }, lang)
        : [t(mode === "used" ? "agentUi.quotaBarItemUsed" : "agentUi.quotaBarItem", { agent, window: reading.label, percent: `${percent(reading.remaining)}%` }, lang),
          extras?.credits, extras?.resets].filter(Boolean).join(lang.startsWith("zh") || lang === "ja" ? "，" : ", ");
      const selected = executorKey(option.executor) === currentKey;
      return <QuotaHover key={option.key} option={option} lang={lang}>{open =>
        <button type="button" className="composer-quota-item" data-selected={selected || undefined}
          data-low={(!pending && reading && quotaIsLow(reading.remaining)) || undefined} aria-label={label} aria-pressed={selected} aria-expanded={open} aria-busy={pending || undefined}
          disabled={disabled && !selected} onClick={() => { if (!selected) onSelect(option.executor); }}>
          <AgentIcon providerId={option.executor.providerId} size="small" />
          <span className="composer-quota-value" data-pending={pending || undefined} aria-hidden={pending || undefined}>{reading ? percent(reading.remaining) : "00"}<small>%</small></span>
          {extras?.credits && <span className="composer-quota-extra" aria-hidden="true">{extras.credits}</span>}
          {extras?.resets && <span className="composer-quota-extra" data-resets="" aria-hidden="true" data-tooltip={extras.resets}>
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13.2 6.4A5.4 5.4 0 0 0 3.3 4.6M2.8 9.6a5.4 5.4 0 0 0 9.9 1.8" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" /><path d="M3.1 2.2v2.6h2.6M12.9 13.8v-2.6h-2.6" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" /></svg>
            {option.quota!.resetCredits!.available}
          </span>}
        </button>}
      </QuotaHover>;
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

/**
 * Hovering or focusing an agent's figure shows its whole reading, laid out as on the
 * Agent page: every window with its meter, share and time to reset, and any balances.
 */
function QuotaHover({ option, lang, children }: { option: QuotaBarOption; lang: ResolvedLanguage; children: (open: boolean) => React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const later = (next: boolean, delay: number) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setOpen(next), delay);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const quota = option.quota ?? null;
  const plan = quota ? quotaPlanLabel(quota, lang) : null;
  return <span className="composer-quota-entry"
    onPointerEnter={() => later(true, 180)} onPointerLeave={() => later(false, 140)}
    onFocus={() => later(true, 0)} onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) later(false, 0); }}
    onKeyDown={event => { if (event.key === "Escape" && open) { event.stopPropagation(); setOpen(false); } }}>
    {children(open)}
    {open && <FloatingPopover className="composer-quota-card" role="tooltip" align="start">
      <header>
        <AgentIcon providerId={option.executor.providerId} size="small" />
        <b>{providerLabel(option.executor.providerId, lang)}</b>
        {option.detail && <span className="composer-quota-card-account">{option.detail}</span>}
        {plan && <small>{plan}</small>}
      </header>
      <QuotaSummary quota={quota} lang={lang} all />
    </FloatingPopover>}
  </span>;
}
