// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { WorkerQuestions } from "./WorkerQuestions";
import type { WorkflowRequest } from "./types";

it("routes out-of-order answers with reused vendor IDs and keeps the other form intact", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const node = document.createElement("div");
  document.body.append(node);
  const root = createRoot(node);
  const form = { title: "Label", schema: { type: "object", required: ["color"],
    properties: { color: { type: "string", title: "Color", enum: ["Amber", "Violet"] } } } };
  const rows = ["grok", "kimi"].map((provider, i) => ({
    node: provider, attempt: 2, provider, form, state: "pending", title: "Label",
    taskId: "task" + i, turnId: "turn" + i, requestedAtSequence: 3 + i, approvalId: "same",
  }));
  const calls: Record<string, unknown>[] = [];
  const request: WorkflowRequest = async <T,>(call: Record<string, unknown>) => {
    if (call.type === "answer_worker") {
      calls.push(call);
      rows.find(r => r.node === call.node)!.state = "sent";
    }
    return structuredClone(rows) as T;
  };
  try {
    await act(async () => root.render(<WorkerQuestions id="flow" active request={request} />));
    const forms = node.querySelectorAll("form");
    expect(forms).toHaveLength(2);
    await act(async () => forms[0].querySelector<HTMLInputElement>('input[type="radio"]')!.click());
    await act(async () => forms[1].querySelectorAll<HTMLInputElement>('input[type="radio"]')[1].click());
    await act(async () => forms[1].querySelector<HTMLButtonElement>('[type="submit"]')!.click());
    expect(calls[0]).toMatchObject({ id: "flow", node: "kimi", attempt: 2, response: {
      taskId: "task1", turnId: "turn1", approvalId: "same", requestedAtSequence: 4, answer: { values: { color: "Violet" } }
    } });
    expect(node.querySelectorAll("form")).toHaveLength(1);
    await act(async () => forms[0].querySelector<HTMLButtonElement>('[type="submit"]')!.click());
    expect(calls[1]).toMatchObject({ node: "grok", response: { requestedAtSequence: 3, answer: { values: { color: "Amber" } } } });
    expect(node.querySelector("form")).toBeNull();
  } finally {
    await act(async () => root.unmount());
    node.remove();
    vi.unstubAllGlobals();
  }
});
