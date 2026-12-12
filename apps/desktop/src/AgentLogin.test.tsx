// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { AgentLogin, loginRecheckIntervalMs, loginRecheckWindowMs } from "./AgentLogin";
import { I18nProvider } from "./i18n";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: vi.fn(() => true) }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | undefined;
let container: HTMLDivElement;
afterEach(async () => {
  if (root) await act(async () => root?.unmount());
  root = undefined; container?.remove();
  vi.useRealTimers(); vi.mocked(invoke).mockReset();
});

async function mount(onRecheck: () => Promise<void>) {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => root!.render(<I18nProvider language="zh-CN"><AgentLogin installationId="ins_one" name="Kiro" onRecheck={onRecheck} /></I18nProvider>));
  return container.querySelector<HTMLButtonElement>(".agent-login-button")!;
}

describe("agent login", () => {
  it("checks the sign-in again only after the login was opened, when the window returns and for a while after", async () => {
    vi.useFakeTimers();
    vi.mocked(invoke).mockResolvedValue(undefined);
    const recheck = vi.fn(async () => {});
    const button = await mount(recheck);

    await act(async () => { window.dispatchEvent(new Event("focus")); });
    await act(async () => { vi.advanceTimersByTime(loginRecheckIntervalMs); });
    expect(recheck).not.toHaveBeenCalled();

    await act(async () => button.click());
    expect(invoke).toHaveBeenCalledWith("open_agent_login", { installationId: "ins_one" });

    // Coming back from the terminal or browser checks at once; focus and visibility together count once.
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(recheck).toHaveBeenCalledTimes(1);

    await act(async () => { vi.advanceTimersByTime(loginRecheckIntervalMs); });
    expect(recheck).toHaveBeenCalledTimes(2);

    await act(async () => { vi.advanceTimersByTime(loginRecheckWindowMs); });
    const afterWindow = recheck.mock.calls.length;
    await act(async () => { vi.advanceTimersByTime(loginRecheckIntervalMs * 3); });
    expect(recheck).toHaveBeenCalledTimes(afterWindow);

    // Returning to the window still checks once the periodic checks have stopped.
    await act(async () => { window.dispatchEvent(new Event("focus")); });
    expect(recheck).toHaveBeenCalledTimes(afterWindow + 1);
  });

  it("does not check when the login could not be opened", async () => {
    vi.useFakeTimers();
    vi.mocked(invoke).mockRejectedValue("backendText.updateInstallationGone");
    const recheck = vi.fn(async () => {});
    const button = await mount(recheck);
    await act(async () => button.click());
    await act(async () => { window.dispatchEvent(new Event("focus")); vi.advanceTimersByTime(loginRecheckIntervalMs); });
    expect(recheck).not.toHaveBeenCalled();
  });
});
