import { TurnRail, type TurnLink } from "./TurnRail";
import { ScrollContext } from "./ConversationRows";
import { useImperativeHandle, type Ref, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { translate as t } from "./i18n";
export interface ConversationControls {
  viewport: HTMLDivElement | null;
  pause(): void;
  bottom(): void;
  beforePrepend(): void;
}

export function ConversationScroll({
  children,
  taskId,
  latestUserMessageId,
  active = true,
  controls,
  className = "timeline",
  contentClassName = "conversation-flow",
  logLabel,
  history,
  pauseOnClick,
  rememberThreads = false,
  turns,
  onTurn,
}: {
  children: ReactNode;
  taskId: string;
  latestUserMessageId?: string;
  active?: boolean;
  controls?: Ref<ConversationControls>;
  className?: string;
  contentClassName?: string;
  logLabel?: string;
  history?: { cursor: number; load: () => void; autoFill: boolean };
  pauseOnClick?: string;
  rememberThreads?: boolean;
  turns?: TurnLink[];
  onTurn?: (turn: TurnLink) => void;
}) {
  const bottomLabel = t("conversationScroll.toBottom");
  const viewport = useRef<HTMLDivElement>(null),
    content = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const scrollContext = useRef({ viewport, follow }).current;
  const lastTop = useRef(0);
  const lastSize = useRef({ height: 0, viewport: 0 });
  const touchY = useRef<number | null>(null);
  const summaryPositions = useRef(new WeakMap<HTMLDetailsElement, number>());
  const summaryToggle = useRef<{ details: HTMLDetailsElement; open: boolean; top?: number } | null>(null);
  const restoredTop = useRef<number | null>(null);
  const visible = useRef(active);
  visible.current = active;
  const [away, setAway] = useState(false);
  const rememberPosition = (node: HTMLDivElement) => {
    lastTop.current = node.scrollTop;
    lastSize.current = { height: node.scrollHeight, viewport: node.clientHeight };
  };
  const bottom = () => {
    const node = viewport.current;
    if (node && visible.current) {
      restoredTop.current = null;
      node.scrollTop = node.scrollHeight;
      rememberPosition(node);
      follow.current = true;
      setAway(false);
    }
  };
  const trackScroll = (node: HTMLDivElement) => {
    const distance = node.scrollHeight - node.scrollTop - node.clientHeight;
    const resized = node.scrollHeight !== lastSize.current.height || node.clientHeight !== lastSize.current.viewport;
    // Native scrollbar drags may arrive without a pointer event on the viewport.
    // A layout shrink can clamp scrollTop before streamed content grows again.
    // That upward movement is not a request to stop following. Explicit wheel,
    // touch and keyboard input still pauses immediately, including during resize.
    if (!resized && node.scrollTop < lastTop.current && distance > 1) follow.current = false;
    else if (node.scrollTop > lastTop.current && distance <= 1) follow.current = true;
    rememberPosition(node);
    setAway(!follow.current && distance > 1);
  };
  const anchor = useRef<{ task: string; row?: HTMLElement; offset: number; height: number; top: number } | null>(null);
  const positions = useRef(new Map<string, number>());
  const currentTask = useRef(taskId);
  useImperativeHandle(controls, () => ({
    viewport: viewport.current,
    pause: () => { follow.current = false; },
    bottom,
    beforePrepend() {
      const node = viewport.current;
      if (!node || !visible.current || follow.current) return;
      // Measure when the page arrives. The reader may have moved during the request.
      const edge = node.getBoundingClientRect().top;
      const row = Array.from(node.querySelectorAll<HTMLElement>("[data-timeline-item], [data-scroll-row]:not(:has([data-timeline-item]))"))
        .find(item => item.getBoundingClientRect().bottom > edge);
      anchor.current = { task: taskId, row, offset: row?.getBoundingClientRect().top ?? 0,
        height: node.scrollHeight, top: node.scrollTop };
    },
  }));
  useLayoutEffect(() => {
    const saved = anchor.current;
    anchor.current = null;
    const node = viewport.current;
    if (!saved || !node || !active || saved.task !== taskId || follow.current) return;
    if (saved.row && node.contains(saved.row)) node.scrollTop += saved.row.getBoundingClientRect().top - saved.offset;
    else node.scrollTop = saved.top + node.scrollHeight - saved.height;
    rememberPosition(node);
    setAway(node.scrollHeight - node.scrollTop - node.clientHeight > 1);
  });
  useLayoutEffect(() => {
    if (rememberThreads && currentTask.current !== taskId) {
      if (follow.current) positions.current.delete(currentTask.current);
      else positions.current.set(currentTask.current, lastTop.current);
      currentTask.current = taskId;
      const top = positions.current.get(taskId);
      if (top !== undefined && viewport.current) {
        follow.current = false;
        viewport.current.scrollTop = top;
        rememberPosition(viewport.current);
        setAway(true);
        return;
      }
    }
    summaryPositions.current = new WeakMap();
    summaryToggle.current = null;
    touchY.current = null;
    follow.current = true;
    setAway(false);
    bottom();
  // A new prompt explicitly resumes following, even after reading older messages.
  // Use its identity rather than all timeline changes so streamed replies still
  // respect subsequent manual scrolling.
  }, [taskId, latestUserMessageId, rememberThreads]);
  useLayoutEffect(() => {
    if (!active || !viewport.current) return;
    if (follow.current) bottom();
    else viewport.current.scrollTop = lastTop.current;
  }, [active]);
  const nearTop = (node: HTMLDivElement) =>
    node.clientHeight > 0 && node.scrollTop <= Math.min(320, node.clientHeight / 2);
  const historyRef = useRef(history);
  useLayoutEffect(() => {
    historyRef.current = history;
    const node = viewport.current;
    if (active && history?.autoFill && node) {
      if (follow.current) bottom();
      if (nearTop(node)) history.load();
    }
  }, [active, taskId, history?.autoFill, history?.cursor]);
  useLayoutEffect(() => {
    const node = content.current;
    if (!node || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (summaryToggle.current?.open === false) return;
      if (visible.current && follow.current && !window.getSelection()?.toString()) {
        // ResizeObserver can run before the pending native scroll event.
        if (viewport.current) trackScroll(viewport.current);
        if (follow.current) bottom();
      }
      const panel = viewport.current;
      if (visible.current && historyRef.current?.autoFill && panel && nearTop(panel)) historyRef.current.load();
    });
    observer.observe(node);
    const scrollport = viewport.current;
    // Re-rendering a turn (its actions mounting, for one) removes the old DOM before
    // inserting the new. A layout read in between clamps scrollTop, and the content
    // can return to the same height, leaving no resize to explain the move. Correct
    // it before paint, while the queued scroll event would still read as scrolling up.
    const mutations = new MutationObserver(() => {
      if (scrollport && visible.current && follow.current && !summaryToggle.current
        && !window.getSelection()?.toString() && scrollport.scrollTop < lastTop.current) bottom();
    });
    mutations.observe(node, { childList: true, subtree: true });
    const onToggle = (event: Event) => {
      const request = summaryToggle.current;
      if (!request || !scrollport || event.target !== request.details || request.details.open !== request.open) return;
      summaryToggle.current = null;
      // Let native details activation and the card's expansion cache stay in
      // sync, then measure the final layout before scrolling.
      if (request.open) bottom();
      else if (request.top !== undefined) {
        follow.current = false;
        scrollport.scrollTop = request.top;
        rememberPosition(scrollport);
        restoredTop.current = scrollport.scrollTop;
        const distance = scrollport.scrollHeight - scrollport.scrollTop - scrollport.clientHeight;
        follow.current = distance <= 1;
        setAway(distance > 1);
        summaryPositions.current.delete(request.details);
      }
    };
    if (scrollport) {
      observer.observe(scrollport);
      scrollport.addEventListener("toggle", onToggle, true);
    }
    return () => { observer.disconnect(); mutations.disconnect(); scrollport?.removeEventListener("toggle", onToggle, true); };
  }, []);
  return (
    <div
      className={className}
      role={logLabel ? "log" : undefined}
      ref={viewport}
      aria-label={logLabel ?? t("conversationScroll.label")}
      style={{ scrollBehavior: "auto" }}
      data-reading-history={away || undefined}
      onWheel={event => {
        if (event.deltaY >= 0) return;
        follow.current = false;
        if (history && !history.autoFill && nearTop(event.currentTarget)) history.load();
      }}
      onTouchStart={event => { touchY.current = event.touches?.[0]?.clientY ?? null; }}
      onTouchMove={event => {
        const y = event.touches?.[0]?.clientY;
        if (y === undefined) return;
        if (touchY.current !== null && y > touchY.current) follow.current = false;
        touchY.current = y;
      }}
      onTouchEnd={() => { touchY.current = null; }}
      onTouchCancel={() => { touchY.current = null; }}
      onClickCapture={event => {
        const node = viewport.current;
        const target = event.target instanceof Element ? event.target : null;
        if (pauseOnClick && target?.closest(pauseOnClick)) follow.current = false;
        const heading = target?.closest("summary.turn-summary-heading");
        const details = heading?.parentElement;
        if (!node || !(details instanceof HTMLDetailsElement) || event.defaultPrevented
          || target?.closest("button, a, input, select, textarea, [role='button']")) return;
        const cards = content.current?.querySelectorAll<HTMLDetailsElement>("details.turn-summary");
        const previousTop = summaryPositions.current.get(details);
        if (details.open && previousTop !== undefined) {
          follow.current = false;
          summaryToggle.current = { details, open: false, top: previousTop };
        } else if (!details.open && cards?.[cards.length - 1] === details) {
          summaryPositions.current.set(details, node.scrollTop);
          summaryToggle.current = { details, open: true };
          follow.current = true;
        }
      }}
      onKeyDown={event => {
        const target = event.target instanceof Element ? event.target : null;
        if (event.defaultPrevented || target?.closest("button, a, input, select, textarea, [role='button'], [contenteditable='true']")) return;
        if (["ArrowUp", "PageUp", "Home"].includes(event.key) || (event.key === " " && event.shiftKey)) follow.current = false;
      }}
      onScroll={() => {
        const node = viewport.current;
        if (!node || !visible.current) return;
        if (summaryToggle.current?.open === false) return;
        if (restoredTop.current !== null) {
          const restored = restoredTop.current;
          restoredTop.current = null;
          if (Math.abs(node.scrollTop - restored) <= 1) { rememberPosition(node); return; }
        }
        const movingUp = node.scrollTop < lastTop.current;
        trackScroll(node);
        if (history && (history.autoFill || movingUp) && nearTop(node)) history.load();
        // A wheel or trackpad scroll that reaches the end may overshoot and bounce
        // back on its own; pinning scrollTop then fights that native motion.
        if (follow.current && node.scrollHeight - node.scrollTop - node.clientHeight > 1) bottom();
      }}
    >
      <ScrollContext.Provider value={scrollContext}>
        {active && turns && turns.length > 1 && <TurnRail key={taskId} turns={turns} onTurn={onTurn} />}
        <div className={contentClassName} ref={content}>{children}</div>
      </ScrollContext.Provider>
      {away && (
        <button className="conversation-latest" type="button" aria-label={bottomLabel} data-tooltip={bottomLabel} onClick={bottom}>
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M8 3v10m-4-4 4 4 4-4" />
          </svg>
        </button>
      )}
    </div>
  );
}
