// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { I18nProvider } from "./i18n";
import { PhonePanel } from "./PhonePanel";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("previews the selected simulator and stops capturing when the panel closes", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const onClose = vi.fn();
  const devices = [
    { platform: "ios", id: "ipad", name: "iPad", ready: false },
    { platform: "android", id: "emulator-5554", name: "Pixel", ready: true },
  ];
  const mock = vi.mocked(invoke);
  mock.mockImplementation(async (_, payload) => {
    const call = (payload as { call: { type: string; id?: string } }).call;
    if (call.type === "list") return { devices, available: true };
    if (call.type === "boot") { devices[0]!.ready = true; return null; }
    return { image: "YQ==" };
  });
  const click = (label: string) => [...host.querySelectorAll("button")].find(
    button => (button.getAttribute("aria-label") ?? button.textContent) === label,
  )?.click();
  let unmounted = false;
  try {
    await act(async () => root.render(<I18nProvider language="en"><PhonePanel onClose={onClose} /></I18nProvider>));
    expect(host.querySelector("img")).toBeNull();
    await act(async () => click("Start"));
    expect(mock).toHaveBeenCalledWith("core_phone_use", { call: { type: "boot", id: "ipad" } });
    expect(host.querySelector("img")?.alt).toBe("iPad");

    await act(async () => {
      const picker = host.querySelector("select")!;
      picker.value = "android:emulator-5554";
      picker.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(host.querySelector("img")?.alt).toBe("Pixel");
    expect(mock).toHaveBeenCalledWith("core_phone_use", { call: { type: "frame", platform: "android", id: "emulator-5554" } });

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
