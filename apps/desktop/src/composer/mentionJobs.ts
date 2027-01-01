import { useMemo, useSyncExternalStore } from "react";
import type { TaskId, TimelineItem } from "@dogcodes/protocol";
import { lanCall, type MentionAddress, type MentionAction } from "../lanApi";

export function lanMention<T>(address: MentionAddress, action: MentionAction) {
  const { key, revision, target, operation } = address;
  return lanCall<T>({ type: "mention", key, revision, request: { target, operation, action } });
}

// Persist only receipts. Questions and replies stay in their owning Bot or host.
type Anchor = { label: string; after: number; sent: string; operation: string };
export type Job = MentionAddress & Anchor & { provider?: string; projectId?: string | null };
export type BotJob = Anchor & { botId: string | null; avatar?: number; projectId: string | null };
export type Exchange = Job | BotJob;
const key = (scope: string) => "dogcodes.lan-mentions." + scope;
const changed = "dogcodes:lan-mentions";
const volatile = new Map<string, string>();
function read(scope: string) {
  try {
    return volatile.get(scope) ?? localStorage.getItem(key(scope));
  } catch {
    return volatile.get(scope) ?? null;
  }
}
function parse(raw: string | null): Exchange[] {
  try {
    const list = JSON.parse(raw ?? "[]");
    return Array.isArray(list)
      ? list.filter(
          (v) =>
            typeof v?.operation === "string" &&
            ((typeof v.key === "string" && v.target) || typeof v.botId === "string" || v.botId === null)
        )
      : [];
  } catch {
    return [];
  }
}
export const jobs = (scope: string) => parse(read(scope));
function save(scope: string, rows: Exchange[]) {
  const value = JSON.stringify(rows);
  try {
    if (rows.length) localStorage.setItem(key(scope), value);
    else localStorage.removeItem(key(scope));
    volatile.delete(scope);
  } catch {
    volatile.set(scope, value);
  }
  window.dispatchEvent(new Event(changed));
}
export function addJob(scope: string, job: Exchange) {
  save(scope, [...jobs(scope).filter((v) => v.operation !== job.operation), job]);
}
export function replaceJob(scope: string, operation: string, job: Exchange) {
  const rows = jobs(scope);
  const index = rows.findIndex((item) => item.operation === operation);
  if (index < 0) return;
  rows[index] = job;
  save(scope, rows);
}
export function moveJobs(from: string, to: string) {
  const rows = jobs(from);
  if (!rows.length || from === to) return;
  save(to, [...rows, ...jobs(to)]);
  save(from, []);
}
function subscribe(refresh: () => void) {
  window.addEventListener(changed, refresh);
  window.addEventListener("storage", refresh);
  return () => {
    window.removeEventListener(changed, refresh);
    window.removeEventListener("storage", refresh);
  };
}
export function useJobs(scope: string) {
  const raw = useSyncExternalStore(
    subscribe,
    () => read(scope),
    () => null
  );
  return useMemo(() => parse(raw), [raw]);
}

export type MentionItem = TimelineItem & { job: Exchange; origin: string };
// Group each exchange with the last message visible when it was sent.
// This projection is for rendering only and never becomes a core timeline.
export function useMentionTimeline(scope: string, task: TaskId, items: TimelineItem[]) {
  const rows = useJobs(scope);
  return useMemo(() => {
    if (!rows.length) return items;
    const result: TimelineItem[] = [];
    let index = 0;
    for (const job of rows) {
      while (index < items.length && items[index].sequence <= job.after) result.push(items[index++]);
      const entry: MentionItem = {
        kind: "lan_mention",
        job,
        origin: scope,
        taskId: task,
        turnId: null,
        providerId: null,
        attachments: [],
        itemId: "mention-" + job.operation,
        sequence: job.after,
        occurredAt: job.sent,
        text: "",
      };
      result.push(entry);
    }
    return result.concat(items.slice(index));
  }, [scope, rows, task, items]);
}
