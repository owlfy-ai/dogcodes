import type { QuotaSnapshot, QuotaSnapshotView } from "@dogcodes/protocol";

// While quota reads are rate limited or Claude Code's token awaits renewal, keep
// showing the last successful reading. Readings are stored so they also survive an app restart; each keeps
// its own collection time, so the UI already presents it as stale.
const storageKey = "dogcodes.quota.lastReading.v1";
// Failures that leave the last reading outdated rather than wrong.
const outdatedBy = new Set(["quota_rate_limited", "claude_quota_rate_limited", "claude_quota_token_expired"]);

export const quotaShowsLastReading = (diagnostic?: string | null): boolean => !!diagnostic && outdatedBy.has(diagnostic);

/** Account quota can follow an installation across conversations; session usage cannot. */
export function accountQuotaReading(view: QuotaSnapshotView): QuotaSnapshotView {
  return view.quota?.context || view.quota?.sessionUsage
    ? { ...view, quota: { ...view.quota, context: null, sessionUsage: null } }
    : view;
}

/** Each managed account of an installation keeps its own last reading. */
const readingKey = (view: QuotaSnapshotView) => view.accountId ? `${view.installationId}#${view.accountId}` : view.installationId;

function readings(): Record<string, QuotaSnapshot> {
  try { return JSON.parse(localStorage.getItem(storageKey) ?? "{}") ?? {}; } catch { return {}; }
}

/** Remember a successful reading, or stand in the last one while it cannot be refreshed. */
export function withLastReading(view: QuotaSnapshotView): QuotaSnapshotView {
  const quota = view.quota;
  // Provider API credentials can rotate without changing installationId. These readings
  // are cached with credential identity in Rust; never restore another account in the UI.
  if (["opencode", "pi", "deepseek-harness"].includes(view.providerId)) return view;
  if (quota?.windows.length && !view.diagnostic) {
    if (quota.confidence === "demo") return view;
    const stored = readings();
    if (stored[readingKey(view)]?.collectedAtUnixMs !== quota.collectedAtUnixMs) {
      // Session usage and context belong to one conversation, not to the account reading.
      stored[readingKey(view)] = { ...quota, sessionUsage: null, context: null };
      try { localStorage.setItem(storageKey, JSON.stringify(stored)); } catch { /* Storage can be disabled. */ }
    }
    return view;
  }
  if (!quotaShowsLastReading(view.diagnostic) || quota?.windows.length) return view;
  const last = readings()[readingKey(view)];
  if (!last?.windows?.length) return view;
  return { ...view, quota: { ...last, sessionUsage: quota?.sessionUsage ?? null, context: quota?.context ?? null } };
}
