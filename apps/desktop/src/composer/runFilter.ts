import { useSyncExternalStore } from "react";
import type { ProjectRunCommand } from "../projectRunClient";

const listeners = new Set<() => void>();
let selected: string | null = null;
export function filterTests(task: string | null) {
  selected = task;
  listeners.forEach((fn) => fn());
}
function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}
export function useTestsOnly(task: string) {
  return useSyncExternalStore(subscribe, () => selected === task);
}
export const isTest = (command: ProjectRunCommand) =>
  /(?:\b(?:tests?|testing|vitest|jest|pytest|ctest|unittest|mocha|playwright|cypress|rspec|check|verify|lint)\b|测试|測試)/i.test(
    command.label + " " + command.command
  );
