import { useEffect, useState } from "react";
import type { QuotaSnapshot } from "@dogcodes/protocol";
import { quotaMeterRows } from "./AgentQuotaRing";
import type { ComposerModelOption } from "./ComposerModelPicker";
import { useI18n, translate as t, type ResolvedLanguage } from "./i18n";
import { shownFigure, shownPercent, useQuotaDisplay, type QuotaDisplay } from "./quotaDisplay";
import {
  antigravityGroupWindows, antigravityModelGroup, formatProviderBalance, pickerQuotaWindows,
  providerBalanceLabel, quotaColor, quotaExtras, quotaIsLow, quotaIsStale, quotaIsWarning, quotaScopeLabel, quotaWindowHasReset, remainingPercent,
} from "./quotaPresentation";

function readQuota(quota: QuotaSnapshot, providerId: string, group: string | null, mode: QuotaDisplay, lang: ResolvedLanguage) {
  const label = t(mode === "used" ? "quota.columnUsed" : "quota.columnRemaining", undefined, lang);
  const windows = group ? antigravityGroupWindows(quota.windows, group) : pickerQuotaWindows(quota.windows, providerId);
  const rows = quotaMeterRows(windows, quota, providerId, mode, lang);
  const readings = rows.flatMap(row => row.remaining === null ? [] : [row.remaining]);
  const remaining = readings.length ? Math.min(...readings) : null;
  const stale = quotaIsStale(quota.staleAfterUnixMs);
  const details = rows.map(row => [
    [quotaScopeLabel(group), row.label, label].filter(Boolean).join(" "),
    row.pendingReset ? t("quota.resetWaiting") : [row.text, row.resetAt].filter(Boolean).join(" · "),
  ]);
  for (const balance of quota.balances ?? []) {
    details.push([providerBalanceLabel(balance, lang), formatProviderBalance(balance.amount, balance.currency, lang)]);
  }
  for (const extra of quotaExtras(quota, lang)) details.push([extra.label, extra.value]);
  if (stale && details.length) details.push([t("quota.status"), t("agentUi.stale")]);
  return {
    rows, label, mode, stale, group: quotaScopeLabel(group), remaining,
    warning: remaining !== null && quotaIsLow(remaining) && !stale,
    tooltip: details.length ? JSON.stringify(details) : undefined,
    description: details.map(pair => pair.join(" ")).join(" · ") || undefined,
  };
}

export type PickerReading = ReturnType<typeof readQuota>;

/** One countdown clock per open menu. Read live sign-in snapshots, even for cached search results. */
export function useModelPickerQuota(agents: ComposerModelOption[], open: boolean) {
  const { resolvedLanguage: lang } = useI18n();
  const mode = useQuotaDisplay();
  const [, tick] = useState(0);
  useEffect(() => {
    if (!open) return;
    const timer = setInterval(() => tick(value => value + 1), 30_000);
    return () => clearInterval(timer);
  }, [open]);

  // Models in the same pool share one calculation. Never transfer a reading between accounts.
  const sources = new Map(agents.map(agent => [agent.key, agent]));
  const pools = new Map<string, PickerReading>();
  return (key: string, model: string | null, modelRow = false) => {
    const source = sources.get(key);
    if (!source?.quota) return;
    const { providerId } = source.executor;
    const scoped = providerId === "antigravity";
    const group = scoped && model ? antigravityModelGroup(model) : null;
    if (modelRow && !group) return;
    // Closed controls only need full labels and reset dates for low-quota warnings.
    if (!open && ((scoped && !group) || !source.quota.windows.some(window =>
      !quotaWindowHasReset(window) && quotaIsLow(remainingPercent(window.usedPercent) ?? 100)))) return;
    // In the rail and before a model is chosen, name the same overview pool as the quota bar.
    const pool = group ?? (scoped ? "Gemini Models" : null);
    const id = key + ":" + (pool ?? "");
    if (!pools.has(id)) pools.set(id, readQuota(source.quota, providerId, pool, mode, lang));
    return pools.get(id);
  };
}

export function PickerQuotaArc({ reading }: { reading?: PickerReading }) {
  if (!reading || reading.remaining === null) return null;
  const { remaining, mode } = reading;
  const exhausted = remaining === 0;
  const percent = shownPercent(remaining, mode);
  return <svg className="model-quota-arc" data-exhausted={exhausted || undefined} viewBox="0 0 36 36" aria-hidden="true">
    <circle cx="18" cy="18" r="16" />
    {(exhausted || percent > 0) && <circle cx="18" cy="18" r="16" pathLength="100" stroke={quotaColor(remaining)}
      strokeDasharray={exhausted ? "6 4" : `${percent} 100`} />}
  </svg>;
}

export function PickerQuotaValue({ reading, remaining = reading.remaining }: { reading: PickerReading; remaining?: number | null }) {
  const level = remaining === null || reading.stale ? undefined : quotaIsLow(remaining) ? "low" : quotaIsWarning(remaining) ? "warning" : "normal";
  return <strong className="model-quota-value" data-level={level}>
    {remaining === null ? "—" : shownFigure(remaining, reading.mode) + "%"}
  </strong>;
}

export function PickerQuotaHeader({ reading, name }: { reading?: PickerReading; name: string }) {
  if (!reading?.rows.length) return null;
  return <div className="model-quota-summary" data-tooltip={name} data-tooltip-rows={reading.tooltip}>
    <span>{[reading.group, reading.label].filter(Boolean).join(" ")}</span>
    {reading.rows.map(row => <span key={row.id}>{row.label} <PickerQuotaValue reading={reading} remaining={row.remaining} /></span>)}
  </div>;
}
