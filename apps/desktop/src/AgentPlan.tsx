import { createContext, useState } from "react";
import type { TimelineItem } from "@dogcodes/protocol";
import type { Activity } from "./ConversationActivity";
import { useI18n } from "./i18n";

export const transcriptModes = ["compact", "standard", "detailed"] as const;
export type TranscriptMode = typeof transcriptModes[number];
export const TranscriptModeContext = createContext<TranscriptMode>("standard");

type Step = { title: string; status: "pending" | "in_progress" | "completed"; activeTitle?: string };
type Plan = { title?: string; steps: Step[]; partial?: boolean };

const field = (value: unknown) => typeof value === "string" ? value.trim() : "";
function step(title: unknown, status: unknown, activeTitle?: unknown): Step | null {
  const text = field(title);
  if (!text || !(status === "pending" || status === "in_progress" || status === "completed")) return null;
  return { title: text, status, activeTitle: field(activeTitle) };
}

/** Replay confirmed operations, so a restored timeline and a live stream have the same plan.
 * A turn gets its own snapshot only if it actually changed or fetched the checklist. */
export function collectPlans(items: TimelineItem[], read: (item: TimelineItem) => Activity | null) {
  const plans = new Map<string, Plan>();
  const consumed = new Set<string>();
  const sessions = new Map<string, Map<string, Step>>();
  for (const item of items) {
    const turn = item.turnId;
    const a = read(item);
    if (!turn || !a || a.parentId) continue;
    if (a.type === "plan") {
      if (Array.isArray(a.entries)) {
        const entries = a.entries.map(e => step(e?.title, e?.status));
        if (entries.every(e => e !== null)) plans.set(turn, { title: field(a.title), steps: entries, partial: a.partial });
      }
      continue;
    }
    if (a.type !== "tool" || !["completed", "succeeded"].includes(a.status ?? "")) continue;
    const input = a.input as Record<string, unknown> | undefined;
    if (a.name === "TodoWrite" && Array.isArray(input?.todos)) {
      const entries = input.todos.map(e => step(e?.content, e?.status, e?.activeForm));
      if (!entries.every(e => e !== null)) continue;
      plans.set(turn, { steps: entries, partial: a.partial });
    } else if (a.name === "TaskCreate" || a.name === "TaskUpdate" || a.name === "TaskList") {
      const scope = JSON.stringify([item.taskId, item.providerId, a.planSessionId || turn]);
      let tasks = sessions.get(scope) ?? new Map<string, Step>();
      if (a.name === "TaskList") {
        if (!Array.isArray(a.planTasks)) continue;
        const next = new Map<string, Step>();
        for (const entry of a.planTasks) {
          const id = field(entry?.id);
          const parsed = step(entry?.subject, entry?.status, tasks.get(id)?.activeTitle);
          if (id && parsed) next.set(id, parsed);
        }
        if (next.size !== a.planTasks.length) continue;
        tasks = next;
      } else if (a.name === "TaskCreate") {
        const id = field(a.planTaskId);
        const parsed = step(input?.subject, "pending", input?.activeForm);
        if (!id || !parsed) continue;
        tasks.set(id, parsed);
      } else {
        const id = field(input?.taskId);
        const previous = tasks.get(id);
        if (!previous) continue;
        if (input?.status === "deleted") tasks.delete(id);
        else {
          const parsed = step(input?.subject ?? previous.title, input?.status ?? previous.status, input?.activeForm ?? previous.activeTitle);
          if (!parsed) continue;
          tasks.set(id, parsed);
        }
      }
      sessions.set(scope, tasks);
      plans.set(turn, { steps: [...tasks.values()] });
    } else continue;
    consumed.add(item.itemId);
  }
  return { plans, consumed };
}

export function AgentPlan({ plan, active }: { plan: Plan; active: boolean }) {
  const { t } = useI18n();
  const { steps, title, partial } = plan;
  const done = steps.filter(s => s.status === "completed").length;
  const finished = !partial && done === steps.length;
  const [expanded, setExpanded] = useState<boolean>();
  const [all, setAll] = useState(false);
  const open = expanded ?? (active && !finished);
  const current = steps.findIndex(s => s.status === "in_progress");
  const focus = current < 0 ? steps.findIndex(s => s.status === "pending") : current;
  const start = Math.max(0, Math.min(focus - 1, steps.length - 5));
  const shown = all ? steps : steps.slice(start, start + 5);
  const heading = title || t("transcript.plan");
  return <section className="agent-plan">
    <button className="plan-heading" type="button" aria-expanded={open} onClick={() => setExpanded(!open)}>
      <span data-tooltip={heading} data-tooltip-overflow="">{heading}</span>
      <span aria-live="polite">{done} / {steps.length}{partial && "…"}</span>
      <svg className="tool-run-chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" stroke="currentColor" strokeWidth="1.6" fill="none"/></svg>
    </button>
    {open && <ul>{shown.map((s, index) => {
      const live = active && s.status === "in_progress";
      const status = s.status === "completed" ? "done" : s.status === "pending" ? "pending" : live ? "running" : "unknown";
      return <li key={index} data-status={status}>
        <span className="plan-mark" role="img" aria-label={t("activity.status." + status)}>{status === "done" && "✓"}</span>
        <span>{live && s.activeTitle || s.title}</span>
      </li>;
    })}</ul>}
    {open && steps.length > 5 && <button className="plan-more" type="button" onClick={() => setAll(!all)}>
      {t(all ? "transcript.less" : "transcript.all", { count: steps.length })}
    </button>}
  </section>;
}
