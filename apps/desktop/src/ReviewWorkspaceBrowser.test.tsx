// @vitest-environment jsdom
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { SCRATCH_PROJECT_NAME } from "./displayNames";
import { ReviewWorkspaceBrowser, type ReviewWorkspace } from "./ReviewWorkspaceBrowser";

const main: ReviewWorkspace = { taskId: "main", name: "Project", conversationTitle: "原会话", path: "/project", branch: "main", head: "123456789", changedFiles: 2, current: true, primary: true, git: true, running: false, error: null };
const fork: ReviewWorkspace = { ...main, taskId: "fork", name: "Project · Fork", conversationTitle: "另一种实现", path: "/worktrees/fork", branch: "codex/fork-demo", changedFiles: 5, current: false, primary: false };
let root: Root, container: HTMLDivElement;
const api = { list: vi.fn<() => Promise<ReviewWorkspace[]>>() }, openConversation = vi.fn();
function Reader({ id, busy }: { id: string; busy: (value: boolean) => void }) {
  const [value, setValue] = useState(0);
  return <><button onClick={() => setValue(n => n + 1)}>{id}: {value}</button><button onClick={() => busy(true)}>开始操作</button><button onClick={() => busy(false)}>结束操作</button></>;
}
const render = (visible = true, request?: number, page: "changes" | "files" | "run" = "changes") => act(async () => root.render(<ReviewWorkspaceBrowser page={page} taskId="main" running={false} visible={visible} api={api} onOpenConversation={openConversation} requestedPath={request ? "src/main.ts" : undefined} fileRequestId={request}>
  {target => <section data-reader hidden={!target.visible}>{target.header}<Reader id={target.taskId} busy={target.onBusy}/></section>}
</ReviewWorkspaceBrowser>));
const active = () => container.querySelector('[data-reader]:not([hidden])')!;
const button = (text: string) => [...active().querySelectorAll("button")].find(node => node.textContent === text)!;
const click = async (node: Element) => act(async () => (node as HTMLElement).click());
const menu = () => active().querySelector('[aria-label="切换查看的工作区"]')!;
const back = () => active().querySelector<HTMLButtonElement>('[aria-label="返回当前会话工作区"]')!;
const chooseFork = async () => { await click(menu()); await click(active().querySelectorAll('[role="menuitemradio"]')[1]); };
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  api.list.mockReset().mockResolvedValue([main, fork]); openConversation.mockReset();
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.unstubAllGlobals(); });

it("distinguishes workspaces and preserves the original reader when browsing a fork", async () => {
  await render(); await click(button("main: 0")); await chooseFork();
  expect(active().textContent).toContain("codex/fork-demo");
  expect(active().textContent).toContain("5 个文件有改动");
  expect(back().textContent).toContain("其他工作区");
  await click(menu());
  expect(active().textContent).toContain("会话仍使用 Project");
  expect(openConversation).not.toHaveBeenCalled();
  await click(button("打开关联会话")); expect(openConversation).toHaveBeenCalledWith("fork");
  await click(back());
  expect(button("main: 1")).toBeDefined();
  expect(active().textContent).not.toContain("当前会话使用");
  expect(back()).toBeNull();
});

it("shows the scratch project by its localized name instead of the stored sentinel", async () => {
  api.list.mockResolvedValue([{ ...main, name: SCRATCH_PROJECT_NAME }, { ...fork, name: SCRATCH_PROJECT_NAME }]);
  await render();
  expect(menu().textContent).toContain("无项目");
  await click(menu());
  const options = [...active().querySelectorAll('[role="menuitemradio"]')].map(node => node.textContent);
  expect(options[0]).toContain("无项目");
  expect(options[1]).toContain("Worktree");
  await click(active().querySelectorAll('[role="menuitemradio"]')[1]);
  await click(menu());
  expect(active().textContent).toContain("会话仍使用 无项目");
  expect(active().textContent).not.toContain(SCRATCH_PROJECT_NAME);
});

it("locks workspace navigation for the duration of a Git operation", async () => {
  await render(); await chooseFork(); await click(button("开始操作"));
  expect((menu() as HTMLButtonElement).disabled).toBe(true);
  expect(back().disabled).toBe(true);
  expect(active().querySelector('[role="menu"]')).toBeNull();
  await click(back()); expect(button("fork: 0")).toBeDefined();
  await click(button("结束操作")); await click(back());
  expect(button("main: 0")).toBeDefined();
});

it("opens files requested by the chat in the chat's original workspace", async () => {
  await render(); await chooseFork(); await render(true, 1);
  expect(button("main: 0")).toBeDefined();
  await chooseFork(); await render(true, 2);
  expect(button("main: 0")).toBeDefined();
});

it("supports keyboard selection and Escape returns focus to the trigger", async () => {
  await render(); await click(menu());
  const choices = active().querySelectorAll('[role="menuitemradio"]');
  expect(document.activeElement).toBe(choices[0]);
  await act(async () => choices[0].dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })));
  expect(document.activeElement).toBe(choices[1]);
  await act(async () => choices[1].dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  expect(active().querySelector('[role="menu"]')).toBeNull();
  expect(document.activeElement).toBe(menu());
});

it("shows errors and allows retry without blocking the current reader", async () => {
  api.list.mockRejectedValueOnce(new Error("读取失败")); await render();
  expect(active().querySelector('[role="alert"]')?.textContent).toContain("读取失败");
  expect(button("main: 0")).toBeDefined();
  await click(active().querySelector<HTMLButtonElement>('button[aria-label="重试"]')!); expect(active().querySelector('[role="alert"]')).toBeNull();
  expect(active().textContent).toContain("2 个文件有改动");
});

it("does not load hidden panels and discards responses after hiding", async () => {
  await render(false); expect(api.list).not.toHaveBeenCalled();
  let resolve!: (items: ReviewWorkspace[]) => void;
  api.list.mockImplementationOnce(() => new Promise(done => { resolve = done; }));
  await render(); await render(false);
  await act(async () => resolve([{ ...main, name: "Stale" }]));
  await render(); expect(active().textContent).not.toContain("Stale");
  await chooseFork(); api.list.mockResolvedValue([main]);
  await click(menu());
  await click(active().querySelector('[aria-label="刷新工作区列表"]')!);
  expect(button("main: 0")).toBeDefined();
});

it.each(["files", "run"] as const)("hides the single workspace on %s and stops Git polling", async page => {
  vi.useFakeTimers();
  try {
    api.list.mockResolvedValue([main]);
    await render(true, undefined, page);
    expect(active().querySelector(".review-workspace")).toBeNull();
    await act(async () => { window.dispatchEvent(new Event("focus")); await vi.advanceTimersByTimeAsync(31000); });
    expect(api.list).toHaveBeenCalledTimes(1);
    await render();
    expect(active().querySelector(".review-workspace-changes")?.textContent).toContain("2 个文件有改动");
    expect(menu().textContent).toBe("main");
    const count = api.list.mock.calls.length;
    await act(async () => { await vi.advanceTimersByTimeAsync(15001); });
    expect(api.list).toHaveBeenCalledTimes(count + 1);
    await render(true, undefined, page);
    expect(active().querySelector(".review-workspace")).toBeNull();
    await act(async () => { await vi.advanceTimersByTimeAsync(30000); });
    expect(api.list).toHaveBeenCalledTimes(count + 1);
  } finally { vi.useRealTimers(); }
});

it("keeps the chosen workspace across pages with paths and refresh inside the menu", async () => {
  await render(true, undefined, "files");
  expect(menu().getAttribute("data-tooltip")).toContain(main.path);
  expect(active().querySelector(".review-workspace-refresh")).toBeNull();
  await chooseFork();
  await render(true, undefined, "run");
  expect(button("fork: 0")).toBeDefined();
  expect(active().querySelector(".review-workspace-changes")).toBeNull();
  expect(active().querySelector(".review-workspace-path")).toBeNull();
  await click(menu());
  expect(active().querySelector('[role="menu"]')?.textContent).toContain(fork.path);
  expect(active().textContent).not.toContain("个文件有改动");
  await click(button("刷新工作区列表"));
  expect(api.list).toHaveBeenCalledTimes(2);
  expect(active().querySelector('[role="menu"]')).toBeNull();
  await click(back());
  expect(button("main: 0")).toBeDefined();
});
