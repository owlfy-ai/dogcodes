// @vitest-environment jsdom
import { invoke } from "@tauri-apps/api/core";
import type { TaskSummary } from "@dogcodes/protocol";
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ComposerFooter, ComposerInput } from "./App";
import { ComposerVoiceInput } from "./ComposerVoiceInput";
import { useVoiceDraft } from "./voiceDraft";

vi.mock("@tauri-apps/api/core", async importOriginal => ({
  ...await importOriginal<typeof import("@tauri-apps/api/core")>(),
  invoke: vi.fn(),
  Channel: class {
    constructor(public onmessage: (value: unknown) => void = () => {}) {}
  },
}));

type ProgressChannel = { onmessage: (value: { received: number; total: number }) => void };
type PartialChannel = { onmessage: (value: { text: string }) => void };

const selectedTask = {
  taskId: "tsk_test", projectId: "prj_test", title: "Test", streamVersion: 1, preferredExecutor: {
    providerId: "codex", installationId: "ins_test",
  }, activePrimaryRun: null,
} as TaskSummary;

function Composer({ scope, onSend }: { scope: string; onSend: () => void }) {
  const [draft, setDraft] = useState("Check");
  const dictate = useVoiceDraft(draft, setDraft);
  return <form className="composer" onSubmit={event => { event.preventDefault(); onSend(); }}>
    <ComposerInput draft={draft} setDraft={setDraft} />
    <ComposerFooter lang="en" selectedTask={selectedTask} selectedQuota={null} turnQuotaExhausted={false}
      executorOptions={[]} sending={false} cancelling={false} draft={draft}
      onSelect={() => {}} onCancel={() => {}}
      voiceInput={<ComposerVoiceInput key={scope} lang="en" onTranscript={dictate} />} />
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

  expect(call).toHaveBeenCalledWith("voice_input_start", {
    id: expect.any(String), hotwords: ["dog.codes", "Kubernetes"], partial: expect.anything(),
  });
  expect(call).toHaveBeenCalledWith("voice_input_finish", { id: expect.any(String) });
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
  const recording = call.mock.calls.find(([command]) => command === "voice_input_start")?.[1] as { id: string };

  await act(async () => root.render(<Composer scope="second" onSend={onSend} />));
  expect(call).toHaveBeenCalledWith("voice_input_cancel", { id: recording.id });
  await act(async () => resolveTranscript("stale"));
  expect(host.querySelector("textarea")?.value).toBe("Check");
});

it("asks before downloading, then shows progress on the button without blocking the window", async () => {
  let ready = false;
  let channel: ProgressChannel | undefined;
  let completeDownload: () => void = () => {};
  const download = new Promise<void>(resolve => { completeDownload = resolve; });
  call.mockImplementation(async (command, args) => {
    if (command === "voice_input_start" && !ready) throw "needsDownload";
    if (command === "voice_input_download_size") return 1_036_424_068;
    if (command === "voice_input_install") {
      channel = (args as { progress: ProgressChannel }).progress;
      await download;
      ready = true;
    }
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  await act(async () => mic().click());
  expect(document.querySelector("dialog h2")?.textContent).toBe("Download offline speech recognition");
  expect(document.querySelector("dialog p")?.textContent).toContain("(988 MB)");
  expect(call.mock.calls.map(([command]) => command)).toEqual(["voice_input_start", "voice_input_download_size"]);

  await act(async () => document.querySelector<HTMLButtonElement>("dialog .app-dialog-button--primary")!.click());
  expect(document.querySelector("dialog")).toBeNull();
  await act(async () => channel!.onmessage({ received: 457, total: 1000 }));
  expect(mic().querySelector(".composer-voice-ring text")?.textContent).toBe("45%");
  expect(mic().getAttribute("aria-label")).toBe("Downloading 45%");
  expect(mic().disabled).toBe(false);

  await act(async () => mic().click());
  expect(document.querySelector("dialog")).toBeNull();
  await act(async () => root.render(<Composer scope="other" onSend={vi.fn()} />));
  expect(mic().querySelector(".composer-voice-ring text")?.textContent).toBe("45%");

  await act(async () => completeDownload());
  expect(mic().querySelector(".composer-voice-ring")).toBeNull();
  await act(async () => channel!.onmessage({ received: 1000, total: 1000 }));
  expect(mic().querySelector(".composer-voice-ring")).toBeNull();
  expect(document.querySelector("dialog")).toBeNull();
  expect(call.mock.calls.map(([command]) => command)).toEqual(["voice_input_start", "voice_input_download_size", "voice_input_install"]);

  await act(async () => mic().click());
  expect(call).toHaveBeenLastCalledWith("voice_input_start", { id: expect.any(String), hotwords: [], partial: expect.anything() });
  expect(mic().getAttribute("aria-pressed")).toBe("true");
});

it("reopens the download prompt with the error when the download fails", async () => {
  let failDownload: () => void = () => {};
  const download = new Promise<void>((_, reject) => { failDownload = () => reject("network"); });
  call.mockImplementation(async command => {
    if (command === "voice_input_start") throw "needsDownload";
    if (command === "voice_input_download_size") return call.mock.calls.some(([name]) => name === "voice_input_install") ? 214_392_544 : 1_036_424_068;
    if (command === "voice_input_install") await download;
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  await act(async () => mic().click());
  await act(async () => document.querySelector<HTMLButtonElement>("dialog .app-dialog-button--primary")!.click());
  expect(document.querySelector("dialog")).toBeNull();

  await act(async () => failDownload());
  expect(document.querySelector("dialog [role=alert]")?.textContent).toBe("The download could not finish. Check your connection and try again.");
  expect(document.querySelector("dialog p")?.textContent).toContain("(204 MB)");
  expect(mic().querySelector(".composer-voice-ring")).toBeNull();
  await act(async () => document.querySelector<HTMLButtonElement>("dialog .app-dialog-button--default")!.click());
  expect(document.querySelector("dialog")).toBeNull();
});

it("writes live results into the draft and lets later results correct earlier words", async () => {
  let partial: PartialChannel | undefined;
  let resolveTranscript: (text: string) => void = () => {};
  call.mockImplementation(async (command, args) => {
    if (command === "voice_input_start") partial = (args as { partial: PartialChannel }).partial;
    if (command === "voice_input_finish") return new Promise<string>(resolve => { resolveTranscript = resolve; });
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  const draft = () => host.querySelector("textarea")!.value;
  await act(async () => mic().click());

  await act(async () => partial!.onmessage({ text: "现在的时" }));
  expect(draft()).toBe("Check 现在的时");
  await act(async () => partial!.onmessage({ text: "现在的实现是录完整段" }));
  expect(draft()).toBe("Check 现在的实现是录完整段");

  // The user edits around the live text; the next result keeps those edits.
  const textarea = host.querySelector("textarea")!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(textarea, "Please check 现在的实现是录完整段");
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await act(async () => partial!.onmessage({ text: "现在的实现是录完整段音频之后" }));
  expect(draft()).toBe("Please check 现在的实现是录完整段音频之后");

  await act(async () => mic().click());
  expect(mic().getAttribute("aria-pressed")).toBe("false");
  await act(async () => resolveTranscript("现在的实现是录完整段音频之后再识别。"));
  expect(draft()).toBe("Please check 现在的实现是录完整段音频之后再识别。");
  // A result that trails the final one is dropped.
  await act(async () => partial!.onmessage({ text: "stale" }));
  expect(draft()).toBe("Please check 现在的实现是录完整段音频之后再识别。");
});

it("takes the live text back out when the recording is discarded", async () => {
  let partial: PartialChannel | undefined;
  call.mockImplementation(async (command, args) => {
    if (command === "voice_input_start") partial = (args as { partial: PartialChannel }).partial;
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  await act(async () => mic().click());
  await act(async () => partial!.onmessage({ text: "hello there" }));
  expect(host.querySelector("textarea")!.value).toBe("Check hello there");

  await act(async () => mic().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  expect(call).toHaveBeenCalledWith("voice_input_cancel", { id: expect.any(String) });
  expect(host.querySelector("textarea")!.value).toBe("Check");
  await act(async () => partial!.onmessage({ text: "late" }));
  expect(host.querySelector("textarea")!.value).toBe("Check");
});

it("keeps the live text when the final recognition fails", async () => {
  let partial: PartialChannel | undefined;
  call.mockImplementation(async (command, args) => {
    if (command === "voice_input_start") partial = (args as { partial: PartialChannel }).partial;
    if (command === "voice_input_finish") throw "recognitionFailed";
  });
  await act(async () => root.render(<Composer scope="task" onSend={vi.fn()} />));
  await act(async () => mic().click());
  await act(async () => partial!.onmessage({ text: "almost done" }));
  await act(async () => mic().click());
  expect(host.querySelector("textarea")!.value).toBe("Check almost done");
  expect(document.querySelector("dialog [role=alert]")).not.toBeNull();
});
