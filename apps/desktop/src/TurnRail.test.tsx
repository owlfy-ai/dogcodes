// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import type { TimelineItem } from "@dogcodes/protocol";
import { ConversationScroll } from "./ConversationScroll";
import { projectTurns } from "./TurnRail";

afterEach(() => vi.unstubAllGlobals());

it("pairs project answers by turn and skips tool steps", () => {
  const item = (itemId: string, turnId: TimelineItem["turnId"], kind: string, text: string): TimelineItem => ({
    itemId, turnId, kind, text, taskId: "tsk_demo", attachments: [], providerId: "codex",
    sequence: 1, occurredAt: "2026-09-15T10:00:00Z",
  });
  expect(projectTurns([
    item("a", "trn_1", "user_message", "A"),
    item("b", "trn_2", "user_message", "B"),
    item("c", "trn_2", "assistant_message", "reply B"),
    item("d", "trn_1", "assistant_message", "reply A"),
    item("e", "trn_1", "tool_call", "command"),
  ])).toEqual([
    { id: "a", row: "trn_1", question: "A", answer: "reply A" },
    { id: "b", row: "trn_2", question: "B", answer: "reply B" },
  ]);
});

it("windows thousands of markers and jumps to the selected question", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  try {
    const turns = Array.from({ length: 2000 }, (_, i) => ({ id: String(i), question: "Q" + i, answer: "**A**" + i }));
    await act(async () => root.render(<ConversationScroll taskId="demo" turns={turns}>
      <div data-timeline-item="0" />
    </ConversationScroll>));
    const list = host.querySelector<HTMLElement>('[role="listbox"]')!;
    const press = (key: string) => act(async () => { list.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, key })); });
    const target = host.querySelector<HTMLElement>('[data-timeline-item]')!;
    target.scrollIntoView = vi.fn();
    expect(list.querySelectorAll('[role="option"]').length).toBeLessThan(100);
    await press("Home");
    expect(host.querySelector(".turn-rail-preview")?.textContent).toBe("Q0A0");
    await press("Enter");
    expect(target.scrollIntoView).toHaveBeenCalledWith({ block: "start" });
    expect(target.classList.contains("timeline-item-revealed")).toBe(true);
    await press("End");
    expect(host.querySelector(".turn-rail-preview")?.textContent).toBe("Q1999A1999");
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});

it("does not pull the markers back while browsing older turns", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const render = (count: number) => act(async () => root.render(
    <ConversationScroll taskId="demo" turns={Array.from({ length: count }, (_, i) => ({ id: String(i), question: String(i) }))}>
      <div />
    </ConversationScroll>
  ));
  try {
    await render(500);
    const list = host.querySelector<HTMLElement>('[role="listbox"]')!;
    await act(async () => { list.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaY: -100 })); });
    list.scrollTop = 0;
    await act(async () => { list.dispatchEvent(new Event("scroll")); });
    await render(501);
    expect(list.scrollTop).toBe(0);
    expect(list.querySelector('[aria-posinset="1"]')).not.toBeNull();
    await act(async () => { list.dispatchEvent(new MouseEvent("mouseout", { bubbles: true })); });
    expect(list.scrollTop).toBeGreaterThan(0);
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});
