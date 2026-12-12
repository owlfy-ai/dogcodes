// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import type { QuotaSnapshot } from "@dogcodes/protocol";
import { ComposerQuotaBar, type QuotaBarOption } from "./ComposerQuotaBar";

let root: Root;
let container: HTMLDivElement;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  localStorage.clear();
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.unstubAllGlobals(); });

const future = Math.floor(Date.now() / 1000) + 3600;
const quota = (used: number): QuotaSnapshot => ({ windows: [{ id: "five_hour", windowMinutes: 300, usedPercent: used, resetsAtUnix: future }],
  collectedAtUnixMs: Date.now(), staleAfterUnixMs: Date.now() + 60_000, source: "t", confidence: "provider_reported", parserVersion: "1" });
const agent = (providerId: string, used: number | null): QuotaBarOption =>
  ({ key: providerId, executor: { providerId, installationId: `ins_${providerId}` }, quota: used === null ? null : quota(used) });

const row = () => [...container.querySelectorAll(".composer-quota-item")].map(item => {
  const value = item.querySelector(".composer-quota-value")!;
  return `${item.getAttribute("aria-label")?.split(/[ :·]/)[0]}=${value.hasAttribute("data-pending") ? "…" : value.textContent}`;
});

it("keeps every agent in its place while the quota refreshes, with a placeholder until its new reading", async () => {
  const render = (options: QuotaBarOption[], refreshing: boolean) => act(async () => root.render(<ComposerQuotaBar lang="en" disabled={false}
    current={options[0]?.executor ?? { providerId: "codex", installationId: "ins_codex" }} refreshing={refreshing} options={options} onSelect={() => {}} onRefresh={() => {}} />));
  const codex = agent("codex", 100), claude = agent("claude-code", 76), kimi = agent("kimi", 11);
  await render([codex, claude, kimi], false);
  expect(row()).toEqual(["Codex=0%", "Claude=24%", "Kimi=89%"]);

  await render([codex, claude, kimi], true);
  expect(row()).toEqual(["Codex=…", "Claude=…", "Kimi=…"]);
  // Claude has lost its reading mid-refresh and Codex dropped out of the options for now.
  await render([agent("claude-code", null), { ...kimi, quota: quota(20) }], true);
  expect(row()).toEqual(["Codex=…", "Claude=…", "Kimi=80%"]);
  expect(container.querySelector(".composer-quota-missing")).toBeNull();

  await render([{ ...codex, quota: quota(50) }, { ...claude, quota: quota(70) }, { ...kimi, quota: quota(20) }], true);
  expect(row()).toEqual(["Codex=50%", "Claude=30%", "Kimi=80%"]);
  await render([{ ...codex, quota: quota(50) }, { ...claude, quota: quota(70) }, { ...kimi, quota: quota(20) }], false);
  expect(row()).toEqual(["Codex=50%", "Claude=30%", "Kimi=80%"]);
});

it("shows every enabled agent in order from launch, each with a placeholder until its reading comes back", async () => {
  const render = (options: QuotaBarOption[]) => act(async () => root.render(<ComposerQuotaBar lang="en" disabled={false}
    current={options[0].executor} options={options} onSelect={() => {}} onRefresh={() => {}} />));
  const waiting = (providerId: string): QuotaBarOption => ({ ...agent(providerId, null), pending: true });
  await render([waiting("codex"), waiting("claude-code"), waiting("kimi"), waiting("deepseek")]);
  expect(row()).toEqual(["Codex=…", "Claude=…", "Kimi=…", "deepseek=…"]);
  expect(container.querySelector(".composer-quota-missing")).toBeNull();

  await render([waiting("codex"), agent("claude-code", 76), waiting("kimi"), waiting("deepseek")]);
  expect(row()).toEqual(["Codex=…", "Claude=24%", "Kimi=…", "deepseek=…"]);
  // Codex's read came back without a reading; DeepSeek reports only a balance.
  const balance = { ...agent("deepseek", null), quota: { ...quota(0), windows: [], balances: [{ label: "CNY", amount: 1, currency: "CNY" }] } };
  await render([agent("codex", null), agent("claude-code", 76), agent("kimi", 11), balance]);
  expect(row()).toEqual(["Claude=24%", "Kimi=89%"]);
  expect(container.querySelector(".composer-quota-missing")?.getAttribute("aria-label")).toContain("Codex");

  // On the next launch the balance-only agent does not hold a placeholder it would give up.
  await act(async () => root.unmount());
  root = createRoot(container);
  await render([waiting("codex"), waiting("claude-code"), waiting("kimi"), waiting("deepseek")]);
  expect(row()).toEqual(["Codex=…", "Claude=…", "Kimi=…"]);
});
