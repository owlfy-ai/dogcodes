// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ContextMenuHost } from "./ContextMenu";
import { I18nProvider } from "./i18n";
import { PhonePanel } from "./PhonePanel";
import { noDevice, type DeviceRef } from "./phoneUse";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("previews the selected simulator and stops capturing when the panel closes", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const onClose = vi.fn();
  const onBrowser = vi.fn();
  const onWorkspaceTab = vi.fn();
  const devices = [
    { platform: "ios", id: "ipad", name: "iPad", ready: false, version: "iOS 27.0" },
    { platform: "android", id: "emulator-5554", name: "Pixel", ready: true },
  ];
  let selected: DeviceRef | null = null;
  const mock = vi.mocked(invoke);
  mock.mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string; device?: DeviceRef } }).call;
    if (call.type === "list") return { devices, available: true, session: { ...noDevice, selected } };
    if (call.type === "close") {
      selected = null;
      return { ...noDevice, selected };
    }
    if (call.type === "select" || call.type === "boot") {
      selected = call.device ?? null;
      if (call.type === "boot") devices[0]!.ready = true;
      return { ...noDevice, selected };
    }
    return { image: "YQ==", device: selected, version: "first", width: 200, height: 400 };
  });
  const click = (label: string) => [...host.querySelectorAll("button")].find(
    button => (button.getAttribute("aria-label") ?? button.textContent) === label,
  )?.click();
  let unmounted = false;
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="task" onClose={onClose} onBrowser={onBrowser} onWorkspaceTab={onWorkspaceTab} /></I18nProvider>));
    expect(host.querySelector('[role="tab"][aria-selected="true"]')?.getAttribute("aria-label")).toBe("Device");
    await act(async () => click("Browser"));
    expect(onBrowser).toHaveBeenCalledOnce();
    expect(host.querySelector("img")).toBeNull();
    // Devices are listed by platform with their release and state.
    expect([...host.querySelectorAll(".phone-device-group h3")].map(heading => heading.textContent)).toEqual(["iOS Simulators", "Android Devices"]);
    expect(host.querySelector(".phone-device-text")?.textContent).toBe("iPadiOS 27.0 · Stopped");
    await act(async () => click("Start iPad"));
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "boot", device: { platform: "ios", id: "ipad" } } });
    await act(async () => vi.advanceTimersByTimeAsync(1800));
    expect(host.querySelector("img")?.alt).toBe("iPad");
    // iOS has no Back or Recents buttons.
    expect(host.querySelector('[role="toolbar"] button[aria-label="Back"]')).toBeNull();

    await act(async () => click("All devices"));
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "close" } });
    await act(async () => click("Open Pixel"));
    await act(async () => vi.advanceTimersByTimeAsync(200));
    expect(host.querySelector("img")?.alt).toBe("Pixel");
    expect(host.querySelector('[role="toolbar"] button[aria-label="Back"]')).not.toBeNull();
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "frame", previous: undefined, preview: true } });

    await act(async () => click("Hide device panel"));
    expect(onClose).toHaveBeenCalledOnce();
    await act(async () => root.unmount());
    unmounted = true;
    const before = mock.mock.calls.length;
    await vi.advanceTimersByTimeAsync(5000);
    expect(mock).toHaveBeenCalledTimes(before);
  } finally {
    if (!unmounted) await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("changes the text size and location from the device tools", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) { this.open = false; };
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "android", id: "emulator-5554" };
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "Pixel", ready: true }], available: true, session: { ...noDevice, selected } };
    if (call.type === "frame") return { image: "YQ==", device: selected, version: "v", width: 200, height: 400, mimeType: "image/png" };
    if (call.type === "settings") return { appearance: "light", textSize: "large", reduceMotion: true, network: false };
    return { ...noDevice, selected };
  });
  // A menu item's name is its label span; a ✓ beside it marks the current value.
  const item = (label: string) => [...document.querySelectorAll("button")].find(
    button => (button.getAttribute("aria-label") ?? button.querySelector("span")?.textContent ?? button.textContent) === label,
  )!;
  const press = (label: string) => act(async () => item(label).click());
  const acted = (action: object) => expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "tools-task", call: { type: "act", action, device: selected } });
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="tools-task" onClose={() => {}} /><ContextMenuHost /></I18nProvider>));
    await press("Device tools");
    await press("Text size");
    expect(item("Large").textContent).toBe("Large✓");
    expect(item("Default").textContent).toBe("Default");
    await press("Default");
    acted({ type: "textSize", size: "default" });

    // Only the settings this Android emulator reported are offered.
    await press("Device tools");
    await press("Accessibility");
    expect([...document.querySelectorAll('[role="menuitem"]')].map(button => button.textContent)).toEqual(["Reduce motion✓", "Network"]);
    await press("Network");
    acted({ type: "setting", setting: "network", enabled: true });

    await press("Device tools");
    expect(document.body.textContent).not.toContain("Send notification");
    await press("Change app permission…");
    const app = document.querySelector<HTMLInputElement>('input[aria-label="App ID"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(app, "com.example.app");
      app.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const options = [...document.querySelectorAll<HTMLOptionElement>('select[aria-label="Permission"] option')].map(option => option.value);
    expect(options).toContain("notifications");
    expect(options).not.toContain("faceid");
    const choose = (label: string, value: string) => act(async () => {
      const select = document.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`)!;
      select.value = value;
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await choose("Permission", "location");
    await choose("Change", "revoke");
    await press("Change app permission");
    acted({ type: "permission", app: "com.example.app", permission: "location", decision: "revoke" });

    await press("Device tools");
    await press("Set location…");
    const input = document.querySelector<HTMLInputElement>('input[aria-label="Set location"]')!;
    const type = (value: string) => act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await type("north pole");
    await press("Set location");
    expect(document.body.textContent).toContain("Enter a latitude and longitude");
    await type("25.033, 121.5654");
    await press("Set location");
    acted({ type: "location", latitude: 25.033, longitude: 121.5654 });
    expect(document.querySelector('input[aria-label="Set location"]')).toBeNull();
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("saves a screenshot through the raw attachment export", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "ios", id: "00000000-0000-0000-0000-000000000000" };
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (command, payload) => {
    if (command === "core_export_attachment") return true;
    const call = (payload as { call: { type: string } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "iPhone", ready: true }], available: true, session: { ...noDevice, selected } };
    if (call.type === "frame") return { image: "YQ==", device: selected, version: "v", width: 200, height: 400, mimeType: "image/png" };
    return { ...noDevice, selected };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="screenshot-task" onClose={() => {}} /></I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 50)); });
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Save screenshot"]')!.click());
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(mock).toHaveBeenCalledWith("core_export_attachment", new Uint8Array([97]), { headers: { "x-dogcodes-file-name": btoa("ios-screen.png") } });
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("keeps its list while hidden behind another tab, without listing again", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const devices = [{ platform: "android", id: "emulator-5554", name: "Pixel", ready: false }];
  const mock = vi.mocked(invoke);
  mock.mockImplementation(async () => ({ devices, available: true, session: noDevice }));
  const root = createRoot(host);
  const panel = (visible: boolean) => <I18nProvider language="en"><PhonePanel taskId="hidden-task" visible={visible} onClose={() => {}} /></I18nProvider>;
  try {
    await act(async () => root.render(panel(true)));
    await act(async () => root.render(panel(false)));
    const aside = host.querySelector("aside")!;
    expect(aside.hidden).toBe(true);
    const listings = mock.mock.calls.length;
    await act(async () => vi.advanceTimersByTimeAsync(10000));
    expect(mock.mock.calls.length).toBe(listings);
    // The same page elements come back, so nothing is removed from the page and redrawn.
    await act(async () => root.render(panel(true)));
    expect(host.querySelector("aside")).toBe(aside);
    expect(aside.hidden).toBe(false);
    expect(host.querySelector(".loading-skeleton")).toBeNull();
    expect(host.querySelector(".phone-device-text strong")?.textContent).toBe("Pixel");
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  }
});

it("lists a connected phone as a physical Android device that cannot be stopped", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const phone = { platform: "android", id: "4GJBB24C19038725" } as const;
  const devices = [{ ...phone, name: "HUAWEI BRE-AL80", ready: true, physical: true, version: "Android 12.0" }];
  let session = noDevice;
  vi.mocked(invoke).mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string; device?: DeviceRef } }).call;
    if (call.type === "select") session = { ...noDevice, selected: call.device! };
    if (call.type === "list") return { devices, available: true, session };
    if (call.type === "screenshot") return { image: "YQ==", device: phone, version: "first", width: 200, height: 400 };
    return session;
  });
  const root = createRoot(host);
  try {
    await act(async () => root.render(<I18nProvider language="en"><ContextMenuHost /><PhonePanel taskId="phone-task" onClose={() => {}} /></I18nProvider>));
    expect(host.querySelector(".phone-device-group h3")?.textContent).toBe("Android Devices");
    expect(host.querySelector(".phone-device-text")?.textContent).toBe("HUAWEI BRE-AL80Android 12.0 · Physical · Running");
    await act(async () => (host.querySelector(".phone-device-row button") as HTMLButtonElement).click());
    await act(async () => (host.querySelector('[aria-label="Device actions"]') as HTMLButtonElement).click());
    const items = [...document.querySelectorAll('[role="menuitem"]')].map(item => item.textContent);
    expect(items).toContain("Lock screen");
    expect(items.some(item => item?.startsWith("Power off"))).toBe(false);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  }
});

it("starts a stopped device while the Agent may control devices", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const devices = [{ platform: "ios", id: "53F097FD-9299-4B6A-AEE1-52F0EEF06B7B", name: "iPhone 17", ready: false, version: "iOS 27.0" }];
  const calls: string[] = [];
  vi.mocked(invoke).mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string } }).call;
    calls.push(call.type);
    if (call.type === "list") return { devices, available: true, session: { ...noDevice, agentEnabled: true } };
    return { ...noDevice, agentEnabled: true };
  });
  const root = createRoot(host);
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="agent-task" onClose={() => {}} /></I18nProvider>));
    const start = host.querySelector<HTMLButtonElement>('.phone-device-row button[aria-label="Start iPhone 17"]')!;
    expect(start.disabled).toBe(false);
    await act(async () => start.click());
    expect(calls).toContain("boot");
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  }
});
