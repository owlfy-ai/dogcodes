import { invoke } from "./projectRuntime";
import { useEffect, useRef, useState, type MouseEvent, type WheelEvent } from "react";
import { BrowserButton } from "./BrowserButton";
import { annotationFiles, annotationText, type BrowserAnnotation, type BrowserPoint as Point } from "./browserAnnotation";
import { copyText } from "./clipboard";
import { useI18n } from "./i18n";

export type PickerTool = "element" | "region";
type Bounds = { x: number; y: number; width: number; height: number };
type Target = { bounds?: Bounds; label?: string };
type Selection = BrowserAnnotation & Target;
const percent = (value: number) => value * 100 + "%";
function point(event: MouseEvent<HTMLImageElement>) {
  const rect = event.currentTarget.getBoundingClientRect();
  const clamp = (n: number) => Math.max(0, Math.min(1, n));
  return { x: clamp((event.clientX - rect.left) / rect.width), y: clamp((event.clientY - rect.top) / rect.height) };
}

function box(a: Point, b: Point): Bounds {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x), height: Math.abs(a.y - b.y) };
}

export function BrowserPicker({ taskId, tab, frame, embedded, tool, close, onAttach, onError, onScroll }: {
  taskId: string; tab?: string; frame: string; embedded?: boolean; tool: PickerTool;
  close: () => void; onAttach?: (files: File[]) => void;
  onError: (error: unknown) => void;
  onScroll?: (event: WheelEvent<HTMLImageElement>) => void;
}) {
  const { t } = useI18n();
  const [sharp, setSharp] = useState("");
  const [hover, setHover] = useState<Target | null>(null);
  const [selected, setSelected] = useState<Selection | null>(null);
  const [note, setNote] = useState("");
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
  }

  async function capture(start: Point, end?: Point) {
    const id = ++revision.current;
    ++hoverId.current;
    nextPoint.current = null;
    setSelected(null);
    try {
      const result = await invoke<Selection>("core_browser_use", {
        taskId, call: { type: "annotate", start, end, expectedTab: tab },
      });
      if (id === revision.current) {
        setSelected(result);
        setHover(null);
      }
    } catch (error) { if (id === revision.current) onError(error); }
  }

  const target = drag.length === 2 ? { bounds: box(drag[0]!, drag[1]!) } : selected ?? hover;
  const b = target?.bounds;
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
    }
  }}>
    <div className="browser-canvas selecting">
      <img alt={t("browserUse.viewport")} draggable={false} src={sharp || frame}
        onPointerMove={event => {
          const p = point(event);
          if (drag.length) setDrag([drag[0]!, p]);
          else if (tool === "element" && !selected && !scrolling) void inspect(p);
        }}
        onPointerLeave={clearHover}
        onWheel={event => {
          if (!onScroll || selected || drag.length) return;
          clearHover();
          setSharp("");
          setScrolling(true);
          onScroll(event);
          clearTimeout(settle.current);
          settle.current = setTimeout(() => setScrolling(false), 180);
        }}
        onPointerDown={event => {
          if (event.button !== 0 || tool !== "region") return;
          event.preventDefault();
          reset();
          event.currentTarget.setPointerCapture(event.pointerId);
          setDrag([point(event)]);
        }}
        onPointerCancel={() => setDrag([])}
        onPointerUp={event => {
          if (!drag.length) return;
          const end = point(event);
          setDrag([]);
          void capture(drag[0]!, end);
        }}
        onClick={event => {
          if (tool === "element") void capture(point(event));
        }} />
      {b && <div className="browser-selection" style={{ left: percent(b.x), top: percent(b.y), width: percent(b.width), height: percent(b.height) }} />}
      {b && target?.label && <code className="browser-target" style={{
        left: percent(Math.min(b.x, 0.36)), top: b.y < 0.06 ? "3px" : "calc(" + percent(b.y) + " - 22px)",
      }}>{target.label}</code>}
      {selected && <form className="browser-annotation" style={{
        "--x": percent(b ? b.x + b.width / 2 : 0.5),
        "--y": b ? (b.y + b.height < 0.84 ? "calc(" + percent(b.y + b.height) + " + 10px)" : "calc(" + percent(b.y) + " - 60px)") : "70%",
      } as React.CSSProperties} onSubmit={event => { event.preventDefault(); attach(); }}>
        <BrowserButton icon="copy" label={t("browserUse.copy")} onClick={() => void copyText(annotationText(selected, note)).catch(onError)} />
        <input autoFocus aria-label={t("browserUse.note")} placeholder={t("browserUse.note")} value={note} onChange={event => setNote(event.currentTarget.value)} />
        {onAttach && <button type="submit" className="browser-attach" aria-label={t("browserUse.attach")}>{t("browserUse.add")}</button>}
        <BrowserButton icon="close" label={t("browserUse.dismiss")} onClick={reset} />
      </form>}
    </div>
  </div>;
}
