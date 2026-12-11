// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ProjectId, ProjectSummary, TaskId, TaskSummary } from "@dogcodes/protocol";
import { SidebarProjectMenu } from "./SidebarProjectMenu";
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
  // The project's own heading stays; the Projects section heading above it goes.
  expect(container.querySelector(".history-projects > .history-section-header")).toBeNull();
  expect(container.querySelector(".project-group")?.textContent).toContain("DogCodes");
  expect([...container.querySelectorAll(".task-title")].map(node => node.textContent)).toEqual(["a", "a-fork"]);
});
