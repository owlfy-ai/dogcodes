import { describe, expect, it } from "vitest";
import { antigravityQuotaForModel, pickerQuotaWindows, pickerWindowLabel, primaryQuotaWindow, quotaIsExhausted, quotaIsStale, remainingPercent, quotaNativeResetLabel, nativeResetDisplay, quotaPlanLabel, quotaWindowLabel, ringQuotaWindow, formatProviderBalance, formatQuotaPercent, quotaColor, quotaExtras, providerBalanceLabel, balanceKey } from "./quotaPresentation";

describe("quota presentation", () => {
  it("turns yellow under 30% left and red under 10% left", () => {
    expect(quotaColor(30)).toBe("#34a853");
    expect(quotaColor(29.9)).toBe("#e2b96f");
    expect(quotaColor(10)).toBe("#e2b96f");
    expect(quotaColor(9.9)).toBe("#d93025");
    expect(quotaColor(0)).toBe("#d93025");
  });

  it("formats quota windows and wallet amounts in the chosen UI language", () => {
    expect(quotaWindowLabel(300, undefined, "en")).toBe("5 hours");
    expect(quotaWindowLabel(0, "opencode-go-monthly", "fr")).toBe("Mensuel");
    expect(formatProviderBalance(12.5, "CNY", "en")).toContain("12.50");
    expect(formatProviderBalance(12.5, "CNY", "fr")).toContain("12,50");
    expect(formatProviderBalance(0, "USD", "fr")).toContain("0,00");
    expect(formatProviderBalance(0.0000001, "USD", "fr")).toBe("USD <0,000001");
    expect(formatQuotaPercent(87.5, "de")).toContain("87,5");
    expect(formatQuotaPercent(87.5, "en")).toBe("87.5%");
    const q = { windows: [], planType: "Pro", onDemand: true, bonusQuota: true, source: "native_pull", confidence: "provider_reported", parserVersion: "test", collectedAtUnixMs: 0, staleAfterUnixMs: 1 };
    expect(quotaPlanLabel(q, "en")).toBe("Pro · Usage-based billing enabled · Bonus quota available");
  });
  it("does not gate OpenCode's other providers on Go quota or turn wallet balances into percentages", () => {
    const q = { windows: [
      { id: "opencode-go-monthly", scope: "OpenCode Go", windowMinutes: 0, usedPercent: 100 },
      { id: "opencode-go-rolling", scope: "OpenCode Go", windowMinutes: 300, usedPercent: 100 },
    ], collectedAtUnixMs: 1000, staleAfterUnixMs: 2000, source: "provider_api", confidence: "provider_reported", parserVersion: "test" };
    expect(ringQuotaWindow(q.windows, "opencode")?.windowMinutes).toBe(300);
    expect(quotaWindowLabel(0, "opencode-go-monthly")).toBe("每月");
    expect(quotaIsExhausted(q, 1500)).toBe(false);
    expect(quotaIsExhausted({ ...q, windows: [], balances: [{ label: "DeepSeek", amount: 0, currency: "CNY" }] }, 1500)).toBe(false);
    expect(formatProviderBalance(0, "USD")).toContain("0.00");
    expect(formatProviderBalance(0.0000001, "USD")).toBe("USD <0.000001");
  });
  it("keeps Codex working on credits once its windows are used up", () => {
    const q = { windows: [
      { id: "primary", windowMinutes: 300, usedPercent: 100, resetsAtUnix: 1_900_000_000 },
      { id: "secondary", windowMinutes: 10080, usedPercent: 100, resetsAtUnix: 1_900_000_000 },
    ], collectedAtUnixMs: 1000, staleAfterUnixMs: 2000, source: "native_push", confidence: "provider_reported", parserVersion: "test" };
    expect(quotaIsExhausted(q, 1500)).toBe(true);
    expect(quotaIsExhausted({ ...q, credits: { balance: 0, unlimited: false } }, 1500)).toBe(true);
    expect(quotaIsExhausted({ ...q, credits: { balance: 120, unlimited: false } }, 1500)).toBe(false);
    expect(quotaIsExhausted({ ...q, credits: { balance: null, unlimited: true } }, 1500)).toBe(false);
  });
  it("shows Kiro's included allowance without blocking bonus or paid usage", () => {
    // The reset year follows the current one so the same-year display never
    // flips the year on; the exact date shape is the OS locale's choice.
    const year = new Date().getFullYear();
    const q = { windows: [{ id: "kiro-included", scope: "included", windowMinutes: 0, usedPercent: 100, resetsAtUnix: null }],
      planType: "KIRO FREE", nativeResetOn: `${year}-10-01`, onDemand: true, collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
      source: "native_pull", confidence: "provider_reported", parserVersion: "kiro-account-usage-v1" };
    expect(primaryQuotaWindow(q.windows)?.id).toBe("kiro-included");
    expect(quotaIsExhausted(q, 1500)).toBe(false);
    expect(quotaNativeResetLabel(q, q.windows[0])).toBe("重置时间：10/1");
    expect(quotaPlanLabel(q)).toBe("KIRO FREE · 按量付费已开启");
  });
  it("shows Qoder's plan end as the period's end, never as a reset", () => {
    const year = new Date().getFullYear();
    const q = { windows: [{ id: "qoder-included", scope: "included", windowMinutes: 0, usedPercent: 3.3, resetsAtUnix: null }],
      planType: "Personal Professional Trial", nativeResetOn: `${year}-12-10`, purchasedQuota: true, collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
      source: "native_pull", confidence: "provider_reported", parserVersion: "qoder-usage-info-v1" };
    expect(primaryQuotaWindow(q.windows)?.id).toBe("qoder-included");
    expect(quotaWindowLabel(0, "qoder-included")).toBe("当前账期");
    expect(quotaNativeResetLabel(q, q.windows[0])).toBe("本期结束：12/10");
    expect(quotaNativeResetLabel(q, q.windows[0], "en")).toBe("Period ends: 12/10");
    expect(quotaIsExhausted(q, 1500)).toBe(false);
  });
  it("keeps a differing native reset year and never invents a time of day", () => {
    const nextYear = new Date().getFullYear() + 1;
    const q = { windows: [{ id: "kiro-included", scope: "included", windowMinutes: 0, usedPercent: 0, resetsAtUnix: null }],
      planType: "KIRO FREE", nativeResetOn: `${nextYear}-01-02`, collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
      source: "native_pull", confidence: "provider_reported", parserVersion: "test" };
    expect(nativeResetDisplay(q, q.windows[0])).toContain(String(nextYear));
    const named = { ...q, nativeResetOn: "Oct 4" };
    expect(nativeResetDisplay(named, q.windows[0])).toBe("10/4");
  });
  it("maps only the explicitly selected model group", () => {
    const quota = { windows: [
      { id: "gemini", scope: "Gemini Models", windowMinutes: 300, usedPercent: 100 },
      { id: "claude", scope: "Claude and GPT models", windowMinutes: 300, usedPercent: 20 },
    ], collectedAtUnixMs: 1000, staleAfterUnixMs: 2000, source: "native_pull", confidence: "provider_reported", parserVersion: "test" };
    const claude = antigravityQuotaForModel(quota, "claude-sonnet-4-6")!;
    expect(primaryQuotaWindow(claude.windows)?.usedPercent).toBe(20);
    expect(quotaIsExhausted(claude, 1500)).toBe(false);
    expect(quotaIsExhausted(antigravityQuotaForModel(quota, "gemini-3.1-pro-high"), 1500)).toBe(true);
    expect(primaryQuotaWindow(antigravityQuotaForModel(quota, null)!.windows)).toBeNull();
    expect(quota.windows[0].scope).toBe("Gemini Models");
  });
  it("displays an informational account pool without blocking", () => {
    const windows = [{ id: "included", scope: "included", windowMinutes: 0, usedPercent: 100 }];
    expect(primaryQuotaWindow(windows)?.id).toBe("included");
    expect(quotaIsExhausted({ windows, collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
      source: "native_tui", confidence: "provider_reported", parserVersion: "test" }, 1500)).toBe(false);
  });
  it("does not select or block on an unresolved model pool", () => {
    const windows = [{ id: "gemini", scope: "Gemini Models", windowMinutes: 300, usedPercent: 100 }];
    expect(primaryQuotaWindow(windows)).toBeNull();
    expect(quotaIsExhausted({ windows, collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
      source: "native_pull", confidence: "provider_reported", parserVersion: "test" }, 1500)).toBe(false);
  });
  it("lists every picker window and the Gemini Antigravity pool", () => {
    expect(pickerQuotaWindows([
      { id: "secondary", windowMinutes: 10_080, usedPercent: 100 },
      { id: "primary", windowMinutes: 300, usedPercent: 0 },
    ]).map(window => window.id)).toEqual(["primary", "secondary"]);
    const anti = [
      { id: "g5", scope: "Gemini Models", windowMinutes: 300, usedPercent: 1 },
      { id: "g7", scope: "Gemini Models", windowMinutes: 10_080, usedPercent: 2 },
      { id: "c5", scope: "Claude and GPT models", windowMinutes: 300, usedPercent: 3 },
      { id: "c7", scope: "Claude and GPT models", windowMinutes: 10_080, usedPercent: 4 },
    ];
    expect(pickerQuotaWindows(anti, "antigravity", "claude-sonnet-4-6").map(window => window.id)).toEqual(["g5", "g7"]);
    expect(pickerQuotaWindows(anti, "antigravity", null).map(window => window.id)).toEqual(["g5", "g7"]);
    expect(pickerWindowLabel(anti[0], "antigravity")).toBe("5 小时");
  });

  it("prefers the five-hour account window even when input order differs", () => {
    const primary = primaryQuotaWindow([
      { id: "secondary", windowMinutes: 10_080, usedPercent: 63 },
      { id: "primary", windowMinutes: 300, usedPercent: 39 },
    ]);
    expect(primary?.id).toBe("primary");
  });

  it("falls back to the shortest provider-reported window", () => {
    const primary = primaryQuotaWindow([
      { id: "long", windowMinutes: 1_440, usedPercent: 20 },
      { id: "short", windowMinutes: 60, usedPercent: 80 },
    ]);
    expect(primary?.id).toBe("short");
  });

  it("clamps remaining quota and marks TTL expiry", () => {
    expect(remainingPercent(null)).toBeNull();
    expect(remainingPercent(Number.NaN)).toBeNull();
    expect(remainingPercent(39)).toBe(61);
    expect(remainingPercent(110)).toBe(0);
    expect(quotaIsStale(1_000, 1_000)).toBe(true);
  });

  it("only treats a fresh zero-percent primary window as exhausted", () => {
    const quota = {
      windows: [{ id: "primary", windowMinutes: 300, usedPercent: 100 }],
      collectedAtUnixMs: 1_000,
      staleAfterUnixMs: 2_000,
      source: "native_pull",
      confidence: "provider_reported",
      parserVersion: "test",
    };
    expect(quotaIsExhausted(quota, 1_500)).toBe(true);
    // No reset time: the cache TTL is the only bound, so a stale reading must not keep blocking.
    expect(quotaIsExhausted(quota, 2_000)).toBe(false);
    expect(quotaIsExhausted({ ...quota, windows: [] }, 1_500)).toBe(false);
    expect(quotaIsExhausted({
      ...quota,
      windows: [{ ...quota.windows[0], resetsAtUnix: 1 }],
    }, 1_500)).toBe(false);
    expect(quotaIsExhausted({
      ...quota,
      windows: [
        { id: "five-hour", windowMinutes: 300, usedPercent: 20 },
        { id: "weekly", windowMinutes: 10_080, usedPercent: 100 },
      ],
    }, 1_500)).toBe(true);
    expect(quotaIsExhausted({
      ...quota,
      windows: [
        { id: "five-hour", windowMinutes: 300, usedPercent: 0, resetsAtUnix: 5_000 },
        { id: "weekly", windowMinutes: 10_080, usedPercent: 100, resetsAtUnix: 90_000 },
      ],
    }, 2_000)).toBe(true);
    expect(quotaIsExhausted({
      ...quota,
      windows: [
        { id: "five-hour", windowMinutes: 300, usedPercent: 0, resetsAtUnix: 5_000 },
        { id: "weekly", windowMinutes: 10_080, usedPercent: 100, resetsAtUnix: 90_000 },
      ],
    }, 90_000_000)).toBe(false);
    expect(quotaIsExhausted({ ...quota, confidence: "demo" }, 1_500)).toBe(false);
  });
});

describe("credits and earned resets", () => {
  const base = { windows: [], collectedAtUnixMs: 0, staleAfterUnixMs: 0, source: "t", confidence: "provider_reported", parserVersion: "1" };
  const now = Date.UTC(2026, 11, 15);
  it("lists the credit balance and resets still usable, with the soonest expiry", () => {
    const rows = quotaExtras({ ...base, credits: { balance: 54518 }, resetCredits: { available: 2, nextExpiresAtUnix: now / 1000 + 3 * 86_400 } }, "zh-CN", now);
    expect(rows.map(row => [row.label, row.value, row.note])).toEqual([["积分", "54,518", null], ["可用重置", "2 次", "最早 3天后过期"]]);
  });
  it("names unlimited credits and leaves out resets that are used up or an expiry already past", () => {
    expect(quotaExtras({ ...base, credits: { balance: null, unlimited: true }, resetCredits: { available: 0 } }, "en", now).map(row => row.value)).toEqual(["Unlimited"]);
    expect(quotaExtras({ ...base, resetCredits: { available: 1, nextExpiresAtUnix: 1 } }, "en", now)[0].note).toBeNull();
    expect(quotaExtras(null, "en", now)).toEqual([]);
  });
});

describe("overage spending and monthly windows", () => {
  const base = { windows: [], collectedAtUnixMs: 0, staleAfterUnixMs: 0, source: "t", confidence: "provider_reported", parserVersion: "1" };
  it("shows what pay-as-you-go has cost against its cap, and any prepaid money left", () => {
    const rows = quotaExtras({ ...base, extraUsage: { currency: "USD", used: 12.5, limit: 50, balance: 8 } }, "en");
    expect(rows.map(row => [row.key, row.value])).toEqual([["extraUsage", "$12.50 of $50.00"], ["extraBalance", "$8.00"]]);
    expect(quotaExtras({ ...base, extraUsage: { currency: "USD", used: 0 } }, "zh-CN").map(row => [row.label, row.value])).toEqual([["超额用量", "US$0.00"]]);
    expect(quotaExtras({ ...base, extraUsage: { currency: "EUR", limit: 20 } }, "en")[0].value).toBe("limit €20.00");
  });
  it("names a 30-day window monthly, as ZCode's MCP allowance", () => {
    expect(quotaWindowLabel(43_200, "TIME_LIMIT:5:1", "zh-CN")).toBe(quotaWindowLabel(0, "opencode-go-monthly", "zh-CN"));
  });
});

describe("granted balances", () => {
  it("are named apart from paid money, in the reader's language", () => {
    expect(providerBalanceLabel({ label: "DeepSeek API" }, "zh-CN")).toBe("DeepSeek API");
    expect(providerBalanceLabel({ label: "DeepSeek API", granted: true }, "zh-CN")).toBe("DeepSeek API · 赠送");
    expect(providerBalanceLabel({ label: "DeepSeek API", granted: true }, "en")).toBe("DeepSeek API · granted");
    expect(balanceKey({ label: "DeepSeek", currency: "CNY" })).not.toBe(balanceKey({ label: "DeepSeek", currency: "CNY", granted: true }));
  });
});
