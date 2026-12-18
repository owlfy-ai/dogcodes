// @vitest-environment jsdom
import { act, StrictMode, useState, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { LanComputers, LanRequests } from "./LanComputers";
import { LanHistory, LanProvider, LanProjectPage, type LanProject } from "./LanProjects";
import { SidebarProjectMenu } from "./SidebarProjectMenu";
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
  invoke.mockReset();
  node = document.createElement("div");
  document.body.append(node);
  root = createRoot(node);
});
afterEach(async () => {
  await act(async () => root.unmount());
  vi.useRealTimers();
  node.remove();
});
function Harness({ children }: { children?: ReactNode }) {
  const [selected, open] = useState<LanProject>();
  return <LanProvider enabled open={open} selected={selected}>
    {children ?? <LanComputers lang="zh-CN" />}
    {selected && <LanProjectPage selected={selected} lang="zh-CN" />}
  </LanProvider>;
}
async function mount(children?: ReactNode) {
  await act(async () => root.render(<StrictMode><Harness>{children}</Harness></StrictMode>));
}
function button(text: string) {
  const found = [...node.querySelectorAll("button")].find(b => b.textContent === text);
  if (!found) throw new Error(text);
  return found;
}
const click = async (selector: string) => act(async () => node.querySelector<HTMLButtonElement>(selector)!.click());

describe("LAN computers", () => {
  it("never enables discovery automatically", async () => {
    invoke.mockResolvedValue({ enabled: false, name: "Windows-PC" });
    await mount();
    expect(node.querySelector("input")?.value).toBe("Windows-PC");
    expect(button("开启局域网").disabled).toBe(false);
    expect(invoke.mock.calls.every(([cmd, args]) => cmd === "core_lan_control" && args.call.type === "status")).toBe(true);
  });

  it("permits one-click consent outside settings without selecting a project", async () => {
    let approved = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "approve") approved = true;
      return { ...base, pending: approved ? [] : [request] };
    });
    await mount(<LanRequests lang="zh-CN" inline />);
    expect(node.textContent).toContain("AABB CCDD EEFF");
    expect(node.querySelector("select")).toBeNull();
    expect(node.querySelector("input")).toBeNull();
    await act(async () => button("同意连接").click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "approve", id: request.id } });
    expect(node.textContent).not.toContain("AABB CCDD EEFF");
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
    expect(node.querySelector(".lan-history-row")?.textContent).toBe("DogCodesWindows");
    expect(invoke.mock.calls.some(([, { call }]) => call.type === "approve")).toBe(false);
    revoked = true;
    await act(async () => vi.advanceTimersByTimeAsync(15000));
    expect(node.querySelector(".lan-history-row")).toBeNull();
  });

  it("keeps identical project IDs separate across machines and searches the sidebar by machine", async () => {
    const local = vi.fn();
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "status") return { ...linked, links: [...linked.links, { key: "pin2", name: "Mac" }] };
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

  it("renders plain-text excerpts and clears the snapshot if access is revoked", async () => {
    let denied = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "status") return linked;
      if (call.type === "catalog") return catalog;
      if (denied) throw "Denied";
      if (call.task) return { Messages: [{ user: true, text: "<i>excerpt</i>" }] };
      return { Project: { name: "Project B", messages: true, tasks: [{ id: "one", title: "Review", running: false }] } };
    });
    await mount(<LanHistory />);
    await click(".lan-history-row");
    await act(async () => button("查看节选").click());
    expect(node.textContent).toContain("<i>excerpt</i>");
    expect(node.querySelector("i")).toBeNull();
    denied = true;
    await act(async () => button("刷新项目").click());
    expect(node.querySelector('[role="alert"]')?.textContent).toContain("无法读取项目");
    expect(node.textContent).not.toContain("excerpt");
    expect(node.textContent).not.toContain("Review");
  });
});
