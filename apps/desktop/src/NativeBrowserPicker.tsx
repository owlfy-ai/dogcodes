import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { annotationFiles, type BrowserAnnotation } from "./browserAnnotation";
import { useI18n } from "./i18n";

type Result = { closed: true } | { annotation: BrowserAnnotation; note: string };

// Only the desktop can turn the isolated page's completed selection into files.
// The CEF renderer handles every pointer event and paint locally.
export function NativeBrowserPicker({ taskId, tab, close, onAttach, onError }: {
  taskId: string; tab: string; close: () => void;
  onAttach?: (files: File[]) => void; onError: (error: unknown) => void;
}) {
  const { t } = useI18n();
  const [ready, setReady] = useState(false);
  const callbacks = useRef({ close, onAttach, onError });
  callbacks.current = { close, onAttach, onError };
  const attach = onAttach ? t("browserUse.add") : null;
  useEffect(() => {
    const id = crypto.randomUUID();
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const call = <T,>(type: string, labels?: object) => invoke<T>("core_browser_use", {
      taskId, call: { type, expectedTab: tab, id, labels },
    });
    function fail(error: unknown) {
      if (disposed) return;
      callbacks.current.onError(error);
      callbacks.current.close();
    }
    async function check() {
      try {
        const result = await call<Result | null>("picker_read");
        if (disposed) return;
        if (!result) {
          timer = setTimeout(check, 120);
          return;
        }
        if ("annotation" in result) callbacks.current.onAttach?.(annotationFiles(result.annotation, result.note));
        callbacks.current.close();
      } catch (error) { fail(error); }
    }
    setReady(false);
    void call("picker_start", {
      tools: [t("browserUse.select"), t("browserUse.area"), t("browserUse.draw"), t("browserUse.erase")],
      attach, close: t("browserUse.dismiss"), copy: t("browserUse.copy"), note: t("browserUse.note"),
    }).then(() => {
      if (disposed) return;
      setReady(true);
      void check();
    }).catch(fail);
    return () => {
      disposed = true;
      clearTimeout(timer);
      void call("picker_stop").catch(() => {});
    };
  }, [taskId, tab, attach, t]);
  return <span hidden data-native-picker={ready ? "ready" : "starting"} />;
}
