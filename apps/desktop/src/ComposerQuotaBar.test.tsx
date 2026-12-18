import { afterEach, describe, expect, it } from "vitest";
import { setQuotaDisplay } from "./quotaDisplay";
import { renderToStaticMarkup } from "react-dom/server";
import type { QuotaSnapshot } from "@dogcodes/protocol";
import { ComposerQuotaBar, quotaBarReading } from "./ComposerQuotaBar";

const quota = (windows: QuotaSnapshot["windows"], balances?: QuotaSnapshot["balances"]): QuotaSnapshot =>
  ({ windows, balances, collectedAtUnixMs: 0, staleAfterUnixMs: Date.now() + 60_000, source: "test", confidence: "provider_reported", parserVersion: "1" });
const future = Math.floor(Date.now() / 1000) + 3600;
const claude = { key: "claude", executor: { providerId: "claude-code", installationId: "ins_claude" }, quota: quota([
  { id: "five_hour", windowMinutes: 300, usedPercent: 18, resetsAtUnix: future },
  { id: "seven_day", windowMinutes: 10080, usedPercent: 64, resetsAtUnix: future },
]) };

describe("composer quota bar", () => {
  afterEach(() => setQuotaDisplay("remaining"));

  it("reports the tightest remaining window, as one number", () => {
    expect(quotaBarReading(claude, "en")?.remaining).toBe(36);
  });

  it("shows one icon and percentage per agent, and names agents without a reading", () => {
    const html = renderToStaticMarkup(<ComposerQuotaBar lang="en" disabled={false} current={claude.executor}
      onSelect={() => {}} onRefresh={() => {}} options={[
        claude,
        { key: "codex", executor: { providerId: "codex", installationId: "ins_codex" }, quota: null },
        { key: "deepseek", executor: { providerId: "deepseek", installationId: "ins_ds" }, quota: quota([], [{ label: "CNY", amount: 1, currency: "CNY" }]) },
      ]} />);
    expect(html.match(/composer-quota-item/g)).toHaveLength(1);
    expect(html).toContain(">36<small>%</small>");
    expect(html).toContain('data-selected="true"');
    expect(html).toContain("composer-quota-missing");
    expect(html).toContain("Codex");
    expect(html).not.toMatch(/No quota reading:[^"]*DeepSeek/);
  });

  it("labels the row and shows used shares when the setting says so", () => {
    const render = () => renderToStaticMarkup(<ComposerQuotaBar lang="zh-CN" disabled={false} current={claude.executor}
      onSelect={() => {}} onRefresh={() => {}} options={[claude]} />);
    expect(render()).toContain('composer-quota-caption">剩余<');
    expect(render()).toContain(">36<small>%</small>");
    setQuotaDisplay("used");
    expect(render()).toContain('composer-quota-caption">已用<');
    expect(render()).toContain(">64<small>%</small>");
    expect(render()).toContain("已用 64%");
  });

  it("shows Codex's credits and earned resets beside its figure", () => {
    const codex = { key: "codex", executor: { providerId: "codex", installationId: "ins_codex" }, quota: {
      ...quota([{ id: "primary", windowMinutes: 300, usedPercent: 0, resetsAtUnix: future }]),
      credits: { balance: 54518 }, resetCredits: { available: 2, nextExpiresAtUnix: future },
    } };
    const html = renderToStaticMarkup(<ComposerQuotaBar lang="zh-CN" disabled={false} current={codex.executor}
      onSelect={() => {}} onRefresh={() => {}} options={[codex, claude]} />);
    expect(html).toContain("54,518 积分");
    expect(html).toContain("可用重置 2 次");
    expect(html.match(/composer-quota-extra/g)).toHaveLength(2);
    // No credits and no resets: nothing extra beside Claude's figure.
    const plain = renderToStaticMarkup(<ComposerQuotaBar lang="zh-CN" disabled={false} current={claude.executor}
      onSelect={() => {}} onRefresh={() => {}} options={[claude, { ...codex, quota: { ...codex.quota, credits: null, resetCredits: { available: 0 } } }]} />);
    expect(plain).not.toContain("composer-quota-extra");
  });
});
