import { useEffect, useState } from "react";
import { PanelResizeHandle } from "./PanelResizeHandle";
import { MIN_REVIEW_WIDTH } from "./ReviewResizeHandle";

const WIDTH_KEY = "dogcodes.sidebar.width";
/** The icon rail at the sidebar's left edge; the panel beside it keeps its old widths. */
const RAIL_WIDTH = 44;
const MIN_WIDTH = 200 + RAIL_WIDTH;
const MAX_WIDTH = 480 + RAIL_WIDTH;
export function useSidebarWidth() {
  const [viewport, setViewport] = useState(window.innerWidth);
  const defaultWidth = (viewport <= 1180 ? 240 : 286) + RAIL_WIDTH;
  const [preferred, setPreferred] = useState<number | null>(() => {
    try {
      const value = Number(localStorage.getItem(WIDTH_KEY));
      return Number.isFinite(value) && value >= MIN_WIDTH ? Math.min(value, MAX_WIDTH) : null;
    } catch { return null; }
  });
  useEffect(() => {
    const resize = () => setViewport(window.innerWidth);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  // Reserve room for both readers independently of whether the right dock is open.
  const max = Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, viewport - 320 - MIN_REVIEW_WIDTH));
  const width = Math.min(preferred ?? defaultWidth, max);
  const setWidth = (value: number) => {
    const next = Math.round(Math.max(MIN_WIDTH, Math.min(value, max)));
    setPreferred(next);
    try { localStorage.setItem(WIDTH_KEY, String(next)); } catch { /* Storage is optional. */ }
  };
  return { width, max, defaultWidth, setWidth };
}
export function SidebarResizeHandle({ width, max, defaultWidth, onResize }: { width: number; max: number; defaultWidth: number; onResize: (width: number) => void }) {
  return <PanelResizeHandle side="left" min={MIN_WIDTH} {...{ width, max, defaultWidth, onResize }} />;
}
