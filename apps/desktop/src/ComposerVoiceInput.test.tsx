// @vitest-environment jsdom
import { invoke } from "@tauri-apps/api/core";
import type { TaskSummary } from "@dogcodes/protocol";
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ComposerFooter, ComposerInput } from "./App";
import { ComposerVoiceInput } from "./ComposerVoiceInput";

vi.mock("@tauri-apps/api/core", async importOriginal => ({
  ...await importOriginal<typeof import("@tauri-apps/api/core")>(),
  invoke: vi.fn(),
  Channel: class {},
}));

const selectedTask = {
  taskId: "tsk_test", projectId: "prj_test", title: "Test", streamVersion: 1, preferredExecutor: {
    providerId: "codex", installationId: "ins_test",
  }, activePrimaryRun: null,
} as TaskSummary;

function Composer({ scope, onSend }: { scope: string; onSend: () => void }) {
  const [draft, setDraft] = useState("Check");
  return <form className="composer" onSubmit={event => { event.preventDefault(); onSend(); }}>
    <ComposerInput draft={draft} setDraft={setDraft} />
    <ComposerFooter lang="en" selectedTask={selectedTask} selectedQuota={null} turnQuotaExhausted={false}
      executorOptions={[]} sending={false} cancelling={false} draft={draft}
      onSelect={() => {}} onCancel={() => {}}
      voiceInput={<ComposerVoiceInput key={scope} lang="en" onTranscript={text => setDraft(value => value + " " + text)} />} />
  </form>;
}

let host: HTMLDivElement;
let root: Root;
const call = vi.mocked(invoke);
const mic = () => host.querySelector<HTMLButtonElement>(".composer-voice-button")!;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true, value(this: HTMLDialogElement) { this.open = true; },
  });
  Object.defineProperty(HTMLDialogElement.prototype, "close", {
    configurable: true, value(this: HTMLDialogElement) { this.open = false; },
  });
  localStorage.clear();
  call.mockReset();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  vi.unstubAllGlobals();
});

it("records from the button left of Send and appends a hotword-biased transcript without submitting", async () => {
  const onSend = vi.fn();
  call.mockImplementation(async command => {
    if (command === "voice_input_finish") return "dog.codes";
  });
  await act(async () => root.render(<Composer scope="task" onSend={onSend} />));
  expect(mic().nextElementSibling?.getAttribute("type")).toBe("submit");

  await act(async () => mic().dispatchEvent(new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true })));
  const dialog = document.querySelector("dialog")!;
  const input = dialog.querySelector("textarea")!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, "dog.codes\nDOG.CODES\nKubernetes");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await act(async () => dialog.querySelector<HTMLButtonElement>(".app-dialog-button--primary")!.click());

  await act(async () => mic().click());
  expect(mic().getAttribute("aria-pressed")).toBe("true");
  await act(async () => mic().click());

  expect(call).toHaveBeenCalledWith("voice_input_finish", {
    id: expect.any(String), hotwords: ["dog.codes", "Kubernetes"],
  });
  expect(host.querySelector("textarea")?.value).toBe("Check dog.codes");
  expect(onSend).not.toHaveBeenCalled();
});

it("cancels an in-flight transcription when the conversation changes and discards a late result", async () => {
  let resolveTranscript: (text: string) => void = () => {};
  const transcript = new Promise<string>(resolve => { resolveTranscript = resolve; });
  call.mockImplementation(async command => {
    if (command === "voice_input_finish") return transcript;
  });
  const onSend = vi.fn();
  await act(async () => root.render(<Composer scope="first" onSend={onSend} />));
  await act(async () => mic().click());
  await act(async () => { mic().click(); });
  const recording = call.mock.calls.find(([command]) => command === "voice_input_start")?.[1];

  await act(async () => root.render(<Composer scope="second" onSend={onSend} />));
  expect(call).toHaveBeenCalledWith("voice_input_cancel", recording);
  await act(async () => resolveTranscript("stale"));
  expect(host.querySelector("textarea")?.value).toBe("Check");
});

it("asks before downloading the model and waits for another click before recording", async () => {
  let ready = false;
  let completeDownload: () => void = () => {};
  const download = new Promise<void>(resolve => { completeDownload = resolve; });
  call.mockImplementation(async command => {
    if (command === "voice_input_start" && !ready) throw "needsDownload";
    if (command === "voice_input_install") {
      await download;
      ready = true;
    }
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  await act(async () => mic().click());
  expect(document.querySelector("dialog h2")?.textContent).toBe("Download offline speech recognition");
  expect(call.mock.calls.map(([command]) => command)).toEqual(["voice_input_start"]);

  await act(async () => document.querySelector<HTMLButtonElement>("dialog .app-dialog-button--primary")!.click());
  await act(async () => document.querySelector<HTMLButtonElement>("dialog .app-dialog-button--default")!.click());
  expect(document.querySelector("dialog")).toBeNull();
  await act(async () => mic().click());
  expect(document.querySelector("dialog progress")).not.toBeNull();
  await act(async () => completeDownload());
  expect(document.querySelector("dialog")).toBeNull();
  expect(call.mock.calls.map(([command]) => command)).toEqual(["voice_input_start", "voice_input_install"]);

  await act(async () => mic().click());
  expect(call).toHaveBeenLastCalledWith("voice_input_start", { id: expect.any(String) });
  expect(mic().getAttribute("aria-pressed")).toBe("true");
});
