import type { BootstrapSnapshot, ExecutorRef, InstallationSummary } from "@dogcodes/protocol";

/** One agent sign-in: provider, installation and, for a managed account, the account. */
export function executorKey(executor: ExecutorRef | null | undefined): string {
  if (!executor) return "";
  return `${executor.providerId}:${executor.installationId ?? ""}${executor.accountId ? `#${executor.accountId}` : ""}`;
}

export function sameExecutor(a: ExecutorRef | null | undefined, b: ExecutorRef | null | undefined): boolean {
  return !!a && !!b && executorKey(a) === executorKey(b);
}

/** Whether a quota reading belongs to this sign-in. */
export function quotaBelongsTo(view: { providerId: string; installationId: string; accountId?: string | null }, executor: ExecutorRef): boolean {
  return view.providerId === executor.providerId && view.installationId === executor.installationId
    && (view.accountId ?? null) === (executor.accountId ?? null);
}

/**
 * Whom an agent's default login is signed in as. Its own quota reading says so best. Claude
 * Code's default login may run on Claude Desktop's sign-in, which the CLI's `.claude.json`
 * does not know, so for Claude only the reading names it; other agents' readings carry no
 * account and their login files name the account they run as.
 */
export function defaultLoginEmail(providerId: string, reported: string | null | undefined,
  logins: readonly { providerId: string; email: string | null }[] | undefined): string | null {
  if (reported) return reported;
  if (providerId === "claude-code") return null;
  return logins?.find(login => login.providerId === providerId)?.email ?? null;
}

/** The backend resolves the user's command and returns one installation per Agent. */
export function visibleAgentInstallations(installations: InstallationSummary[]): InstallationSummary[] {
  return installations.filter(installation => installation.providerId !== "fake");
}

export function readyAgentInstallations(installations: InstallationSummary[]): InstallationSummary[] {
  return visibleAgentInstallations(installations).filter(installation => installation.status === "ready");
}

/** All ready sign-ins on the selected host, shared by conversation and auxiliary pickers. */
export function readyAgentExecutors(installations: InstallationSummary[],
  accounts: { providerId: string; accountId?: string | null; installationId?: string | null }[]): ExecutorRef[] {
  return visibleAgentInstallations(installations).flatMap(({ providerId, installationId, status, targetId }) => {
    const owned = targetId ? [] : accounts
      .filter(account => account.accountId && account.providerId === providerId && (!account.installationId || account.installationId === installationId))
      .map(({ accountId }) => ({ providerId, installationId, accountId }));
    return status === "ready" ? [{ providerId, installationId }, ...owned] : owned;
  });
}

/** An agent only works on directories on its own machine. */
export function installationsOnTarget(installations: InstallationSummary[], targetId: string | null | undefined): InstallationSummary[] {
  return installations.filter(installation => (installation.targetId ?? null) === (targetId ?? null));
}

/** The agents that can work on this conversation's project. */
export function installationsForTask(snapshot: Pick<BootstrapSnapshot, "installations"> & Partial<Pick<BootstrapSnapshot, "projects" | "tasks">>, taskId: string): InstallationSummary[] {
  const projectId = snapshot.tasks?.find(task => task.taskId === taskId)?.projectId;
  const targetId = snapshot.projects?.find(project => project.projectId === projectId)?.targetId;
  return installationsOnTarget(snapshot.installations, targetId);
}

/** Restore a selection against discovery's current executable for the same Agent. */
export function currentAgentExecutor(executor: ExecutorRef, installations: InstallationSummary[]): ExecutorRef {
  const candidates = readyAgentInstallations(installations).filter(installation => installation.providerId === executor.providerId);
  if (candidates.some(installation => installation.installationId === executor.installationId)) return executor;
  // Do not guess when discovery is incomplete or the host exposes multiple installations.
  if (candidates.length !== 1) return executor;
  return { providerId: executor.providerId, installationId: candidates[0].installationId, ...(executor.accountId ? { accountId: executor.accountId } : {}) };
}

/** Version comparison is only for update notices, never installation selection. */
export function compareVersions(left: string | null, right: string | null): number {
  const parts = (value: string | null) => value?.match(/\d+/g)?.map(Number) ?? [];
  const a = parts(left), b = parts(right);
  for (let index = 0; index < Math.max(a.length, b.length); index++) {
    const difference = (a[index] ?? 0) - (b[index] ?? 0);
    if (difference) return difference;
  }
  return 0;
}
