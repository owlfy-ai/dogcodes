import { useEffect, useState, type ReactNode } from "react";
import { DeferredDetails } from "./DeferredDetails";
import { translate as t } from "./i18n";

/**
 * Shared work summary for the main conversation and review tool activity.
 * Without `children` (a turn that answered with no steps first) it is a plain heading.
 */
export function TurnProcess({ turnId, startedAt, completedAt, active = false, agent, preview, children }: {
  turnId?: string; startedAt: string; completedAt?: string | null; active?: boolean; preview?: string; agent?: ReactNode; children?: () => ReactNode;
}) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);
  const end = active ? now : completedAt ? Date.parse(completedAt) : Number.NaN;
  const seconds = Math.max(0, Math.round((end - Date.parse(startedAt)) / 1000));
  const label = Number.isFinite(seconds)
    ? t(active ? "turnProcess.workingFor" : "turnProcess.workedFor", { minutes: Math.floor(seconds / 60), seconds: seconds % 60 })
    : t(active ? "turnProcess.working" : "turnProcess.worked");
  if (!children) return <div className="turn-process">
    <div className="turn-process-heading turn-process-static">{agent && <span className="turn-process-agent">{agent}</span>}{label}</div>
  </div>;
  return <DeferredDetails className="turn-process" turnId={turnId} summary={
    <summary className="turn-process-heading">{agent && <span className="turn-process-agent">{agent}</span>}{label}<svg aria-hidden="true" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5"><path d="m6 4 4 4-4 4"/></svg>
      {preview && <span className="turn-preview" data-tooltip={preview} data-tooltip-overflow="">{preview}</span>}
    </summary>}>
    {() => <div className="conversation-flow turn-process-body">{children()}</div>}
  </DeferredDetails>;
}
