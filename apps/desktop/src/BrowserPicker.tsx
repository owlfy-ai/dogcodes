import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type MouseEvent, type WheelEvent } from "react";
import { BrowserButton } from "./BrowserButton";
import { annotationFiles, annotationText, type BrowserAnnotation, type BrowserPoint as Point } from "./browserAnnotation";
import { copyText } from "./clipboard";
import { useI18n } from "./i18n";

export type PickerTool = "element" | "region" | "draw" | "erase";
type Bounds = { x: number; y: number; width: number; height: number };
type Target = { bounds?: Bounds; label?: string };
type Selection = BrowserAnnotation & Target;
const tools = [
  ["element", "select", "V"], ["region", "area", "R"], ["draw", "draw", "D"], ["erase", "erase", "E"],
] as const;
const percent = (value: number) => value * 100 + "%";
function point(event: MouseEvent<HTMLImageElement>) {
  const rect = event.currentTarget.getBoundingClientRect();
  const clamp = (n: number) => Math.max(0, Math.min(1, n));
  return { x: clamp((event.clientX - rect.left) / rect.width), y: clamp((event.clientY - rect.top) / rect.height) };
}

function box(points: Point[], padding = 0): Bounds {
  let x = 1, y = 1, right = 0, bottom = 0;
  for (const p of points) {
    x = Math.min(x, p.x);
    y = Math.min(y, p.y);
    right = Math.max(right, p.x);
    bottom = Math.max(bottom, p.y);
  }
  x = Math.max(0, x - padding);
  y = Math.max(0, y - padding);
  return { x, y, width: Math.min(1, right + padding) - x, height: Math.min(1, bottom + padding) - y };
}

// Hit-test segments, including fast strokes with few sampled points.
function touches(line: Point[], p: Point, rect: DOMRect) {
  return line.some((a, i) => {
    const b = line[i + 1] ?? a;
    const dx = (b.x - a.x) * rect.width, dy = (b.y - a.y) * rect.height;
    const x = (p.x - a.x) * rect.width, y = (p.y - a.y) * rect.height;
    const along = Math.max(0, Math.min(1, (x * dx + y * dy) / (dx * dx + dy * dy || 1)));
    return Math.hypot(x - along * dx, y - along * dy) < 12;
  });
}

async function markImage(data: string, bounds: Bounds, strokes: Point[][]) {
  const img = new Image();
  img.src = "data:image/jpeg;base64," + data;
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  const ctx = canvas.getContext("2d")!;
  ctx.drawImage(img, 0, 0);
  ctx.strokeStyle = "#2051eb";
  ctx.lineCap = ctx.lineJoin = "round";
  ctx.lineWidth = Math.max(2, canvas.width / bounds.width / 220);
  for (const stroke of strokes) {
    ctx.beginPath();
    for (const p of stroke) ctx.lineTo((p.x - bounds.x) * canvas.width / bounds.width, (p.y - bounds.y) * canvas.height / bounds.height);
    ctx.stroke();
  }
  return canvas.toDataURL("image/jpeg", 0.95).split(",")[1];
}

export function BrowserPicker({ taskId, tab, frame, embedded, tool, change, close, onAttach, onError, onScroll }: {
  taskId: string; tab?: string; frame: string; embedded?: boolean; tool: PickerTool;
  change: (tool: PickerTool) => void; close: () => void; onAttach?: (files: File[]) => void;
  onError: (error: unknown) => void;
  onScroll?: (event: WheelEvent<HTMLImageElement>) => void;
}) {
  const { t } = useI18n();
  const [sharp, setSharp] = useState("");
  const [hover, setHover] = useState<Target | null>(null);
  const [selected, setSelected] = useState<Selection | null>(null);
  const [note, setNote] = useState("");
  const [strokes, setStrokes] = useState<Point[][]>([]);
  const [drag, setDrag] = useState<Point[]>([]);
  const revision = useRef(0);
  const nextPoint = useRef<Point | null>(null);
  const inspecting = useRef(false);
  const root = useRef<HTMLDivElement>(null);
  const hoverId = useRef(0);
  const [scrolling, setScrolling] = useState(false);
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => {
    root.current?.focus({ preventScroll: true });
    return () => {
      ++revision.current;
      ++hoverId.current;
      nextPoint.current = null;
      clearTimeout(settle.current);
    };
  }, []);

  useEffect(() => {
    if (!embedded || scrolling) return;
    let disposed = false;
    void invoke<string>("core_browser_use", { taskId, call: { type: "inspect_frame", expectedTab: tab } })
      .then(data => { if (!disposed && data) setSharp("data:image/png;base64," + data); })
      .catch(() => {}); // Keep the live preview when capture isn't available.
    return () => { disposed = true; };
  }, [taskId, tab, embedded, scrolling]);

  function clearHover() {
    ++hoverId.current;
    nextPoint.current = null;
    setHover(null);
  }

  // Keep at most one hit test in flight. Fast movements replace the waiting point.
  async function inspect(start: Point) {
    nextPoint.current = start;
    if (inspecting.current) return;
    inspecting.current = true;
    try {
      while (nextPoint.current) {
        const current = hoverId.current;
        const p: Point = nextPoint.current;
        nextPoint.current = null;
        const target = await invoke<Target>("core_browser_use", {
          taskId, call: { type: "inspect_point", start: p, expectedTab: tab },
        }).catch(() => null);
        if (current === hoverId.current) setHover(target);
      }
    } finally { inspecting.current = false; }
  }

  function reset() {
    ++revision.current;
    clearHover();
    setDrag([]);
    setSelected(null);
    setNote("");
    setStrokes([]);
  }

  async function capture(start: Point, end?: Point, lines: Point[][] = []) {
    const id = ++revision.current;
    ++hoverId.current;
    nextPoint.current = null;
    setSelected(null);
    try {
      const result = await invoke<Selection>("core_browser_use", {
        taskId, call: { type: "annotate", start, end, expectedTab: tab },
      });
      if (result.image && result.bounds && lines.length) result.image = await markImage(result.image, result.bounds, lines);
      if (id === revision.current) {
        setSelected(result);
        setHover(null);
      }
    } catch (error) { if (id === revision.current) onError(error); }
  }

  function updateLines(lines: Point[][]) {
    if (!lines.length) { reset(); return; }
    setStrokes(lines);
    const b = box(lines.flat(), 0.025);
    void capture({ x: b.x, y: b.y }, { x: b.x + b.width, y: b.y + b.height }, lines);
  }

  function choose(next: PickerTool) {
    if (next !== "erase" && !(next === "draw" && strokes.length)) reset();
    clearHover();
    setDrag([]);
    change(next);
    root.current?.focus({ preventScroll: true });
  }

  const target = drag.length && tool === "region" ? { bounds: box(drag) } : selected ?? hover;
  const b = target?.bounds;
  const lowerTools = !!b && b.y < 0.10 && b.height < 0.4 && !!selected;
  const attach = () => {
    if (!selected || !onAttach) return;
    onAttach(annotationFiles(selected, note));
    close();
  };
  return <div ref={root} tabIndex={-1} className="browser-picker" onKeyDown={event => {
    if (event.nativeEvent.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "Escape") {
      event.stopPropagation();
      if (selected || drag.length) { reset(); root.current?.focus(); } else close();
    } else if (!(event.target instanceof HTMLInputElement)) {
      const next = tools.find(([, , key]) => key === event.key.toUpperCase());
      if (next) choose(next[0]);
    }
  }}>
    <div className="browser-canvas selecting">
      <img alt={t("browserUse.viewport")} draggable={false} src={sharp || frame}
        onPointerMove={event => {
          const p = point(event);
          if (drag.length) setDrag(tool === "draw" ? [...drag, p] : [drag[0]!, p]);
          else if (tool === "element" && !selected && !scrolling) void inspect(p);
        }}
        onPointerLeave={clearHover}
        onWheel={event => {
          if (!onScroll || selected || drag.length || strokes.length) return;
          clearHover();
          setSharp("");
          setScrolling(true);
          onScroll(event);
          clearTimeout(settle.current);
          settle.current = setTimeout(() => setScrolling(false), 180);
        }}
        onPointerDown={event => {
          if (event.button !== 0 || (tool !== "region" && tool !== "draw")) return;
          event.preventDefault();
          if (tool === "region") reset();
          event.currentTarget.setPointerCapture(event.pointerId);
          setDrag([point(event)]);
        }}
        onPointerCancel={() => setDrag([])}
        onPointerUp={event => {
          if (!drag.length) return;
          const end = point(event);
          setDrag([]);
          if (tool === "draw") updateLines([...strokes, [...drag, end]]);
          else if (tool === "region") void capture(drag[0]!, end);
        }}
        onClick={event => {
          const p = point(event);
          if (tool === "element") void capture(p);
          if (tool === "erase" && b && p.x >= b.x && p.x <= b.x + b.width && p.y >= b.y && p.y <= b.y + b.height) {
            if (!strokes.length) reset();
            else {
              const rect = event.currentTarget.getBoundingClientRect();
              const remaining = strokes.filter(line => !touches(line, p, rect));
              if (remaining.length !== strokes.length) updateLines(remaining);
            }
          }
        }} />
      {b && <div className="browser-selection" style={{ left: percent(b.x), top: percent(b.y), width: percent(b.width), height: percent(b.height) }} />}
      {b && target?.label && <code className="browser-target" style={{
        left: percent(Math.min(b.x, 0.36)), top: b.y < 0.06 ? "3px" : "calc(" + percent(b.y) + " - 22px)",
      }}>{target.label}</code>}
      {(strokes.length > 0 || tool === "draw") && <svg className="browser-ink" viewBox="0 0 1 1" preserveAspectRatio="none">
        {[...strokes, drag].map((line, i) => <polyline key={i} vectorEffect="non-scaling-stroke" points={line.map(p => p.x + "," + p.y).join(" ")} />)}
      </svg>}
      {selected && tool !== "erase" && <form className="browser-annotation" style={{
        "--x": percent(b ? b.x + b.width / 2 : 0.5),
        "--y": b ? (b.y + b.height < 0.84 ? "calc(" + percent(b.y + b.height) + " + 10px)" : "calc(" + percent(b.y) + " - 60px)") : "70%",
      } as React.CSSProperties} onSubmit={event => { event.preventDefault(); attach(); }}>
        <BrowserButton icon="copy" label={t("browserUse.copy")} onClick={() => void copyText(annotationText(selected, note)).catch(onError)} />
        <input autoFocus={tool !== "draw"} aria-label={t("browserUse.note")} placeholder={t("browserUse.note")} value={note} onChange={event => setNote(event.currentTarget.value)} />
        {onAttach && <button type="submit" className="browser-attach" aria-label={t("browserUse.attach")}>{t("browserUse.add")}</button>}
        <BrowserButton icon="close" label={t("browserUse.dismiss")} onClick={reset} />
      </form>}
    </div>
    <div role="toolbar" aria-label={t("browserUse.inspect")} className="browser-picker-tools" data-bottom={lowerTools || undefined}>
      {tools.map(([id, key, shortcut]) => <button type="button" key={key} aria-pressed={tool === id}
        data-tooltip={t(`browserUse.${key}`) + " (" + shortcut + ")"} onClick={() => choose(id)}>{t(`browserUse.${key}`)}</button>)}
    </div>
  </div>;
}
