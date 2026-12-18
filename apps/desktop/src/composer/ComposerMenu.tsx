import { useId, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { AgentIcon } from "../agentPresentation";
import { FileIcon } from "../FileIcon";
import { LoadingStatus } from "../LoadingStatus";
import { group, phrase } from "../i18n/composer";
import type { MenuItem } from "./menu";

export function ComposerMenu({
  id,
  anchor,
  items,
  active,
  loading,
  error,
  pick,
  hover,
}: {
  id: string;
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
  const uid = useId();
  useLayoutEffect(() => {
    const owner = anchor.current;
    if (!owner) return;
    const update = () => setBox(owner.getBoundingClientRect());
    update();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(update);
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
    menu.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" });
  }, [active, items]);
  if (!box) return null;
  const above = box.top > 220 || box.top > innerHeight - box.bottom;
  return createPortal(
    <div
      ref={menu}
      id={id}
      role="listbox"
      aria-label={phrase.suggestions()}
      className="composer-suggestions"
      onMouseDown={(e) => e.preventDefault()}
      style={{
        left: Math.max(8, Math.min(box.left, innerWidth - 300)),
        width: Math.min(innerWidth - 16, Math.max(284, box.width)),
        maxHeight: Math.min(380, Math.max(120, (above ? box.top : innerHeight - box.bottom) - 18)),
        ...(above ? { bottom: innerHeight - box.top + 6 } : { top: box.bottom + 6 }),
      }}
    >
      {items.map((row, i) => (
        <div key={row.key}>
          {items[i - 1]?.category !== row.category && (
            <div className="cs-group" id={uid + i}>
              {group()[row.category]}
            </div>
          )}
          <button
            type="button"
            id={id + "-" + i}
            role="option"
            aria-selected={active === i}
            disabled={!!row.disabled}
            tabIndex={-1}
            onMouseMove={() => hover(i)}
            onClick={() => pick(row)}
          >
            {row.ref?.kind === "file" ? (
              <FileIcon path={row.ref.file.path} />
            ) : row.ref?.kind === "agent" ? (
              <AgentIcon providerId={row.ref.executor.providerId} size="small" />
            ) : null}
            <bdi>{row.label}</bdi>
            <small>{row.disabled ?? row.hint}</small>
          </button>
        </div>
      ))}
      {loading && <LoadingStatus layout="panel">{phrase.searching()}</LoadingStatus>}
      {!loading && !items.length && <p role="status">{error || phrase.noMatches()}</p>}
    </div>,
    document.body
  );
}
