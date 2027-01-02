import { useContext, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { TimelineItem } from "@dogcodes/protocol";
import { ScrollContext } from "./ConversationRows";
import { activityOf } from "./ConversationActivity";
import { revealTimelineItem } from "./revealTimelineItem";
import { translate as t } from "./i18n";
import "./turnRail.css";

export type TurnLink = {
  id: string;
  row?: string;
  sequence?: number;
  question: string;
  answer?: string;
};

export function projectTurns(items: TimelineItem[]) {
  const turns: TurnLink[] = [];
  const byTurn = new Map<string, TurnLink>();
  for (const item of items) {
    if (item.kind === "user_message") {
      const turn: TurnLink = { id: item.itemId, row: item.turnId ?? undefined,
        question: item.text.trim().slice(0, 240) || item.attachments?.[0]?.name || "…" };
      turns.push(turn);
      if (item.turnId) byTurn.set(item.turnId, turn);
    } else {
      const turn = item.turnId ? byTurn.get(item.turnId) : turns.at(-1);
      if (!turn) continue;
      const activity = activityOf(item);
      const text = item.kind === "assistant_message" ? item.text : activity?.type === "message" ? activity.text : "";
      if (text?.trim()) turn.answer = text.trim().slice(0, 240);
    }
  }
  return turns;
}

const step = 11;
const plain = (text: string) => text.slice(0, 240).replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
  .replace(/^\s*(?:#+|[-*>])\s+/gm, "").replace(/\*\*|\x60+/g, "").replace(/\s+/g, " ").trim();

export function TurnRail({ turns, onTurn }: { turns: TurnLink[]; onTurn?: (turn: TurnLink) => void }) {
  const { viewport, follow } = useContext(ScrollContext)!;
  const [size, setSize] = useState({ height: 0, inset: 0, width: 0 });
  const [current, setCurrent] = useState(turns.length - 1);
  const [preview, setPreview] = useState<number | null>(null);
  const [browsing, setBrowsing] = useState(false);
  const [offset, setOffset] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const cancel = useRef<() => void>(undefined);
  const id = useId();
  useEffect(() => () => cancel.current?.(), []);
  useEffect(() => {
    const panel = viewport.current;
    if (!panel) return;
    const measure = () => {
      const style = getComputedStyle(panel);
      setSize({ height: panel.clientHeight - (parseFloat(style.paddingTop) || 0) - (parseFloat(style.paddingBottom) || 0),
        inset: parseFloat(style.paddingLeft) || 0, width: panel.clientWidth });
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(panel);
    return () => observer?.disconnect();
  }, [viewport]);

  useEffect(() => {
    const panel = viewport.current;
    if (!panel) return;
    const keys = new Map<string, number>();
    turns.forEach(({ id, row }, i) => { keys.set(id, i); if (row) keys.set(row, i); });
    // Binary search stable row boxes, including unmounted history.
    const anchors: [HTMLElement, number][] = [];
    for (const node of panel.querySelectorAll<HTMLElement>("[data-scroll-row], [data-timeline-item]")) {
      const index = keys.get(node.dataset.scrollRow ?? node.dataset.timelineItem!);
      if (index !== undefined && index !== anchors.at(-1)?.[1]) anchors.push([node, index]);
    }
    let frame = 0;
    const read = () => {
      frame = 0;
      if (panel.scrollHeight - panel.scrollTop - panel.clientHeight < 2) return setCurrent(turns.length - 1);
      const edge = panel.getBoundingClientRect().top + Math.min(96, panel.clientHeight / 4);
      let lo = 0, hi = anchors.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (anchors[mid][0].getBoundingClientRect().top <= edge) lo = mid + 1;
        else hi = mid;
      }
      setCurrent(anchors[Math.max(0, lo - 1)]?.[1] ?? 0);
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(read); };
    read();
    const content = panel.querySelector(".bot-log-content, .conversation-flow");
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(schedule);
    if (content) observer?.observe(content);
    panel.addEventListener("scroll", schedule);
    return () => { observer?.disconnect(); panel.removeEventListener("scroll", schedule); if (frame) cancelAnimationFrame(frame); };
  }, [turns, viewport, size.height]);

  const height = Math.min(turns.length * step, Math.max(step, size.height - 24));
  const selected = Math.min(preview ?? current, turns.length - 1);
  useLayoutEffect(() => {
    const node = list.current;
    if (!node || browsing || preview !== null) return;
    if (current * step < node.scrollTop || (current + 1) * step > node.scrollTop + height) {
      node.scrollTop = Math.max(0, current * step - height / 2);
      setOffset(node.scrollTop);
    }
  }, [current, height, preview, browsing]);

  const jump = (index: number) => {
    const turn = turns[index];
    if (!turn || !viewport.current) return;
    follow.current = false;
    setBrowsing(false);
    setPreview(null);
    cancel.current?.();
    if (onTurn) onTurn(turn);
    else cancel.current = revealTimelineItem(turn.id, turn.row ?? null, () => {}, viewport.current);
  };
  const first = Math.max(0, Math.floor(offset / step) - 3);
  const last = Math.ceil((offset + height) / step) + 3;
  const turn = preview === null ? undefined : turns[selected];
  const markerY = Math.max(0, Math.min(height, (selected + .5) * step - offset));
  const label = t("conversationScroll.turns");
  return <div className="turn-rail" style={{ marginLeft: -size.inset }}>
    <div className="turn-rail-inner" style={{ top: Math.max(0, (size.height - height) / 2), height }}
      onMouseEnter={() => setBrowsing(true)}
      onMouseLeave={() => { setBrowsing(false); setPreview(null); }}>
      <div className="turn-rail-list" ref={list} role="listbox" aria-label={label} tabIndex={0}
        aria-activedescendant={id + selected}
        onWheel={e => { if (turns.length * step > height) { setBrowsing(true); e.stopPropagation(); } }}
        onScroll={e => setOffset(e.currentTarget.scrollTop)}
        onFocus={e => { if (e.currentTarget.matches(":focus-visible")) setPreview(current); }}
        onBlur={() => setPreview(null)}
        onKeyDown={e => {
          if (e.key === "Escape") { e.currentTarget.blur(); return; }
          if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(selected); return; }
          const next = e.key === "Home" ? 0 : e.key === "End" ? turns.length - 1
            : e.key === "ArrowUp" ? selected - 1 : e.key === "ArrowDown" ? selected + 1 : null;
          if (next === null) return;
          e.preventDefault();
          const index = Math.max(0, Math.min(next, turns.length - 1));
          const node = e.currentTarget;
          if (index * step < offset || (index + 1) * step > offset + height) {
            node.scrollTop = Math.max(0, index * step - height / 2);
            setOffset(node.scrollTop);
          }
          setPreview(index);
        }}>
        <div style={{height: turns.length * step, paddingTop: first * step, boxSizing: "border-box"}}>
          {turns.slice(first, last).map((item, n) => {
            const i = first + n;
            return <div key={item.id} id={id + i} role="option" aria-selected={selected === i}
              aria-setsize={turns.length} aria-posinset={i + 1} aria-label={plain(item.question)}
              style={{ height: step }} data-current={current === i || undefined}
              onMouseEnter={() => setPreview(i)} onClick={() => jump(i)} />;
          })}
        </div>
      </div>
      {turn && <div className="turn-rail-preview" aria-hidden="true" style={{
        top: markerY,
        transform: `translateY(-${100 * markerY / height}%)`,
        width: Math.max(120, Math.min(330, size.width - 48)),
      }} onClick={() => jump(selected)}>
        <strong>{plain(turn.question)}</strong>
        {turn.answer && <span>{plain(turn.answer)}</span>}
      </div>}
    </div>
  </div>;
}
