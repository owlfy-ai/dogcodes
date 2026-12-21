// File-tree visits and mentions share a small, per-conversation working set.
// Keep paths in this window only. A LAN task ID includes the paired host.
export type WorkspacePath = { root: number; path: string; directory: boolean };
const visits = new Map<string, WorkspacePath[]>();
export function recordWorkspacePath(scope: string, file: WorkspacePath) {
  const previous = visits.get(scope) ?? [];
  visits.delete(scope);
  visits.set(scope, [file, ...previous.filter((f) => f.root !== file.root || f.path !== file.path)].slice(0, 8));
  if (visits.size > 32) visits.delete(visits.keys().next().value!);
}
export const recentWorkspacePaths = (scope: string) => visits.get(scope) ?? [];
export function clearWorkspacePaths(scope: string) {
  visits.delete(scope);
}
