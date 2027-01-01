// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ProjectId, ProjectSummary, TaskId, TaskSummary } from "@dogcodes/protocol";
import { SidebarProjectMenu, SidebarProjectSummary } from "./SidebarProjectMenu";
import { ProjectIcon } from "./ProjectHoverCard";
import { ConversationHistory } from "./ConversationHistory";
import { tasksInProject } from "./forkTree";
import { SCRATCH_PROJECT_NAME } from "./displayNames";

const project = (id: string, displayName: string, extra: Partial<ProjectSummary> = {}): ProjectSummary =>
  ({ projectId: id as ProjectId, displayName, path: `/w/${id}`, additionalDirectories: [], taskCount: 0, ...extra });
const one = project("one", "DogCodes");
const two = project("two", "client", { targetId: "devbox" } as Partial<ProjectSummary>);
const scratch = project("scratch", SCRATCH_PROJECT_NAME);
const task = (id: string, projectId: string, forkedFrom?: string): TaskSummary =>
  ({ taskId: id as TaskId, projectId: projectId as ProjectId, title: id, preferredExecutor: { providerId: "codex", installationId: "ins_codex" }, forkedFrom: forkedFrom as TaskId | undefined } as TaskSummary);

let root: Root;
let container: HTMLDivElement;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
});
afterEach(async () => { await act(async () => root.unmount()); container.remove(); vi.unstubAllGlobals(); });
const click = async (node: Element) => act(async () => { (node as HTMLElement).click(); });

it("adds folders and narrows the list to one project, no project included", async () => {
  const onFilter = vi.fn(), onOpenFolder = vi.fn(), onChooseHost = vi.fn(), onNewHost = vi.fn();
  const list = vi.fn(async () => [{ target: { targetId: "devbox", displayName: "devbox", connection: { kind: "ssh", destination: "me@devbox" } } }]);
  await act(async () => root.render(<SidebarProjectMenu projects={[scratch, one, two]} filter={null} onFilter={onFilter} onOpenFolder={onOpenFolder}
    onChooseHost={onChooseHost} onNewHost={onNewHost} targetApi={{ list } as never} />));
  const trigger = container.querySelector(".sidebar-project-trigger")!;
  expect(trigger.hasAttribute("data-active")).toBe(false);
  await click(trigger);
  const rows = [...container.querySelectorAll(".sidebar-project-list button")].map(node => node.textContent);
  expect(rows[0]).toContain("全部项目");
  expect(rows.slice(1).map(text => text!.replace("✓", ""))).toEqual(["DogCodes", "clientdevbox", "无项目"]);
  expect(container.querySelector(".sidebar-project-add")?.textContent).toContain("添加远程主机目录");
  await click([...container.querySelectorAll(".sidebar-project-list button")][2]);
  expect(onFilter).toHaveBeenCalledWith("two");
  expect(container.querySelector(".sidebar-project-popover")).toBeNull();
  await click(trigger);
  await click(container.querySelector(".sidebar-project-add button")!);
  expect(onOpenFolder).toHaveBeenCalled();
});

it("shows the filter as highlighted and lists only that project's conversations, forks included", async () => {
  const tasks = [task("a", "one"), task("b", "two"), task("a-fork", "fork-ws", "a")];
  expect(tasksInProject(tasks, "one").map(item => item.taskId)).toEqual(["a", "a-fork"]);
  await act(async () => root.render(<>
    <SidebarProjectMenu projects={[one, two]} filter={"one" as ProjectId} onFilter={() => {}} onOpenFolder={() => {}} />
    <ConversationHistory projects={[one, two]} tasks={tasks} projectFilter={"one" as ProjectId} selectedTaskId={null} onSelect={() => {}} />
  </>));
  expect(container.querySelector(".sidebar-project-trigger")?.hasAttribute("data-active")).toBe(true);
  expect(container.querySelectorAll(".project-group")).toHaveLength(1);
  expect(container.querySelector(".history-projects > .history-section-header")?.textContent).toContain("项目");
  expect(container.querySelector(".project-group")?.textContent).toContain("DogCodes");
  expect([...container.querySelectorAll(".task-title")].map(node => node.textContent)).toEqual(["a", "a-fork"]);
});

it("places filter and add on either side of project sorting and shares the menu actions", async () => {
  const onFilter = vi.fn(), onOpenFolder = vi.fn(), onChooseHost = vi.fn();
  const host = { target: { targetId: "devbox", displayName: "devbox", connection: { kind: "ssh", destination: "me@devbox" } } };
  const projects = [one, two];
  const projectMenu = { projects, filter: null, onFilter, onOpenFolder, onChooseHost, onNewHost: vi.fn(),
    targetApi: { list: async () => [host] } as never };
  const renderHistory = (filter: ProjectId | null) => act(async () => root.render(
    <ConversationHistory projects={projects} tasks={[]} selectedTaskId={null} projectFilter={filter}
      onSelect={() => {}} projectMenu={{ ...projectMenu, filter }} />));
  await renderHistory(null);
  const header = container.querySelector(".history-projects .history-section-header")!;
  const [filter, sort, add] = header.querySelectorAll("button.history-section-action");
  expect(filter.getAttribute("aria-label")).toBe("筛选项目");
  expect(sort.getAttribute("aria-haspopup")).toBe("menu");
  expect(add.getAttribute("aria-label")).toBe("新建项目");
  await click(add);
  expect(header.querySelector("input, .sidebar-project-list")).toBeNull();
  expect([...header.querySelectorAll('[role="dialog"] button')].map(b => b.textContent))
    .toEqual(["添加本地文件夹…", "添加远程主机目录"]);
  await click(header.querySelector(".sidebar-project-add button")!);
  expect(onOpenFolder).toHaveBeenCalledOnce();
  await click(add);
  const hosts = header.querySelector(".project-picker-hosts button")!;
  await click(hosts);
  expect(hosts.getAttribute("aria-expanded")).toBe("true");
  await click(hosts);
  expect(hosts.getAttribute("aria-expanded")).toBe("false");
  await click(hosts);
  await click(header.querySelector('[role="menuitem"]')!);
  expect(onChooseHost).toHaveBeenCalledWith(host);

  await click(filter);
  expect(header.querySelector(".sidebar-project-add")).toBeNull();
  const input = header.querySelector<HTMLInputElement>('input[aria-label="搜索项目"]')!;
  expect(document.activeElement).toBe(input);
  const rows = () => [...header.querySelectorAll(".sidebar-project-list button")];
  expect(rows()[0].textContent).toContain("全部项目");
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "client");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(rows()).toHaveLength(1);
  await click(rows()[0]);
  expect(onFilter).toHaveBeenCalledWith("two");
  await renderHistory(two.projectId);
  expect(container.contains(header)).toBe(true);
  expect([...header.querySelectorAll("button.history-section-action")]).toEqual([filter, sort, add]);
  await click(filter);
  expect(rows().find(row => row.getAttribute("aria-pressed") === "true")?.textContent).toContain("client");
  await click(rows()[0]);
  expect(onFilter).toHaveBeenLastCalledWith(null);
  await click(sort);
  expect(header.querySelectorAll('[role="menuitemradio"]')).toHaveLength(2);
});

it("shows only the project total excluding scratch when collapsed", async () => {
  const projects = [scratch, one, two, ...Array.from({ length: 6 }, (_, i) => project(String(i), "Project " + i))];
  await act(async () => root.render(<SidebarProjectSummary projects={projects} />));
  expect(container.querySelector("img, svg, .project-initial")).toBeNull();
  expect(container.querySelector(".sidebar-project-total")?.textContent).toBe("共 8 个项目");
  await act(async () => root.render(<SidebarProjectSummary projects={[scratch]} />));
  expect(container.querySelector(".sidebar-project-total")?.textContent).toBe("共 0 个项目");
});

it("keeps project initials and colors stable across list order and skips scratch", async () => {
  const projects = [project("a", "icmingjia"), project("b", "game"), project("c", ".测试"), scratch];
  const initials = () => [...container.querySelectorAll<HTMLElement>(".project-initial")].map(el => [el.dataset.initial, el.style.backgroundColor]);
  const renderIcons = (items: ProjectSummary[]) => act(async () => root.render(items.map(item => <ProjectIcon key={item.projectId} project={item} />)));
  await renderIcons(projects);
  const first = initials();
  expect(first.map(([letter]) => letter)).toEqual(["I", "G", "测"]);
  expect(first[0][1]).not.toBe(first[1][1]);
  await renderIcons([...projects].reverse());
  expect(initials()).toEqual(first.reverse());
});
