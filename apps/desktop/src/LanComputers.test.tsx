// @vitest-environment jsdom
import { act, StrictMode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { LanComputers } from "./LanComputers";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const project = { id: "test-id", name: "My project", version: 1 };
const base = {
  enabled: true, name: "A", addresses: ["192.168.1.101:45454"], discovery: true,
  nearby: [], projects: [project], pending: [], grants: [], links: [],
};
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
  node.remove();
});
async function mount() {
  await act(async () => root.render(<StrictMode><LanComputers lang="zh-CN" /></StrictMode>));
}
function button(text: string) {
  const found = [...node.querySelectorAll("button")].find(b => b.textContent === text);
  if (!found) throw new Error(text);
  return found;
}

describe("LAN computers", () => {
  it("never enables discovery automatically", async () => {
    invoke.mockResolvedValue({ enabled: false });
    await mount();
    expect(button("开启局域网").disabled).toBe(true);
    expect(invoke.mock.calls.every(([cmd, args]) => cmd === "core_lan_control" && args.call.type === "status")).toBe(true);
  });

  it("requires a local project selection and keeps message access opt-in", async () => {
    let approved = false;
    const request = { id: "binding", name: "B", inbound: true, code: "AABBCCDDEEFF", seconds: 100 };
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "approve") approved = true;
      return { ...base, pending: approved ? [] : [request] };
    });
    await mount();
    expect(node.textContent).toContain("AABB CCDD EEFF");
    const approve = button("配对码一致，授权只读");
    expect(approve.disabled).toBe(true);
    const select = node.querySelector("select")!;
    await act(async () => {
      select.selectedIndex = 1;
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(approve.disabled).toBe(false);
    await act(async () => approve.click());
    expect(invoke).toHaveBeenCalledWith("core_lan_control", { call: { type: "approve", id: request.id, project, messages: false } });
    expect(node.textContent).not.toContain("AABB CCDD EEFF");
  });

  it("renders plain-text excerpts and clears the snapshot if access is revoked", async () => {
    let denied = false;
    invoke.mockImplementation(async (_, { call }) => {
      if (call.type === "status") return { ...base, links: [{ name: "B", key: "pin", nearby: true }] };
      if (denied) throw "Denied";
      if (call.task) return { Messages: [{ user: true, text: "<i>excerpt</i>" }] };
      return { Project: { name: "Project B", messages: true, tasks: [{ id: "one", title: "Review", running: false }] } };
    });
    await mount();
    await act(async () => button("查看共享项目").click());
    await act(async () => button("查看节选").click());
    expect(node.textContent).toContain("<i>excerpt</i>");
    expect(node.querySelector("i")).toBeNull();
    denied = true;
    await act(async () => button("刷新项目").click());
    expect(node.querySelector('[role="alert"]')?.textContent).toContain("授权校验失败");
    expect(node.textContent).not.toContain("excerpt");
    expect(node.textContent).not.toContain("Project B");
  });
});
