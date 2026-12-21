import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { ReferenceIcon } from "./ReferenceIcon";
import type { Trigger } from "./syntax";
import { LoadingStatus } from "../LoadingStatus";
import { group, phrase } from "../i18n/composer";
import type { MenuItem } from "./menu";

function detail(row: MenuItem) {
  if (row.disabled) return row.disabled;
  if (row.ref?.kind !== "file") return row.hint;
  // Keep the full path for matching and the tooltip, omit the repeated filename.
  const { path, root } = row.ref.file;
  const parent = path.slice(0, path.lastIndexOf("/") + 1);
  return [root ? "#" + (root + 1) : "", parent].filter(Boolean).join(" · ");
}

export function ComposerMenu({
  id,
  trigger,
  anchor,
  items,
  active,
  loading,
  error,
  pick,
  hover,
}: {
  id: string;
  trigger: Trigger;
  anchor: RefObject<HTMLFormElement | null>;
  items: MenuItem[];
  active: number;
  loading: boolean;
  error: string;
  pick: (row: MenuItem) => void;
  hover: (i: number) => void;
}) {
  const [box, setBox] = useState<DOMRect>();
  const menu = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const owner = anchor.current;
    if (!owner) return;
    const update = (event?: Event) => {
      if (event?.target === menu.current) return;
      setBox(owner.getBoundingClientRect());
    };
    update();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => update());
    observer?.observe(owner);
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [anchor]);
  useLayoutEffect(() => {
    const list = menu.current;
    const item = list?.querySelector<HTMLElement>('[aria-selected="true"]');
    if (!list || !item) return;
    if (active === 0) list.scrollTop = 0;
    else if (item.offsetTop < list.scrollTop) list.scrollTop = item.offsetTop;
    else if (item.offsetTop + item.offsetHeight > list.scrollTop + list.clientHeight)
      list.scrollTop = item.offsetTop + item.offsetHeight - list.clientHeight;
  }, [active, items[active]?.key, !!box]);
  if (!box) return null;
  const above = box.top > 220 || box.top > innerHeight - box.bottom;
  const room = Math.max(96, (above ? box.top : innerHeight - box.bottom) - 18);
  const height = `min(${room}px, calc(326px * var(--ui-scale)))`;
  return createPortal(
    <div
      ref={menu}
      id={id}
      role="listbox"
      aria-busy={loading}
      aria-label={phrase.suggestions()}
      className="composer-suggestions"
      onMouseDown={(e) => e.preventDefault()}
      style={{
        left: Math.max(8, Math.min(box.left, innerWidth - 300)),
        width: Math.min(innerWidth - 16, Math.max(284, box.width)),
        maxWidth: "calc(496px * var(--ui-scale))",
        maxHeight: height,
        // The menu opens upwards. Appending results must not push its top edge up.
        height: trigger.kind === "@" ? height : undefined,
        ...(above ? { bottom: innerHeight - box.top + 6 } : { top: box.bottom + 6 }),
      }}
    >
      {items.map((row, i) => (
        <div key={row.key}>
          {items[i - 1]?.category !== row.category && <div className="cs-group">{group()[row.category]}</div>}
          <button
            type="button"
            id={id + "-" + i}
            role="option"
            aria-selected={active === i}
            aria-disabled={row.stale}
            disabled={!!row.disabled}
            tabIndex={-1}
            onMouseMove={() => active !== i && hover(i)}
            onClick={() => pick(row)}
          >
            {row.ref && <ReferenceIcon value={row.ref} />}
            <bdi data-tooltip={row.display ?? row.label} data-tooltip-overflow="">
              {row.display ?? row.label}
            </bdi>
            <small data-tooltip={row.hint} data-tooltip-overflow="">
              {detail(row)}
            </small>
            {row.branch ? (
              <span className="cs-next" aria-hidden="true">
                ›
              </span>
            ) : (
              <svg className="cs-enter" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M13 3v5a2 2 0 0 1-2 2H3m3-3-3 3 3 3" />
              </svg>
            )}
          </button>
        </div>
      ))}
      {error && items[0]?.back && <p role="alert">{error}</p>}
      {loading && (!items.length || items[0]?.back) && <LoadingStatus>{phrase.searching()}</LoadingStatus>}
      {!loading && !items.length && <p role="status">{error || phrase.noMatches()}</p>}
    </div>,
    document.body
  );
}
