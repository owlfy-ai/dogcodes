import { useEffect, useState } from "react";

/** Pointer hover precedes the first click. Keep that preview open until the next click. */
export function useHoverSubmenu(parentOpen: boolean) {
  const [mode, setMode] = useState<"preview" | "active" | null>(null);
  useEffect(() => { if (!parentOpen) setMode(null); }, [parentOpen]);
  return {
    open: mode !== null,
    preview: () => setMode(current => current ?? "preview"),
    toggle: () => setMode(current => current === "active" ? null : "active"),
    activate: () => setMode("active"),
    close: () => setMode(null),
  };
}
