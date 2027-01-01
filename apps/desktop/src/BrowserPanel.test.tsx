// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { Menu } from "@tauri-apps/api/menu";
import { BrowserPanel } from "./BrowserPanel";
import { I18nProvider } from "./i18n";

vi.mock("@tauri-apps/api/menu", () => ({ Menu: { new: vi.fn() } }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("opens for a page created by the agent and keeps the same frame through takeover", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const onAgentOpen = vi.fn();
  const createObjectURL = vi.fn(() => "blob:fixture-frame");
  const revokeObjectURL = vi.fn();
  vi.stubGlobal("URL", class extends URL {
    static createObjectURL = createObjectURL;
    static revokeObjectURL = revokeObjectURL;
  });
  let manual = false;
  vi.mocked(invoke).mockImplementation(async (_name, args) => {
    if (_name === "core_browser_frame") {
      const header = new TextEncoder().encode(JSON.stringify({ open: true, manual, title: "Fixture", sequence: 7 }) + "\n");
      return new Uint8Array([...header, 255, 216, 255, 217]).buffer;
    }
    const { call } = args as { call: { type: string } };
    if (call.type === "takeover") manual = true;
    if (call.type === "release") manual = false;
    return { open: true, manual, url: "http://localhost:3000", title: "Fixture" };
  });
  const render = (open: boolean) => act(async () => root.render(
    <I18nProvider language="en"><BrowserPanel taskId="task" open={open} running
      onAgentOpen={onAgentOpen} onHide={() => {}} /></I18nProvider>,
  ));
  const click = (text: string) => act(async () => {
    const button = Array.from(host.querySelectorAll("button")).find(item => item.getAttribute("aria-label") === text || item.textContent === text);
    expect(button).toBeDefined();
    button?.click();
  });
  try {
    await render(false);
    expect(onAgentOpen).toHaveBeenCalledWith("task");
    await render(true);
    expect(host.querySelector("img")?.alt).toBe("Fixture");
    expect(createObjectURL).toHaveBeenCalledWith(expect.objectContaining({ size: 4, type: "image/jpeg" }));
    expect(host.querySelector("textarea")).toBeNull();

    await click("Take control");
    expect(host.querySelector("img")?.src).toContain("fixture-frame");
    expect(host.querySelector("textarea")).not.toBeNull();
    expect(invoke).toHaveBeenCalledWith("core_browser_use", { taskId: "task", call: { type: "takeover" } });

    await click("Return to Agent");
    expect(host.querySelector("textarea")).toBeNull();
    expect(invoke).toHaveBeenCalledWith("core_browser_use", { taskId: "task", call: { type: "release" } });
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("keeps the browser in the workspace tabs and attaches picked elements to the composer", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const onAttach = vi.fn();
  const onWorkspaceTab = vi.fn();
  vi.mocked(invoke).mockImplementation(async (_name, args) => {
    const call = _name === "core_browser_frame" ? { type: "frame" } : (args as { call: { type: string } }).call;
    if (call.type === "profiles") return { profiles: [] };
    if (call.type === "inspect_point") {
      return {label:"button#submit",bounds:{x:0.1,y:0.2,width:0.5,height:0.25}};
    }
    if (call.type === "annotate") {
      return { url: "https://example.invalid", title: "Fixture", selector: "#submit", html: "<button>Submit</button>", image: "YQ==" };
    }
    return { open: true, manual: false, url: "https://example.invalid", title: "Fixture", image: "YQ==" };
  });
  const click = (text: string) => act(async () => {
    const button = Array.from(host.querySelectorAll("button")).find(item => item.getAttribute("aria-label") === text || item.textContent === text);
    expect(button).toBeDefined();
    button?.click();
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}}
        onAttach={onAttach} onWorkspaceTab={onWorkspaceTab} />
    </I18nProvider>));
    const browser = host.querySelector(".browser-panel");
    expect(browser?.querySelector('[role="tab"][aria-selected="true"]')?.getAttribute("aria-label")).toBe("Browser");
    const workspaceTab = browser?.querySelector('[role="tab"]:not([aria-selected="true"])') as HTMLButtonElement;
    await act(async () => workspaceTab.click());
    expect(onWorkspaceTab).toHaveBeenCalledWith("changes");

    await click("Pick element");
    const image = browser!.querySelector(".browser-canvas img")!;
    vi.spyOn(image, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 120));
    await act(async () => { image.dispatchEvent(new MouseEvent("pointermove", { bubbles: true, clientX: 100, clientY: 60 })); });
    expect(browser!.querySelector(".browser-target")?.textContent).toBe("button#submit");
    expect(browser!.querySelector<HTMLElement>(".browser-selection")!.style.width).toBe("50%");
    expect(vi.mocked(invoke).mock.calls.some(([, args]) => (args as {call?:{type:string}}).call?.type==="annotate")).toBe(false);
    await act(async () => { image.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: 100, clientY: 60 })); });
    expect(invoke).toHaveBeenCalledWith("core_browser_use", { taskId: "task", call: { type: "annotate", start: { x: 0.5, y: 0.5 }, end: undefined } });
    await click("Attach to composer");
    expect(onAttach.mock.calls[0]?.[0].map((file: File) => file.name))
      .toEqual(["browser-context.txt", "browser-selection.jpg"]);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("does not click the page when a region selection ends under user control", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (_name, args) => {
    const call = _name === "core_browser_frame" ? { type: "frame" } : (args as { call: { type: string } }).call;
    if (call.type === "profiles") return { profiles: [] };
    if (call.type === "annotate") return { url: "https://example.invalid", title: "Fixture", region: { x: 0, y: 0, width: 50, height: 30 } };
    return { open: true, manual: true, url: "https://example.invalid", title: "Fixture", image: "YQ==" };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    await act(async () => {
      Array.from(host.querySelectorAll("button")).find(item => item.getAttribute("aria-label") === "Pick element")?.click();
    });
    await act(async () => {
      host.querySelector<HTMLButtonElement>('[aria-label="Mark area"]')!.click();
    });
    expect(host.querySelector(".browser-picker [role=toolbar]")).toBeNull();
    expect(host.querySelector('[aria-label="Pick element"] + [aria-label="Mark area"]')?.getAttribute("aria-pressed")).toBe("true");
    let image = host.querySelector(".browser-canvas img") as HTMLImageElement;
    vi.spyOn(image, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
    image.setPointerCapture = vi.fn();
    const pointer = (type: string, x: number, y: number) => act(async () => {
      image.dispatchEvent(new MouseEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y }));
    });
    await pointer("pointerdown", 20, 10);
    await pointer("pointermove", 120, 60);
    await pointer("pointerup", 120, 60);
    // The browser fires a click after the pointer is released.
    await pointer("click", 120, 60);
    const calls = vi.mocked(invoke).mock.calls.map(([, args]) => (args as { call: { type: string } }).call);
    expect(calls).toContainEqual({ type: "annotate", start: { x: 0.1, y: 0.1 }, end: { x: 0.6, y: 0.6 } });
    expect(calls.some(call => call?.type === "click" || call?.type === "pointer")).toBe(false);

    // Selection stays active until explicitly closed.
    expect(host.querySelector(".browser-annotation")).toBeTruthy();
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Mark area"]')!.click());
    const normal = host.querySelector(".browser-canvas img") as HTMLImageElement;
    normal.setPointerCapture = vi.fn();
    vi.spyOn(normal, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
    image = normal;
    // A later plain click under user control still reaches the page.
    await pointer("pointerdown", 40, 20);
    await pointer("pointermove", 60, 40);
    await pointer("pointerup", 60, 40);
    await pointer("click", 60, 40);
    await act(async () => {
      for (let i = 0; i < 10; ++i) {
        image.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaX: -2, deltaY: 6 }));
      }
    });
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
    const actions = vi.mocked(invoke).mock.calls.map(([, args]) => (args as { call?: { type: string } }).call);
    expect(actions.filter(call => call?.type === "scroll")).toEqual([
      expect.objectContaining({ deltaX: -20, delta: 60 }),
    ]);
    expect(actions.filter(call => call?.type === "pointer")).toEqual([
      expect.objectContaining({ phase: "down", x: 0.2, y: 0.2 }),
      expect.objectContaining({ phase: "move", x: 0.3, y: 0.4 }),
      expect.objectContaining({ phase: "up", x: 0.3, y: 0.4 }),
    ]);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("exports a non-ASCII file name through the header", async () => {
  const { exportAttachment } = await import("./attachmentExport");
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockResolvedValue(true);
  await expect(exportAttachment("录屏.webm", new Uint8Array([7]))).resolves.toBe(true);
  const [, body, options] = vi.mocked(invoke).mock.calls[0]!;
  expect(body).toEqual(new Uint8Array([7]));
  const header = (options as { headers: Record<string, string> }).headers["x-dogcodes-file-name"]!;
  expect(new TextDecoder().decode(Uint8Array.from(atob(header), char => char.charCodeAt(0)))).toBe("录屏.webm");
});

it("only suggests loopback origins from this conversation and drops paths and tokens", async () => {
  const { localServers } = await import("./PreviewDock");
  expect(localServers([
    { taskId: "other", text: "http://localhost:8080" },
    { taskId: "task", text: "http://localhost:3000/private?token=abc http://localhost:3000/ http://localhost:3000.fake.net" },
    { taskId: "task", text: "http://0.0.0.0:5173/ http://localhost:99999/ https://example.org" },
  ], "task")).toEqual(["http://localhost:5173","http://localhost:3000"]);
});

it("scopes page search to the controlled tab and closes it without releasing control", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (name, args) => {
    if (name === "core_browser_frame") return { open: true, manual: true, tab: "active", image: "data:image/jpeg;base64,YQ==" };
    const { call } = args as { call: { type: string } };
    return call.type === "find" ? { found: true } : { profiles: [] };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    await act(async () => {
      host.querySelector("textarea")!.dispatchEvent(new KeyboardEvent("keydown", { key: "f", ctrlKey: true, bubbles: true }));
    });
    const field = host.querySelector<HTMLInputElement>('input[type="search"]')!;
    expect(field).toBeTruthy();
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, "Sample");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", shiftKey: true, bubbles: true }));
    });
    expect(invoke).toHaveBeenCalledWith("core_browser_use", {
      taskId: "task", call: { type: "find", expectedTab: "active", text: "Sample", backwards: true },
    });
    await act(async () => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(host.querySelector('input[type="search"]')).toBeNull();
    expect(host.querySelector("textarea")).not.toBeNull();
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("offers engine setup when missing and refreshes when preferences change", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  const root = createRoot(host);
  let available = false;
  vi.mocked(invoke).mockClear().mockImplementation(async (name, args) => {
    if (name === "core_browser_frame") return { open: false };
    if ((args as { call: { type: string } }).call.type === "dependencies") return { available };
    return { profiles: [] };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    expect(host.querySelector(".review-empty-actions button")?.textContent).toBe("Browser engine");
    expect(vi.mocked(invoke).mock.calls.some(([name]) => name === "core_browser_component")).toBe(false);
    available = true;
    await act(async () => { window.dispatchEvent(new Event("browser-component-changed")); });
    expect(host.textContent).toContain("No page open");
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});

it("gives page dialogs their own buttons, leaves Escape to the page and searches from the address bar", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  let dialog: { type: string; message: string } | undefined = { type: "alert", message: "Saved" };
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (name, args) => {
    if (name === "core_browser_frame") {
      return { open: true, manual: true, tab: "active", url: "http://localhost:3000/a", image: "data:image/jpeg;base64,YQ==", dialog };
    }
    const { call } = args as { call: { type: string } };
    if (call.type === "dialog") dialog = undefined;
    return call.type === "profiles" ? { profiles: [] } : { open: true, manual: true, tab: "active", url: "http://localhost:3000/a" };
  });
  const dialogButtons = () => Array.from(document.querySelectorAll(".app-dialog footer button")).map(button => button.textContent);
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
  const wait = () => act(async () => { await new Promise(resolve => setTimeout(resolve, 30)); });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    await wait();
    expect(document.body.textContent).toContain("localhost:3000 says");
    expect(dialogButtons()).toEqual(["Confirm"]);

    dialog = { type: "beforeunload", message: "" };
    await wait();
    expect(document.body.textContent).toContain("Leave this page?");
    expect(dialogButtons()).toEqual(["Stay", "Leave"]);
    dialog = undefined;
    await wait();

    vi.mocked(invoke).mockClear();
    await act(async () => {
      host.querySelector("textarea")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    const calls = vi.mocked(invoke).mock.calls.map(([, payload]) => (payload as { call?: { type: string; key?: string } }).call).filter(Boolean);
    expect(calls).toContainEqual(expect.objectContaining({ type: "key", key: "Escape" }));
    expect(calls.map(call => call!.type)).not.toContain("release");

    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Browser page"]')!.click());
    // Fitted viewports cannot rotate.
    expect(host.querySelector<HTMLButtonElement>("button[aria-label='Rotate']")?.disabled).toBe(true);

    const address = host.querySelector<HTMLInputElement>("input[aria-label='Page address']")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(address, "react hooks");
      address.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => { address.form!.requestSubmit(); await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(invoke).toHaveBeenCalledWith("core_browser_use", expect.objectContaining({
      call: expect.objectContaining({ type: "navigate", url: "https://www.bing.com/search?q=react%20hooks" }),
    }));
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("explains the tab limit, keeps screenshots in the toolbar and lets a failure be closed", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const tabs = [{ id: "a", title: "A" }, { id: "b", title: "B" }, { id: "c", title: "C" }];
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (name, args) => {
    if (name === "core_browser_frame") return { open: true, manual: true, tab: "active", tabs, url: "http://localhost:3000", image: "data:image/jpeg;base64,YQ==" };
    const { call } = args as { call: { type: string } };
    if (call.type === "screenshot") throw new Error("The page is not ready.");
    return { profiles: [] };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 30)); });
    const newTab = host.querySelector<HTMLButtonElement>('[aria-label="New tab"]')!;
    const tabStrip = host.querySelector(".browser-panel > .browser-panel-header + .preview-tabs");
    expect(tabStrip?.querySelector('[role="tablist"]')).toBeTruthy();
    expect(tabStrip?.contains(newTab)).toBe(true);
    expect(tabStrip?.nextElementSibling).toBe(host.querySelector(".browser-toolbar"));
    expect(newTab.disabled).toBe(true);
    expect(newTab.dataset.tooltip).toBe("Up to 4 tabs. Close one to open another.");
    expect([...host.querySelectorAll(".browser-panel-header .review-window-controls button")]
      .map(button => button.getAttribute("aria-label"))).toEqual(["Float panel", "Close sidebar"]);
    expect(host.querySelector('.browser-panel-header [aria-label="Browser access for Agent"]')).toBeNull();
    expect(host.querySelector('[role=combobox][aria-label="Zoom"]')).toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Browser page"]')!.click());
    expect(host.querySelector('[role=combobox][aria-label="Zoom"]')).not.toBeNull();

    await act(async () => {
      host.querySelector<HTMLButtonElement>('[aria-label="Save screenshot"]')!.click();
      await new Promise(resolve => setTimeout(resolve, 0));
    });
    const failure = host.querySelector(".browser-feedback")!;
    expect(failure.textContent).toContain("couldn’t complete");
    await act(async () => failure.querySelector<HTMLButtonElement>('[aria-label="Close"]')!.click());
    expect(host.querySelector(".browser-feedback")).toBeNull();
  } finally {
    await act(async () => root.unmount());
    host.remove();
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});

it("gates local manual controls through download and installation, leaving agent pages untouched", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  const root = createRoot(host);
  let phase = "downloading";
  let agent = true;
  const actions: string[] = [];
  vi.mocked(invoke).mockClear().mockImplementation(async (name, args) => {
    if (name === "core_cef_status") return { phase, received: 10, total: 40 };
    const type = name === "core_browser_frame" ? "frame" : (args as { call: { type: string } }).call.type;
    actions.push(type);
    if (type === "new_tab") agent = false;
    if (type === "profiles") return { profiles: [] };
    return { open: agent, manual: false, tab: agent ? "original" : "next", available: true };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    expect(host.querySelector("progress")?.position).toBe(0.25);
    expect(host.querySelector(".browser-address")).toBeNull();
    expect(actions).not.toContain("frame");
    phase = "installing";
    await act(async () => { await vi.advanceTimersByTimeAsync(400); });
    expect(host.querySelector(".browser-address")).toBeNull();
    phase = "ready";
    await act(async () => { await vi.advanceTimersByTimeAsync(400); });
    expect(host.textContent).toContain("previous browser");
    expect(host.querySelector(".browser-control")).toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>(".browser-engine-wait button")!.click());
    expect(host.querySelector(".browser-address")).toBeTruthy();
    expect(actions).not.toContain("close");
    expect(actions).not.toContain("takeover");
  } finally {
    await act(async () => root.unmount());
    visibility.mockRestore();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("keeps the native surface through menu, focus and picker changes without fetching frames", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const bounds = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 500, 400));
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const page = { open: true, embedded: true, tab: "one", url: "http://localhost" };
  const popup = vi.fn();
  const close = vi.fn();
  vi.mocked(Menu.new).mockResolvedValue({ popup, close } as unknown as Menu);
  let visible = true;
  vi.mocked(invoke).mockReset().mockImplementation(async (name, args) => {
    if (name === "core_cef_status") return { phase: "ready" };
    if (name === "core_cef_layout") return visible;
    const type = (args as { call?: { type: string } }).call?.type;
    if (type === "picker_read") return null;
    if (type === "profiles") return { profiles: [] };
    return page;
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    const viewport = host.querySelector(".browser-viewport")!;
    expect(viewport.querySelector("img")).toBeNull();
    expect(host.querySelector('[aria-label="Save screenshot"]')).not.toBeNull();
    await act(async () => {
      host.querySelector<HTMLButtonElement>('[aria-label="Page actions"]')!.click();
      await vi.dynamicImportSettled();
    });
    expect(popup).toHaveBeenCalledOnce();
    expect(close).toHaveBeenCalledOnce();
    const recordAction = () => vi.mocked(Menu.new).mock.calls.at(-1)?.[0]?.items?.find(
      item => "text" in item && item.text === "Record"
    ) as { action: () => void } | undefined;
    const items = vi.mocked(Menu.new).mock.calls.at(-1)?.[0]?.items;
    expect(items).not.toContainEqual(expect.objectContaining({ text: "Browser access for Agent" }));
    expect(items).toContainEqual(expect.objectContaining({ text: "Browser engine" }));
    expect(recordAction()).toBeDefined();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    await act(async () => {
      window.dispatchEvent(new Event("blur"));
      await vi.advanceTimersByTimeAsync(2300);
    });
    visible = false;
    await act(async () => {
      host.querySelector<HTMLButtonElement>('[aria-label="Pick element"]')!.click();
      window.dispatchEvent(new Event("pointerup"));
    });
    const picker = host.querySelector('[data-native-picker="ready"]');
    expect(picker).not.toBeNull();
    expect(viewport.querySelector("img")).toBeNull();
    visible = true;
    await act(async () => { window.dispatchEvent(new Event("focus")); });
    expect(host.querySelector(".browser-viewport")).toBe(viewport);
    expect(vi.mocked(invoke).mock.calls.some(([name]) => name === "core_browser_frame")).toBe(false);
    const layouts = vi.mocked(invoke).mock.calls.filter(([name]) => name === "core_cef_layout");
    expect(layouts.length).toBeGreaterThan(1);
    for (const [, args] of layouts) expect(args).toMatchObject({rect:[0,0,500,400]});
    expect(host.querySelector("[data-native-picker]")).toBe(picker);
    const element = host.querySelector<HTMLButtonElement>('[aria-label="Pick element"]')!;
    const region = host.querySelector<HTMLButtonElement>('[aria-label="Mark area"]')!;
    expect(document.activeElement).toBe(element);
    expect(element.nextElementSibling).toBe(region);
    await act(async () => region.click());
    expect(region.getAttribute("aria-pressed")).toBe("true");
    expect(element.getAttribute("aria-pressed")).toBe("false");
    expect(invoke).toHaveBeenCalledWith("core_browser_use", {
      taskId: "task", call: expect.objectContaining({
        type: "picker_start", labels: expect.objectContaining({ region: true }),
      }),
    });
    await act(async () => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(host.querySelector("[data-native-picker]")).toBeNull();

    // No first frame arrives. The native view stays mounted and Record becomes available again.
    await act(async () => recordAction()!.action());
    expect(vi.mocked(invoke).mock.calls.some(([name]) => name === "core_browser_frame")).toBe(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(8100); });
    expect(host.textContent).toContain("Browser recording is unavailable or failed.");
    expect(host.querySelector(".browser-viewport")).toBe(viewport);
    await act(async () => {
      host.querySelector<HTMLButtonElement>('[aria-label="Page actions"]')!.click();
      await vi.dynamicImportSettled();
    });
    expect(popup).toHaveBeenCalledTimes(2);
    expect(recordAction()).toBeDefined();
  } finally {
    await act(async () => root.unmount());
    host.remove();
    bounds.mockRestore();
    visibility.mockRestore();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("keeps a disconnected CEF tab's address and retries only on request", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  const root = createRoot(host);
  const url = "https://example.org/recover";
  const opened = vi.fn();
  let disconnected = true;
  vi.mocked(invoke).mockReset().mockImplementation(async (name, args) => {
    if (name === "core_cef_status") return { phase: "ready" };
    if (name === "core_cef_layout") return true;
    const call = (args as { call?: { type: string } }).call;
    if (call?.type === "profiles") return { profiles: [] };
    if (call?.type === "navigate") {
      opened(call);
      disconnected = false;
    }
    return { open: !disconnected, embedded: !disconnected, disconnected, tab: "a", url };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    expect(host.querySelector<HTMLInputElement>(".browser-address input")?.value).toBe(url);
    expect(host.textContent).toContain("Connection interrupted");
    expect(opened).not.toHaveBeenCalled();
    await act(async () => host.querySelector<HTMLButtonElement>(".review-empty-state button")!.click());
    expect(opened).toHaveBeenCalledWith({ type: "navigate", embedded: true, expectedTab: "a", url });
    expect(host.querySelector(".review-empty-state")).toBeNull();
  } finally {
    await act(async () => root.unmount());
    visibility.mockRestore();
    vi.unstubAllGlobals();
  }
});
