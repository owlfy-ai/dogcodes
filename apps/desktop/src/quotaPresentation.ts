import { getGlobalResolvedLanguage, t, type ResolvedLanguage } from "./i18n";
import type { QuotaSnapshot, QuotaWindow } from "@dogcodes/protocol";

/** Only map explicit native model IDs; never infer an agent's default model. */
export function antigravityModelGroup(model: string) {
  return model.startsWith("gemini-") ? "Gemini Models"
    : model.startsWith("claude-") || model.startsWith("gpt-") ? "Claude and GPT models" : null;
}

export function antigravityQuotaForModel(quota: QuotaSnapshot | null, model: string | null): QuotaSnapshot | null {
  if (!quota || !model) return quota;
  const group = antigravityModelGroup(model);
  if (!group || !quota.windows.some(window => window.scope === group)) return quota;
  return { ...quota, planType: model, windows: quota.windows.map(window =>
    window.scope === group ? { ...window, scope: null } : window) };
}

export function quotaWindowLabel(minutes: number, windowId?: string, lang: ResolvedLanguage = "zh-CN"): string {
  if (windowId === "opencode-go-monthly") return t("agentUi.monthly", undefined, lang);
  if (hasNativeBillingDate(windowId)) return t("agentUi.monthly", undefined, lang);
  if (minutes === 43_200) return t("agentUi.monthly", undefined, lang);
  const key = minutes === 300 ? "fiveHours" : minutes === 10_080 ? "weekly" : minutes === 0 ? "billingPeriod" : "minutes";
  return t(`agentUi.${key}`, { count: minutes }, lang);
}

function byWindowLength(windows: QuotaWindow[]): QuotaWindow[] {
  const rank = (minutes: number) => minutes === 0 ? Number.MAX_SAFE_INTEGER : minutes;
  return [...windows].sort((left, right) => rank(left.windowMinutes) - rank(right.windowMinutes));
}

export function antigravityGroupWindows(windows: QuotaWindow[], group: string) {
  return byWindowLength(windows.filter((window) => window.scope === group || window.id.startsWith(`${group}:`)));
}

/** Picker rows list every window the user can act on. Antigravity always shows the Gemini pool. */
export function pickerQuotaWindows(windows: QuotaWindow[], providerId?: string, _model?: string | null): QuotaWindow[] {
  if (providerId === "antigravity") {
    return antigravityGroupWindows(windows, "Gemini Models");
  }
  if (providerId === "opencode") {
    const go = windows.filter((window) => window.id.startsWith("opencode-go-"));
    return byWindowLength(go.length ? go : windows);
  }
  const account = windows.filter((window) => !window.scope);
  const included = windows.every((window) => window.scope === "included") ? windows : [];
  return byWindowLength(account.length ? account : included);
}

/** The shorter set under the message box: OpenCode Go's monthly window stays in the picker only. */
export function composerQuotaWindows(windows: QuotaWindow[], providerId?: string, model?: string | null): QuotaWindow[] {
  const picked = pickerQuotaWindows(windows, providerId, model);
  if (providerId !== "opencode") return picked;
  const short = picked.filter((window) => window.id !== "opencode-go-monthly");
  return short.length ? short : picked;
}

export function pickerWindowLabel(window: QuotaWindow, _providerId?: string, lang: ResolvedLanguage = "zh-CN"): string {
  return quotaWindowLabel(window.windowMinutes, window.id, lang);
}

/** Overview rings use a named pool, never a synthetic total across model groups. */
export function ringQuotaWindow(windows: QuotaWindow[], providerId?: string): QuotaWindow | null {
  if (providerId === "opencode") return windows.find(window => window.id === "opencode-go-rolling") ?? primaryQuotaWindow(windows);
  if (providerId !== "antigravity") return primaryQuotaWindow(windows);
  return windows.find(window => window.windowMinutes === 300
    && (window.scope === "Gemini Models" || window.id.startsWith("Gemini Models:"))) ?? null;
}

/** A balance's name, marking money the provider gave: "DeepSeek API · 赠送". */
export function providerBalanceLabel(balance: { label: string; granted?: boolean }, lang?: ResolvedLanguage): string {
  return balance.granted ? `${balance.label} · ${t("agentUi.balanceGranted", undefined, lang)}` : balance.label;
}

export function balanceKey(balance: { label: string; currency: string; granted?: boolean }): string {
  return `${balance.label}:${balance.currency}:${balance.granted ? "granted" : "paid"}`;
}

export function formatProviderBalance(amount: number, currency: string, lang?: ResolvedLanguage): string {
  if (amount > 0 && amount < 0.000001) return `${currency} <${new Intl.NumberFormat(lang, { maximumFractionDigits: 6 }).format(0.000001)}`;
  return new Intl.NumberFormat(lang, { style: "currency", currency, currencyDisplay: "code", maximumFractionDigits: 6 }).format(amount);
}

/** Credits are unitless: grouped digits, with cents only for a small balance. */
export function formatCredits(balance: number, lang?: ResolvedLanguage): string {
  return new Intl.NumberFormat(lang, { maximumFractionDigits: balance >= 100 ? 0 : 2 }).format(balance);
}

export type QuotaExtra = { key: "credits" | "resets" | "extraUsage" | "extraBalance"; label: string; value: string; note: string | null };

function formatMoney(amount: number, currency: string, lang?: ResolvedLanguage): string {
  try { return new Intl.NumberFormat(lang, { style: "currency", currency, minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount); }
  catch { return `${currency} ${amount.toFixed(2)}`; }
}

/** What a plan has besides its windows, as rows: its credit balance and earned resets still usable. */
export function quotaExtras(quota: QuotaSnapshot | null | undefined, lang: ResolvedLanguage, nowUnixMs = Date.now()): QuotaExtra[] {
  const rows: QuotaExtra[] = [];
  const credits = quota?.credits;
  if (credits && (credits.unlimited || credits.balance != null)) rows.push({ key: "credits", label: t("agentUi.credits", undefined, lang),
    value: credits.unlimited ? t("agentUi.creditsUnlimited", undefined, lang) : formatCredits(credits.balance!, lang), note: null });
  const extra = quota?.extraUsage;
  if (extra && (extra.used != null || extra.limit != null)) {
    const used = extra.used != null ? formatMoney(extra.used, extra.currency, lang) : null;
    const limit = extra.limit != null ? formatMoney(extra.limit, extra.currency, lang) : null;
    rows.push({ key: "extraUsage", label: t("agentUi.extraUsage", undefined, lang), note: null,
      value: used && limit ? t("agentUi.extraUsageOfLimit", { used, limit }, lang) : used ?? t("agentUi.extraUsageLimit", { limit: limit! }, lang) });
  }
  if (extra?.balance != null) rows.push({ key: "extraBalance", label: t("agentUi.extraUsageBalance", undefined, lang), value: formatMoney(extra.balance, extra.currency, lang), note: null });
  const resets = quota?.resetCredits;
  if (resets && resets.available > 0) {
    const expires = resets.nextExpiresAtUnix && resets.nextExpiresAtUnix * 1_000 > nowUnixMs ? resets.nextExpiresAtUnix : null;
    rows.push({ key: "resets", label: t("agentUi.resetCredits", undefined, lang), value: t("agentUi.resetCreditsCount", { count: resets.available }, lang),
      note: expires ? t("agentUi.resetCreditsExpire", { time: formatResetCountdown(expires, nowUnixMs, lang) }, lang) : null });
  }
  return rows;
}

export function formatQuotaPercent(percent: number, lang: ResolvedLanguage): string {
  return new Intl.NumberFormat(lang, { style: "percent", maximumFractionDigits: 1 }).format(percent / 100);
}

export function remainingPercent(usedPercent: number | null | undefined): number | null {
  if (usedPercent == null || !Number.isFinite(usedPercent)) return null;
  const remaining = Math.max(0, Math.min(100, 100 - usedPercent));
  // Rounding must not turn a small positive balance into an exhausted bucket.
  return remaining > 0 && remaining < 0.1 ? 0.1 : Math.round(remaining * 10) / 10;
}

/** Under 10% left (over 90% used) is red; under 30% left (over 70% used) is yellow. */
export const quotaIsLow = (remaining: number) => remaining < 10;
export const quotaIsWarning = (remaining: number) => remaining < 30;

export function quotaColor(remaining: number): string {
  return quotaIsLow(remaining) ? "#d93025" : quotaIsWarning(remaining) ? "#e2b96f" : "#34a853";
}

/** Prefer the account five-hour bucket, then the shortest reported window. */
export function primaryQuotaWindow(windows: QuotaWindow[]): QuotaWindow | null {
  // A single informational account pool can be displayed but never blocks.
  // Multiple model groups still require a verified active-model association.
  const accountWindows = windows.filter((window) => !window.scope);
  windows = accountWindows.length ? accountWindows
    : windows.every((window) => window.scope === "included") ? windows : [];
  return windows.find((window) => window.windowMinutes === 300)
    ?? [...windows].sort((left, right) => left.windowMinutes - right.windowMinutes)[0]
    ?? null;
}

export function quotaIsStale(staleAfterUnixMs: number, nowUnixMs = Date.now()): boolean {
  return nowUnixMs >= staleAfterUnixMs;
}

export function quotaWindowHasReset(window: QuotaWindow, nowUnixMs = Date.now()): boolean {
  return window.resetsAtUnix != null && window.resetsAtUnix * 1_000 <= nowUnixMs;
}

/** A provider-reported account window at 0% stays exhausted until its reset.
 *  Cache TTL only drops a window with no reset time, so a failed refresh cannot
 *  block forever. A known future reset still shows exhausted after the TTL. */
/** Credits the plan spends once its windows run out, such as Codex's, keep the agent working. */
function hasCreditsLeft(quota: QuotaSnapshot): boolean {
  const credits = quota.credits;
  return Boolean(credits && (credits.unlimited || (credits.balance != null && credits.balance > 0)));
}

export function quotaIsExhausted(quota: QuotaSnapshot | null | undefined, nowUnixMs = Date.now()): boolean {
  if (!quota || quota.confidence !== "provider_reported" || hasCreditsLeft(quota)) return false;
  const stale = quotaIsStale(quota.staleAfterUnixMs, nowUnixMs);
  return quota.windows.some((window) => {
    if (window.scope) return false;
    if (quotaWindowHasReset(window, nowUnixMs)) return false;
    if (window.usedPercent == null || !Number.isFinite(window.usedPercent) || window.usedPercent < 100) return false;
    return !(stale && window.resetsAtUnix == null);
  });
}

/** Windows whose date-only reading ends the current period instead of restoring credits:
 *  Qoder's plan (or trial) expiry. It is shown, but never treated as a reset. */
const PERIOD_END_WINDOWS = new Set(["qoder-included"]);
export function nativeDateEndsPeriod(id?: string): boolean {
  return id != null && PERIOD_END_WINDOWS.has(id);
}

function hasNativeBillingDate(id?: string): boolean {
  return id === "kiro-included";
}

const NATIVE_MONTHS: Record<string, number> = {
  jan: 0, january: 0, feb: 1, february: 1, mar: 2, march: 2, apr: 3, april: 3,
  may: 4, jun: 5, june: 5, jul: 6, july: 6, aug: 7, august: 7,
  sep: 8, sept: 8, september: 8, oct: 9, october: 9, nov: 10, november: 10, dec: 11, december: 11,
};

// Reset readings from native clients carry no time of day; show the date in
// the operating system's own format. `undefined` hands the choice to Intl.
function nativeResetDisplayText(text: string, lang?: ResolvedLanguage): string {
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(text);
  if (iso) {
    const date = new Date(Number(iso[1]), Number(iso[2]) - 1, Number(iso[3]));
    return date.toLocaleDateString(lang, date.getFullYear() !== new Date().getFullYear()
      ? { year: "numeric", month: "numeric", day: "numeric" }
      : { month: "numeric", day: "numeric" });
  }
  const named = /^([A-Za-z]+)\.?\s+(\d{1,2})$/.exec(text);
  const month = named ? NATIVE_MONTHS[named[1].toLowerCase()] : undefined;
  if (named && month != null) {
    // The reading names no year and monthly cadence makes it obvious; never add one.
    return new Date(new Date().getFullYear(), month, Number(named[2]))
      .toLocaleDateString(lang, { month: "numeric", day: "numeric" });
  }
  return text;
}

/** Bare reset date for a window whose adapter stored a date-only reading. */
export function nativeResetDisplay(quota: QuotaSnapshot, window: QuotaWindow, lang?: ResolvedLanguage): string {
  if (!hasNativeBillingDate(window.id) && !nativeDateEndsPeriod(window.id)) return "";
  const text = quota.nativeResetOn?.trim();
  return text ? nativeResetDisplayText(text, lang) : "";
}

export function quotaPlanLabel(quota: QuotaSnapshot, lang: ResolvedLanguage = "zh-CN"): string | null | undefined {
  // Some providers report plans in lower case ("pro", "plus"); show them like names.
  const named = (part: string) => /^[a-z][a-z0-9]*$/.test(part) ? part[0].toUpperCase() + part.slice(1) : part;
  const parts = (quota.planType ?? "").split(" · ").map(part => part.trim()).filter(Boolean).map(named);
  if (quota.onDemand === true) parts.push(t("agentUi.onDemandOn", undefined, lang));
  if (quota.onDemand === false) parts.push(t("agentUi.onDemandOff", undefined, lang));
  if (quota.bonusQuota) parts.push(t("agentUi.bonusQuota", undefined, lang));
  if (quota.purchasedQuota) parts.push(t("agentUi.purchasedQuota", undefined, lang));
  if (!parts.length) return quota.planType;
  return parts.join(" · ");
}

/** When the newest of these quota readings was collected, if any. */
export function latestQuotaCollection(views: { quota?: { collectedAtUnixMs: number } | null }[]): number | undefined {
  const times = views.map(view => view.quota?.collectedAtUnixMs).filter((time): time is number => typeof time === "number");
  return times.length ? Math.max(...times) : undefined;
}

export function quotaNativeResetLabel(quota: QuotaSnapshot, window: QuotaWindow, lang: ResolvedLanguage = "zh-CN"): string {
  const display = nativeResetDisplay(quota, window, lang);
  if (!display) return "";
  return t(nativeDateEndsPeriod(window.id) ? "agentUi.periodEndsAt" : "agentUi.resetAt", { time: display }, lang);
}

export function quotaScopeLabel(scope: string | null | undefined): string {
  if (scope === "Gemini Models") return "Gemini";
  if (scope === "Claude and GPT models") return "Claude/GPT";
  if (scope === "included") return "";
  return scope ?? "";
}

/** Time left until a reset, rounded up so it never reads as nothing left while the reset
 *  is still ahead. The two largest units are enough to scan a list: "3天12小时", "4小时8分".
 *  `exact` keeps every unit, for where there's room to read it: "3天12小时24分钟". */
export function formatResetCountdown(unixSeconds: number, nowUnixMs = Date.now(), lang?: ResolvedLanguage, exact = false): string {
  const total = Math.max(1, Math.ceil((unixSeconds * 1_000 - nowUnixMs) / 60_000));
  const days = Math.floor(total / 1_440), hours = Math.floor(total / 60) % 24, minutes = total % 60;
  const parts = [
    [days, "quota.durationDays"],
    [hours, "quota.durationHours"],
    [exact || !days ? minutes : 0, exact ? "quota.durationMinutes" : "quota.durationMinutesShort"],
  ] as const;
  const language = lang ?? getGlobalResolvedLanguage();
  return parts.filter(([count]) => count > 0).map(([count, key]) => t(key, { count }, language))
    .join(language.startsWith("zh") || language === "ja" ? "" : " ");
}

export function formatResetTime(unixSeconds: number, nowUnixMs = Date.now(), lang?: ResolvedLanguage): string {
  // Reset timestamps always carry a time of day, so it is shown; a same-day
  // reset needs no date, and the shape follows the operating system locale.
  const date = new Date(unixSeconds * 1000);
  if (date.toDateString() === new Date(nowUnixMs).toDateString())
    return date.toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" });
  return date.toLocaleString(lang, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}
