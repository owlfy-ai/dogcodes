// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { setQuotaDisplay } from "./quotaDisplay";
import type { ExecutorRef, ModelCatalog, QuotaSnapshot, QuotaWindow } from "@dogcodes/protocol";
import { ComposerModelPicker } from "./ComposerModelPicker";
import { ModelCatalogCache } from "./modelCatalogCache";

let root: Root;
let container: HTMLDivElement;
const claude: ExecutorRef = { providerId: "claude-code", installationId: "ins_claude" };
const codex: ExecutorRef = { providerId: "codex", installationId: "ins_codex" };
const claudeModels: ModelCatalog = { defaultModel: "opus", models: [
  { id: "opus", label: "Opus 5.5", thinkingOptions: [{ id: "low", label: "Low" }, { id: "medium", label: "Medium" }, { id: "high", label: "High" }], defaultThinking: "medium" },
  { id: "sonnet", label: "Sonnet 5.5", thinkingOptions: [{ id: "low", label: "Low" }], defaultThinking: "low" },
] };
const codexModels: ModelCatalog = { defaultModel: "gpt", models: [{ id: "gpt", label: "GPT Codex", thinkingOptions: [], defaultThinking: null }] };
const choose = vi.fn();
const selectAgent = vi.fn();

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  choose.mockReset(); selectAgent.mockReset();
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.unstubAllGlobals(); });
const click = async (node: Element) => act(async () => { (node as HTMLElement).click(); });
const type = async (text: string) => act(async () => {
  const input = document.querySelector<HTMLInputElement>(".composer-model-search input")!;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
  input.dispatchEvent(new Event("input", { bubbles: true }));
});

async function render() {
  const cache = new ModelCatalogCache(async executor => executor.providerId === "codex" ? codexModels : claudeModels);
  await act(async () => root.render(<ComposerModelPicker
    options={[{ key: "claude", executor: claude }, { key: "codex", executor: codex }]} current={claude}
    catalog={claudeModels} model="opus" thinking="high" loading={false} error={null} disabled={false}
    modelCache={cache} versionOf={() => null} onRetry={() => {}} onSelectAgent={selectAgent} onChoose={choose} />));
}

it("shows the agent, model and reasoning as one control", async () => {
  await render();
  const trigger = container.querySelector(".composer-model-trigger")!;
  expect(trigger.querySelector(".composer-model-name")?.textContent).toBe("Opus 5.5");
  expect(trigger.querySelector(".composer-model-effort")?.textContent).toBe("高");
  expect(trigger.querySelector(".agent-icon")).not.toBeNull();
});

it("lists the agent's models and the reasoning of the model under the pointer", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  expect([...document.querySelectorAll(".composer-model-option")].map(node => node.textContent)).toEqual(["Opus 5.5", "Sonnet 5.5"]);
  expect(document.querySelector(".composer-model-efforts .selected")?.textContent).toBe("高");
  expect(document.querySelector(".composer-model-efforts")?.textContent).toContain("默认");
  await click([...document.querySelectorAll(".composer-model-efforts button")][0]);
  expect(choose).toHaveBeenLastCalledWith(claude, "opus", "low");
  expect(document.querySelector(".composer-model-menu")).toBeNull();
});

it("changes the model only when one of its efforts is picked", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  await click([...document.querySelectorAll(".composer-model-option")].find(node => node.textContent === "Sonnet 5.5")!);
  expect(choose).not.toHaveBeenCalled();
  expect(document.querySelector(".composer-model-menu")).not.toBeNull();
  expect(document.querySelector(".composer-model-option.focused")?.textContent).toBe("Sonnet 5.5");
  expect(document.querySelector(".composer-model-option.selected")?.textContent).toBe("Opus 5.5");
  expect(document.querySelector(".composer-model-efforts > header")?.textContent).toContain("Sonnet 5.5");
  await click([...document.querySelectorAll(".composer-model-efforts button")][0]);
  expect(choose).toHaveBeenCalledWith(claude, "sonnet", "low");
  expect(document.querySelector(".composer-model-menu")).toBeNull();
});

it("switches agent from the rail and finds other agents' models by search", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  await click(document.querySelector('.agent-picker-option[aria-label="Codex"]')!);
  expect(selectAgent).toHaveBeenCalledWith(codex);
  await type("codex");
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
  const result = document.querySelector(".composer-model-option")!;
  expect(result.textContent).toContain("GPT Codex");
  await click(result);
  expect(choose).toHaveBeenLastCalledWith(codex, "gpt", null);
});

const snapshot = (...windows: QuotaWindow[]): QuotaSnapshot => ({
  windows, source: "test", confidence: "provider_reported", parserVersion: "1",
  collectedAtUnixMs: Date.now(), staleAfterUnixMs: Date.now() + 600_000,
});
const five = { id: "5h", windowMinutes: 300, usedPercent: 32 };
const week = { id: "week", windowMinutes: 10080, usedPercent: 94 };
const summary = () => document.querySelector(".composer-model-list header .model-quota-summary");
const arc = () => document.querySelector('.composer-model-rail .active .model-quota-arc circle[stroke]');

it("keeps both periods in the header but only the tightest window in each account ring", async () => {
  const work = { ...claude, accountId: "work" };
  const show = async (current: ExecutorRef, quota: QuotaSnapshot) => act(async () => root.render(<ComposerModelPicker
    options={[{ key: "main", executor: claude, detail: "Main", quota }, { key: "work", executor: work, detail: "Work", quota: snapshot(five) }, { key: "codex", executor: codex }]}
    current={current} catalog={claudeModels} model="opus" thinking="high" loading={false} error={null} disabled={false}
    onRetry={() => {}} onSelectAgent={selectAgent} onChoose={choose} />));
  const both = snapshot(week, { ...five, resetsAtUnix: Date.now() / 1000 + 600 });
  await show(claude, both);
  expect(container.querySelector(".model-trigger-icon[data-low]")).not.toBeNull();
  await click(container.querySelector(".composer-model-trigger")!);
  expect(summary()?.textContent).toBe("剩余5 小时 68%每周 6%");
  expect(summary()?.getAttribute("data-tooltip-rows")).toContain("重置时间");
  expect(arc()?.getAttribute("stroke-dasharray")).toBe("6 100");
  const freshRing = arc()?.closest("svg")?.outerHTML;
  expect(document.querySelectorAll(".model-quota-arc")).toHaveLength(2);
  expect(document.querySelectorAll(".composer-model-account")).toHaveLength(2);
  expect(document.querySelector(".composer-model-option .model-quota-value")).toBeNull();
  await show(work, both);
  expect(summary()?.textContent).toBe("剩余5 小时 68%");
  expect(arc()?.getAttribute("stroke-dasharray")).toBe("68 100");
  expect(container.querySelector(".model-trigger-icon[data-low]")).toBeNull();
  await show(claude, { ...both, staleAfterUnixMs: 1 });
  expect(arc()?.closest("svg")?.outerHTML).toBe(freshRing);
  expect(summary()?.getAttribute("data-tooltip-rows")).toContain("读数已过期");
  expect(container.querySelector(".model-trigger-icon[data-low]")).toBeNull();
  await show(claude, snapshot({ ...week, usedPercent: 100, resetsAtUnix: 1 }, five));
  expect(summary()?.textContent).toBe("剩余5 小时 68%每周 —");
  expect(arc()?.getAttribute("stroke-dasharray")).toBe("68 100");
  await show(codex, both);
  expect(summary()).toBeNull();
  expect(arc()).toBeNull();
});

it("marks an exhausted Agent in the rail in both quota display modes", async () => {
  const showCodexQuota = async (quota: QuotaSnapshot) => act(async () => root.render(<ComposerModelPicker
    options={[{ key: "claude", executor: claude }, { key: "codex", executor: codex, quota }]}
    current={claude} catalog={claudeModels} model="opus" thinking="high" loading={false} error={null} disabled={false}
    onRetry={() => {}} onSelectAgent={selectAgent} onChoose={choose} />));
  const exhaustedQuota = snapshot(five, { ...week, usedPercent: 100 });
  await showCodexQuota(exhaustedQuota);
  await click(container.querySelector(".composer-model-trigger")!);
  const codexOption = document.querySelector('.agent-picker-option[aria-label="Codex"]')!;
  const exhaustedRing = () => codexOption.querySelector(".model-quota-arc[data-exhausted] circle[stroke]");
  expect(exhaustedRing()?.getAttribute("stroke-dasharray")).toBe("6 4");
  const freshRing = exhaustedRing()?.closest("svg")?.outerHTML;
  expect(codexOption.getAttribute("aria-description")).toContain("用尽");
  expect(document.querySelector('.agent-picker-option[aria-label="Claude Code"] .model-quota-arc')).toBeNull();
  try {
    await act(async () => setQuotaDisplay("used"));
    expect(exhaustedRing()?.getAttribute("stroke-dasharray")).toBe("6 4");
  } finally { await act(async () => setQuotaDisplay("remaining")); }
  await showCodexQuota({ ...exhaustedQuota, staleAfterUnixMs: 1 });
  expect(exhaustedRing()?.closest("svg")?.outerHTML).toBe(freshRing);
  expect(codexOption.getAttribute("aria-description")).toContain("读数已过期");
  await showCodexQuota(exhaustedQuota);
  expect(exhaustedRing()?.closest("svg")?.outerHTML).toBe(freshRing);
  expect(codexOption.getAttribute("aria-description")).not.toContain("读数已过期");
  await showCodexQuota(snapshot(five, { ...week, usedPercent: 99.9 }));
  expect(exhaustedRing()).toBeNull();
  expect(codexOption.querySelector("circle[stroke]")?.getAttribute("stroke-dasharray")).toBe("0.1 100");
});

it("uses live model pools for Antigravity without assigning unknown models a percentage", async () => {
  const executor = { providerId: "antigravity", installationId: "local" };
  const catalog = { defaultModel: null, models: ["gemini-pro", "claude-opus", "unknown"].map(id => ({ id, label: id, thinkingOptions: id === "gemini-pro" ? [{ id: "low", label: "Low" }] : [], defaultThinking: null })) };
  const show = async (usedPercent: number) => act(async () => root.render(<ComposerModelPicker
    options={[{ key: "a", executor, quota: snapshot({ ...five, scope: "Gemini Models" },
      { ...five, scope: "Claude and GPT models", usedPercent }, { ...week, scope: "Claude and GPT models" }) }]}
    current={executor} catalog={catalog} model="claude-opus" thinking={null} loading={false} error={null} disabled={false}
    onRetry={() => {}} onSelectAgent={selectAgent} onChoose={choose} />));
  await show(100);
  await click(container.querySelector(".composer-model-trigger")!);
  const figures = () => Array.from(document.querySelectorAll(".composer-model-option .model-quota-value"), node => node.textContent);
  expect(summary()?.textContent).toBe("Claude/GPT 剩余5 小时 0%每周 6%");
  expect(figures()).toEqual(["68%", "0%"]);
  await show(62);
  expect(figures()).toEqual(["68%", "6%"]);
  try {
    await act(async () => setQuotaDisplay("used"));
    expect(summary()?.textContent).toBe("Claude/GPT 已用5 小时 62%每周 94%");
    expect(figures()).toEqual(["32%", "94%"]);
  } finally { await act(async () => setQuotaDisplay("remaining")); }
  await click(document.querySelector(".composer-model-option")!);
  expect(summary()?.textContent).toBe("Gemini 剩余5 小时 68%");
  expect(arc()?.getAttribute("stroke-dasharray")).toBe("68 100");
  expect(choose).not.toHaveBeenCalled();
  await show(100);
  await click(document.querySelector(".composer-model-option.selected")!);
  expect(choose).toHaveBeenCalledWith(executor, "claude-opus", null);
});

async function arrow(key: string, options: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  await act(async () => { document.activeElement!.dispatchEvent(event); });
  return event.defaultPrevented;
}

it("moves between Agent, model and effort without committing while navigating", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  await arrow("ArrowDown");
  expect(document.activeElement?.textContent).toBe("Opus 5.5");
  await arrow("ArrowLeft");
  expect(document.activeElement).toBe(container.querySelector('.agent-picker-option[aria-label="Claude Code"]'));
  await arrow("ArrowDown");
  expect(document.activeElement).toBe(container.querySelector('.agent-picker-option[aria-label="Codex"]'));
  await arrow("ArrowUp");
  const [opus, sonnet] = container.querySelectorAll(".composer-model-option");
  await arrow("ArrowRight");
  expect(document.activeElement).toBe(opus);
  await arrow("ArrowRight");
  expect(document.activeElement?.textContent).toBe("高");
  await arrow("ArrowUp");
  expect(document.activeElement?.textContent).toContain("中");
  await arrow("ArrowLeft");
  expect(document.activeElement).toBe(opus);
  await arrow("ArrowDown");
  expect(document.activeElement).toBe(sonnet);
  expect(container.querySelector(".composer-model-efforts header")?.textContent).toContain("Sonnet 5.5");
  await arrow("ArrowRight");
  expect(document.activeElement?.textContent).toContain("低");
  await arrow("ArrowLeft");
  expect(document.activeElement).toBe(sonnet);
  expect(selectAgent).not.toHaveBeenCalled();
  expect(choose).not.toHaveBeenCalled();
  await arrow("ArrowRight");
  await click(document.activeElement!);
  expect(choose).toHaveBeenCalledWith(claude, "sonnet", "low");
});

it("preserves search caret movement and skips an absent effort column", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  const input = container.querySelector<HTMLInputElement>("input")!;
  input.focus();
  expect(await arrow("ArrowLeft", { isComposing: true })).toBe(false);
  await type("codex");
  expect(await arrow("ArrowLeft")).toBe(false);
  expect(await arrow("ArrowRight")).toBe(false);
  expect(document.activeElement).toBe(input);
  await arrow("ArrowDown");
  const result = document.activeElement;
  expect(result?.textContent).toContain("GPT Codex");
  await arrow("ArrowRight");
  expect(document.activeElement).toBe(result);
  expect(choose).not.toHaveBeenCalled();
});

it("previews the rail's Agent and confirms its model only on Enter", async () => {
  await render();
  await click(container.querySelector(".composer-model-trigger")!);
  await arrow("ArrowLeft");
  await arrow("ArrowDown");
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Codex");
  expect(container.querySelector(".composer-model-list header")?.textContent).toContain("Codex");
  expect(container.querySelector(".composer-model-option")?.textContent).toBe("GPT Codex");
  expect(container.querySelector(".composer-model-efforts button")).toBeNull();
  expect(container.querySelector(".composer-model-trigger")?.textContent).toContain("Opus");
  await arrow("ArrowRight");
  expect(document.activeElement?.textContent).toBe("GPT Codex");
  expect(choose).not.toHaveBeenCalled();
  expect(selectAgent).not.toHaveBeenCalled();
  await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); });
  expect(choose).toHaveBeenCalledExactlyOnceWith(codex, "gpt", null);
  expect(container.querySelector(".composer-model-menu")).toBeNull();
});

it("enters a delayed preview after one right arrow and discards it on Escape", async () => {
  let resolve!: (catalog: ModelCatalog) => void;
  const cache = new ModelCatalogCache(() => new Promise(done => { resolve = done; }), []);
  await act(async () => root.render(<ComposerModelPicker
    options={[{ key: "claude", executor: claude }, { key: "codex", executor: codex }]} current={claude}
    catalog={claudeModels} model="opus" thinking="high" loading={false} error={null} disabled={false}
    modelCache={cache} versionOf={() => null} onRetry={() => {}} onSelectAgent={selectAgent} onChoose={choose} />));
  await click(container.querySelector(".composer-model-trigger")!);
  await arrow("ArrowLeft");
  await arrow("ArrowDown");
  await arrow("ArrowRight");
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Codex");
  await act(async () => resolve(codexModels));
  expect(document.activeElement?.textContent).toBe("GPT Codex");
  await act(async () => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); });
  await click(container.querySelector(".composer-model-trigger")!);
  expect(container.querySelector(".composer-model-option")?.textContent).toBe("Opus 5.5");
  expect(selectAgent).not.toHaveBeenCalled();
  expect(choose).not.toHaveBeenCalled();
});
