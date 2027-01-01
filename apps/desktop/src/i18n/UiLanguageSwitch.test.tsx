// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { DemoCoreClient } from "../demoClient";
import { t, UI_LANGUAGE_KEY } from "./index";
import { invoke } from "@tauri-apps/api/core";

vi.mock("@tauri-apps/api/core", async importOriginal => ({
  ...await importOriginal<typeof import("@tauri-apps/api/core")>(),
  invoke: vi.fn(),
}));

let root: Root, element: HTMLDivElement, client: DemoCoreClient;

const click = async (target: Element) => {
  await act(async () => {
    (target as HTMLElement).click();
  });
};

describe("UiLanguage switching across international languages", () => {
  beforeEach(async () => {
    localStorage.clear();
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0));
    vi.stubGlobal("cancelAnimationFrame", clearTimeout);
    vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
    HTMLElement.prototype.scrollIntoView = vi.fn();
    client = new DemoCoreClient();
    element = document.createElement("div");
    document.body.append(element);
    root = createRoot(element);
    await act(async () => {
      root.render(<App client={client} />);
    });
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
    });
    element.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("controls computer use globally in preferences, outside the composer", async () => {
    const computerUse = vi.fn(async ({ enabled = true }) => ({ available: true, enabled, active: false, externalInput: false }));
    Object.assign(client, { computerUse });
    expect(computerUse).not.toHaveBeenCalled();
    await click(element.querySelector<HTMLButtonElement>(".preferences-trigger")!);
    const selector = `[role="switch"][aria-label="${t("computerUse.menuLabel")}"]`;
    const toggle = document.body.querySelector(`.preferences-popover ${selector}`)!;
    expect(computerUse).toHaveBeenCalledWith({ type: "status" });
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    await click(toggle);
    expect(computerUse).toHaveBeenLastCalledWith({ type: "set", enabled: false });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(element.querySelector(`.composer-controls ${selector}`)).toBeNull();
  });

  it("opens preference submenus on hover without dropping them on the way in", async () => {
    await click(element.querySelector<HTMLButtonElement>(".preferences-trigger")!);
    const row = (section: string) => document.body.querySelector<HTMLButtonElement>(`.preferences-popover [data-section="${section}"]`)!;
    const submenu = () => document.body.querySelector<HTMLElement>(".preferences-submenu");
    const move = (target: Element, x: number, y: number) => act(async () => {
      target.dispatchEvent(new MouseEvent("pointermove", { bubbles: true, clientX: x, clientY: y }));
    });
    const rect = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.classList.contains("preferences-submenu") ? new DOMRect(200, 0, 196, 120) : rect.call(this);
    });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    await move(row("language"), 50, 10);
    expect(submenu()?.getAttribute("aria-label")).toBe(row("language").textContent?.replace("›", ""));
    expect(row("language").getAttribute("aria-expanded")).toBe("true");

    const inline = (index: number) => document.body.querySelectorAll<HTMLElement>(".preferences-popover > .preferences-inline")[index]!;
    // Crossing the inline activity row diagonally toward the open submenu keeps Language open.
    await move(inline(0), 70, 20);
    expect(row("language").getAttribute("aria-expanded")).toBe("true");
    await move(submenu()!, 205, 40);
    await act(async () => { vi.advanceTimersByTime(500); });
    expect(row("language").getAttribute("aria-expanded")).toBe("true");

    // Moving away from the submenu closes it at once.
    await move(inline(0), 40, 30);
    expect(row("language").getAttribute("aria-expanded")).toBe("false");
    expect(submenu()).toBeNull();

    // A pointer click on an already hover-opened row keeps it open.
    await move(row("language"), 50, 10);
    await act(async () => { row("language").dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
    expect(row("language").getAttribute("aria-expanded")).toBe("true");
    await act(async () => { row("language").dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
    await move(row("language"), 51, 10);
    expect(row("language").getAttribute("aria-expanded")).toBe("false");
    expect(submenu()).toBeNull();
  });

  it("aligns the submenu's first option with its own row and clamps tall lists on resize", async () => {
    vi.stubGlobal("innerHeight", 700);
    const rect = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      if (this.classList.contains("preferences-popover")) return new DOMRect(12, 470, 280, 204);
      if (this.dataset.section) return new DOMRect(18, 476, 268, 31);
      if (this.classList.contains("preferences-submenu")) return new DOMRect(0, 0, 196, 384);
      return rect.call(this);
    });
    vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockReturnValue(5);
    await click(element.querySelector(".preferences-trigger")!);
    const submenu = () => document.body.querySelector<HTMLElement>(".preferences-submenu")!;
    await click(document.body.querySelector('[data-section="language"]')!);
    expect(submenu().style.left).toBe("291px");
    expect(submenu().style.top).toBe("304px");
    vi.stubGlobal("innerHeight", 1000);
    await act(async () => { window.dispatchEvent(new Event("resize")); });
    expect(submenu().style.top).toBe("471px");
  });

  it("falls back to standard when a removed mode was saved", async () => {
    localStorage.setItem("dogcodes.ui.transcript", "compact");
    await act(async () => root.render(<App key="restored" client={client} />));
    expect(localStorage.getItem("dogcodes.ui.transcript")).toBe("standard");
  });

  it("switches activity, theme, scale and quota display inline without a submenu", async () => {
    await click(element.querySelector<HTMLButtonElement>(".preferences-trigger")!);
    const popover = () => document.body.querySelector<HTMLElement>(".preferences-popover");
    expect([...popover()!.querySelectorAll<HTMLElement>("[data-section]")].map(row => row.dataset.section))
      .toEqual(["language"]);
    const groups = [...popover()!.querySelectorAll<HTMLElement>(".preferences-inline")];
    expect(groups).toHaveLength(4);
    const [activity, theme, scale, quota] = groups.map(group => [...group.querySelectorAll<HTMLButtonElement>(".preferences-segments button")]);

    expect(activity).toHaveLength(2);
    await click(activity[1]!);
    expect(localStorage.getItem("dogcodes.ui.transcript")).toBe("detailed");
    expect(popover()!.querySelector(".preferences-submenu")).toBeNull();
    await click(activity[0]!);
    expect(localStorage.getItem("dogcodes.ui.transcript")).toBe("standard");
    expect(activity[0]!.getAttribute("aria-checked")).toBe("true");

    await click(theme[2]!);
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(popover()).not.toBeNull();
    expect(theme[2]!.getAttribute("aria-checked")).toBe("true");
    expect(theme[0]!.getAttribute("aria-checked")).toBe("false");

    expect(scale[1]!.textContent).toBe("100%");
    expect(scale[1]!.disabled).toBe(true);
    await click(scale[2]!);
    expect(scale[1]!.textContent).not.toBe("100%");
    await click(scale[1]!);
    expect(scale[1]!.textContent).toBe("100%");

    await click(quota[1]!);
    expect(quota[1]!.getAttribute("aria-checked")).toBe("true");
    expect(popover()).not.toBeNull();
    await click(quota[0]!);
  });

  it("switches interface language to English", async () => {
    const trigger = element.querySelector<HTMLButtonElement>(".preferences-trigger")!;
    expect(trigger).toBeTruthy();
    await click(trigger);

    const langMenuItem = [...document.body.querySelectorAll<HTMLButtonElement>(".preferences-popover button")].find(
      (b) => b.textContent?.includes("界面语言") || b.textContent?.includes("Language")
    )!;
    expect(langMenuItem).toBeTruthy();
    await click(langMenuItem);

    const enOption = [...document.body.querySelectorAll<HTMLButtonElement>('.preferences-submenu button')].find(
      (b) => b.textContent?.includes("English")
    )!;
    expect(enOption).toBeTruthy();
    await click(enOption);

    expect(localStorage.getItem(UI_LANGUAGE_KEY)).toBe("en");
    expect(document.documentElement.lang).toBe("en");

    expect(element.querySelector(".sidebar-new-conversation")?.getAttribute("aria-label")).toBe("New conversation");
    expect(element.textContent).toContain("Agent Management");
    const navigation = element.querySelector(".sidebar-rail")!;
    const entries = [...navigation.querySelectorAll(":scope > button")];
    expect(entries.map(button => button.textContent)).toEqual(["Conversations", "Agent Management", "Connect phone"]);
    expect(entries[0].getAttribute("aria-current")).toBe("page");
    expect(element.querySelector(".primary-nav")).toBeNull();
    expect(entries[2].hasAttribute("aria-haspopup")).toBe(false);
    await click(trigger);
    expect(document.querySelector(".preferences-popover")?.textContent).not.toContain("Connect phone");
    await click(entries[1]);
    const management = element.querySelector(".agent-management")!;
    expect(management.textContent).toContain("Enabled");
    expect(management.textContent).toContain("Not installed");
    expect(management.textContent).not.toMatch(/\p{Script=Han}/u);
    expect(management.querySelector('[role="switch"]')?.getAttribute("aria-label")).toMatch(/^Enable /);
  });

  it("opens phone pairing as a page and cancels its invitation only when navigating away", async () => {
    vi.mocked(invoke).mockClear().mockResolvedValue({ configured: false, connected: false, devices: [] });
    const entries = [...element.querySelectorAll<HTMLButtonElement>(".sidebar-rail button")];
    await click(entries[2]);
    expect(element.querySelector(".global-content > .remote-page")?.getAttribute("aria-label")).toBe(entries[2].textContent);
    expect(element.querySelector(".task-heading h1")?.textContent).toBe(entries[2].textContent);
    expect(entries[2].getAttribute("aria-current")).toBe("page");
    expect(element.querySelector('[role="dialog"]')).toBeNull();
    expect(element.querySelector(".composer")).toBeNull();
    expect(element.querySelector(".remote-primary")).toBeNull();
    const calls = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === "core_remote_control")
      .map(([, args]) => (args as { call: { type: string; dialogId?: string } }).call);
    const invitation = calls().find(call => call.type === "invite")!;
    expect(invitation).toBeDefined();
    await click(entries[2]);
    await act(async () => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
    expect(element.querySelector(".remote-page")).not.toBeNull();
    expect(calls().filter(call => call.type === "cancel_invitation")).toHaveLength(0);
    await click(entries[1]);
    expect(element.querySelector(".remote-page")).toBeNull();
    expect(element.querySelector(".agent-management")).not.toBeNull();
    expect(invoke).toHaveBeenCalledWith("core_remote_control", { call: { type: "cancel_invitation", dialogId: invitation.dialogId } });
  });

  it("switches interface language to Japanese", async () => {
    const trigger = element.querySelector<HTMLButtonElement>(".preferences-trigger")!;
    await click(trigger);

    const langMenuItem = [...document.body.querySelectorAll<HTMLButtonElement>(".preferences-popover button")].find(
      (b) => b.textContent?.includes("界面语言") || b.textContent?.includes("Language")
    )!;
    await click(langMenuItem);

    const jaOption = [...document.body.querySelectorAll<HTMLButtonElement>('.preferences-submenu button')].find(
      (b) => b.textContent?.includes("日本語")
    )!;
    expect(jaOption).toBeTruthy();
    await click(jaOption);

    expect(localStorage.getItem(UI_LANGUAGE_KEY)).toBe("ja");
    expect(document.documentElement.lang).toBe("ja");

    expect(element.querySelector(".sidebar-new-conversation")?.getAttribute("aria-label")).toBe("新規チャット");
    expect(element.textContent).toContain("Agent 管理");
    expect(element.querySelector(".sidebar-rail")?.textContent).toContain("スマートフォンを接続");
  });

  it("switches interface language to French", async () => {
    const trigger = element.querySelector<HTMLButtonElement>(".preferences-trigger")!;
    await click(trigger);

    const langMenuItem = [...document.body.querySelectorAll<HTMLButtonElement>(".preferences-popover button")].find(
      (b) => b.textContent?.includes("界面语言") || b.textContent?.includes("Language")
    )!;
    await click(langMenuItem);

    const frOption = [...document.body.querySelectorAll<HTMLButtonElement>('.preferences-submenu button')].find(
      (b) => b.textContent?.includes("Français")
    )!;
    expect(frOption).toBeTruthy();
    await click(frOption);

    expect(localStorage.getItem(UI_LANGUAGE_KEY)).toBe("fr");
    expect(document.documentElement.lang).toBe("fr");

    expect(element.querySelector(".sidebar-new-conversation")?.getAttribute("aria-label")).toBe("Nouvelle conversation");
  });

  it("switches interface language to Traditional Chinese", async () => {
    const trigger = element.querySelector<HTMLButtonElement>(".preferences-trigger")!;
    await click(trigger);

    const langMenuItem = [...document.body.querySelectorAll<HTMLButtonElement>(".preferences-popover button")].find(
      (b) => b.textContent?.includes("界面语言") || b.textContent?.includes("Language")
    )!;
    await click(langMenuItem);

    const twOption = [...document.body.querySelectorAll<HTMLButtonElement>('.preferences-submenu button')].find(
      (b) => b.textContent?.includes("繁體中文")
    )!;
    expect(twOption).toBeTruthy();
    await click(twOption);

    expect(localStorage.getItem(UI_LANGUAGE_KEY)).toBe("zh-TW");
    expect(document.documentElement.lang).toBe("zh-TW");

    expect(element.querySelector(".sidebar-new-conversation")?.getAttribute("aria-label")).toBe("新增對話");
  });
});
