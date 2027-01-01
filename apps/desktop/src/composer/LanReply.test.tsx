// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { App } from "../App";
import { DemoCoreClient } from "../demoClient";

vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke: vi.fn(),
}));
vi.mock("../LanProjects", async (original) => {
  const api = await original<typeof import("../LanProjects")>();
  return {
    ...api,
    LanProvider: (props: React.ComponentProps<typeof api.LanProvider>) => <api.LanProvider {...props} enabled />,
  };
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  localStorage.clear();
  sessionStorage.clear();
});

it.each(["WinBox", "Keyvox"])(
  "keeps a first question to %s in the local project and restores it without resubmission",
  async (target) => {
    localStorage.clear();
    vi.useFakeTimers();
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
        unobserve() {}
      }
    );
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0));
    vi.stubGlobal("cancelAnimationFrame", clearTimeout);
    vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
    HTMLElement.prototype.scrollIntoView = vi.fn();
    const client = new DemoCoreClient();
    const create = vi.spyOn(client, "createTask");
    const submit = vi.spyOn(client, "submitTurn");
    const host = { name: "WinBox", key: "host", revision: "rev", nearby: true };
    const starts: unknown[] = [];
    if (target === "Keyvox") {
      Object.assign(client, {
        workflow: async (input: any) => {
          if (input.type === "bots") return [{ id: "guest", name: target }];
          if (input.type !== "as_bot") return [];
          const request = input.call.request;
          if (request.action === "profile") return { version: 1 };
          if (request.action === "send") {
            starts.push(request);
            return {};
          }
          if (request.action === "mention_result")
            return { question: "CPU?", sequence: 1, thread: 0, pending: false, response: { text: "8 cores" } };
          return [];
        },
      });
    }
    vi.mocked(invoke).mockImplementation(async (method, args: any) => {
      if (method !== "core_lan_control") return null as any;
      const call = args.call;
      if (call.type === "startup" || call.type === "status")
        return { enabled: true, pending: [], requests: [], grants: [], links: [host] } as any;
      if (call.type === "catalog")
        return { Catalog: { name: host.name, projects: [], assistants: ["codex"], approved: [], next: null } } as any;
      if (call.type === "history") return { History: { tasks: [], next: null } } as any;
      if (call.type === "mention") {
        if (call.request.action.kind === "start") {
          starts.push(call);
          return { Sent: { task: "tsk_host" } } as any;
        }
        return { Mention: { question: "CPU?", answer: "8 cores", running: false, failed: false, waiting: false } } as any;
      }
      throw new Error(call.type);
    });
    const node = document.createElement("div");
    document.body.append(node);
    const root = createRoot(node);
    const newChat = async () =>
      act(async () => {
        node.querySelector<HTMLButtonElement>(".sidebar-new-conversation")!.click();
      });
    try {
      await act(async () => root.render(<App client={client} />));
      await newChat();
      await act(async () => {
        const input = node.querySelector("textarea")!;
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, "CPU? @" + target);
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
      await act(async () => vi.advanceTimersByTimeAsync(160));
      await act(async () => document.querySelector<HTMLButtonElement>(".composer-suggestions [role=option]")!.click());
      await act(async () => {
        node.querySelector("form.composer")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
      });
      await act(async () => vi.advanceTimersByTimeAsync(750));
      expect(node.querySelector(".lan-reply")?.textContent).toContain("8 cores");
      expect(node.querySelector("textarea")?.value).toBe("");
      expect(create).toHaveBeenCalledOnce();
      expect(submit).not.toHaveBeenCalled();
      await newChat();
      expect(node.querySelector(".welcome-stage")).not.toBeNull();
      const previous = Array.from(node.querySelectorAll<HTMLElement>(".history-row")).find((el) =>
        el.textContent?.includes("CPU?")
      );
      expect(previous).toBeDefined();
      await act(async () => previous!.click());
      await act(async () => vi.advanceTimersByTimeAsync(750));
      expect(node.querySelector(".timeline .lan-reply")?.textContent).toContain("8 cores");
      expect(starts).toHaveLength(1);
      if (target === "Keyvox") expect(node.querySelector(".timeline .mention-author")?.textContent).toContain("Keyvox");
    } finally {
      await act(async () => root.unmount());
      node.remove();
    }
  }
);
