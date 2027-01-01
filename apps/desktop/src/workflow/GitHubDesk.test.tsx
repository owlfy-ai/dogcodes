// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { beforeEach, afterEach, it, expect, vi } from "vitest";
import type { CoreClient } from "@dogcodes/protocol";
import { GitHubDesk } from "./GitHubDesk";
import { I18nProvider, setGlobalResolvedLanguage } from "../i18n";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  Object.assign(HTMLDialogElement.prototype, { showModal: vi.fn(), close: vi.fn() });
  setGlobalResolvedLanguage("zh-CN");
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});
const click = async (text: string) =>
  act(async () =>
    Array.from(document.querySelectorAll("button"))
      .reverse()
      .find((b) => b.textContent?.includes(text))!
      .click(),
  );
function fixture(mergeable = false) {
  const project = { projectId: "local", name: "client", repository: "team/app" };
  const open = vi.fn();
  const workflow = vi.fn(async ({ type, request: r }) => {
    if (type === "bots") return [{ id: null, name: "Bot" }];
    if (r.action === "connect") return { login: "dev", projects: [project] };
    if (r.action === "merge") return { pending: false };
    if (r.action === "handoff") return { pending: true };
    if (r.action === "list")
      return {
        more: false,
        items: [
          {
            number: r.pulls ? 8 : 7,
            title: r.pulls ? "Draft" : "Fix",
            labels: [],
            reviewers: [],
            assigned: ["dev"],
            author: "dev",
          },
        ],
      };
    if (r.action === "queue") return [{ ...project, id: "wf", number: 7, goal: "Ship", ready: true }];
    if (r.action === "item")
      return {
        number: r.number,
        title: "Fix",
        state: "OPEN",
        updatedAt: "version",
        body: "<script>untrusted</script>",
        comments: { nodes: [] },
        ...(r.number === 8
          ? {
              isDraft: !mergeable,
              canMerge: mergeable,
              baseRefOid: "base-revision",
              headRefOid: "1234567890",
              ci: "SUCCESS",
              unresolved: 0,
            }
          : {}),
      };
    throw Error("unexpected request");
  });
  const client = { workflow } as unknown as CoreClient;
  return { client, workflow, open };
}
it("hands off one scoped issue only after confirmation", async () => {
  const { client, workflow, open } = fixture();
  await act(async () => root.render(<GitHubDesk client={client} openBot={open} />));
  await click("Fix");
  expect(host.querySelector("script")).toBeNull();
  await click("交给 Bot");
  expect(open).not.toHaveBeenCalled();
  await click("交给 Bot");
  expect(workflow).toHaveBeenLastCalledWith({
    type: "github",
    request: expect.objectContaining({
      action: "handoff",
      repository: "team/app",
      projectId: "local",
      number: 7,
      updatedAt: "version",
    }),
  });
  expect(open).toHaveBeenCalledWith(null, undefined);
});
it("hides merge for drafts and opens linked work from the queue", async () => {
  const { client, open } = fixture();
  await act(async () => root.render(<GitHubDesk client={client} openBot={open} />));
  await click("Pull Requests");
  await click("Draft");
  expect(host.textContent).toContain("CI 通过");
  expect(host.textContent).not.toContain("合并 PR");
  await click("我的待办");
  await click("Ship");
  expect(open).toHaveBeenCalledWith(null, "wf");
});

it("shows localized check results and actions in English", async () => {
  const { client, open } = fixture();
  await act(async () =>
    root.render(
      <I18nProvider language="en">
        <GitHubDesk client={client} openBot={open} />
      </I18nProvider>,
    ),
  );
  await click("Pull Requests");
  await click("Draft");
  expect(host.textContent).toContain("CI Passed");
  expect(host.textContent).toContain("Back to list");
});

it("pins both revisions for a confirmed merge and never merges just by opening the dialog", async () => {
  const { client, workflow, open } = fixture(true);
  await act(async () => root.render(<GitHubDesk client={client} openBot={open} />));
  await click("Pull Requests");
  await click("Draft");
  await click("合并 PR");
  const merges = () => workflow.mock.calls.filter(([call]) => call.request?.action === "merge");
  expect(merges()).toHaveLength(0);
  await click("合并 PR");
  expect(merges()).toEqual([
    [
      {
        type: "github",
        request: {
          action: "merge",
          projectId: "local",
          repository: "team/app",
          number: 8,
          head: "1234567890",
          base: "base-revision",
        },
      },
    ],
  ]);
});
it("does not let a late PR response replace the current Issue", async () => {
  const { client, workflow, open } = fixture();
  const resolve = workflow.getMockImplementation()!;
  let finish!: () => void;
  const delay = new Promise<void>((done) => {
    finish = done;
  });
  workflow.mockImplementation(async (call) => {
    if (call.request?.action === "item" && call.request.number === 8) await delay;
    return resolve(call);
  });
  await act(async () => root.render(<GitHubDesk client={client} openBot={open} />));
  await click("Pull Requests");
  await click("Draft");
  await click("Issues");
  await click("Fix");
  await act(async () => finish());
  expect(host.querySelector("article")?.textContent).toContain("#7");
  expect(host.querySelector("article")?.textContent).not.toContain("CI 通过");
});
