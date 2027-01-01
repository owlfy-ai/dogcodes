import { useEffect, useId, useRef, useState, type RefObject } from "react";
import type { ReviewKind } from "@dogcodes/protocol";
import { FloatingPopover } from "./FloatingPopover";
import { ActionIcon, reviewKinds, reviewLabels } from "./ReviewActions";
import { translate as t } from "./i18n";

export function TurnReviewMenu({ trigger, disabled, unavailable, onChoose }: {
  trigger: RefObject<HTMLButtonElement | null>;
  disabled: boolean;
  unavailable: (kind: ReviewKind) => boolean;
  onChoose: (kind: ReviewKind) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const id = useId();
  const label = t("projectReview.title");
  useEffect(() => {
    if (!open) return;
    root.current?.querySelector<HTMLButtonElement>('[role="menuitem"]:enabled')?.focus();
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);
  return <div className="turn-review-menu" ref={root} onBlur={event => {
    if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }} onKeyDown={event => {
    if (event.key === "Escape" && open) {
      event.preventDefault(); event.stopPropagation(); setOpen(false); trigger.current?.focus();
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    event.preventDefault(); event.stopPropagation();
    if (!open) { setOpen(true); return; }
    const items = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:enabled')];
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 :
      (index + (event.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
    items[next]?.focus();
  }}>
    <button type="button" className="turn-action" ref={trigger} aria-label={label} data-tooltip={label}
      aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined}
      disabled={disabled} onClick={() => setOpen(value => !value)}><ActionIcon name="code"/></button>
    {open && <FloatingPopover id={id} className="turn-review-options" role="menu" aria-label={label} placement="bottom" align="start">
      {reviewKinds.map(kind => <button key={kind} type="button" role="menuitem" disabled={unavailable(kind)}
        onClick={() => { setOpen(false); onChoose(kind); }}>
        <ActionIcon name={kind}/>{reviewLabels[kind]}
        {unavailable(kind) && <small>{t("turnActions.state.running")}</small>}
      </button>)}
    </FloatingPopover>}
  </div>;
}
