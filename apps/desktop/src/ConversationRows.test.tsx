// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import { ConversationRows, revealRow } from "./ConversationRows";
import { ConversationScroll } from "./ConversationScroll";

afterEach(() => vi.unstubAllGlobals());

it.each([true, false])("windows grouped rows, keeps focus and restores measured heights (bot=%s)", async bot => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  let intersect!: (entries: Partial<IntersectionObserverEntry>[]) => void;
  let resized!: (entries: Partial<ResizeObserverEntry>[]) => void;
  const disconnect = vi.fn();
  vi.stubGlobal("IntersectionObserver", class {
    constructor(callback: typeof intersect) { intersect = callback; }
    observe() {} unobserve() {} disconnect = disconnect;
  });
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback: typeof resized) { resized = callback; }
    observe() {} unobserve() {} disconnect() {}
  });
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const format = vi.fn((i: number) => <button key={i}>{i}</button>);
  const render = (count: number) => act(async () => root.render(
    <ConversationScroll taskId="test">
      <ConversationRows bot={bot} rows={Array.from({ length: count }, (_, i) => ({
        id: String(i), targets: ["message-" + i], keep: i === 2,
        content: bot ? () => format(i) : <button key={i}>{i}</button>,
      }))} />
    </ConversationScroll>
  ));
  try {
    await render(12);
    const panel = host.querySelector<HTMLElement>(".timeline")!;
    Object.defineProperty(panel, "clientHeight", { value: 400 });
    const rows = panel.querySelectorAll<HTMLElement>("[data-scroll-row]");
    expect(rows[0].firstChild).toBeNull();
    if (bot) {
      // Typing in the composer rerenders BotHome, even on a paused history.
      await render(12);
      expect(format).not.toHaveBeenCalledWith(0);
      expect(format).toHaveBeenCalledWith(11);
    }
    expect(rows[2].textContent).toBe("2");
    expect(rows[11].textContent).toBe("11");
    const visit = (index: number, visible: boolean) => act(async () =>
      intersect([{ target: rows[index], isIntersecting: visible }]));
    const first = rows[0];
    let height = 360;
    first.getBoundingClientRect = () => new DOMRect(0, -600, 500, first.firstChild ? height : parseFloat(first.style.height));
    panel.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaY: -20 }));
    panel.scrollTop = 450;
    const estimate = parseFloat(first.style.height);
    await visit(0, true);
    if (bot) expect(format).toHaveBeenCalledWith(0);
    expect(panel.scrollTop).toBe(450 + height - estimate);
    height = 487;
    await act(async () => resized([{ target: first }]));
    expect(panel.scrollTop).toBe(450 + height - estimate);
    await visit(0, false);
    expect(first.style.height).toBe("487px");
    expect(first.firstChild).toBeNull();
    await visit(1, true);
    rows[1].querySelector("button")!.focus();
    await visit(1, false);
    expect(document.activeElement).toBe(rows[1].firstChild);
    await act(async () => revealRow("message-3"));
    expect(rows[3].textContent).toBe("3");
    await visit(3, false);
    expect(rows[3].textContent).toBe("3");
    // The row just above the search result straddles the viewport edge.
    panel.getBoundingClientRect = () => new DOMRect(0, 0, 500, 400);
    rows[3].getBoundingClientRect = () => new DOMRect(0, 120, 500, 90);
    const offset = panel.scrollTop;
    first.getBoundingClientRect = () => new DOMRect(0, -367, 500, first.firstChild ? 687 : 487);
    await visit(0, true);
    expect(panel.scrollTop).toBe(offset + 200);
    await visit(3, true);
    await visit(3, false);
    expect(rows[3].firstChild).toBeNull();
    await render(11);
    expect(panel.querySelectorAll("[data-scroll-row] button")).toHaveLength(11);
    expect(disconnect).toHaveBeenCalledOnce();
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});
