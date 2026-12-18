import { invoke, isLanTask } from "./projectRuntime";
import { useEffect, useState } from "react";
import { localServers } from "./PreviewDock";
import type { OutputBatch } from "./terminalClient";
import { translate as t } from "./i18n";

export function RunServer({ taskId, id, open }: { taskId: string; id: string; open: (url: string) => void }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let cursor = 0;
    let tail = "";
    const read = async () => {
      try {
        const batch = await invoke<OutputBatch>("core_terminal_read", { id, after: cursor, ...(isLanTask(taskId) && { taskId }) });
        if (disposed || batch.info.taskId !== taskId || batch.info.id !== id) return;
        cursor = Math.max(batch.next, batch.info.outputEnd - 8192);
        tail = (tail + new TextDecoder().decode(Uint8Array.from(batch.bytes))).slice(-8192);
        const origin = localServers([{ taskId, text: tail }], taskId)[0];
        if (origin) { setUrl(origin); return; }
      } catch { /* The terminal may still be starting. */ }
      if (!disposed) timer = setTimeout(read, 2000);
    };
    void read();
    return () => { disposed = true; clearTimeout(timer); };
  }, [id, taskId]);
  return url ? <button className="run-open-server" type="button" data-tooltip={t("browserUse.title") + " · " + url}
    onClick={() => open(url)}>{new URL(url).host}</button> : null;
}

export function RunOutputResize({ value, set }: { value: number; set: (height: number) => void }) {
  const resize = (next: number) => set(Math.round(Math.min(85, Math.max(20, next))));
  return <div role="separator" tabIndex={0} className="run-resize" aria-label={t("projectRun.output")}
    aria-orientation="horizontal" aria-valuemin={20} aria-valuemax={85} aria-valuenow={value}
    onPointerDown={event => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
    }}
    onPointerMove={event => {
      if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
      const rect = event.currentTarget.closest(".project-run-panel")!.getBoundingClientRect();
      if (rect.height) resize(100 * (rect.bottom - event.clientY) / rect.height);
    }}
    onDoubleClick={() => set(45)}
    onKeyDown={event => {
      const next = event.key === "ArrowUp" ? value + 5 : event.key === "ArrowDown" ? value - 5
        : event.key === "Home" ? 20 : event.key === "End" ? 85 : null;
      if (next !== null) { event.preventDefault(); resize(next); }
    }} />;
}
