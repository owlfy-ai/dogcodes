// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { BrowserComponentDialog } from "./BrowserComponentDialog";
import { I18nProvider } from "./i18n";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class {} }));

async function mount(remoteTask?: string) {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  Object.assign(HTMLDialogElement.prototype, { showModal: vi.fn(), close: vi.fn() });
  const root = createRoot(document.createElement("div"));
  await act(async () => root.render(<I18nProvider language="en">
    <BrowserComponentDialog remoteTask={remoteTask} onClose={vi.fn()} />
  </I18nProvider>));
  return root;
}
afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("waits for a click to download, reports progress and confirms removal", async () => {
  const missing = { available: false, bytes: 4194304, release: "1.2.3.4" };
  let finish!: (value: unknown) => void;
  const done = new Promise<unknown>(resolve => { finish = resolve; });
  vi.mocked(invoke).mockResolvedValueOnce(missing).mockImplementationOnce(async (_, args) => {
    (args as { progress: { onmessage: (size: number) => void } }).progress.onmessage(2097152);
    return done;
  }).mockResolvedValueOnce(missing);
  const root = await mount();
  try {
    const click = (text: string) => act(async () => {
      Array.from(document.querySelectorAll("button")).reverse().find(b => b.textContent?.includes(text))!.click();
    });
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("core_browser_component", expect.objectContaining({ action: "inspect" }));
    await click("Install / update");
    expect(document.querySelector("progress")?.position).toBe(0.5);
    await act(async () => finish({ ...missing, installed: missing.release, available: true, intact: true, source: "managed" }));
    await click("Uninstall fallback");
    expect(invoke).toHaveBeenCalledTimes(2);
    await click("Uninstall fallback");
    expect(invoke).toHaveBeenLastCalledWith("core_browser_component", expect.objectContaining({ action: "remove" }));
  } finally { await act(async () => root.unmount()); }
});

it("checks only the SSH target and offers no local download", async () => {
  vi.mocked(invoke).mockResolvedValue({ remote: true, available: false });
  const root = await mount("ssh-task");
  try {
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("core_browser_use", { taskId: "ssh-task", call: { type: "dependencies" } });
    expect(document.body.textContent).toContain("SSH host");
    expect(document.body.textContent).not.toContain("Install / update");
  } finally { await act(async () => root.unmount()); }
});
