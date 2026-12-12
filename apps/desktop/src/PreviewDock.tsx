import { useState, type CSSProperties, type PointerEvent } from "react";
import { useI18n } from "./i18n";
import "./previewDock.css";

export function usePreviewDock() {
  const { t } = useI18n();
  const [position, setPosition] = useState<{ x: number; y: number }>();
  const label = t(position ? "browserUse.dock" : "browserUse.float");
  const style: CSSProperties | undefined = position && {
    position: "fixed", zIndex: 30, left: position.x, top: position.y,
    width: "min(460px, 95vw)", height: "min(720px, 85vh)",
    resize: "both", overflow: "hidden", minWidth: "min(310px,90vw)", minHeight: "min(290px,80vh)",
    maxWidth: "98vw", maxHeight: "95vh", border: "1px solid var(--line)", borderRadius: 14,
    boxShadow: "0 12px 48px #0003", margin: 0,
  };
  function move(e: PointerEvent<HTMLButtonElement>) {
    if (!position || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const panel = e.currentTarget.closest("aside")!.getBoundingClientRect();
    setPosition({ x: Math.max(0, Math.min(window.innerWidth - panel.width, panel.left + e.movementX)),
      y: Math.max(0, Math.min(window.innerHeight - 48, panel.top + e.movementY)) });
  }
  return { style, controls: <>
    {position && <button type="button" className="panel-toggle preview-grip" aria-label={t("browserUse.move")} data-tooltip={t("browserUse.move")}
      onPointerDown={e => e.currentTarget.setPointerCapture(e.pointerId)} onPointerMove={move}>
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" aria-hidden="true">
        <path d="M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01" />
      </svg>
    </button>}
    <button type="button" className="panel-toggle" aria-label={label} data-tooltip={label}
      onClick={() => setPosition(position ? undefined : { x: Math.max(0, window.innerWidth - 485), y: 54 })}>
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <rect x="3" y="4" width="18" height="16" rx="3"/><path d={position ? "M14 4v16" : "M10 10h8v7h-8z"}/>
      </svg>
    </button>
  </> };
}

export function localServers(items: readonly {text: string; taskId:string}[], taskId:string) {
  const servers = new Set<string>();
  for (const item of items.slice(-60).reverse()) {
    if (item.taskId !== taskId) continue;
    for (const [match] of item.text.slice(-8192).matchAll(/https?:\/\/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\]):[0-9]{1,5}(?=[\s/]|$)/gi)) {
      try { servers.add(new URL(match.replace("0.0.0.0", "localhost")).origin); } catch { continue; }
      if (servers.size === 6) return [...servers];
    }
  }
  return [...servers];
}
