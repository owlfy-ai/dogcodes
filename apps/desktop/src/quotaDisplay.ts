import { useSyncExternalStore } from "react";

/** Whether quota numbers, bars and rings show what is left or what has been used. */
export type QuotaDisplay = "remaining" | "used";

const KEY = "dogcodes.ui.quotaDisplay";
const listeners = new Set<() => void>();

function read(): QuotaDisplay {
  try {
    return typeof localStorage !== "undefined" && localStorage.getItem(KEY) === "used" ? "used" : "remaining";
  } catch {
    return "remaining";
  }
}

let current: QuotaDisplay = read();

export function getQuotaDisplay(): QuotaDisplay {
  return current;
}

export function setQuotaDisplay(next: QuotaDisplay) {
  if (next === current) return;
  current = next;
  try { localStorage.setItem(KEY, next); } catch { /* storage may be unavailable */ }
  listeners.forEach(listener => listener());
}

export function useQuotaDisplay(): QuotaDisplay {
  return useSyncExternalStore(listener => {
    listeners.add(listener);
    // Another window changing the setting updates this one too.
    const onStorage = (event: StorageEvent) => {
      if (event.key !== KEY) return;
      current = read();
      listener();
    };
    window.addEventListener("storage", onStorage);
    return () => { listeners.delete(listener); window.removeEventListener("storage", onStorage); };
  }, () => current, () => current);
}

/** The percentage to show for a reading whose remaining share is `remaining`. */
export function shownPercent(remaining: number, mode: QuotaDisplay = current): number {
  return mode === "used" ? Math.round((100 - remaining) * 10) / 10 : remaining;
}

/**
 * A whole-number figure without the % sign. A sliver left never reads as fully
 * remaining-empty or fully used: "<1" left, ">99" used.
 */
export function shownFigure(remaining: number, mode: QuotaDisplay = current): string {
  if (mode === "used") {
    const used = 100 - remaining;
    return remaining > 0 && used > 99 ? ">99" : String(Math.round(used));
  }
  return remaining > 0 && remaining < 1 ? "<1" : String(Math.round(remaining));
}

/** The same figure with one decimal, for detail rows. */
export function shownDetail(remaining: number, mode: QuotaDisplay = current): string {
  if (mode === "used" && remaining > 0 && remaining < 0.1) return ">99.9";
  return String(shownPercent(remaining, mode));
}
