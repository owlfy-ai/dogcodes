// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { BrowserPanel } from "./BrowserPanel";
import { I18nProvider } from "./i18n";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("opens for a page created by the agent and keeps the same frame through takeover", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const onAgentOpen = vi.fn();
  let manual = false;
  vi.mocked(invoke).mockImplementation(async (_name, args) => {
    const { call } = args as { call: { type: string } };
    if (call.type === "takeover") manual = true;
    if (call.type === "release") manual = false;
    return { open: true, manual, url: "http://localhost:3000", title: "Fixture", image: "fixture-frame" };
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
    const { call } = args as { call: { type: string } };
    if (call.type === "profiles") return { profiles: [] };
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
    const { call } = args as { call: { type: string } };
    if (call.type === "profiles") return { profiles: [] };
    if (call.type === "annotate") return { url: "https://example.invalid", title: "Fixture", region: { x: 0, y: 0, width: 50, height: 30 } };
    return { open: true, manual: true, url: "https://example.invalid", title: "Fixture", image: "YQ==" };
  });
  try {
    await act(async () => root.render(<I18nProvider language="en">
      <BrowserPanel taskId="task" open running={false} onAgentOpen={() => {}} onHide={() => {}} />
    </I18nProvider>));
    await act(async () => {
      Array.from(host.querySelectorAll("button")).find(item => item.getAttribute("aria-label") === "Mark area")?.click();
    });
    const image = host.querySelector(".browser-canvas img") as HTMLImageElement;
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
    expect(calls.some(call => call.type === "click")).toBe(false);

    // A later plain click under user control still reaches the page.
    await pointer("pointerdown", 40, 20);
    await pointer("click", 40, 20);
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(vi.mocked(invoke).mock.calls.map(([, args]) => (args as { call: { type: string } }).call))
      .toContainEqual({ type: "click", x: 0.2, y: 0.2 });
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
