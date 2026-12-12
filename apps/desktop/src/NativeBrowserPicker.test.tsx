// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { NativeBrowserPicker } from "./NativeBrowserPicker";
import { I18nProvider } from "./i18n";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("isolates native picker sessions across tab switches and discards late attachments", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  const root = createRoot(host);
  const onAttach = vi.fn();
  const onError = vi.fn();
  const close = vi.fn();
  const calls: { type: string; id: string; expectedTab: string }[] = [];
  const reads = new Map<string, (result: unknown) => void>();
  vi.mocked(invoke).mockImplementation(async (_, args) => {
    const { call } = args as {call: typeof calls[number]};
    calls.push(call);
    if (call.type === "picker_read") return new Promise(resolve => reads.set(call.expectedTab, resolve));
    return {};
  });
  const show = (tab: string) => act(async () => root.render(<I18nProvider language="en">
    <NativeBrowserPicker key={tab} tab={tab} taskId="task" close={close} onAttach={onAttach} onError={onError} />
  </I18nProvider>));
  try {
    await show("first");
    await show("second");
    expect(calls.map(c => c.type)).toEqual(["picker_start","picker_read","picker_stop","picker_start","picker_read"]);
    expect(calls[2]!.id).toBe(calls[0]!.id);
    expect(calls[2]!.expectedTab).toBe("first");
    expect(calls[3]!.id).not.toBe(calls[0]!.id);
    const result = {annotation:{title:"Page",url:"https://example.com",image:"YQ=="},note:"Note"};
    await act(async () => reads.get("first")!(result));
    expect(onAttach).not.toHaveBeenCalled();
    expect(close).not.toHaveBeenCalled();
    await act(async () => reads.get("second")!(result));
    expect(onAttach).toHaveBeenCalledOnce();
    expect(close).toHaveBeenCalledOnce();
    expect(onError).not.toHaveBeenCalled();
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});
