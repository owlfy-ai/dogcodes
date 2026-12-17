// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { CoreClient, TimelineItem } from "@dogcodes/protocol";
import { TranscriptModeContext, type TranscriptMode } from "./AgentPlan";
import { ConversationContent } from "./ConversationActivity";

vi.mock("./TurnFiles", () => ({ TurnFiles: () => <div data-testid="turn-files" /> }));

let sequence = 0;
const item = (id: string, kind: string, text: string, turnId: `trn_${string}` = "trn_one"): TimelineItem => ({
  attachments: [], itemId: id, taskId: "tsk_test", turnId, kind, text, providerId: "kimi",
  sequence: ++sequence, occurredAt: "2026-11-10T10:00:00Z",
});
const tool = (id: string, command: string, status = "completed") =>
  item(id, "activity", JSON.stringify({ type: "tool", name: "Bash", status, input: { command } }));
const message = (id: string, text: string) => item(id, "assistant_message", text);
const thought = (id: string) => item(id, "activity", JSON.stringify({ type: "thought", status: "completed", durationMs: 7000 }));

let host: HTMLDivElement, root: ReturnType<typeof createRoot>;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});
const render = (items: TimelineItem[], activeTurnId: string | null = "trn_one", mode: TranscriptMode = "standard") => act(async () => root.render(
  <TranscriptModeContext.Provider value={mode}><ConversationContent items={items} client={{} as CoreClient} activeTurnId={activeTurnId ?? undefined} onSubagent={() => {}}
    renderEntry={(i) => <p key={i.itemId} data-kind={i.kind}>{i.text}</p>} /></TranscriptModeContext.Provider>,
));
const titles = () => [...host.querySelectorAll(".activity-title")]
  .filter((node) => !node.closest(".tool-run-toggle")).map((node) => node.textContent);
const toggles = () => [...host.querySelectorAll<HTMLButtonElement>(".tool-run-toggle")];

it("summarizes the full run without leaking the last command into the heading", async () => {
  await render([tool("a", "ls"), tool("b", "npm run build"), tool("c", "npm test")]);
  const [toggle] = toggles();
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(toggle.textContent).toBe("执行了 3 条命令");
  expect(toggle.dataset.hiddenCalls).toBe("2");
  expect(host.querySelector(".tool-run-list")).toBeNull();
});

it("folds edit patches and artifact results into the same run", async () => {
  const edit = (id: string, before: string, after: string) => item(id, "activity", JSON.stringify({
    type: "tool", name: "Edit", status: "completed", input: { file_path: "main.ts", old_string: before, new_string: after },
  }));
  const captured = item("artifact", "activity", JSON.stringify({ type: "tool", artifact: { artifactId: "art_capture" } }));
  await render([tool("start", "pwd"), edit("first", "old\n", "new\nextra\n"), captured, edit("again", "other\n", "updated\n"), thought("last")]);
  expect(toggles()).toHaveLength(1);
  const [toggle] = toggles();
  expect(toggle.textContent).toContain("执行了 1 条命令");
  expect(toggle.textContent).toContain("编辑了 main.ts");
  expect(toggle.querySelector(".additions")?.textContent).toBe("+3");
  expect(toggle.querySelector(".deletions")?.textContent).toBe("−2");
  expect(host.querySelector(".inline-file-edit")).toBeNull();
  await act(async () => toggle.click());
  expect(host.querySelectorAll(".inline-file-edit")).toHaveLength(2);
  expect(host.querySelector('[data-testid="turn-files"]')).not.toBeNull();
});

it("does not report an attempted failed or running edit as edited files", async () => {
  await render(["failed", "running"].map((status, index) => item(String(index), "activity", JSON.stringify({
    type: "tool", name: "Edit", status, input: { path: "a.ts", old_string: "old", new_string: "new" },
  }))));
  expect(host.querySelector(".tool-run-edits")).toBeNull();
});

it("starts a new run only after assistant text", async () => {
  await render([
    tool("a", "ls"), tool("b", "pwd"),
    message("m", "接下来检查构建。"),
    tool("c", "npm run build"), tool("d", "npm test"),
    thought("t"),
    tool("e", "git status"),
  ]);
  expect(toggles()).toHaveLength(2);
  expect(toggles().map(toggle => toggle.dataset.hiddenCalls)).toEqual(["1","2"]);
  expect(toggles().map(toggle => toggle.textContent)).toEqual(["执行了 2 条命令", "执行了 3 条命令"]);
  expect(titles()).toEqual([]);
  expect(host.textContent).toContain("接下来检查构建。");
});

it("only fetches and displays thinking in detailed mode, which lists every step", async () => {
  const live = item("t2", "activity", JSON.stringify({ type: "thought", status: "running", liveText: "看看测试" }));
  const steps = [thought("t1"), tool("a", "ls"), live];
  await render(steps);
  expect(host.textContent).toBe("执行了 1 条命令");
  await act(async () => toggles()[0].click());
  expect(host.querySelector(".thought-line")).toBeNull();
  await render(steps, "trn_one", "detailed");
  expect(toggles()).toHaveLength(0);
  expect(titles()).toEqual(["ls"]);
  expect(host.querySelector(".thought-marquee")?.textContent).toBe("看看测试");
});

it("folds computer-use actions with the other steps", async () => {
  const action = item("cu", "computer_use", JSON.stringify({ tool: "click", mode: "background" }));
  await render([thought("t"), action, tool("a", "ls")], null);
  const [toggle] = toggles();
  expect(toggle.textContent).toContain("电脑操作 1 次");
  expect(toggle.textContent).toContain("执行了 1 条命令");
  await act(async () => toggle.click());
  expect(host.querySelectorAll(".tool-run-list > *")).toHaveLength(2);
});

it("never combines calls from different turns", async () => {
  await render([tool("a", "ls"), tool("b", "pwd"), { ...tool("c", "npm test"), turnId: "trn_two" }], "trn_two");
  expect(toggles().map(toggle => toggle.textContent)).toEqual(["执行了 2 条命令","执行了 1 条命令"]);
});

it("keeps approval-waiting calls on screen and folds running and failed ones", async () => {
  await render([
    tool("a", "ls"),
    tool("b", "rm -rf build", "awaiting_approval"),
    tool("c", "npm run build", "failed"),
    tool("d", "git status"),
    tool("e", "npm test", "running"),
  ]);
  const toggle = toggles()[1];
  expect(toggle.classList.contains("activity-running")).toBe(true);
  expect(titles()).toEqual(["rm -rf build"]);
  expect(toggle.dataset.hiddenCalls).toBe("2");
  expect(toggle.querySelector(".activity-status-failed")?.textContent).toBe("失败 1 次");
  await act(async () => toggle.click());
  const failedRow = [...host.querySelectorAll(".activity-line")].find((row) => row.textContent?.includes("npm run build"))!;
  expect(failedRow.querySelector(".activity-status-failed")!.textContent).toBe("失败");
});

it("shows no fold when every call must stay visible", async () => {
  await render([tool("a", "rm -rf build", "awaiting_approval"), tool("b", "npm test", "pending_approval")]);
  expect(toggles()).toHaveLength(0);
  expect(titles()).toEqual(["rm -rf build", "npm test"]);
});

it("folds parallel calls immediately and keeps the same group while results stream in", async () => {
  const a = tool("a", "lsof -a -p 79338 -d cwd -Fn", "running");
  const b = item("b", "activity", JSON.stringify({ type: "tool", name: "Read", status: "in_progress", input: { file_path: "electron/main.ts" } }));
  const c = tool("c", "npm run build", "started");
  const complete = (call: TimelineItem) => ({ ...call, text: JSON.stringify({ ...JSON.parse(call.text), status: "completed" }) });
  await render([a, b]);
  expect(toggles()).toHaveLength(1);
  const toggle = toggles()[0];
  expect(toggle.textContent).toBe("终端 1 次 · 读取 1 次");
  expect(titles()).toEqual([]);
  expect(host.querySelector(".tool-run-list")).toBeNull();
  for (const calls of [[a, b, c], [a, complete(b), complete(c)], [complete(a), complete(b), complete(c)]]) {
    await render(calls);
    expect(toggles()).toEqual([toggle]);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(toggle.dataset.hiddenCalls).toBe("2");
    expect(titles()).toEqual([]);
    expect(host.querySelector(".tool-run-list")).toBeNull();
    expect(toggle.classList.contains("activity-running")).toBe(calls.some(call => JSON.parse(call.text).status !== "completed"));
  }
  await act(async () => toggle.click());
  expect(titles()).toEqual(["lsof -a -p 79338 -d cwd -Fn", "electron/main.ts", "npm run build"]);
});

it("folds legacy tool.started entries before they complete", async () => {
  await render([item("a", "tool.started", "read a"), item("b", "tool.started", "read b")]);
  expect(toggles()).toHaveLength(1);
  expect(toggles()[0].classList.contains("activity-running")).toBe(true);
  expect(toggles()[0].textContent).toBe("工具 2 次");
  expect(host.querySelector(".tool-run-list")).toBeNull();
  await act(async () => toggles()[0].click());
  expect(host.querySelectorAll('.tool-run-list [data-kind="tool.started"]')).toHaveLength(2);
});

it("keeps the latest approval visible when other calls are folded", async () => {
  await render([tool("a", "pwd", "running"), tool("b", "npm run build", "pending_approval")]);
  expect(toggles()).toHaveLength(1);
  expect(toggles()[0].textContent).toBe("终端 1 次");
  expect(titles()).toEqual(["npm run build"]);
  expect(host.querySelector(".conversation-activity")?.closest(".tool-run-list")).toBeNull();
  await render([tool("a", "pwd", "running"), tool("b", "npm run build", "completed")]);
  expect(host.querySelector(".tool-run-list")).toBeNull();
  expect(toggles()[0].classList.contains("activity-running")).toBe(true);
});

it("folds a failed call with the rest of its run", async () => {
  await render([tool("a", "cat AGENTS.md", "failed"), tool("b", "cat README.md")], null);
  expect(toggles()).toHaveLength(1);
  expect(titles()).toEqual([]);
  expect(toggles()[0].textContent).toContain("终端 2 次");
});

it("shows a lone failed call as its own row", async () => {
  await render([tool("a", "cat AGENTS.md", "failed")], null);
  expect(toggles()).toHaveLength(0);
  expect(titles()).toEqual(["cat AGENTS.md"]);
});

it("expands to the same rows the unfolded timeline renders", async () => {
  const run = [tool("a", "ls"), tool("b", "npm run build", "failed"), tool("c", "npm test")];
  await render(run.slice(0, 1), "trn_one", "detailed");
  const single = host.querySelector(".conversation-activity")!.outerHTML;
  await render(run);
  await act(async () => toggles()[0].click());
  expect(toggles()[0].getAttribute("aria-expanded")).toBe("true");
  expect(titles()).toEqual(["ls", "npm run build", "npm test"]);
  expect(host.querySelectorAll(".tool-run-list > *")).toHaveLength(3);
  expect(host.querySelector(".conversation-activity")!.outerHTML).toBe(single);
  // Opening a row inside the run keeps working as before.
  const details = host.querySelector<HTMLDetailsElement>(".conversation-activity")!;
  await act(async () => details.querySelector("summary")!.click());
  expect(details.open).toBe(true);
  expect(details.querySelector(".terminal-activity-command")!.textContent).toContain("ls");
  await act(async () => toggles()[0].click());
  expect(titles()).toEqual([]);
});

it("folds history the same way once the turn is over", async () => {
  const completion = { startedAt: "2026-11-10T10:00:00Z", completedAt: "2026-11-10T10:01:00Z" };
  await render([
    { ...item("p", "user_message", "打包"), turnCompletion: completion },
    message("m1", "先检查。"),
    tool("a", "ls"), tool("b", "npm run build", "running"), tool("c", "npm test"),
    message("final", "完成了。"),
  ], null);
  const process = host.querySelector<HTMLDetailsElement>(".turn-process")!;
  await act(async () => process.querySelector("summary")!.click());
  await act(async () => process.dispatchEvent(new Event("toggle")));
  // A call left "running" by a finished turn is no longer in progress.
  expect(toggles()).toHaveLength(1);
  expect(toggles()[0].dataset.hiddenCalls).toBe("2");
  expect(toggles()[0].classList.contains("activity-running")).toBe(false);
  expect(titles()).toEqual([]);
});

it("keeps only the latest update in compact mode and reveals earlier messages on demand", async () => {
  const many = Array.from({ length: 50 }, (_, i) => [
    message("m" + i, "进度 " + i), tool("a" + i, "ls"), thought("t" + i), tool("b" + i, "pwd"),
  ]).flat();
  await render(many, "trn_one", "compact");
  expect(host.querySelectorAll(".turn-process")).toHaveLength(1);
  expect(host.querySelector(".turn-preview")?.textContent).toBe("进度 49");
  expect(host.querySelectorAll("[data-kind]")).toHaveLength(0);
  expect(toggles()).toHaveLength(0);
  const details = host.querySelector<HTMLDetailsElement>(".turn-process")!;
  await act(async () => { details.open = true; details.dispatchEvent(new Event("toggle")); });
  expect(host.querySelectorAll('[data-kind="assistant_message"]')).toHaveLength(50);
  expect(toggles()).toHaveLength(50);
  await render([...many, message("final", "测试通过")], "trn_one", "compact");
  expect(host.querySelector(".turn-process")).toBe(details);
  expect(details.open).toBe(true);
  expect(host.lastElementChild?.textContent).toBe("测试通过");
});

it("keeps direct replies, approvals, errors and user input visible in compact mode", async () => {
  await render([message("m", "答案")], "trn_one", "compact");
  expect(host.querySelector(".turn-process")).toBeNull();
  await render([item("p","user_message","验证"), message("m","检查中"), tool("a","ls"),
    tool("b","needs approval","needs_approval"), item("e","system_message","已中断")], "trn_one", "compact");
  expect(host.textContent).toContain("验证");
  expect(host.textContent).toContain("已中断");
  expect(titles()).toEqual(["needs approval"]);
});

const activity = (id: string, data: object) => item(id, "activity", JSON.stringify(data));
const checklist = (id: string, name: string, input: object, extra = {}) => activity(id, {
  type: "tool", name, status: "completed", input, planSessionId: "session", ...extra,
});
const card = () => host.querySelector<HTMLElement>(".agent-plan")!;
const heading = () => card().querySelector<HTMLButtonElement>(".plan-heading")!;
it("replays successful Claude operations and isolates child tools and session IDs", async () => {
  const create = checklist("c","TaskCreate",{ subject:"部署", activeForm:"正在部署" },{ planTaskId:"1" });
  const start = checklist("s","TaskUpdate",{ taskId:"1", status:"in_progress" });
  const finish = checklist("f","TaskUpdate",{ taskId:"1", status:"completed" });
  const items = [create, start, checklist("child","TaskUpdate",{taskId:"1",status:"deleted"},{parentId:"other"}),
    checklist("no","TaskUpdate",{taskId:"1",status:"completed"},{status:"failed"}),
    checklist("foreign","TaskUpdate",{taskId:"1",status:"completed"},{planSessionId:"other"})];
  await render(items);
  expect(card().textContent).toContain("正在部署");
  expect(card().textContent).toContain("0 / 1");
  expect(host.textContent).not.toContain("TaskCreate");
  expect(host.textContent).toContain("失败");
  await act(async () => heading().click());
  const original = card();
  await render([...items, message("m","刚收到更新")]);
  expect(card()).toBe(original);
  expect(heading().getAttribute("aria-expanded")).toBe("false");
  await render([create,start,finish]);
  expect(heading().textContent).toContain("1 / 1");
  expect(heading().getAttribute("aria-expanded")).toBe("false");
  await render([create,start,finish,checklist("delete","TaskUpdate",{taskId:"1",status:"deleted"})]);
  expect(card()).toBeNull();
});

it("keeps the current item in a five-item window and replaces TodoWrite snapshots", async () => {
  const todos = Array.from({length:9}, (_,i) => ({content:"步骤 " + i, status:i === 7 ? "in_progress" : "pending"}));
  const list = checklist("list","TodoWrite",{todos});
  await render([list]);
  expect(card().querySelectorAll("li")).toHaveLength(5);
  expect(card().querySelector('[data-status="running"]')?.textContent).toBe("步骤 7");
  await act(async () => card().querySelector<HTMLButtonElement>(".plan-more")!.click());
  expect(card().querySelectorAll("li")).toHaveLength(9);
  await render([list,checklist("update","TodoWrite",{todos:[]})]);
  expect(card()).toBeNull();
});

it("restores native snapshots once and never marks interrupted work complete", async () => {
  const list = activity("plan:current",{type:"plan",title:"验证构建",entries:[
    {title:"安装",status:"completed"},{title:"测试",status:"in_progress"}]});
  const prompt = item("p","user_message","开始");
  await render([prompt,list,message("m","继续执行")]);
  expect(host.lastElementChild).toBe(card());
  expect(card().textContent).toContain("验证构建");
  await render([prompt,list,item("e","system_message","已中断")],null);
  expect(heading().textContent).toContain("1 / 2");
  await act(async () => heading().click());
  expect(card().querySelector('[data-status="running"]')).toBeNull();
  expect(card().querySelector('[data-status="unknown"]')?.textContent).toBe("测试");
  await render([prompt,activity("plan:current",{type:"plan",entries:[]})]);
  expect(card()).toBeNull();
});

it("uses the agent's short description for a single Bash operation", async () => {
  await render([activity("cmd", {type:"tool", name:"Bash", status:"completed",
    input:{command:"node scripts/build", description:"构建桌面应用"}})]);
  expect(toggles()[0].textContent).toBe("构建桌面应用");
  await act(async () => toggles()[0].click());
  expect(titles()).toEqual(["node scripts/build"]);
});

it("restores a task list across turns in the same session without altering the earlier snapshot", async () => {
  const list = checklist("a","TaskList",{}, {planTasks:[{id:"1",subject:"构建",status:"pending"}]});
  const update = checklist("b","TaskUpdate",{taskId:"1",status:"completed"});
  await render([item("p","user_message","开始"),list,{...update,turnId:"trn_two"}], "trn_two");
  expect([...host.querySelectorAll(".plan-heading")].map(h => h.textContent)).toEqual(["任务清单0 / 1","任务清单1 / 1"]);
  expect(host.textContent).not.toContain("TaskUpdate");
});
