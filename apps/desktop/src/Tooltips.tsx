import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import "./tooltips.css";

function detailRows(raw?: string): [string, string][] {
  try {
    const rows: unknown = JSON.parse(raw ?? "null");
    return Array.isArray(rows) ? rows.filter((row): row is [string, string] => Array.isArray(row) && row.length === 2 && row.every(value => typeof value === "string")).slice(0, 20) : [];
  } catch { return []; }
}

/** Shared tooltips. data-tooltip-toggle opts into click-to-pin alongside hover. */
export function Tooltips() {
  const [active, setActive] = useState<{ anchor: HTMLElement; text: string; rows?: string; pinned?: boolean } | null>(null);
  const tooltip = useRef<HTMLDivElement>(null);
  const id = useId();

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let anchor: HTMLElement | null = null;
    let pinned = false;
    const hide = () => { clearTimeout(timer); anchor = null; pinned = false; setActive(null); };
    const find = (target: EventTarget | null) => target instanceof Element ? target.closest<HTMLElement>("[data-tooltip]") : null;
    const needsTooltip = (element: HTMLElement) => {
      const selector = element.dataset.tooltipOverflow;
      if (selector === undefined) return true;
      const label = selector ? element.querySelector<HTMLElement>(selector) : element;
      return Boolean(label && label.clientWidth > 0 && label.scrollWidth > label.clientWidth);
    };
    const show = (next: HTMLElement | null, delay: number) => {
      if (pinned) return;
      if (next === anchor) return;
      hide();
      if (!next?.dataset.tooltip) return;
      anchor = next;
      timer = setTimeout(() => {
        // Measure after the hover delay, when row actions have settled into place.
        if (next.isConnected && next.getClientRects().length && needsTooltip(next)) setActive({ anchor: next, text: next.dataset.tooltip!, rows: next.dataset.tooltipRows });
      }, delay);
    };
    const hoverOnly = (target: EventTarget | null) => target instanceof Element && target.closest("[data-tooltip-hover-only]");
    let navigating = false;
    const enter = (event: PointerEvent) => {
      if (event.pointerType === "touch" || (navigating && hoverOnly(event.target))) return;
      show(find(event.target), 500);
    };
    const resumeHover = (event: PointerEvent) => {
      navigating = false;
      if (hoverOnly(event.target)) enter(event);
    };
    const leave = (event: PointerEvent) => { if (!pinned && find(event.relatedTarget) !== anchor) hide(); };
    const down = (event: PointerEvent) => {
      if (pinned && event.target instanceof Node && tooltip.current?.contains(event.target)) return;
      if (find(event.target)?.hasAttribute("data-tooltip-toggle")) return;
      hide();
    };
    const click = (event: MouseEvent) => {
      const next = find(event.target);
      if (!next?.hasAttribute("data-tooltip-toggle") || next.matches(":disabled")) return;
      if (pinned && next === anchor) { hide(); return; }
      hide();
      if (!next.dataset.tooltip || !next.isConnected || !next.getClientRects().length || !needsTooltip(next)) return;
      anchor = next;
      pinned = true;
      setActive({ anchor: next, text: next.dataset.tooltip, rows: next.dataset.tooltipRows, pinned: true });
    };
    const focus = (event: FocusEvent) => {
      if (hoverOnly(event.target)) return;
      const next = find(event.target);
      if (document.documentElement.dataset.focusModality !== "pointer" && next?.matches(":focus-visible")) show(next, 0);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
      if (!event.key.startsWith("Arrow") || !hoverOnly(event.target)) return;
      hide();
      // Scrolling or replacing rows under a stationary pointer can fire pointerover.
      navigating = true;
      document.addEventListener("pointermove", resumeHover, { capture: true, once: true });
    };
    const blur = (event: FocusEvent) => {
      if (!pinned || event.relatedTarget instanceof Node && !anchor?.contains(event.relatedTarget) && !tooltip.current?.contains(event.relatedTarget)) hide();
    };
    document.addEventListener("pointerover", enter, true);
    document.addEventListener("pointerout", leave, true);
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("click", click, true);
    document.addEventListener("focusin", focus);
    document.addEventListener("focusout", blur);
    document.addEventListener("keydown", key, true);
    window.addEventListener("scroll", hide, true);
    window.addEventListener("resize", hide);
    window.addEventListener("blur", hide);
    const observer = new MutationObserver(() => {
      if (!anchor) return;
      const text = anchor.dataset.tooltip;
      if (!anchor.isConnected || !text) { hide(); return; }
      setActive(current => current && (current.text !== text || current.rows !== anchor?.dataset.tooltipRows) ? { ...current, text, rows: anchor?.dataset.tooltipRows } : current);
    });
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-tooltip", "data-tooltip-rows"] });
    return () => {
      clearTimeout(timer); observer.disconnect();
      document.removeEventListener("pointerover", enter, true);
      document.removeEventListener("pointermove", resumeHover, true);
      document.removeEventListener("pointerout", leave, true);
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("click", click, true);
      document.removeEventListener("focusin", focus);
      document.removeEventListener("focusout", blur);
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("resize", hide);
      window.removeEventListener("blur", hide);
    };
  }, []);

  useLayoutEffect(() => {
    const node = tooltip.current;
    if (!active || !node) return;
    const { anchor } = active;
    const descriptions = anchor.getAttribute("aria-describedby");
    const expandable = anchor.hasAttribute("data-tooltip-toggle");
    const expanded = anchor.getAttribute("aria-expanded");
    if (expandable) anchor.setAttribute("aria-expanded", "true");
    anchor.setAttribute("aria-describedby", [descriptions, id].filter(Boolean).join(" "));
    // Use the top layer so scroll containers and other popovers cannot clip the hint.
    if (typeof node.showPopover === "function") {
      node.setAttribute("popover", "manual");
      node.showPopover();
    }
    const rect = anchor.getBoundingClientRect();
    const { width, height } = node.getBoundingClientRect();
    const gutter = 8;
    const left = Math.max(gutter, Math.min(rect.left + (rect.width - width) / 2, window.innerWidth - width - gutter));
    const top = rect.top >= height + gutter * 2 ? rect.top - height - gutter : rect.bottom + gutter;
    node.style.left = `${Math.round(left)}px`;
    node.style.top = `${Math.round(Math.max(gutter, Math.min(top, window.innerHeight - height - gutter)))}px`;
    return () => {
      if (descriptions === null) anchor.removeAttribute("aria-describedby");
      else anchor.setAttribute("aria-describedby", descriptions);
      if (expandable) {
        if (expanded === null) anchor.removeAttribute("aria-expanded");
        else anchor.setAttribute("aria-expanded", expanded);
      }
      if (node.hasAttribute("popover") && node.matches(":popover-open")) node.hidePopover();
    };
  }, [active, id]);

  const rows = detailRows(active?.rows);
  return active && createPortal(<div ref={tooltip} id={id} role="tooltip" className={`icon-tooltip${rows.length ? " icon-tooltip-details" : ""}${active.pinned ? " icon-tooltip-pinned" : ""}`}>
    {rows.length ? <><strong>{active.text}</strong><dl>{rows.map(([label, value], index) => <div key={index}><dt>{label}</dt><dd>{value}</dd></div>)}</dl></> : active.text}
  </div>, document.body);
}
