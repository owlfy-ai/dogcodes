// @vitest-environment jsdom
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { clearWorkspacePaths, recordWorkspacePath } from "../recentWorkspaceFiles";
import { readEditor, setCaret } from "./InlinePrompt";
import { ComposerForm } from "./ComposerForm";
import { useLan } from "../LanProjects";
import { lanCall } from "../lanApi";
import { MentionReply } from "./BotCall";
import { useJobs } from "./mentionJobs";
import { identity, type Context } from "./context";
import { setGlobalResolvedLanguage } from "../i18n";
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tauri-apps/api/core")>()),
  invoke: vi.fn(),
}));
vi.mock("../LanProjects", async (original) => ({
  ...(await original<typeof import("../LanProjects")>()),
  useLan: vi.fn(() => null),
}));
vi.mock("../lanApi", async (original) => ({ ...(await original<typeof import("../lanApi")>()), lanCall: vi.fn() }));
let root: Root, container: HTMLDivElement, ctx: Context;
const submit = vi.fn(),
  open = vi.fn(),
  picker = vi.fn();
const input = () => container.querySelector("textarea")!;
const editor = () => container.querySelector<HTMLElement>("textarea, .composer-inline")!;
const value = () => readEditor(editor()).value;
const type = async (text: string) =>
  act(async () => {
    const el = input();
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(el, text);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
const press = async (key: string, options: KeyboardEventInit = {}) =>
  act(async () => {
    editor().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options }));
  });
const click = async (selector: string) =>
  act(async () => {
    document.querySelector<HTMLButtonElement>(selector)!.click();
  });
const flush = () =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(150);
  });
function Fixture({ context }: { context: Context }) {
  const [draft, edit] = useState("");
  return (
    <>
      {useJobs(context.scope).map((job) => (
        <MentionReply key={job.operation} job={job} client={context.client} origin={context.scope} />
      ))}
      <ComposerForm draft={draft} edit={edit} context={context} submit={submit}>
        <button type="button" className="composer-model-trigger" onClick={picker}>
          model
        </button>
        <button type="submit" className="send">
          send
        </button>
      </ComposerForm>
    </>
  );
}
beforeEach(async () => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  clearWorkspacePaths("tsk_chat");
  localStorage.clear();
  sessionStorage.clear();
  setGlobalResolvedLanguage("en");
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("requestAnimationFrame", (cb: () => void) => setTimeout(cb, 0));
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  const executor = { providerId: "codex", installationId: null };
  ctx = {
    scope: "a",
    task: "tsk_chat",
    agents: [{ executor }],
    current: executor,
    timeline: [],
    projects: [],
    open,
    project: {
      projectId: "prj_1",
      displayName: "Repo",
      path: "/first",
      additionalDirectories: ["/second"],
      taskCount: 1,
      streamVersion: 1,
    },
  };
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => root.render(<Fixture context={ctx} />));
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});
it("keeps input mounted when changing scope, closes during IME and routes shortcuts without a turn", async () => {
  await type("/dif");
  expect(document.querySelector('[role="option"]')?.textContent).toContain("/diff");
  await press("Enter", { isComposing: true });
  await press("Enter", { keyCode: 229 });
  expect(open).not.toHaveBeenCalled();
  await press("Tab");
  expect(open).toHaveBeenCalledWith("changes");
  const textarea = input();
  await act(async () => root.render(<Fixture context={{ ...ctx, scope: "b", task: null, bot: true }} />));
  expect(input()).toBe(textarea);
  for (const name of ["model", "agent"]) {
    await type("/" + name);
    await press("Enter");
  }
  expect(picker).toHaveBeenCalledTimes(2);
  expect(submit).not.toHaveBeenCalled();
});
it("recognizes only a selected root, supports undo/remount and sends the path only without a preview", async () => {
  vi.mocked(invoke).mockImplementation(async (_name, args: any) =>
    args.query.action.kind === "files"
      ? { files: [0, 1].map((root) => ({ root, path: "src/index.ts", directory: false })) }
      : ({ version: "1", text: "token=secret" } as any)
  );
  await type("看看@index");
  await flush();
  await press("ArrowDown");
  await press("Enter");
  await flush();
  expect(value()).toContain("#2/src/index.ts");
  expect(editor().textContent).not.toContain("@【");
  expect(editor().querySelector("bdi")?.textContent).toBe("index.ts");
  expect(editor().querySelectorAll(".composer-ref")).toHaveLength(1);
  expect(editor().querySelector(".composer-ref button")?.getAttribute("data-tooltip")).toContain("#2");
  await press("z", { ctrlKey: true });
  expect(value()).toBe("看看@index");
  await press("z", { ctrlKey: true, shiftKey: true });
  expect(value()).toContain("#2/src/index.ts");
  await act(async () => root.render(<Fixture key="restore" context={ctx} />));
  expect(value()).toContain("#2/src/index.ts");
  vi.mocked(invoke).mockClear();
  await click(".send");
  expect(document.querySelector("dialog")).toBeNull();
  expect(invoke).not.toHaveBeenCalled();
  expect(submit).toHaveBeenCalledTimes(1);
  expect(submit.mock.calls[0][1]).toBe("看看/second/src/index.ts");
});
it("cancels stale searches, rejects unbound references and sends unknown commands as text", async () => {
  let finish!: (data: unknown) => void;
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      })
  );
  await type("@stale");
  await flush();
  await type("/run");
  await act(async () => finish({ files: [{ root: 0, path: "stale.ts", directory: false }] }));
  expect(document.querySelector('[role="listbox"]')?.textContent).not.toContain("stale.ts");
  await press("Escape");
  expect(document.querySelector('[role="listbox"]')).toBeNull();
  await type("@【#1/private】");
  await click(".send");
  expect(container.querySelector('[role="alert"]')).toBeTruthy();
  await type("/nonesuch");
  await click(".send");
  expect(document.querySelector("dialog")).toBeNull();
  expect(submit).toHaveBeenCalledTimes(1);
});
it("inserts skills from a partial slash selection and preserves their source", async () => {
  const skill = {
    root: 0,
    name: "review",
    path: "review/SKILL.md",
    source: "#1/.agents/skills",
    description: "",
    version: "sha",
  };
  vi.mocked(invoke).mockResolvedValue([skill]);
  await type("/ski");
  await press("Enter");
  await act(async () => {
    await Promise.resolve();
  });
  vi.mocked(invoke)
    .mockResolvedValueOnce([skill])
    .mockResolvedValueOnce({ version: "sha", text: "inspect the selected change" });
  await click(".composer-choice-list button");
  await click("dialog .app-dialog-button--primary");
  expect(value()).toContain("@【review · #1/.agents/skills】");
  expect(value()).not.toContain("/ski ");
  expect(submit).not.toHaveBeenCalled();
});
it("never interprets a typed machine label as permission to dispatch locally", async () => {
  await type("/review @Windows·Claude");
  await click(".send");
  expect(container.querySelector('[role="alert"]')).toBeTruthy();
  expect(invoke).not.toHaveBeenCalled();
  expect(submit).not.toHaveBeenCalled();
});
it("hands off directly to the selected destination without a separate switch or preview", async () => {
  const executor = { providerId: "claude-code", installationId: "B" };
  const context = { ...ctx, client: {} as any, agents: [...ctx.agents, { executor }], switchAgent: vi.fn() };
  await act(async () => root.render(<Fixture context={context} />));
  await type("/handoff check this");
  await click(".send");
  expect(document.querySelector("dialog")).toBeNull();
  expect(submit).toHaveBeenCalledWith(expect.anything(), expect.stringContaining("check this"), executor);
  expect(context.switchAgent).not.toHaveBeenCalled();
});
it("stores project notes with explicit project scope and never turns a memory action into a chat request", async () => {
  vi.mocked(invoke).mockResolvedValue([]);
  const workflow = vi.fn(async () => []);
  await act(async () => root.render(<Fixture context={{ ...ctx, client: { workflow } as any }} />));
  await type("/skills");
  await click(".send");
  await click("dialog .app-dialog-button");
  await act(async () => {
    const note = document.querySelector<HTMLTextAreaElement>("dialog textarea")!;
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(note, "Keep the API stable");
    note.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await click("dialog .app-dialog-button--primary");
  expect(workflow).toHaveBeenCalledWith(
    expect.objectContaining({ type: "save_memory", projectId: "prj_1", version: 0, text: "Keep the API stable" })
  );
  expect(submit).not.toHaveBeenCalled();
});
it("keeps unsupported retired actions out of the picker and never sends them as chat", async () => {
  vi.mocked(invoke).mockResolvedValue([]);
  for (const name of ["verify", "fix", "usage", "test", "memory"]) {
    await type("/" + name);
    await flush();
    expect(document.querySelector('[role="listbox"]')?.textContent).not.toContain("/" + name);
    await click(".send");
    expect(value()).toBe("/" + name);
    expect(container.querySelector('[role="alert"]')).toBeTruthy();
  }
  expect(document.querySelector("dialog")).toBeNull();
  expect(picker).not.toHaveBeenCalled();
  expect(submit).not.toHaveBeenCalled();
});
it("only notifies an explicitly requested Bot and correlates the reply to the same request", async () => {
  const sent: string[] = [];
  const workflow = vi.fn(async (input: any) => {
    const call = input.call ?? input;
    if (call.type === "bots") return [{ id: "bot_1", name: "Auditor" }];
    if (call.type === "memories") return [];
    expect(input.botId).toBe("bot_1");
    if (call.request.action === "profile") return { version: 7 };
    if (call.request.action === "send") {
      expect(call.request.projectId).toBe("prj_1");
      expect(call.request.version).toBe(7);
      sent.push(call.request.requestId);
      return {};
    }
    expect(call.request).toEqual({ action: "mention_result", requestId: sent[0] });
    return { question: "please check", sequence: 7, thread: 0, pending: false, response: { text: "Verified reply" } };
  });
  vi.mocked(invoke).mockResolvedValue({ files: [] });
  await act(async () => root.render(<Fixture context={{ ...ctx, client: { workflow } as any }} />));
  await type("please check @Auditor");
  await flush();
  await press("Enter");
  await flush();
  await click(".send");
  expect(document.querySelector("dialog")).toBeNull();
  expect(sent).toHaveLength(1);
  await flush();
  expect(container.querySelector(".composer-results")).toBeNull();
  expect(container.querySelector(".bot-exchange")?.textContent).toContain("Verified reply");
  expect(submit).not.toHaveBeenCalled();
  await type("follow up");
  await click(".send");
  expect(submit).toHaveBeenCalledWith(
    expect.anything(),
    expect.stringMatching(/^follow up[\s\S]*Verified reply/),
    undefined
  );
  expect(sent).toHaveLength(1);
  expect(JSON.stringify(localStorage)).not.toContain("Verified reply");
});

it("restores an old Bot card without resending, retries in place and routes follow-ups back to the host", async () => {
  const sent: string[] = [];
  const workflow = vi.fn(async (input: any) => {
    const r = input.call.request;
    expect(input.botId).toBe("guest");
    if (r.action === "profile") return { version: 8 };
    if (r.action === "send") {
      expect(r.text).toBe("Status?");
      sent.push(r.requestId);
      return {};
    }
    expect(r.action).toBe("mention_result");
    return {
      question: "Status?",
      sequence: 7,
      thread: 4,
      pending: false,
      response: r.requestId === "cmd_old" ? { error: "unavailable" } : { text: "Ready" },
    };
  });
  const context = { ...ctx, task: null, bot: true, botId: "host", scope: "bot:host:0:", client: { workflow } as any };
  localStorage.setItem(
    "dogcodes.botCall." + identity({ ...context, scope: "bot:host:0:prj_1" }),
    JSON.stringify({ id: "cmd_old", bot: "guest", label: "Guest" })
  );
  await act(async () => root.render(<Fixture context={context} />));
  expect(sent).toHaveLength(0);
  expect(container.querySelector(".bot-user")?.textContent).toContain("@Guest Status?");
  expect(container.querySelector(".bot-exchange [role=alert]")?.textContent).not.toContain("unavailable");
  await click(".bot-exchange [role=alert] button");
  expect(sent).toHaveLength(1);
  expect(sent[0]).not.toBe("cmd_old");
  expect(container.querySelectorAll(".bot-exchange")).toHaveLength(1);
  expect(container.querySelector(".bot-reply")?.textContent).toContain("Ready");
  const show = vi.fn();
  window.addEventListener("dogcodes:open-bot-exchange", show, { once: true });
  await click(".mention-author");
  expect(show.mock.calls[0][0].detail).toMatchObject({ botId: "guest", thread: 4, sequence: 7 });
  await type("summarize");
  await click(".send");
  expect(submit).toHaveBeenCalledWith(expect.anything(), expect.stringContaining("Ready"), undefined);
  expect(sent).toHaveLength(1);
  await act(async () => root.render(<Fixture context={{ ...context, scope: "bot:host:8:prj_1" }} />));
  expect(container.querySelector(".bot-exchange")).toBeNull();
});

it("appends delayed results without moving or reselecting an existing suggestion", async () => {
  let resolve!: (data: unknown) => void;
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((done) => {
        resolve = done;
      })
  );
  await act(async () => root.render(<Fixture context={{ ...ctx, projects: [ctx.project!] }} />));
  await type("@");
  await press("ArrowDown");
  const items = () => Array.from(document.querySelectorAll('[role="option"]'));
  const before = items();
  const active = document.querySelector('[aria-selected="true"]');
  expect(before[1]).toBe(active);
  await flush();
  await act(async () => resolve({ files: [{ root: 0, path: "README.md", directory: false }] }));
  expect(items().at(-1)?.textContent).toContain("README.md");
  before.forEach((option, index) => expect(items()[index]).toBe(option));
  expect(document.querySelector('[aria-selected="true"]')).toBe(active);
  expect(document.querySelector<HTMLElement>('[role="listbox"]')?.style.height).toBeTruthy();
});

it("edits around inline references and removes only the chosen occurrence", async () => {
  await type("check @");
  await press("Enter");
  await flush();
  const one = value();
  const inline = editor();
  await act(async () => {
    inline.append("and @");
    setCaret(inline, one.length + 5);
    inline.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await press("Enter");
  await flush();
  expect(editor().querySelectorAll(".composer-ref")).toHaveLength(2);
  await click(".composer-ref:last-of-type button + button");
  await flush();
  expect(value()).toBe(one + "and ");
  setCaret(editor(), one.length);
  await press("Backspace");
  await flush();
  expect(input().value).toBe("check and ");
  expect(input().selectionStart).toBe(6);
  expect(submit).not.toHaveBeenCalled();
});

it("keeps plain-text paste, IME, multiline and clipboard edits independent of reference metadata", async () => {
  await type("@changes");
  await press("Enter");
  const token = value();
  await press("Enter", { isComposing: true });
  expect(document.querySelector("dialog")).toBeNull();
  await press("Enter", { shiftKey: true });
  const clipboard = { files: [], getData: () => "one\r\ntwo", setData: vi.fn() };
  const dispatch = (name: string) =>
    act(async () => {
      const e = new Event(name, { bubbles: true, cancelable: true });
      Object.defineProperty(e, "clipboardData", { value: clipboard });
      editor().dispatchEvent(e);
    });
  await dispatch("paste");
  expect(value()).toBe(token + "\none\ntwo");
  window.getSelection()!.selectAllChildren(editor());
  await dispatch("copy");
  expect(clipboard.setData).toHaveBeenCalledWith("text/plain", "Current changes \none\ntwo");
  await dispatch("cut");
  expect(input().value).toBe("");
  await press("z", { ctrlKey: true });
  expect(value()).toBe(token + "\none\ntwo");
});

it("keeps matching files mounted and highlighted through debounce, slow reads and out-of-order results", async () => {
  const file = (path: string) => ({ root: 0, path, directory: false });
  const pending = new Map<string, (result: unknown) => void>();
  vi.mocked(invoke).mockImplementation(
    (_name, args: any) => new Promise((done) => pending.set(args.query.action.query, done))
  );
  const finish = (query: string, ...paths: string[]) => act(async () => pending.get(query)!({ files: paths.map(file) }));
  const options = () => Array.from(document.querySelectorAll('[role="option"]'));
  await type("@zz");
  await flush();
  await finish("zz", "zzabc.ts", "zzabcd.ts");
  await press("ArrowDown");
  const [first, second] = options();
  expect(second.getAttribute("aria-selected")).toBe("true");
  for (const query of ["zza", "zzab", "zzabc"]) {
    await type("@" + query);
    expect(options()[0]).toBe(first);
    expect(options()[1]).toBe(second);
    await flush();
    expect(options()[1]).toBe(second);
    expect(second.getAttribute("aria-selected")).toBe("true");
    expect(document.querySelector('[role="listbox"] [role="status"]')).toBeNull();
  }
  await finish("zzabc", "zzabc.ts", "zzabcd.ts", "zzabc-new.ts");
  await finish("zzab", "zzab-old.ts");
  await finish("zza", "zza-old.ts");
  expect(options()).toHaveLength(3);
  expect(options()[1]).toBe(second);
  expect(options()[2].textContent).toContain("zzabc-new.ts");
  await press("Enter");
  expect(value()).toContain("#1/zzabcd.ts");
});

it("holds a non-matching page without allowing stale picks and clears it on no matches, failure or dismissal", async () => {
  const files = [{ root: 0, path: "zzabc.ts", directory: false }];
  vi.mocked(invoke)
    .mockResolvedValueOnce({ files })
    .mockResolvedValueOnce({ files: [] })
    .mockResolvedValueOnce({ files })
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce({ files });
  const option = () => document.querySelector<HTMLButtonElement>('[role="option"]');
  for (const suffix of ["x", "y", "z"]) {
    await type("@zz");
    await flush();
    const old = option();
    expect(old?.textContent).toContain("zzabc.ts");
    await type("@zz" + suffix);
    expect(option()).toBe(old);
    expect(old?.getAttribute("aria-disabled")).toBe("true");
    await press("Enter");
    await click('[role="option"]');
    expect(value()).toBe("@zz" + suffix);
    expect(submit).not.toHaveBeenCalled();
    if (suffix === "z") {
      await press("Escape");
      await type("@zza");
      expect(option()).toBeNull();
    } else {
      await flush();
      expect(option()).toBeNull();
      expect(document.querySelector('[role="status"]')).toBeTruthy();
    }
  }
});

it("does not flash filtered files back into the list between rapid edits", async () => {
  vi.mocked(invoke).mockResolvedValue({
    files: ["zzone.ts", "zztwo.ts"].map((path) => ({ root: 0, path, directory: false })),
  });
  await type("@zz");
  await flush();
  const file = document.querySelector('[role="option"]');
  for (const query of ["zzon", "zzonx", "zzon", "zz", "z", ""]) {
    await type("@" + query);
    expect(file?.isConnected).toBe(true);
    expect(document.querySelector('[role="listbox"]')?.textContent).not.toContain("zztwo.ts");
  }
  await flush();
  expect(document.querySelector('[role="listbox"]')?.textContent).toContain("zztwo.ts");
});

it("sends a project mention with Enter and never scans the project or opens a confirmation dialog", async () => {
  const project = {
    ...ctx.project!,
    projectId: "prj_two" as const,
    displayName: "icmingjia",
    path: "/work/icmingjia",
    additionalDirectories: [],
  };
  const client = { bootstrap: async () => ({ projects: [project] }) };
  await act(async () => root.render(<Fixture context={{ ...ctx, projects: [project], client: client as any }} />));
  await type("explain @icming");
  await press("Enter");
  await flush();
  expect(editor().querySelector(".composer-ref")).toBeTruthy();
  await press("Enter");
  expect(submit).toHaveBeenCalledWith(expect.anything(), "explain /work/icmingjia", undefined);
  expect(submit).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalled();
  expect(document.querySelector("dialog")).toBeNull();
});
it("keeps the draft if the project becomes inaccessible and never falls back to a different project", async () => {
  const project = { ...ctx.project!, displayName: "OtherProject" };
  await act(async () =>
    root.render(
      <Fixture context={{ ...ctx, projects: [project], client: { bootstrap: async () => ({ projects: [] }) } as any }} />
    )
  );
  await type("explain @OtherProject");
  await press("Enter");
  await click(".send");
  expect(document.querySelector("dialog")).toBeNull();
  expect(container.querySelector('[role="alert"]')).toBeTruthy();
  expect(editor().querySelector(".composer-ref")).toBeTruthy();
  expect(submit).not.toHaveBeenCalled();
});

const labels = () => Array.from(document.querySelectorAll('[role="option"] bdi'), (e) => e.textContent);
const option = async (name: string) =>
  act(async () => {
    const i = labels().indexOf(name);
    expect(i, labels().join(",")).toBeGreaterThanOrEqual(0);
    document.querySelectorAll<HTMLButtonElement>('[role="option"]')[i].click();
  });
function paired() {
  const remote = { key: "win", machine: "WinBox", id: "win-repo", name: "Repo", version: 3 };
  vi.mocked(useLan).mockReturnValue({
    status: { enabled: true, links: [{ key: "win", revision: "rev" }] },
    catalogs: new Map([
      [
        "win",
        {
          name: "WinBox",
          assistants: ["codex"],
          bots: [{ id: "b", name: "Scout" }],
          projects: [remote, { ...remote, name: "Two", id: "two" }],
        },
      ],
    ]),
    histories: new Map(),
  } as any);
  vi.mocked(lanCall).mockResolvedValue({ Project: { agents: ["codex", "claude-code"] } });
  return remote;
}
it("limits / to usable features, keeping aliases and compare searchable", async () => {
  const context = {
    ...ctx,
    features: ["changes", "runs", "reviews", "fork"],
    start: vi.fn(),
    fresh: vi.fn(),
    onFork: vi.fn(),
    agents: [...ctx.agents, { executor: { providerId: "claude-code", installationId: null } }],
  };
  await act(async () => root.render(<Fixture context={context} />));
  vi.mocked(invoke).mockResolvedValue([]);
  await type("/");
  await flush();
  expect(labels()).toEqual([
    "/new",
    "/model",
    "/fork",
    "/side",
    "/review",
    "/handoff",
    "/compact",
    "/skills",
    "/diff",
    "/commit",
    "/run",
  ]);
  expect(document.querySelector("[role=listbox]")!.textContent).toContain("Summarize");
  await type("/compare");
  expect(labels()[0]).toBe("/compare");
  await type("/btw");
  expect(labels()[0]).toBe("/side");
  await type("/terminal");
  await click(".send");
  expect(open).not.toHaveBeenCalled();
  expect(value()).toBe("/terminal");
  expect(submit).not.toHaveBeenCalled();
});
it("shares recent tree visits with @, keeps file references singular and isolates conversations", async () => {
  const f = { root: 1, path: "src/recent.ts", directory: false };
  recordWorkspacePath("tsk_chat", f);
  vi.mocked(invoke).mockResolvedValue({ files: [f] });
  await type("@");
  expect(labels()[0]).toBe("recent.ts");
  await flush();
  expect(labels().filter((s) => s === "recent.ts")).toHaveLength(1);
  expect(document.querySelector(".cs-group")!.textContent).toBe("Recent");
  expect(labels()).not.toContain("Latest run error");
  await type("");
  await act(async () => root.render(<Fixture context={{ ...ctx, task: "tsk_else", scope: "b" }} />));
  await type("@");
  expect(labels()).not.toContain("recent.ts");
});
it("drills down a paired host without querying every project and supports keyboard back", async () => {
  paired();
  await type("ask @WinBox");
  await flush();
  expect(labels()).toEqual(["WinBox"]);
  await press("ArrowRight");
  expect(labels()).toContain("Repo");
  expect(labels()).toContain("Scout");
  expect(lanCall).not.toHaveBeenCalled();
  await option("Repo");
  expect(lanCall).toHaveBeenCalledExactlyOnceWith({ type: "read", key: "win", project: "win-repo" });
  expect(labels()).toContain("Codex");
  await press("Escape");
  expect(labels()).toContain("Repo");
  await press("ArrowLeft");
  expect(labels()).toContain("WinBox");
  await press("Enter");
  await option("Repo");
  await option("Codex");
  expect(value()).toContain("WinBox · Repo · Codex");
});
it.each(["run", "terminal", "diff", "commit", "phone", "browser", "model", "side", "skills"])(
  "never drops a selected remote project when dispatching /%s",
  async (name) => {
    paired();
    await type("/" + name + " @Repo");
    await option("WinBox · Repo");
    await option("Default Agent");
    const draft = value();
    await click(".send");
    expect(open).not.toHaveBeenCalled();
    expect(picker).not.toHaveBeenCalled();
    expect(submit).not.toHaveBeenCalled();
    expect(container.querySelector("[role=alert]")).toBeTruthy();
    expect(value()).toBe(draft);
    expect(lanCall).toHaveBeenCalledTimes(1);
  }
);
it("shows only advertised commands, resolves collisions and sends the exact ACP invocation", async () => {
  const rows = ["model", "compact", "usage", "plugin:lint", "PLUGIN:lint", "bad command"].map((name) => ({
    name,
    description: "native action",
    hint: "file",
  }));
  vi.mocked(invoke).mockImplementation(async (_name, args: any) => (args.query.action.kind === "commands" ? rows : []));
  await act(async () => root.render(<Fixture context={{ ...ctx, fresh: vi.fn() }} />));
  await type("/");
  await flush();
  expect(labels().filter((n) => n === "/model")).toHaveLength(1);
  expect(labels().filter((n) => n === "/compact")).toHaveLength(1);
  expect(labels()).toContain("/usage");
  expect(labels()).not.toContain("/bad command");
  expect(labels()).not.toContain("/PLUGIN:lint");
  expect(document.querySelector("[role=listbox]")!.textContent).not.toContain("Summarize");
  await type("/plugin:l");
  await flush();
  expect(vi.mocked(invoke).mock.calls.filter(([, args]: any) => args.query.action.kind === "commands")).toHaveLength(1);
  await press("Enter");
  expect(value()).toBe("/plugin:lint ");
  expect(submit).not.toHaveBeenCalled();
  await type("/plugin:lint src/lib.ts");
  await click(".send");
  expect(submit).toHaveBeenCalledExactlyOnceWith(expect.anything(), "/plugin:lint src/lib.ts", undefined);
});
it("does not send a selected native command when the provider changes or withdraws it", async () => {
  vi.mocked(invoke).mockResolvedValue([{ name: "inspect", description: "native" }]);
  await type("/");
  await flush();
  await option("/inspect");
  vi.mocked(invoke).mockResolvedValue([]);
  await click(".send");
  expect(container.querySelector("[role=alert]")).toBeTruthy();
  await act(async () =>
    root.render(<Fixture context={{ ...ctx, current: { providerId: "other", installationId: null } }} />)
  );
  vi.mocked(invoke).mockResolvedValue([{ name: "inspect", description: "other" }]);
  await click(".send");
  expect(value()).toBe("/inspect ");
  expect(submit).not.toHaveBeenCalled();
});
it("gets remote commands from the owning task, including the host executor", async () => {
  const remote = paired();
  vi.mocked(lanCall).mockResolvedValue({ Composer: [{ name: "compact", description: "server command" }] });
  await act(async () =>
    root.render(
      <Fixture
        context={{
          ...ctx,
          remote: {
            ...remote,
            task: { id: "native", project: remote.id, provider: "codex", running: false, title: "X", version: 1 },
          },
        }}
      />
    )
  );
  await type("/");
  await flush();
  expect(lanCall).toHaveBeenCalledWith({
    type: "composer",
    key: "win",
    query: { project: "win-repo", version: 3, task: "native", action: { kind: "commands", executor: ctx.current } },
  });
  await option("/compact");
  await click(".send");
  expect(submit).toHaveBeenCalledExactlyOnceWith(expect.anything(), "/compact", undefined);
  expect(invoke).not.toHaveBeenCalled();
});
