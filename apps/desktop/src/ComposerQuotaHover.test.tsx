// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import type { QuotaSnapshot } from "@dogcodes/protocol";
import { ComposerQuotaBar } from "./ComposerQuotaBar";

let root: Root;
let container: HTMLDivElement;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.useRealTimers(); vi.unstubAllGlobals(); });

it("shows the agent's whole reading, as on the Agent page, while its figure is hovered", async () => {
  const future = Math.floor(Date.now() / 1000) + 2 * 3600;
  const quota: QuotaSnapshot = { windows: [
    { id: "five_hour", windowMinutes: 300, usedPercent: 94, resetsAtUnix: future },
    { id: "seven_day", windowMinutes: 10080, usedPercent: 37, resetsAtUnix: future },
  ], collectedAtUnixMs: Date.now(), staleAfterUnixMs: Date.now() + 60_000, planType: "pro", source: "t", confidence: "provider_reported", parserVersion: "1" };
  const executor = { providerId: "zcode", installationId: "ins_zcode" };
  await act(async () => root.render(<ComposerQuotaBar lang="zh-CN" disabled={false} current={executor}
    options={[{ key: "z", executor, quota }]} onSelect={() => {}} onRefresh={() => {}} />));
  const entry = container.querySelector(".composer-quota-entry")!;
  expect(document.querySelector(".composer-quota-card")).toBeNull();
  await act(async () => { entry.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); entry.dispatchEvent(new PointerEvent("pointerenter")); vi.advanceTimersByTime(200); });
  const card = document.querySelector(".composer-quota-card")!;
  expect(card.textContent).toContain("ZCode");
  expect(card.querySelectorAll(".agent-mini-quota")).toHaveLength(2);
  expect(card.textContent).toContain("6%");
  expect(card.textContent).toContain("63%");
  expect(card.querySelectorAll(".agent-quota-meter")).toHaveLength(2);
  expect(card.querySelector(".agent-mini-reset")?.textContent).toMatch(/小时/);
  await act(async () => { entry.dispatchEvent(new PointerEvent("pointerout", { bubbles: true })); entry.dispatchEvent(new PointerEvent("pointerleave")); vi.advanceTimersByTime(200); });
  expect(document.querySelector(".composer-quota-card")).toBeNull();
});
