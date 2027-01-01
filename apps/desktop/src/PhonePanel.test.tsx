// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ContextMenuHost } from "./ContextMenu";
import { I18nProvider } from "./i18n";
import { PhonePanel } from "./PhonePanel";
import { noDevice, type DeviceRef } from "./phoneUse";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class { onmessage?: (message: unknown) => void } }));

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
    { platform: "android", id: "usb", name: "USB phone", ready: true, physical: true },
    { platform: "ios", id: "ios-usb", name: "USB iPhone", ready: true, physical: true },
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
    expect([...host.querySelectorAll(".phone-panel-header .review-window-controls button")]
      .map(button => button.getAttribute("aria-label"))).toEqual(["Float panel", "Close sidebar"]);
    expect(host.querySelector('.phone-tabs [aria-label="Device sources"]')).toBeTruthy();
    await act(async () => click("Browser"));
    expect(onBrowser).toHaveBeenCalledOnce();
    expect(host.querySelector("img")).toBeNull();
    // Group by hardware type even when Android phones and emulators are interleaved.
    expect([...host.querySelectorAll(".phone-device-group h3")].map(heading => heading.textContent)).toEqual(["Simulators", "Physical Devices"]);
    expect([...host.querySelectorAll(".phone-device-group")].map(group =>
      [...group.querySelectorAll(".phone-device-platform")].map(section => [
        section.querySelector("h4")?.textContent,
        ...[...section.querySelectorAll("strong")].map(name => name.textContent),
      ])
    )).toEqual([
      [["iOS", "iPad"], ["Android", "Pixel"]],
      [["iOS", "USB iPhone"], ["Android", "USB phone"]],
    ]);
    expect(host.querySelector(".phone-device-text")?.textContent).toBe("iPadiOS 27.0 · Stopped");
    await act(async () => click("Start iPad"));
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "boot", device: { platform: "ios", id: "ipad" } } });
    await act(async () => vi.advanceTimersByTimeAsync(1800));
    expect(host.querySelector("img")?.alt).toBe("iPad");
    expect(host.querySelector('.phone-tabs [aria-label="Device sources"]')).toBeTruthy();
    // iOS has no Back or Recents buttons.
    expect(host.querySelector('[role="toolbar"] button[aria-label="Back"]')).toBeNull();

    await act(async () => click("All devices"));
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "close" } });
    await act(async () => click("Open Pixel"));
    await act(async () => vi.advanceTimersByTimeAsync(200));
    expect(host.querySelector("img")?.alt).toBe("Pixel");
    expect(host.querySelector('[role="toolbar"] button[aria-label="Back"]')).not.toBeNull();
    expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: { type: "frame", previous: undefined, preview: true } });

    const image = host.querySelector("img")!;
    vi.spyOn(image, "getBoundingClientRect").mockReturnValue({ width: 300, height: 600, left: 0, top: 0 } as DOMRect);
    await act(async () => {
      for (let i = 0; i < 6; i++) {
        image.dispatchEvent(new WheelEvent("wheel", { deltaY: 10, clientX: 150, clientY: 300, cancelable: true }));
      }
      await vi.advanceTimersByTimeAsync(40);
    });
    const actions = mock.mock.calls.filter(([, payload]) => (payload as { call?: { type: string } })?.call?.type === "act");
    expect(actions).toHaveLength(1);
    expect(actions[0]?.[1]).toMatchObject({ call: { action: {
      type: "gesture", start: { x: 0.5, y: 0.55 }, end: { x: 0.5, y: 0.45 },
    } } });

    image.setPointerCapture = vi.fn();
    const down = Object.assign(new MouseEvent("pointerdown", { bubbles: true, clientX: 150, clientY: 300 }), {
      pointerId: 1, isPrimary: true,
    });
    await act(async () => { image.dispatchEvent(down); });
    await act(async () => click("Close sidebar"));
    expect(onClose).toHaveBeenCalledOnce();
    await act(async () => root.unmount());
    unmounted = true;
    for (const phase of ["begin", "end"]) {
      expect(mock).toHaveBeenCalledWith("core_phone_use", { taskId: "task", call: {
        type: "act", device: selected, action: { type: "touch", phase, point: { x: 0.5, y: 0.5 } },
      } });
    }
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
    await press("Revoke");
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
    expect(host.querySelectorAll(".phone-device-group")).toHaveLength(1);
    expect(host.querySelector(".phone-device-group h3")?.textContent).toBe("Physical Devices");
    expect([...host.querySelectorAll(".phone-device-platform h4")].map(node => node.textContent)).toEqual(["Android"]);
    expect(host.querySelector(".phone-device-text")?.textContent).toBe("HUAWEI BRE-AL80Android 12.0 · Running");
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

it("streams a drag as live touches and coalesces queued moves", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "ios", id: "00000000-0000-0000-0000-000000000000" };
  let physical = false;
  let releaseBegin = () => {};
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string; action?: { type: string; phase?: string } } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "iPhone", ready: true, physical }], available: true, session: { ...noDevice, selected } };
    if (call.type === "frame") return { image: "YQ==", device: selected, version: "v", width: 200, height: 400, mimeType: "image/jpeg" };
    if (call.action?.phase === "begin") await new Promise<void>(resolve => { releaseBegin = resolve; });
    return { ...noDevice, selected };
  });
  const pointer = (type: string, x: number, y: number) => {
    const event = new MouseEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y });
    Object.assign(event, { pointerId: 1, isPrimary: true });
    host.querySelector("img")!.dispatchEvent(event);
  };
  const touches = () => mock.mock.calls
    .map(([, payload]) => (payload as { call?: { type: string; action?: { type: string } } }).call)
    .filter(call => call?.type === "act")
    .map(call => call!.action);
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="touch-task" onClose={() => {}} /></I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 50)); });
    const image = host.querySelector("img")!;
    Object.defineProperty(image, "naturalWidth", { value: 200 });
    image.setPointerCapture = () => {};
    vi.spyOn(image, "getBoundingClientRect").mockReturnValue({ width: 100, height: 200, left: 0, top: 0 } as DOMRect);

    await act(async () => {
      pointer("pointerdown", 50, 150);
      // The device is still taking the first phase; these moves collapse into the latest one.
      pointer("pointermove", 50, 120);
      pointer("pointermove", 50, 100);
      pointer("pointermove", 50, 80);
      pointer("pointerup", 50, 60);
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    expect(touches()).toEqual([{ type: "touch", phase: "begin", point: { x: 0.5, y: 0.75 } }]);
    await act(async () => { releaseBegin(); await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(touches()).toEqual([
      { type: "touch", phase: "begin", point: { x: 0.5, y: 0.75 } },
      { type: "touch", phase: "move", point: { x: 0.5, y: 0.4 } },
      { type: "touch", phase: "end", point: { x: 0.5, y: 0.3 } },
    ]);

    // A connected iPhone takes the drag as one gesture when it is released.
    physical = true;
    mock.mockClear();
    // Coming back to the window reads the devices again.
    await act(async () => { window.dispatchEvent(new Event("focus")); await new Promise(resolve => setTimeout(resolve, 0)); });
    await act(async () => {
      pointer("pointerdown", 50, 150);
      pointer("pointermove", 50, 100);
      pointer("pointerup", 50, 60);
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    expect(touches()).toEqual([{ type: "gesture", start: { x: 0.5, y: 0.75 }, end: { x: 0.5, y: 0.3 } }]);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("shows the H.264 preview on a canvas and falls back to still frames when video fails", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("VideoDecoder", class {});
  vi.stubGlobal("EncodedVideoChunk", class {});
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "android", id: "emulator-5554" };
  let rejectVideo = (_: string) => {};
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (command, payload) => {
    if (command === "core_phone_video") return new Promise((_, reject) => { rejectVideo = reject; });
    if (command === "core_phone_watch" || command === "core_unsubscribe") return undefined;
    const call = (payload as { call: { type: string } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "Pixel", ready: true }], available: true, session: { ...noDevice, selected } };
    return { ...noDevice, selected };
  });
  const commands = () => mock.mock.calls.map(([command]) => command);
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="video-task" onClose={() => {}} /></I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(commands()).toContain("core_phone_video");
    expect(commands()).not.toContain("core_phone_watch");
    // The canvas waits for its first decoded picture behind the loading status.
    expect(host.querySelector<HTMLCanvasElement>("canvas")?.style.display).toBe("none");
    expect(host.querySelector(".phone-frame-screen")).not.toBeNull();

    await act(async () => { rejectVideo("Screen recording is unavailable on this device."); await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(host.querySelector("canvas")).toBeNull();
    expect(commands()).toContain("core_phone_watch");
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("resumes a warm iOS preview while device enumeration is pending", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("VideoDecoder", class {});
  vi.stubGlobal("EncodedVideoChunk", class {});
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "ios", id: "53F097FD-9299-4B6A-AEE1-52F0EEF06B7B" };
  const session = { ...noDevice, selected, previewReady: true };
  let finishList = () => {};
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (command, payload) => {
    if (command !== "core_phone_use") return undefined;
    const { call } = payload as { call: { type: string } };
    if (call.type === "status") return session;
    if (call.type === "list") {
      await new Promise<void>(resolve => { finishList = resolve; });
      return { devices: [{ ...selected, name: "iPhone", ready: true }], available: true, session };
    }
    return {};
  });
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="warm" onClose={() => {}} /></I18nProvider>));
    const subscriptions = () => mock.mock.calls.filter(([command]) => command === "core_phone_video");
    expect(subscriptions()).toHaveLength(1);
    await act(async () => finishList());
    expect(subscriptions()).toHaveLength(1);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("sends editing keys to the device and says when input is skipped", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected: DeviceRef = { platform: "android", id: "emulator-5554" };
  let hold = false;
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "Pixel", ready: true }], available: true, session: { ...noDevice, selected } };
    if (call.type === "frame") return { image: "YQ==", device: selected, version: "v", width: 200, height: 400, mimeType: "image/jpeg" };
    if (call.type === "act" && hold) await new Promise(() => {});
    return { ...noDevice, selected };
  });
  const actions = () => mock.mock.calls
    .map(([, payload]) => (payload as { call?: { type: string; action?: unknown } }).call)
    .filter(call => call?.type === "act").map(call => call!.action);
  const key = (init: KeyboardEventInit) => host.querySelector("textarea")!.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="keys-task" onClose={() => {}} /></I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 50)); });
    const field = host.querySelector("textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, "ab");
      field.dispatchEvent(new Event("input", { bubbles: true }));
      // Typed text reaches the device before the key that follows it.
      key({ key: "Backspace" });
      key({ key: "ArrowLeft" });
      key({ key: "Tab", shiftKey: true });
      key({ key: "a", metaKey: true });
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    expect(actions()).toEqual([
      { type: "text", text: "ab" },
      { type: "key", key: "backspace" },
      { type: "key", key: "left" },
    ]);

    hold = true;
    await act(async () => {
      for (let index = 0; index < 10; index++) key({ key: "Delete" });
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    expect(host.querySelector(".phone-panel-error")?.textContent).toContain("still busy");
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  }
});

it("explains powering off, uses its own device labels and lets a failure be closed", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
  const host = document.createElement("div");
  document.body.append(host);
  const selected: DeviceRef = { platform: "ios", id: "00000000-0000-0000-0000-000000000001" };
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string } }).call;
    if (call.type === "list") return { devices: [{ ...selected, name: "iPhone", ready: true }], available: true, session: { ...noDevice, selected } };
    if (call.type === "frame") return { image: "YQ==", device: selected, version: "v", width: 200, height: 400, mimeType: "image/jpeg" };
    if (call.type === "act") throw new Error("The simulator did not respond.");
    return { ...noDevice, selected };
  });
  const root = createRoot(host);
  try {
    await act(async () => root.render(<I18nProvider language="en"><ContextMenuHost /><PhonePanel taskId="stop-task" onClose={() => {}} /></I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 50)); });
    expect(host.querySelector('.phone-host')).toBeNull();
    expect(host.querySelector('[aria-label="Open another device"] svg')).not.toBeNull();
    expect(host.textContent).not.toContain("＋");

    await act(async () => (host.querySelector('[aria-label="Device actions"]') as HTMLButtonElement).click());
    const stop = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(item => item.textContent?.startsWith("Power off"))!;
    await act(async () => stop.click());
    expect(document.querySelector(".app-dialog")?.textContent).toContain("Its data and installed apps are kept");
    await act(async () => (document.querySelector(".app-dialog footer button") as HTMLButtonElement).click());

    await act(async () => {
      (host.querySelector('[aria-label="Home"]') as HTMLButtonElement).click();
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    const failure = host.querySelector(".phone-panel-error")!;
    expect(failure.textContent).toContain("couldn’t complete");
    await act(async () => (failure.querySelector('[aria-label="Close"]') as HTMLButtonElement).click());
    expect(host.querySelector(".phone-panel-error")).toBeNull();
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  }
});

it("reads the device inventory only when something may have changed", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  let hidden = false;
  const visibility = vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  let session = { ...noDevice };
  const mock = vi.mocked(invoke);
  mock.mockReset();
  mock.mockImplementation(async (command, payload) => {
    if (command !== "core_phone_use") return undefined;
    const { call } = payload as { call: { type: string; enabled?: boolean } };
    if (call.type === "status") return session;
    if (call.type === "list") return { devices: [{ platform: "android", id: "emulator-5554", name: "Pixel", ready: true }], available: true, session };
    return {};
  });
  const calls = (type: string) => mock.mock.calls.filter(([, payload]) => (payload as { call?: { type: string } })?.call?.type === type).length;
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="inventory" onClose={() => {}} /></I18nProvider>));
    expect(calls("list")).toBe(1);
    // The cheap session read runs often; an unchanged session does not scan devices.
    await act(async () => vi.advanceTimersByTimeAsync(4100));
    expect(calls("status")).toBeGreaterThanOrEqual(2);
    expect(calls("list")).toBe(1);
    // Devices started outside the app still show up on a slow timer.
    await act(async () => vi.advanceTimersByTimeAsync(2000));
    expect(calls("list")).toBe(2);

    // A session changed elsewhere, for example by the Agent, reads the inventory at once.
    session = { ...session, agentOpen: 1 };
    await act(async () => vi.advanceTimersByTimeAsync(2000));
    expect(calls("list")).toBe(3);

    expect(host.querySelector('[role="switch"]')).toBeNull();
    expect(calls("allowAgent")).toBe(0);
    session = { ...session, agentActive: true };
    await act(async () => vi.advanceTimersByTimeAsync(2000));
    expect(calls("list")).toBe(4);

    // Nothing is read while the window is hidden.
    hidden = true;
    const before = mock.mock.calls.length;
    await act(async () => vi.advanceTimersByTimeAsync(60000));
    expect(mock.mock.calls.length).toBe(before);
    hidden = false;
    await act(async () => { document.dispatchEvent(new Event("visibilitychange")); await vi.advanceTimersByTimeAsync(0); });
    expect(calls("list")).toBe(5);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("keeps manual input available until an Agent uses the device and restores it after the turn", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const selected = { platform: "android", id: "emulator-5554" } as const;
  const session = { ...noDevice, selected };
  vi.mocked(invoke).mockImplementation(async (_, payload) => {
    const { call } = payload as { call: { type: string; enabled?: boolean } };
    if (call.type === "list") return { devices: [{ ...selected, name: "Pixel", ready: true }], available: true, session: { ...session } };
    if (call.type === "manual") session.manual = !!call.enabled;
    if (call.type === "frame") return { device: selected, image: "YQ==", width: 100, height: 200 };
    return { ...session };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel taskId="control" onClose={() => {}} /></I18nProvider>));
    const home = () => host.querySelector<HTMLButtonElement>('.phone-rail [aria-label="Home"]')!;
    const control = () => host.querySelector<HTMLButtonElement>(".phone-panel-access button");
    expect(home().disabled).toBe(false);
    expect(control()).toBeNull();
    session.agentActive = true;
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    expect(home().disabled).toBe(true);
    expect(control()?.textContent).toBe("Take control");
    await act(async () => control()!.click());
    expect(home().disabled).toBe(false);
    await act(async () => control()!.click());
    expect(home().disabled).toBe(true);
    session.agentActive = false;
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    expect(control()).toBeNull();
    expect(home().disabled).toBe(false);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});
