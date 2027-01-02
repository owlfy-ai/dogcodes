// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, it, expect, vi } from "vitest";
import { MarkdownMessage, imageCandidates, localLinkPath } from "./MarkdownMessage";
import {
  ActivityRow,
  ConversationContent,
  SubagentPanel,
  belongsTo,
  type Activity,
} from "./ConversationActivity";
import { mathSyntax } from "./mathSyntax";
import { editPatch, frozenDiff } from "./conversationDiff";
import { parseGitDiff } from "./diffView";
import type { TimelineItem } from "@dogcodes/protocol";
vi.mock("mermaid", () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn(async () => ({ svg: "<svg><text>diagram</text></svg>" })),
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: vi.fn(async (command: string) => {
    if (command === "core_open_workspace_file") return null;
    if (command === "core_workspace_roots") return ["/project", "/project/client"];
    if (command === "core_workspace_preview") return { text: null, image: "data:image/png;base64,aWNvbg==" };
    if (command === "core_workspace_file_applications") {
      return { absolutePath: "/project/src/example.ts", applications: [], error: null };
    }
    throw new Error(`Unexpected native command: ${command}`);
  }),
}));
let root: Root, container: HTMLDivElement;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.unstubAllGlobals();
});
const item = (id: string, data: Activity): TimelineItem => ({attachments: [], 
  itemId: `tool:tsk_a:trn_a:${id}`,
  taskId: "tsk_a",
  turnId: "trn_a",
  kind: "activity",
  text: JSON.stringify(data),
  sequence: 1,
  occurredAt: "2026-09-11T00:00:00Z",
  providerId: "claude-code",
});
it("renders GFM, highlighted code, formulas without raw HTML execution", async () => {
  await act(async () =>
    root.render(
      <MarkdownMessage
        text={
          "## 标题\n\n| 名称 | 值 |\n| --- | --- |\n| A | 42 |\n\n$x^2$\n\n```ts\nconst n = 42;\n```\n\n<script>alert(1)</script>\n[bad](javascript:alert%281%29)"
        }
      />,
    ),
  );
  expect(container.querySelector("h2")?.textContent).toBe("标题");
  expect(container.querySelector("table")).not.toBeNull();
  expect(container.querySelector(".katex")).not.toBeNull();
  expect(
    container.querySelector(".katex .vlist")?.getAttribute("style"),
  ).toContain("height");
  expect(container.querySelector(".hljs-keyword")).not.toBeNull();
  expect(container.querySelector("script")).toBeNull();
  expect(container.querySelector('a[href^="javascript:"]')).toBeNull();
});
it("waits for a closed Mermaid fence, then renders and offers source", async () => {
  await act(async () =>
    root.render(
      <MarkdownMessage text={"```mermaid\ngraph TD\nA --> B"} streaming />,
    ),
  );
  expect(container.textContent).toContain("图表生成中");
  expect(container.querySelector("svg")).toBeNull();
  await act(async () =>
    root.render(
      <MarkdownMessage text={"```mermaid\ngraph TD\nA --> B\n```"} />,
    ),
  );
  expect(container.querySelector("svg")).not.toBeNull();
});
it("preserves code dollars and currency while normalizing TeX delimiters", () => {
  expect(mathSyntax("费用 $5 与 $10，公式 \\(x^2\\) 和 `$y$`")).toContain(
    "费用 \\$5",
  );
  expect(mathSyntax("\\[x^2\\]")).toBe("$$x^2$$");
  expect(mathSyntax("```tex\n\\(x\\)\n```")).toBe("```tex\n\\(x\\)\n```");
});
it("renders local file links whose paths contain spaces", async () => {
  const path = "/Users/me/Library/Application Support/app/3.txt";
  await act(async () =>
    root.render(<MarkdownMessage text={`已创建：[3.txt](${path})。`} />),
  );
  const link = container.querySelector("a");
  expect(link?.textContent).toBe("3.txt");
  expect(decodeURI(link?.getAttribute("href") ?? "")).toBe(path);
  expect(mathSyntax("`[a](/x y)` [b](see also)")).toBe("`[a](/x y)` [b](see also)");
  expect(mathSyntax('[a](/x "t")')).toBe('[a](/x "t")');
});
it("opens local file links from the task workspace", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  const path = "/Users/me/Library/Application Support/app/3.txt";
  await act(async () =>
    root.render(<MarkdownMessage taskId="tsk_1" text={`[3.txt](${path}) [web](https://example.com)`} />),
  );
  const [local] = container.querySelectorAll("a");
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  await act(async () => { local.dispatchEvent(click); });
  expect(click.defaultPrevented).toBe(true);
  expect(invoke).toHaveBeenCalledWith("core_open_workspace_file", { taskId: "tsk_1", path });
  expect(localLinkPath("file:///C:/a%20b.txt")).toBe("C:/a b.txt");
  expect(localLinkPath("./src/a.ts#L3")).toBe("./src/a.ts");
  expect(localLinkPath("https://example.com/a")).toBeNull();
  expect(localLinkPath("#section")).toBeNull();
});
it("renders workspace images as host-read data URLs", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  await act(async () =>
    root.render(<MarkdownMessage taskId="tsk_img" text={"![icon](/project/client/assets/icon.png)"} />),
  );
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
  expect(container.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,aWNvbg==");
  expect(invoke).toHaveBeenCalledWith("core_workspace_preview", { taskId: "tsk_img", root: 1, path: "assets/icon.png" });
  expect(imageCandidates("./a.png", ["/r", "/s"])).toEqual([{ root: 0, path: "a.png" }, { root: 1, path: "a.png" }]);
  expect(imageCandidates("C:\\w\\a.png", ["C:\\w"])).toEqual([{ root: 0, path: "a.png" }]);
  expect(imageCandidates("/elsewhere/a.png", ["/r"])).toEqual([]);
});
it("routes explicit child records to the correct parent and turn", () => {
  const parent = item("task1", { type: "subagent", childId: "child1" });
  expect(
    belongsTo(item("read", { type: "tool", parentId: "task1" }), parent),
  ).toBe(true);
  expect(
    belongsTo(item("read", { type: "tool", parentId: "task2" }), parent),
  ).toBe(false);
  expect(
    belongsTo(
      {
        ...item("read", { type: "tool", parentId: "task1" }),
        turnId: "trn_other",
      },
      parent,
    ),
  ).toBe(false);
});
it("shows unsupported detail explicitly instead of an empty loading state", async () => {
  const parent = item("task1", {
    type: "subagent",
    details: "unavailable",
    status: "completed",
  });
  await act(async () =>
    root.render(
      <SubagentPanel item={parent} items={[parent]} onClose={() => {}} />,
    ),
  );
  expect(container.textContent).toContain(
    "当前 Agent 无法查看子智能体详细信息",
  );
});
it("never displays thought text after completion or in inactive historical turns", async () => {
  const a: Activity = {
    type: "thought",
    status: "completed",
    durationMs: 3100,
    liveText: "discarded text",
  };
  await act(async () =>
    root.render(
      <ActivityRow
        item={item("t", a)}
        a={a}
        active={false}
        onSubagent={() => {}}
      />,
    ),
  );
  expect(container.textContent).toContain("3 秒");
  expect(container.textContent).not.toContain("discarded text");
});
it("shows a finished thought's saved text collapsed, never its live ticker", async () => {
  const a: Activity = {
    type: "thought",
    status: "completed",
    durationMs: 3100,
    text: "先读配置，再改测试。",
    textTruncated: true,
    liveText: "discarded text",
  };
  await act(async () =>
    root.render(
      <ActivityRow item={item("t", a)} a={a} active={false} onSubagent={() => {}} />,
    ),
  );
  const details = container.querySelector("details.thought-history");
  expect(details).not.toBeNull();
  expect((details as HTMLDetailsElement).open).toBe(false);
  expect(details!.querySelector("summary")!.textContent).toContain("3 秒");
  expect(details!.textContent).toContain("先读配置，再改测试。");
  expect(details!.textContent).toContain("只保存了前面一部分");
  expect(container.textContent).not.toContain("discarded text");
});
it("parses per-edit patches and computes net file statistics from frozen bytes", () => {
  const patch = editPatch("a.ts", "one\ntwo\n", "one\nthree\n");
  const parsed = parseGitDiff(new TextEncoder().encode(patch));
  expect(parsed.kind).toBe("structured");
  if (parsed.kind === "structured") {
    expect(parsed.diff.additions).toBe(1);
    expect(parsed.diff.deletions).toBe(1);
  }
  const hex = (s: string) =>
    Array.from(new TextEncoder().encode(s), (n) =>
      n.toString(16).padStart(2, "0"),
    ).join("");
  const net = frozenDiff({
    files: [
      {
        path: "a.ts",
        before: { hex: hex("one\ntwo\n") },
        after: { hex: hex("one\nthree\n") },
      },
    ],
  });
  expect(net.kind).toBe("structured");
  if (net.kind === "structured") expect(net.diff.additions).toBe(1);
});
it("does not redraw a completed diagram when following text streams in", async () => {
  const mermaid = (await import("mermaid")).default;
  vi.mocked(mermaid.render).mockClear();
  const diagram = "```mermaid\ngraph TD\nA --> B\n```";
  await act(async () =>
    root.render(<MarkdownMessage text={diagram} streaming />),
  );
  expect(mermaid.render).toHaveBeenCalledTimes(1);
  await act(async () =>
    root.render(
      <MarkdownMessage text={diagram + "\n\n下一段正在生成"} streaming />,
    ),
  );
  expect(mermaid.render).toHaveBeenCalledTimes(1);
});
it("keeps an unfinished display formula readable until its delimiter closes", async () => {
  await act(async () =>
    root.render(<MarkdownMessage text={"$$\nx^2"} streaming />),
  );
  expect(container.querySelector(".pending-math")).not.toBeNull();
  expect(container.querySelector(".katex")).toBeNull();
  await act(async () =>
    root.render(<MarkdownMessage text={"$$\nx^2\n$$"} streaming />),
  );
  expect(container.querySelector(".katex")).not.toBeNull();
});
it("hides review for an empty turn artifact even when the turn has a saved snapshot", async () => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const bytes = new TextEncoder().encode(JSON.stringify({ files: [], patch: "" }));
  const payloadSha256 = Array.from(new Uint8Array(await webcrypto.subtle.digest("SHA-256", bytes)),
    byte => byte.toString(16).padStart(2, "0")).join("");
  const metadata = { artifactId: "art_empty", payloadSha256, byteLength: bytes.length };
  const client = { readArtifact: vi.fn(async () => ({ metadata, offset: 0, bytes: Array.from(bytes), nextOffset: null })) } as unknown as import("@dogcodes/protocol").CoreClient;
  const reply = item("reply", { type: "message", text: "你好" });
  await act(async () => root.render(<ConversationContent client={client} onSubagent={() => {}} renderEntry={() => null}
    items={[{ ...reply, turnCompletion: { startedAt: reply.occurredAt, completedAt: reply.occurredAt } },
      { ...reply, itemId: "summary", kind: "turn_files", text: JSON.stringify(metadata) }]} />));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 20)); });
  expect(client.readArtifact).toHaveBeenCalledTimes(1);
  expect(container.querySelector('[role="alert"]')).toBeNull();
  expect(container.querySelector(".turn-files, .turn-review-menu")).toBeNull();
  expect(container.querySelector(".turn-fork")).not.toBeNull();
});

it("loads a collapsed turn summary and opens frozen history instead of the live sidebar", async () => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const { TurnFiles } = await import("./TurnFiles");
  const patch = editPatch("src/example.ts", "before\n", "after\n");
  const bytes = new TextEncoder().encode(
    JSON.stringify({ workspacePaths: ["/project"], files: [{ path: "src/example.ts", status: "M" }, { path: "other.ts", status: "A" }],
      patch: patch + editPatch("other.ts", "", "unrelated\n") }),
  );
  const hash = Array.from(
    new Uint8Array(await webcrypto.subtle.digest("SHA-256", bytes)),
    (n) => n.toString(16).padStart(2, "0"),
  ).join("");
  const metadata = {
    artifactId: "art_test" as const,
    payloadSha256: hash,
    byteLength: bytes.length,
    mediaType: "application/json",
    createdAt: "2026-09-11T00:00:00Z",
    redactionRulesetVersion: 0,
    redactionCount: 0,
  };
  const client = {
    readArtifact: vi.fn(async () => ({
      metadata,
      offset: 0,
      bytes: Array.from(bytes),
      nextOffset: null,
    })),
  } as unknown as import("@dogcodes/protocol").CoreClient;
  const onReviewFile = vi.fn();
  await act(async () =>
    root.render(
      <ConversationContent items={[
        item("edit", { type: "tool", name: "Edit", status: "completed", input: { file_path: "/project/src/example.ts" } }),
        { ...item("summary", { type: "unused" }), kind: "turn_files", text: JSON.stringify(metadata),
          turnCompletion: { startedAt: metadata.createdAt, completedAt: metadata.createdAt } },
      ]} client={client} onSubagent={() => {}} renderEntry={() => null} onReviewFile={onReviewFile} />,
    ),
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(container.querySelector('[aria-label="AI 审查"]')).not.toBeNull();
  expect(container.textContent).toContain("1 个文件已更改");
  expect(container.textContent).toContain("+1");
  const summary = container.querySelector<HTMLDetailsElement>(".turn-summary")!;
  expect(summary.open).toBe(false);
  await act(async () => container.querySelector<HTMLElement>(".turn-summary-heading")!.click());
  expect(summary.open).toBe(true);
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  const diffCounts = container.querySelector<HTMLButtonElement>('button[aria-label="查看 example.ts 的历史 Diff"]')!;
  expect(diffCounts.textContent).toBe("+1−1");
  await act(async () => diffCounts.click());
  expect(onReviewFile).not.toHaveBeenCalled();
  expect(container.textContent).not.toContain("other.ts");
  expect(container.textContent).not.toContain("unrelated");
  expect(container.querySelector(".historical-turn-diff .historical-diff-view")).not.toBeNull();
  expect(container.querySelector(".historical-turn-diff .review-removed code")?.textContent).toBe("before");
  expect(container.querySelector(".historical-turn-diff .review-added code")?.textContent).toBe("after");
  await act(async () => container.querySelector<HTMLButtonElement>(".historical-turn-diff .review-split-toggle")!.click());
  expect(container.querySelector(".historical-turn-diff .review-split-row")).not.toBeNull();
  expect(client.readArtifact).toHaveBeenCalledTimes(1);
  await act(async () => root.render(<TurnFiles taskId="tsk_a" metadata={metadata} client={client} operation />));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 20)); });
  expect(container.querySelector(".turn-files")).toBeNull();
  expect(container.querySelector(".historical-diff-view")).toBeNull();
  expect(container.querySelector(".inline-edit-heading")?.textContent).toContain("example.ts");
  expect(container.querySelector(".inline-edit-code")).toBeNull();
  await act(async () => {
    const details = container.querySelector<HTMLDetailsElement>(".inline-file-edit")!;
    details.open = true; details.dispatchEvent(new Event("toggle"));
  });
  expect(container.querySelector(".inline-edit-line.deletion")?.textContent).toContain("before");
  expect(container.querySelector(".inline-edit-line.addition")?.textContent).toContain("after");
});

it("waits for scrolling to stop before drawing a diagram in a virtual row", async () => {
  const mermaid = (await import("mermaid")).default;
  vi.mocked(mermaid.render).mockClear();
  vi.useFakeTimers();
  try {
    await act(async () => root.render(
      <div className="timeline"><div data-virtual="true">
        <MarkdownMessage text={"```mermaid\ngraph TD\nA --> B\n```"} />
      </div></div>
    ));
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    container.querySelector(".timeline")!.dispatchEvent(new Event("scroll"));
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    expect(mermaid.render).not.toHaveBeenCalled();
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    expect(mermaid.render).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});
