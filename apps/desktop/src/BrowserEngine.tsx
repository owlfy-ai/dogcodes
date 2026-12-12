import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type RefObject } from "react";
import { DialogButton } from "./AppDialog";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";

type Engine = { phase: "checking" | "downloading" | "installing" | "ready" | "legacy" | "failed"; received: number; total: number };
const checking: Engine = { phase: "checking", received: 0, total: 0 };

export function useBrowserEngine(enabled: boolean) {
  const [status, setStatus] = useState(checking);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh(retry = false) {
      try {
        const next = await invoke<Engine>("core_cef_status", { retry });
        if (!alive) return;
        setStatus(next);
        if (next.phase !== "legacy" && next.phase !== "ready" && next.phase !== "failed") timer = setTimeout(refresh, 350);
      } catch {
        if (alive) setStatus({ ...checking, phase: "failed" });
      }
    }
    void refresh(attempt > 0);
    return () => { alive = false; clearTimeout(timer); };
  }, [enabled, attempt]);
  return { status, retry: () => { setStatus(checking); setAttempt(n => n + 1); } };
}

export function BrowserEngineProgress({ status, retry }: ReturnType<typeof useBrowserEngine>) {
  const { t } = useI18n();
  const { phase, received, total } = status;
  const size = (value: number) => (value / 1048576).toFixed(1);
  return <div className="browser-engine-wait">
    {phase === "failed" ? <>
      <strong role="alert">{t("browserUse.cefFailed")}</strong>
      <DialogButton icon="refresh" onClick={retry}>{t("common.retry")}</DialogButton>
    </> : phase === "downloading" && total ? <>
      <strong role="status">{t("browserUse.cefDownloading")}</strong>
      <progress aria-label={t("browserUse.cefDownloading")} max={total} value={received} />
      <span>{size(received)} / {size(total)} MiB · {Math.floor(received * 100 / total)}%</span>
    </> : <LoadingStatus>{t(phase === "installing" ? "browserUse.cefInstalling" : "browserUse.verifying")}</LoadingStatus>}
  </div>;
}

export function useNativeBounds(active: boolean, viewport: RefObject<HTMLDivElement | null>, taskId: string, tab?: string) {
  const [visibleTab, setVisibleTab] = useState<string>();
  useEffect(() => {
    setVisibleTab(undefined);
    const node = viewport.current;
    if (!active || !node || !tab) return;
    let previous = "";
    let last = 0;
    let revision = 0;
    let disposed = false;
    function place(rect: number[]) {
      const id = ++revision;
      const shown = rect[2] !== 0;
      if (!shown && !disposed) setVisibleTab(undefined);
      void invoke<boolean>("core_cef_layout", { taskId, tab, rect, scale: window.devicePixelRatio })
        .catch(() => false).then(visible => {
          if (!disposed && id === revision) setVisibleTab(shown && visible ? tab : undefined);
        });
    }
    function update() {
      const { left, top, width, height } = node!.getBoundingClientRect();
      const covered = Array.from(document.querySelectorAll("dialog[open], [role=menu]:not([hidden])")).some(element => {
        const box = element.getBoundingClientRect();
        return box.width > 0 && box.height > 0 && box.right > left && box.left < left + width &&
          box.bottom > top && box.top < top + height && getComputedStyle(element).visibility !== "hidden";
      });
      const hidden = document.hidden || covered || width < 1 || height < 1;
      const rect = hidden ? [0, 0, 0, 0] : [left, top, width, height].map(Math.round);
      const key = rect.join(",");
      const now = performance.now();
      if (previous === key && now - last < 400) return;
      previous = key;
      last = now;
      place(rect);
    }
    function restore() {
      previous = "";
      update();
    }
    update();
    window.addEventListener("focus", restore);
    window.addEventListener("pointerup", restore, true);
    const timer = setInterval(update, 60);
    document.addEventListener("visibilitychange", update);
    return () => {
      disposed = true;
      window.removeEventListener("focus", restore);
      window.removeEventListener("pointerup", restore, true);
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
      place([0, 0, 0, 0]);
    };
  }, [active, taskId, tab, viewport]);
  return active && !!tab && visibleTab === tab;
}
