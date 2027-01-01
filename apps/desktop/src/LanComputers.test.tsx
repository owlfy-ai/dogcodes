// @vitest-environment jsdom
import { act, StrictMode, useRef, useState, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { LanComputers, LanRequests } from "./LanComputers";
import { LanConversation, LanTaskHeading } from "./App";
import { ContextMenuHost } from "./ContextMenu";
import type { CoreClient } from "@dogcodes/protocol";
import { ConversationSearch } from "./ConversationSearch";
import { ConversationHistory } from "./ConversationHistory";
import { LanProvider, type LanProject } from "./LanProjects";
import { SidebarProjectMenu } from "./SidebarProjectMenu";
import { RemoteTask, type RemoteProposal } from "./workflow/RemoteTask";
import { ProjectPicker } from "./ProjectPicker";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => false }));

const project = { id: "test-id", name: "DogCodes", version: 1 };
const base = {
  enabled: true, name: "A", addresses: ["192.168.1.101:45454"], discovery: true,
  nearby: [], pending: [], grants: [], links: [],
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
const firstRow = { id: "one", project: project.id, title: "Windows chat", provider: "codex", version: 7, running: false };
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
    {selected && <><LanTaskHeading project={selected} /><button className="sidebar-start-test" onClick={() => start.current?.()}>New</button><LanConversation newConversation={start} selected={selected} mode="standard" projects={[]} onSelect={vi.fn()} /></>}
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
    expect(node.textContent).not.toContain("开启电脑互联");
    await act(async () => vi.advanceTimersByTimeAsync(4100));
    expect(invoke.mock.calls.map(([, args]) => args.call.type)).toEqual(["startup", "status", "status"]);
  });

  it("respects an explicit opt-out", async () => {
    vi.useFakeTimers();
    invoke.mockResolvedValue({ enabled: false, name: "Windows-PC" });
    await mount();
    expect(node.querySelector("input")?.value).toBe("Windows-PC");
    expect(button("开启电脑互联").disabled).toBe(false);
    await act(async () => vi.advanceTimersByTimeAsync(4100));
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("guides a first connection from discovery through approval to a project", async () => {
    vi.useFakeTimers();
    const address = "192.168.1.102:45454";
    let requested = false, accepted = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [], next: null } };
      if (call.type === "pair") requested = true;
      return accepted ? linked : { ...base, nearby: [{ instance: "other", name: "B", addresses: [address] }],
        pending: requested ? [{ ...request, inbound: false, address }] : [] };
    });
    await mount();
    expect(node.querySelectorAll(".lan-steps li")).toHaveLength(3);
    expect(node.querySelector(".lan-address-input")).toBeNull();
    await act(async () => button("请求连接").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "pair", address } });
    expect(node.textContent).toContain("请在「B」上核对号码");
    expect(node.textContent).toContain("AABB CCDD EEFF");
    expect(node.querySelector(".lan-steps")).toBeNull();
    accepted = true;
    await act(async () => vi.advanceTimersByTimeAsync(2100));
    expect(button("打开 DogCodes")).toBeTruthy();
    expect(node.querySelector(".lan-pairing")).toBeNull();
    expect(button("连接另一台电脑").querySelector(':scope.page-button > svg[aria-hidden="true"]')).not.toBeNull();
    await act(async () => button("连接另一台电脑").click());
    expect(node.querySelector(".lan-pairing")).not.toBeNull();
  });

  it("shows address entry automatically without discovery and confirms stopping separately", async () => {
    invoke.mockResolvedValue({ ...base, discovery: false });
    await mount();
    expect(node.querySelector(".lan-address-input")).not.toBeNull();
    await act(async () => button("本机地址与设置").click());
    expect(button("复制地址 192.168.1.101:45454")).toBeTruthy();
    await act(async () => button("停止电脑互联").click());
    expect(document.querySelector("dialog[open]")?.textContent).toContain("原配对和授权会恢复");
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "disable")).toBe(false);
    await act(async () => button("取消").click());
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("pairs from a single global dialog with a personal access warning", async () => {
    let approved = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "approve") approved = true;
      return { ...base, pending: approved ? [] : [request] };
    });
    await mount(<LanHistory />);
    const dialog = document.querySelector("dialog[open]")!;
    expect(dialog.textContent).toContain("AABB CCDD EEFF");
    expect(dialog.textContent).toContain("SSH 项目仍需单独共享");
    expect(dialog.querySelector("input, select")).toBeNull();
    await act(async () => button("同意连接").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "approve", id: request.id } });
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
    expect([...document.querySelectorAll("button")].some(b => b.textContent === "同意连接")).toBe(false);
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
      return { Project: { agents: ["codex"] } };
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
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "read", project: project.id, key: "pin" } });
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
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "conversation") return { Conversation: { task: call.task, version: 7, provider: "codex", running: false, messages } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
    });
    await mount(<ConversationSearch tasks={[]} projects={[]} client={{} as CoreClient} shortcutKey="Meta" onOpen={local} onOpenBot={vi.fn()} onReveal={local}>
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

  it("uses the shared menu and inline rename, updates the open host chat and preserves personal pin/archive on remount", async () => {
    let row = { ...firstRow };
    const localRename = vi.fn();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [row], next: null } };
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "conversation") return { Conversation: { ...row, task: row.id, messages } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
      if (call.type === "rename") {
        row = { ...row, title: call.title, version: row.version + 1 };
        return "Renamed";
      }
    });
    const show = () => mount(<><ContextMenuHost /><ConversationHistory projects={[]} tasks={[]} selectedTaskId={null}
      onSelect={vi.fn()} onRename={localRename} /></>);
    const submit = async (title: string) => {
      const input = node.querySelector<HTMLInputElement>(".history-rename input")!;
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, title);
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
      await act(async () => { input.form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
    };
    await show();
    await click(".history-row .task");
    await act(async () => {
      node.querySelector(".history-row")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    });
    const entries = [...document.querySelectorAll<HTMLButtonElement>('.context-menu [role="menuitem"]')];
    expect(entries.map(entry => entry.textContent)).toEqual(["重命名会话", "置顶会话", "归档会话"]);
    await act(async () => entries[0].click());
    await submit("  新标题  ");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "rename", key: "pin", project: project.id, task: "one", expected: 7, title: "新标题" } });
    expect(node.querySelector(".task-heading h1")?.textContent).toBe("新标题");
    expect(node.querySelector(".history-row.active .task-title")?.textContent).toBe("新标题");
    await click('[aria-label="置顶会话"]');
    expect(node.querySelector(".history-pinned .task-title")?.textContent).toBe("新标题");
    await click('.history-pinned [aria-label="取消置顶"]');
    await click('.project-group [aria-label="置顶会话"]');
    await click('.history-pinned [aria-label="归档会话"]');
    await act(async () => root.render(null));
    await show();
    expect(node.querySelector(".history-archived .task-title")?.textContent).toBe("新标题");
    await click('.history-archived [aria-label="重命名会话"]');
    await submit("归档后改名");
    await click('[aria-label="恢复会话：归档后改名"]');
    expect(node.querySelector(".project-group .task-title")?.textContent).toBe("归档后改名");
    expect(localRename).not.toHaveBeenCalled();
  });

  it("keeps a draft rename when a peer changes the same title during editing", async () => {
    vi.useFakeTimers();
    let row = { ...firstRow };
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [row], next: null } };
      if (call.type === "rename") throw "Conflict";
    });
    await mount(<LanHistory />);
    await click('[aria-label="重命名会话"]');
    const input = node.querySelector<HTMLInputElement>(".history-rename input")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "我的修改");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    row = { ...row, version: 8, title: "对方修改" };
    await act(async () => vi.advanceTimersByTimeAsync(6100));
    const submit = () => act(async () => { input.form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
    await submit();
    expect(invoke.mock.calls.some(([, args]) => args.call.type === "rename")).toBe(false);
    expect(node.querySelector(".history-rename [role=alert]")?.textContent).toContain("对方修改");
    expect(input.disabled).toBe(false);
    await submit();
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: expect.objectContaining({ type: "rename", expected: 8 }) });
    expect(input.value).toBe("我的修改");
    expect(node.querySelector(".history-rename [role=alert]")).not.toBeNull();
  });

  it("pins a remote Bot proposal, waits for confirmation and reloads only its receipt", async () => {
    const task: RemoteProposal = { key: "pin", revision: "rev", operation: crypto.randomUUID(), target: { kind: "project", id: project.id, version: 1 },
      computer: "Office", project: "DogCodes", environment: "macOS", provider: "codex", prompt: "Run tests" };
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [], next: null } };
      if (call.type === "mention") return call.request.action.kind === "start" ? { Sent: { task: "one" } }
        : { Mention: { running: false, waiting: false, failed: false, answer: "Checks passed" } };
      return { ...base, links: [{ name: "Office", key: "pin", revision: "rev", path: "relay" }] };
    });
    const startCalls = () => invoke.mock.calls.filter(([, { call }]) => call.request?.action.kind === "start");
    await mount(<RemoteTask language="zh-CN" task={task} current />);
    expect(node.textContent).toContain("加密中继");
    expect(startCalls()).toHaveLength(0);
    await act(async () => button("确认并在远端执行").click());
    expect(startCalls()[0][1].call).toMatchObject({ key: "pin", revision: "rev", request: { operation: task.operation, target: task.target } });
    expect(node.textContent).toContain("Checks passed");
    await mount(<RemoteTask key="remount" language="zh-CN" task={task} current />);
    expect(startCalls()).toHaveLength(1);
    expect(node.textContent).toContain("Checks passed");
  });

  it("requires opt-in and binds remote access to the current pairing revision", async () => {
    invoke.mockResolvedValue({ ...base, grants: [{ name: "Office", key: "pin", revision: "rev1", approved: [] }] });
    await mount();
    expect(node.querySelector(".lan-pairing")).toBeNull();
    expect(button("连接另一台电脑")).toBeTruthy();
    await act(async () => button("开启远程访问").click());
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "setInternet")).toBe(false);
    const dialog = document.querySelector("dialog[open]")!;
    expect(dialog.textContent).toContain("Office");
    await act(async () => [...dialog.querySelectorAll("button")].find(b => b.textContent?.includes("开启远程访问"))!.click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "setInternet", key: "pin", revision: "rev1", enabled: true } });
  });

  it("distinguishes internet sync on the host from opening a remote project", async () => {
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [], next: null } };
      return {
        ...base,
        links: [{ name: "Windows", key: "win", revision: "1", internet: true, path: "direct" }],
        grants: [{ name: "Laptop", key: "mac", revision: "2", approved: [], internet: true, listening: true, synced: false }],
      };
    });
    await mount();
    expect(node.querySelector(".lan-link")?.textContent).toContain("互联网直连");
    expect(node.querySelector(".lan-grant")?.textContent).toContain("等待局域网同步");
    expect(node.querySelector(".lan-grant")?.textContent).toContain("直到同步完成");
    expect(node.querySelector(".lan-project-open")?.getAttribute("aria-label")).toBe("打开 DogCodes");
    expect(node.querySelector(".lan-link")?.textContent).not.toContain("移除连接");
  });

  it("allows stopping devices without any access policy selectors", async () => {
    invoke.mockResolvedValue({ ...base, grants: [{ name: "Windows", key: "pin", revision: "link", sharing: true, approved: [] }] });
    await mount();
    expect(node.querySelector(".lan-grant select")).toBeNull();
    await act(async () => button("停止共享浏览器和手机").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "releaseDevices", key: "pin", revision: "link" } });
  });

  it("asks before revoking a computer or forgetting a connection", async () => {
    invoke.mockResolvedValue({ ...linked, grants: [{ name: "Mac", key: "mac", revision: "link", approved: [] }] });
    await mount();
    await act(async () => button("撤销授权").click());
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "revoke")).toBe(false);
    const dialog = document.querySelector("dialog[open]")!;
    expect(dialog.textContent).toContain("Mac");
    await act(async () => [...dialog.querySelectorAll("button")].find(b => b.textContent?.includes("撤销授权"))!.click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "revoke", key: "mac" } });
    await act(async () => button("管理连接").click());
    await act(async () => button("移除连接").click());
    await act(async () => [...document.querySelectorAll("dialog[open] button")].find(b => b.textContent?.includes("取消"))!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "forget")).toBe(false);
  });

  it("checks a typed address before connecting to it", async () => {
    invoke.mockResolvedValue(base);
    await mount();
    await act(async () => button("输入地址连接").click());
    const input = node.querySelector<HTMLInputElement>(".lan-address-input")!;
    const type = (value: string) => act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await type("192.168.1");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(input.form!.querySelector("button")!.disabled).toBe(true);
    await type("192.168.1.999:45454");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    await type("192.168.1.20:65536");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    await type(" 192.168.1.20:45454 ");
    expect(input.getAttribute("aria-invalid")).toBe("false");
    await act(async () => { input.form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "pair", address: "192.168.1.20:45454" } });
  });

  it("speaks Traditional Chinese when the app does", async () => {
    invoke.mockResolvedValue(base);
    await act(async () => root.render(<LanProvider enabled open={vi.fn()}><LanComputers lang="zh-TW" /></LanProvider>));
    expect(node.textContent).toContain("附近的電腦");
    expect(node.textContent).not.toContain("附近电脑");
  });

  it("uses the local project group, task rows and transcript for host and peer chats and clears them on revocation", async () => {
    vi.useFakeTimers();
    let denied = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (denied) throw "Denied";
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [firstRow, { ...firstRow, id: "two", title: "Mac chat" }], next: null } };
      if (call.type === "read") return { Project: { agents: ["codex"] } };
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

  it("uses the host quota in the shared Agent picker, loads older items and routes answers back", async () => {
    vi.useFakeTimers();
    let delegate = false, hasQuota = true;
    const approval = { approvalId: "native", turnId: "trn_1", requestedAtSequence: 4, commandSummary: "npm test",
      toolName: "shell", options: [{ optionId: "once", label: "Allow", semanticRole: "approve_once" }] };
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [firstRow], next: null } };
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
      if (call.type === "quota") return { Quota: !hasQuota ? null : { windows: [{ id: "primary", usedPercent: 17, windowMinutes: 300 }], staleAfterUnixMs: Date.now() + 60000 } };
      if (call.type === "runtime") return { Runtime: { data: false } };
      if (call.type === "conversation") return { Conversation: { task: call.task, version: 7, provider: "codex", running: delegate,
        approvals: delegate ? [approval] : [], before: call.before ? null : "1", messages: [call.before ? messages[0] : messages[1]] } };
    });
    await mount(<LanHistory />);
    await act(async () => button("Windows chat").click());
    await click(".composer-model-trigger");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "quota", task: "one", project: project.id, key: "pin", provider: "codex" } });
    expect(document.body.textContent).toContain("83%");
    await click(".composer-model-trigger");
    hasQuota = false;
    await act(async () => vi.advanceTimersByTimeAsync(16000));
    await click(".composer-model-trigger");
    expect(document.body.textContent).not.toContain("83%");
    await click(".composer-model-trigger");
    await act(async () => button("加载更早的消息").click());
    expect(node.querySelector(".user-message")?.textContent).toContain("first");
    delegate = true;
    await act(async () => vi.advanceTimersByTimeAsync(6100));
    await click(".approval-primary");
    expect(invoke).toHaveBeenCalledWith("core_lan_control", {call: { type:"runtime", key:"pin", project:project.id, task:"one",
      operation:{kind:"answer",args:{expected:7,response:{taskId:"one",turnId:"trn_1",approvalId:"native",requestedAtSequence:4,optionId:"once"}}} }});
  });

  it("shares only the SSH project confirmed by the owner", async () => {
    invoke.mockImplementation(async (method) => method === "core_execution_target"
      ? [{ target: { targetId: "ssh", displayName: "Linux server" } }]
      : { ...base, grants: [{ name:"Windows", key:"pin", revision:"link", approved:[] }] });
    await mount(<LanComputers lang="zh-CN" projects={[{ projectId:"prj_ssh", targetId:"ssh", displayName:"Demo", path:"/srv/app", streamVersion:3, additionalDirectories:[], taskCount:0 }]} />);
    await act(async () => button("共享 SSH 项目").click());
    expect(invoke.mock.calls.some(([, {call}]) => call.type === "shareSsh")).toBe(false);
    expect(document.querySelector("dialog")?.textContent).toContain("/srv/app");
    expect(document.querySelector("dialog")?.textContent).toContain("Linux server");
    await act(async () => document.querySelector<HTMLButtonElement>("dialog button:last-child")!.click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", {call:{ type:"shareSsh", key:"pin", revision:"link", project:"prj_ssh", version:3, target:"ssh" }});
  });

  it("opens paired projects directly and reflects removal on catalog refresh", async () => {
    vi.useFakeTimers();
    let approved = true;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return { Catalog: { ...catalog.Catalog, projects: approved ? [project] : [] } };
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    expect(node.querySelector("textarea")).not.toBeNull();
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "ask")).toBe(false);
    approved = false;
    await act(async () => vi.advanceTimersByTimeAsync(15100));
    expect(node.querySelector("textarea")).toBeNull();
    expect(node.textContent).not.toContain("申请项目授权");
  });

  it.each([
    { query: "Linux", target: { kind: "machine" }, action: "start" },
    { query: "Shepherd", target: { kind: "bot", id: null }, action: "askBot" },
    { query: "Reviewer", target: { kind: "bot", id: "reviewer" }, action: "askBot" },
  ])("asks $query without a project and returns its reply to the original transcript", async ({query, target, action}) => {
    vi.useFakeTimers();
    localStorage.clear();
    let done = false, linkedHost = true, failed = query === "Reviewer";
    const status = { ...base, links: [{ key: "pin", revision: "source" }, { key: "linux", revision: "target" }] };
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linkedHost ? status : { ...status, links: status.links.slice(0, 1) };
      if (call.type === "catalog") return call.key === "pin" ? catalog :
        { Catalog: { name: "Linux", projects: [], assistants: action === "start" ? ["codex"] : [], bots: [{id: null, name:"Shepherd"}, {id:"reviewer", name:"Reviewer"}], next: null } };
      if (call.type === "history") return { History: { tasks: call.key === "pin" ? [firstRow] : [], next: null } };
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
      if (call.type === "quota") return { Quota: null };
      if (call.type === "conversation") return { Conversation: { task: "one", version: 7, provider: "codex", running: false, messages } };
      if (call.type === "runtime") return { Runtime: { data: false } };
      if (call.type === "mention") {
        if (call.request.action.kind === "start") return { Sent: { task: "machine-only" } };
        if (call.request.action.kind === "askBot") return "BotStarted";
        if (failed && done) return { Mention: { question: "Docker?", answer: "", running: false, waiting: false, failed: true } };
        return { Mention: { question: "Docker?", answer: done ? "**Docker is running**" : "", running: !done, waiting: false, failed: false } };
      }
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await act(async () => button("Windows chat").click());
    await typeMessage("Docker? @" + query);
    await act(async () => document.querySelector<HTMLButtonElement>('.composer-suggestions [role=option]')!.click());
    if (target.kind === "machine") {
      expect(document.querySelector(".composer-suggestions")?.textContent).toContain("Shepherd");
      expect(invoke.mock.calls.some(([,args]) => args.call.type === "mention")).toBe(false);
      await act(async () => document.querySelector<HTMLButtonElement>('.composer-suggestions [aria-selected=true]')!.click());
    }
    await act(async () => button("发送").click());
    expect(document.querySelector("dialog[open]")).toBeNull();
    expect(node.querySelector(".lan-reply")?.textContent).toContain("Docker?");
    const sent = invoke.mock.calls.map(([,args]) => args.call).find(c => c.type === "mention");
    expect(sent).toMatchObject({ key: "linux", revision: "target", request: { target, action: { kind: action, prompt: "Docker?" } } });
    expect(node.querySelector("textarea")?.value).toBe("");
    done = true;
    await act(async () => vi.advanceTimersByTimeAsync(1600));
    if (failed) {
      failed = false;
      await act(async () => node.querySelector<HTMLButtonElement>(".lan-reply [role=alert] button")!.click());
      const asks = invoke.mock.calls.map(([,args]) => args.call).filter(c => c.type === "mention" && c.request.action.kind === "askBot");
      expect(asks).toHaveLength(2);
      expect(asks[1].request.operation).not.toBe(asks[0].request.operation);
      expect(asks[1].request.target).toEqual(target);
      expect(node.querySelectorAll(".lan-reply")).toHaveLength(1);
    }
    expect(node.querySelector(".lan-reply strong")?.textContent).toBe("Docker is running");
    expect(node.textContent).toContain("reply from Windows");
    expect(node.querySelector(".history-row.active .task-title")?.textContent).toBe("Windows chat");
    if (target.kind === "machine") {
      await act(async () => button("插入草稿").click());
      expect(node.querySelector("textarea")?.value).toBe("**Docker is running**");
    } else {
      expect(node.querySelector(".lan-reply")?.textContent).not.toContain("插入草稿");
      expect(node.querySelector("textarea")?.value).toBe("");
    }
    expect(invoke.mock.calls.some(([,args]) => args.call.type === "send")).toBe(false);
    linkedHost = false;
    await act(async () => vi.advanceTimersByTimeAsync(2200));
    expect(node.querySelector(".lan-reply strong")).toBeNull();
    localStorage.clear();
  });

  it("sends an @Agent mention directly on the remote host and uses the same agent for the follow-up", async () => {
    vi.useFakeTimers();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "history") return { History: { tasks: [], next: null } };
      if (call.type === "read") return { Project: { agents: ["codex", "claude-code"] } };
      if (call.type === "models") return { Models: { models: [], defaultModel: null } };
      if (call.type === "quota") return { Quota: null };
      if (call.type === "send") return { Sent: { task: "new-chat" } };
      if (call.type === "conversation") return { Conversation: { task: "new-chat", version: 7, provider: "claude-code", running: false, messages } };
      if (call.type === "runtime") return { Runtime: { data: false } };
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await typeMessage("first @Claude");
    await act(async () => document.querySelector<HTMLButtonElement>('.composer-suggestions [role=option]')!.click());
    await act(async () => button("发送").click());
    expect(document.querySelector("dialog[open]")).toBeNull();
    await typeMessage("next");
    await act(async () => button("发送").click());
    const calls = invoke.mock.calls.map(([,args]) => args.call).filter(c => c.type === "send");
    expect(calls).toHaveLength(2);
    expect(calls[0].turn).toMatchObject({ provider: "claude-code", prompt: "first" });
    expect(calls[1].turn).toMatchObject({ provider: "claude-code", prompt: "next", task: "new-chat" });
    await click(".sidebar-start-test");
    expect(node.querySelector("textarea")?.value).toBe("");
    expect(node.querySelector(".composer-ref")).toBeNull();
  });

  it("directly sends to the selected host, reads the reply and follows up on that same task", async () => {
    vi.useFakeTimers();
    let sent = 0;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "send") { sent++; return { Sent: { task: "remote-task" } }; }
      if (call.type === "conversation") return { Conversation: {
        task: "remote-task", version: 7, provider: "codex", running: false,
        messages,
      } };
      throw Error(call.type);
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    expect(sent).toBe(0);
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
      return { Project: { agents: ["codex"] } };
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

  it("reconciles a lost reply with a read-only receipt before the user retries", async () => {
    vi.useFakeTimers();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "read") return { Project: { agents: ["codex"] } };
      if (call.type === "send" && call.check) return { Sent: { task: "one" } };
      if (call.type === "send") throw "Network";
      if (call.type === "conversation") return { Conversation: { task: "one", version: 7, provider: "codex", running: false, messages } };
    });
    await mount(<LanHistory />);
    await click(".project-group .history-show-more");
    await typeMessage("only once");
    await act(async () => button("发送").click());
    await act(async () => vi.advanceTimersByTimeAsync(1600));
    const calls = invoke.mock.calls.map(([, { call }]) => call).filter(c => c.type === "send");
    expect(calls).toEqual([calls[0], { ...calls[0], check: true }]);
    expect(node.textContent).toContain("reply from Windows");
  });

  it("reuses the operation id when the acknowledgment is lost", async () => {
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "startup" || call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (call.type === "read") return { Project: { agents: ["codex"] } };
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
