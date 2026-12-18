// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { DemoCoreClient } from "./demoClient";

it("starts a local draft with the selected agent, then remembers completion and appearance", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  HTMLElement.prototype.scrollIntoView = vi.fn();
  const snapshot = await new DemoCoreClient().bootstrap();
  const installation = snapshot.installations[0];
  snapshot.installations = ["codebuddy", "workbuddy"].map(providerId => ({
    ...installation, providerId, installationId: `ins_${providerId}` as const, version: "1", diagnostic: null,
  }));
  vi.spyOn(DemoCoreClient.prototype, "bootstrap").mockResolvedValue(snapshot);
  const create = vi.spyOn(DemoCoreClient.prototype, "createTask");
  const submit = vi.spyOn(DemoCoreClient.prototype, "submitTurn");
  localStorage.clear();
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const click = async (selector: string) => act(async () => host.querySelector<HTMLElement>(selector)!.click());
  try {
    await act(async () => root.render(<App />));
    await click('[aria-label="WorkBuddy"] input');
    await click('.welcome-theme button[aria-label="深色"]');
    const language = host.querySelector("select")!;
    await act(async () => {
      language.value = "en";
      language.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(host.querySelector(".welcome-primary")?.textContent).toContain("WorkBuddy");
    await click(".welcome-primary");
    expect(host.querySelector(".welcome-stage")?.textContent).toContain("WorkBuddy");
    expect(host.querySelector("textarea")).not.toBeNull();
    expect(create).not.toHaveBeenCalled();
    expect(submit).not.toHaveBeenCalled();
    expect(localStorage.getItem("dogcodes.welcome.completed.v1")).toBe("true");
    await act(async () => root.render(null));
    await act(async () => root.render(<App />));
    expect(host.querySelector(".agent-welcome")).toBeNull();
    expect(host.querySelector(".app-shell")).not.toBeNull();
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(document.documentElement.lang).toBe("en");
  } finally {
    await act(async () => root.unmount());
    host.remove();
    localStorage.clear();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});
