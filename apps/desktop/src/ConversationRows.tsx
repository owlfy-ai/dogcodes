import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";

export const ScrollContext = createContext<{
  viewport: RefObject<HTMLDivElement | null>;
  follow: RefObject<boolean>;
} | null>(null);

export type ConversationRow = {
  id: string;
  targets?: string[];
  // Expensive message formatting should run only inside a mounted row.
  content: ReactNode | (() => ReactNode);
  keep?: boolean;
};

function renderContent({ content }: ConversationRow) {
  return typeof content === "function" ? content() : content;
}

const revealEvent = "dogcodes:reveal-row";
export function revealRow(id: string) {
  document.dispatchEvent(new CustomEvent(revealEvent, { detail: id }));
}

// Count grouped turns, not raw events. At 12 rows the replay showed a
// clear reduction in mounted content in both the Bot and project views.
const minimumRows = 12;
type Slot = { show: (value: boolean) => void; height: number; measured?: boolean; revealing?: boolean; touched: boolean };
type Pool = {
  slots: Map<HTMLElement, Slot>;
  heights: Map<string, number>;
  observer?: IntersectionObserver;
  resize?: ResizeObserver;
};

// Keep a lightweight box per logical row. Offscreen Markdown, diffs and task
// cards are unmounted, while native scrolling retains a continuous scroll range.
export function ConversationRows({ rows, bot = false }: { rows: ConversationRow[]; bot?: boolean }) {
  const scroll = useContext(ScrollContext);
  const pool = useRef<Pool>({ slots: new Map(), heights: new Map() }).current;
  const enabled = !!scroll && rows.length >= minimumRows && typeof IntersectionObserver !== "undefined";
  const current = useRef(rows);
  useLayoutEffect(() => { current.current = rows; });
  useEffect(() => {
    const panel = scroll?.viewport.current;
    if (!enabled || !panel || !scroll) return;
    const { follow } = scroll;
    let destination: HTMLElement | undefined;
    // After a search jump a partly visible placeholder above the target can
    // grow by more than a screen. Anchor to the target while it is in view.
    const anchorEdge = () => {
      const viewport = panel.getBoundingClientRect();
      const target = destination?.getBoundingClientRect();
      return target && target.top > viewport.top && target.top < viewport.bottom
        ? target.top : viewport.top;
    };
    const resize = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(entries => {
      if (!panel.clientHeight || pool.resize !== resize) return;
      const edge = anchorEdge();
      let delta = 0;
      for (const { target } of entries) {
        const el = target as HTMLElement;
        const slot = pool.slots.get(el);
        if (!slot || !el.hasChildNodes()) continue;
        const rect = el.getBoundingClientRect();
        // Images, diffs and code highlighting can finish after the first layout.
        // A previously short list may just have crossed the threshold.
        // Its existing rows were already positioned by the prepend anchor.
        if (slot.measured && rect.bottom <= edge) delta += rect.height - slot.height;
        slot.measured = true;
        slot.height = rect.height;
        pool.heights.set(el.dataset.scrollRow!, rect.height);
      }
      if (delta && !follow.current) panel.scrollTop += delta;
    });
    pool.resize = resize;
    const observer = new IntersectionObserver(entries => {
      if (!panel.clientHeight || pool.observer !== observer) return;
      const edge = anchorEdge();
      const above: [Element, Slot, number][] = [];
      const selection = window.getSelection();
      flushSync(() => {
        for (const { target, isIntersecting } of entries) {
          const slot = pool.slots.get(target as HTMLElement);
          if (!slot || slot.touched || (!isIntersecting && !target.hasChildNodes())) continue;
          if (isIntersecting) slot.revealing = false;
          if (!isIntersecting && (slot.revealing || target.hasAttribute("data-reveal-anchor") || target.contains(document.activeElement) ||
            (selection?.rangeCount && !selection.isCollapsed && selection.containsNode(target, true)))) continue;
          const rect = target.getBoundingClientRect();
          if (!isIntersecting) { slot.height = rect.height; slot.measured = true; }
          else if (rect.bottom <= edge) above.push([target, slot, rect.height]);
          slot.show(isIntersecting);
        }
      });
      // WebKit has no native scroll anchoring. Compensate only for rows
      // materialized above the reader, never for a streaming reply below.
      if (!follow.current && above.length) {
        const delta = above.reduce((sum, [el, slot, old]) => {
          slot.measured = true;
          slot.height = el.getBoundingClientRect().height;
          return sum + slot.height - old;
        }, 0);
        if (delta) panel.scrollTop += delta;
      }
    }, { root: panel, rootMargin: "1200px 0px" });
    pool.observer = observer;
    pool.slots.forEach((_, node) => {
      observer.observe(node);
      resize?.observe(node);
    });
    function reveal(event: Event) {
      if (!panel?.clientHeight) return;
      const id = (event as CustomEvent<string>).detail;
      const row = current.current.find(r => r.id === id || r.targets?.includes(id));
      if (!row) return;
      for (const [el, slot] of pool.slots) {
        if (el.dataset.scrollRow !== row.id) continue;
        follow.current = false;
        destination = el;
        // Hold a newly mounted result until the search scroll reaches it.
        // Only actual interactions (e.g. opening a disclosure) pin it long term.
        slot.revealing = !el.hasChildNodes();
        slot.show(true);
        break;
      }
    }
    document.addEventListener(revealEvent, reveal);
    return () => {
      document.removeEventListener(revealEvent, reveal);
      observer.disconnect();
      resize?.disconnect();
      pool.resize = undefined;
      pool.observer = undefined;
    };
  }, [enabled, pool, scroll]);
  if (!scroll || typeof IntersectionObserver === "undefined") return <>{rows.map(renderContent)}</>;
  return <>{rows.map((row, i) => <Row key={row.id} row={row} pool={pool} bot={bot}
    enabled={enabled} tail={i >= rows.length - 4} />)}</>;
}

function Row({ row, pool, bot, enabled, tail }: {
  row: ConversationRow; pool: Pool; bot: boolean; enabled: boolean; tail: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [near, show] = useState(!enabled || tail);
  const slot = useRef<Slot>({ show, height: pool.heights.get(row.id) ?? (bot ? 250 : 180), touched: false }).current;
  useLayoutEffect(() => {
    const el = ref.current!;
    pool.slots.set(el, slot);
    pool.observer?.observe(el);
    pool.resize?.observe(el);
    return () => {
      pool.observer?.unobserve(el);
      pool.resize?.unobserve(el);
      pool.slots.delete(el);
    };
  }, [pool, slot]);
  const visible = !enabled || near || tail || row.keep || slot.touched;
  return <div ref={ref} data-scroll-row={row.id} className={bot ? "bot-scroll-row" : "conversation-flow"}
    data-virtual={enabled || undefined}
    style={visible ? undefined : { height: slot.height }}
    onClickCapture={event => {
      if (event.target instanceof Element && event.target.closest("summary,button,input,textarea,select,[role=button]"))
        slot.touched = true;
    }}>
    {visible ? renderContent(row) : null}
  </div>;
}
