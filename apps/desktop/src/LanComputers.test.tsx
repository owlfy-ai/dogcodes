// @vitest-environment jsdom
import { act, StrictMode, useRef, useState, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { LanComputers, LanRequests } from "./LanComputers";
import { LanConversation } from "./App";
import type { CoreClient } from "@dogcodes/protocol";
import { ConversationSearch } from "./ConversationSearch";
import { ConversationHistory } from "./ConversationHistory";
import { LanProvider, type LanProject } from "./LanProjects";
import { SidebarProjectMenu } from "./SidebarProjectMenu";
import { ProjectPicker } from "./ProjectPicker";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => false }));

const project = { id: "test-id", name: "DogCodes", version: 1 };
const base = {
  enabled: true, name: "A", addresses: ["192.168.1.101:45454"], discovery: true,
  nearby: [], pending: [], requests: [], grants: [], links: [],
};
const request = { id: "binding", name: "B", inbound: true, code: "AABBCCDDEEFF", seconds: 100 };
const linked = { ...base, links: [{ name: "B", key: "pin", nearby: true }] };
const catalog = { Catalog: { name: "Windows", projects: [project], next: null } };
let node: HTMLDivElement;
let root: Root;
beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
  invoke.mockReset();
  node = document.createElement("div");
  document.body.append(node);
  root = createRoot(node);
});
afterEach(async () => {
  await act(async () => root.unmount());
  vi.useRealTimers();
  vi.unstubAllGlobals();
  node.remove();
});
function LanHistory() {
  return <ConversationHistory projects={[]} tasks={[]} selectedTaskId={null} onSelect={() => { throw Error("Local task opened"); }} />;
}
const firstRow = { id: "one", project: project.id, title: "Windows chat", provider: "codex", version: 7, running: false, accessible: true };
const messages = ["first", "reply from Windows"].map((text, index) => ({
  itemId: String(index), kind: index ? "assistant_message" : "user_message", turnId: "trn_1",
  occurredAt: "2026-01-01T12:00:00Z", providerId: "codex", sequence: index, attachments: [], text,
}));
function Harness({ children }: { children?: ReactNode }) {
  const [selected, open] = useState<LanProject>();
  const start = useRef<(() => void) | null>(null);
  return <LanProvider enabled open={open} selected={selected}>
    <LanRequests lang="zh-CN" />
    {children ?? <LanComputers lang="zh-CN" />}
    {selected && <><button className="sidebar-start-test" onClick={() => start.current?.()}>New</button><LanConversation newConversation={start} selected={selected} mode="standard" projects={[]} onSelect={vi.fn()} /></>}
  </LanProvider>;
}
async function mount(children?: ReactNode) {
  await act(async () => root.render(<StrictMode><Harness>{children}</Harness></StrictMode>));
}
function button(text: string) {
  const found = [...document.querySelectorAll("button")].find(b => b.textContent === text || b.getAttribute("aria-label") === text);
  if (!found) throw new Error(text);
  return found;
}
const click = async (selector: string) => act(async () => node.querySelector<HTMLButtonElement>(selector)!.click());

describe("LAN computers", () => {
  it("starts discovery on mount without a click and only polls status thereafter", async () => {
    vi.useFakeTimers();
    invoke.mockResolvedValue(base);
    await mount();
    expect(node.textContent).toContain("附近电脑");
    expect(node.textContent).not.toContain("开启局域网");
    await act(async () => vi.advanceTimersByTimeAsync(4100));
    expect(invoke.mock.calls.map(([, args]) => args.call.type)).toEqual(["startup", "status", "status"]);
  });

  it("respects an explicit opt-out", async () => {
    vi.useFakeTimers();
    invoke.mockResolvedValue({ enabled: false, name: "Windows-PC" });
    await mount();
    expect(node.querySelector("input")?.value).toBe("Windows-PC");
    expect(button("开启局域网").disabled).toBe(false);
    await act(async () => vi.advanceTimersByTimeAsync(4100));
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it.each(["all", "perProject"])("pairs from a global dialog with %s access", async mode => {
    let approved = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "approve") approved = true;
      return { ...base, pending: approved ? [] : [request] };
    });
    await mount(<LanHistory />);
    const dialog = document.querySelector("dialog[open]")!;
    expect(dialog.textContent).toContain("AABB CCDD EEFF");
    expect(dialog.textContent).toContain("全部项目");
    expect(dialog.textContent).toContain("每个项目独立授权");
    const radio = dialog.querySelector<HTMLInputElement>('input[value="' + mode + '"]')!;
    await act(async () => radio.click());
    await act(async () => button("同意连接").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "approve", id: request.id, mode } });
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("automatically shows the project after the other computer accepts and drops it on revocation", async () => {
    vi.useFakeTimers();
    let connected = false, revoked = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "catalog") {
        if (revoked) throw "Denied";
        return catalog;
      }
      return connected ? linked : { ...base, pending: [{ ...request, inbound: false }] };
    });
    await mount(<><LanComputers lang="zh-CN" /><LanHistory /></>);
    expect(node.textContent).not.toContain("同意连接");
    expect(node.textContent).toContain("等待对方同意");
    connected = true;
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    expect(node.querySelector(".project-heading-trigger")?.textContent).toBe("DogCodesWindows");
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "approve")).toBe(false);
    revoked = true;
    await act(async () => vi.advanceTimersByTimeAsync(15000));
    expect(node.querySelector(".project-heading-trigger")).toBeNull();
  });

  it("keeps identical project IDs separate across machines and searches the sidebar by machine", async () => {
    const local = vi.fn();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return { ...linked, links: [...linked.links, { key: "pin2", name: "Mac" }] };
      if (call.type === "catalog") return call.key === "pin" ? catalog : { Catalog: { ...catalog.Catalog, name: "Mac" } };
      return { Project: { name: "DogCodes", messages: false, tasks: [] } };
    });
    await mount(<><SidebarProjectMenu projects={[]} filter={null} onFilter={local} onOpenFolder={local} />
      <ProjectPicker showLan projects={[]} selectedProject={null} disabled={false} onSelect={local} /></>);
    await click(".sidebar-project-trigger");
    expect(node.querySelectorAll(".sidebar-project-list .lan-picker-row")).toHaveLength(2);
    const input = node.querySelector("input")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "windows");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(node.querySelectorAll(".sidebar-project-list .lan-picker-row")).toHaveLength(1);
    await click(".lan-picker-row");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "read", project: project.id, key: "pin", task: undefined } });
    await click(".project-picker-trigger");
    expect(node.querySelectorAll(".composer-project .lan-picker-row")).toHaveLength(2);
    expect(local).not.toHaveBeenCalled();
  });

  it("keeps duplicate remote task IDs separated in search, selection, and drafts", async () => {
    const local = vi.fn();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return { ...linked, links: [...linked.links, { key: "pin2", name: "Mac" }] };
      if (call.type === "catalog") return call.key === "pin" ? catalog : { Catalog: { ...catalog.Catalog, name: "Mac" } };
      if (call.type === "history") return { History: { tasks: [firstRow], next: null } };
      if (call.type === "read") return { Project: { chat: true, agents: ["codex"] } };
      if (call.type === "conversation") return { Conversation: { task: call.task, version: 7, provider: "codex", running: false, messages } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
    });
    await mount(<ConversationSearch tasks={[]} projects={[]} client={{} as CoreClient} shortcutKey="Meta" onOpen={local} onReveal={local}>
      <LanHistory />
    </ConversationSearch>);
    const input = node.querySelector("input[role=combobox]")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "chat");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(node.querySelectorAll(".conversation-search-result")).toHaveLength(2);
    await click(".conversation-search-result");
    expect(local).not.toHaveBeenCalled();
    const rows = [...node.querySelectorAll<HTMLButtonElement>(".project-group .task")];
    expect(rows[0].getAttribute("aria-current")).toBe("page");
    await act(async () => {
      const input = node.querySelector("textarea")!;
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, "Windows only");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => rows[1].click());
    expect(node.querySelector("textarea")?.value).toBe("");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "conversation", task: "one", key: "pin2", project: project.id } });
    await act(async () => rows[0].click());
    expect(node.querySelector("textarea")?.value).toBe("Windows only");
  });

  it("keeps existing excerpt permissions read-only", async () => {
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [{ ...firstRow, accessible: false }], next: null } };
      if (call.type === "read" && call.task) return { Messages: [{ user: true, text: "legacy excerpt" }] };
      return { Project: { chat: false, agents: [], messages: true } };
    });
    await mount(<LanHistory />);
    await click(".history-row .task");
    expect(node.querySelector(".user-message")?.textContent).toContain("legacy excerpt");
    expect(node.querySelector("textarea")).toBeNull();
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "conversation")).toBe(false);
  });

  it("uses the local project group, task rows and transcript for host and peer chats and clears them on revocation", async () => {
    vi.useFakeTimers();
    let denied = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (denied) throw "Denied";
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [firstRow, { ...firstRow, id: "two", title: "Mac chat" }], next: null } };
      if (call.type === "read") return { Project: { chat: true, agents: ["codex"] } };
      if (call.type === "conversation") return { Conversation: { task: call.task, version: 7, provider: "codex", running: false, messages } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
      if (call.type === "send") return { Sent: { task: call.turn.task } };
    });
    await mount(<LanHistory />);
    expect(node.querySelectorAll(".project-group .history-row .task")).toHaveLength(2);
    expect(node.querySelector(".project-heading-trigger")?.textContent).toContain("Windows");
    await act(async () => button("Windows chat").click());
    expect(node.querySelector(".history-row.active .task-title")?.textContent).toBe("Windows chat");
    expect(node.querySelector(".workspace.has-history .user-message")?.textContent).toContain("first");
    expect(node.querySelector(".composer-dock .composer .composer-model-trigger")).not.toBeNull();
    expect(node.textContent).toContain("reply from Windows");
    await act(async () => button("Mac chat").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "conversation", task: "two", project: project.id, key: "pin" } });
    await click(".sidebar-start-test");
    expect(node.querySelector(".welcome-stage .welcome-project-bar .project-picker-trigger")).not.toBeNull();
    expect(node.querySelector(".welcome-composer .composer textarea")).not.toBeNull();
    denied = true;
    await act(async () => vi.advanceTimersByTimeAsync(15500));
    expect(node.querySelector(".project-group")).toBeNull();
    expect(node.querySelector("textarea")).toBeNull();
    expect(node.textContent).not.toContain("reply from Windows");
  });
});

describe("LAN remote chats", () => {
  async function typeMessage(text: string) {
    const input = node.querySelector("textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, text);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }

  it("shows incoming project requests on the current screen and handles them one at a time", async () => {
    vi.useFakeTimers();
    let requests: { id: string; name: string; project: typeof project }[] = [];
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "decide") requests = requests.filter(r => r.id !== call.id);
      return { ...base, requests };
    });
    await mount(<LanHistory />);
    requests = [{ id: "one", name: "Mac", project }];
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    requests = [{ id: "two", name: "Windows", project: { ...project, name: "Second" } }, ...requests];
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    const dialog = document.querySelector("dialog[open]")!;
    expect(dialog.textContent).toContain("Mac");
    expect(dialog.textContent).toContain("DogCodes");
    expect(dialog.textContent).toContain("可能修改文件");
    await act(async () => button("允许").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "decide", id: "one", allow: true } });
    expect(document.querySelector("dialog[open]")?.textContent).toContain("Second");
    await act(async () => button("拒绝").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "decide", id: "two", allow: false } });
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("can revoke a single project and change a saved computer to all projects", async () => {
    invoke.mockResolvedValue({ ...base, grants: [{ name: "Mac", key: "mac", revision: "link", mode: "perProject", approved: [project], messages: false }] });
    await mount();
    await act(async () => button("撤销项目授权").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "revokeProject", key: "mac", revision: "link", project: project.id } });
    const select = node.querySelector("select")!;
    await act(async () => { select.value = "all"; select.dispatchEvent(new Event("change", { bubbles: true })); });
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "setMode", key: "mac", revision: "link", mode: "all" } });
  });

  it("opens approved projects directly and reflects project revocation on catalog refresh", async () => {
    vi.useFakeTimers();
    let approved = true;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return { Catalog: { ...catalog.Catalog, chat: false, approved: approved ? [project.id] : [] } };
      if (call.type === "read") return { Project: { chat: approved, agents: ["codex"], messages: false, tasks: [] } };
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    expect(node.querySelector("textarea")).not.toBeNull();
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "ask")).toBe(false);
    approved = false;
    await act(async () => vi.advanceTimersByTimeAsync(15100));
    expect(node.querySelector("textarea")).toBeNull();
    expect(button("申请项目授权").disabled).toBe(false);
  });

  it("asks once, sends to the selected host, reads the reply and follows up on that same task", async () => {
    vi.useFakeTimers();
    let chat = false, sent = 0, asking = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "read") return { Project: { chat, asking, agents: ["codex"], messages: false, tasks: [] } };
      if (call.type === "ask") { asking = true; return "Requested"; }
      if (call.type === "send") { sent++; return { Sent: { task: "remote-task" } }; }
      if (call.type === "conversation") return { Conversation: {
        task: "remote-task", version: 7, provider: "codex", running: false,
        messages,
      } };
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await act(async () => button("申请项目授权").click());
    expect(node.textContent).toContain("等待对方授权");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "ask", key: "pin", project: project.id, version: 1 } });
    expect(sent).toBe(0);
    chat = true;
    await act(async () => vi.advanceTimersByTimeAsync(2600));
    expect(node.textContent).toContain("Windows");
    await typeMessage("first");
    await act(async () => button("发送").click());
    expect(node.textContent).toContain("reply from Windows");
    await typeMessage("second");
    await act(async () => button("发送").click());
    const calls = invoke.mock.calls.map(([, args]) => args.call).filter(c => c.type === "send");
    expect(calls).toHaveLength(2);
    expect(calls[0]).toMatchObject({ key: "pin", turn: { project: "test-id", provider: "codex", version: 1, prompt: "first" } });
    expect(calls[0].turn.task).toBeUndefined();
    expect(calls[1].turn).toMatchObject({ task: "remote-task", prompt: "second", expected: 7 });
    expect(calls[1].turn.operation).not.toBe(calls[0].turn.operation);
  });

  it("keeps the remote draft through a temporary outage and disables sending until reconnected", async () => {
    vi.useFakeTimers();
    let offline = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (offline) throw "Network";
      if (call.type === "catalog") return catalog;
      return { Project: { chat: true, agents: ["codex"], messages: false, tasks: [] } };
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await click(".sidebar-start-test");
    await typeMessage("unsubmitted remote draft");
    offline = true;
    await act(async () => vi.advanceTimersByTimeAsync(15500));
    expect(button("发送").disabled).toBe(true);
    offline = false;
    await act(async () => vi.advanceTimersByTimeAsync(15500));
    expect(node.querySelector("textarea")?.value).toBe("unsubmitted remote draft");
    expect(button("发送").disabled).toBe(false);
  });

  it("stops waiting after the owner declines access", async () => {
    vi.useFakeTimers();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "ask") return "Requested";
      return { Project: { asking: false, chat: false, agents: [], messages: false, tasks: [] } };
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await act(async () => button("申请项目授权").click());
    await act(async () => vi.advanceTimersByTimeAsync(2600));
    expect(node.querySelector('[role="alert"]')?.textContent).toContain("拒绝");
    expect(button("申请项目授权").disabled).toBe(false);
  });

  it("reuses the operation id when the acknowledgment is lost", async () => {
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "read") return { Project: { chat: true, agents: ["codex"], messages: false, tasks: [] } };
      throw "Network";
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await typeMessage("only once");
    await act(async () => button("发送").click());
    expect(node.querySelector("textarea")?.value).toBe("only once");
    await act(async () => button("发送").click());
    const sends = invoke.mock.calls.map(([, args]) => args.call).filter(c => c.type === "send");
    expect(sends).toHaveLength(2);
    expect(sends[1]).toEqual(sends[0]);
  });
});
