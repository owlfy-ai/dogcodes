import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useSyncExternalStore } from "react";
import type { ProjectSummary } from "@dogcodes/protocol";
import { SCRATCH_PROJECT_NAME } from "./displayNames";

type IconProject = Pick<ProjectSummary, "projectId" | "path" | "displayName" | "targetId">;

// Keyed by id and folder, so moving a project to another folder looks again.
const icons = new Map<string, string | null>();
const queued = new Map<string, string>();
const listeners = new Set<() => void>();
let flushScheduled = false;

const iconKey = (project: IconProject) => `${project.projectId}\n${project.path}`;

function flush() {
  flushScheduled = false;
  const batch = [...queued];
  queued.clear();
  if (batch.length === 0) return;
  invoke<Record<string, string | null>>("core_project_icons", { projectIds: batch.map(([, id]) => id) })
    .then(found => { for (const [key, id] of batch) icons.set(key, found[id] ?? null); })
    // An icon is decoration: without one the folder stays.
    .catch(() => { for (const [key] of batch) icons.set(key, null); })
    .finally(() => { for (const listener of listeners) listener(); });
}

function request(project: IconProject) {
  const key = iconKey(project);
  if (icons.has(key) || queued.has(key)) return;
  queued.set(key, project.projectId);
  // One call for every project the sidebar draws at once.
  if (!flushScheduled) { flushScheduled = true; queueMicrotask(flush); }
}

const subscribe = (listener: () => void) => { listeners.add(listener); return () => listeners.delete(listener); };

/** The project's own app icon, favicon or logo as a data URL, once known. */
export function useProjectIcon(project: IconProject | undefined): string | null {
  const eligible = !!project && isTauri() && !project.targetId && project.displayName !== SCRATCH_PROJECT_NAME;
  const key = eligible ? iconKey(project) : null;
  useEffect(() => { if (eligible) request(project); }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return useSyncExternalStore(subscribe, () => key === null ? null : icons.get(key) ?? null);
}
