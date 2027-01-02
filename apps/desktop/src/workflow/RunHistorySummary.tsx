import { useEffect, useRef, useState } from "react";
import { WorkerQuestions } from "./WorkerQuestions";
import { botCopy } from "../i18n/bot";
import { useI18n } from "../i18n";
import type { Workflow, WorkflowRequest } from "./types";

interface MeterRow {
  usage: { inputTokens?: number | null; outputTokens?: number | null; completeness?: string; partial?: boolean } | null;
}

// A provider can report only a subset of calls. Never price missing usage as zero.
export function observedTokens(rows: MeterRow[] | undefined, unknown: string) {
  let sum = 0, count = 0, incomplete = false;
  for (const { usage } of rows ?? []) {
    if (usage?.inputTokens == null || usage.outputTokens == null) continue;
    sum += usage.inputTokens + usage.outputTokens;
    count++;
    incomplete ||= !!usage.partial || usage.completeness !== "complete";
  }
  if (!count) return unknown;
  return (incomplete || count !== rows?.length ? "≥" : "") + sum.toLocaleString();
}

interface Usage {
  leadUsage?: MeterRow[]; workerUsage?: MeterRow[];
  attempts: number; switches: number; priced: number; workerCostUsd: number | null;
  executionMs?: number | null; waitMs: number | null; timed: number; automatic: number;
}
interface Storage { bytes: number; archived: boolean; kept: boolean; protected: boolean }

export function RunHistorySummary({ flow, request }: { flow: Workflow; request: WorkflowRequest }) {
  const c = botCopy(useI18n().resolvedLanguage);
  const [usage, setUsage] = useState<Usage>();
  const [storage, setStorage] = useState<Storage>();
  const [error, setError] = useState(false);
  const [busy, setBusy] = useState(false);
  const load = useRef(request);
  load.current = request;
  const { id, version } = flow;
  const workspace = !!flow.delivery?.directory;
  useEffect(() => {
    let disposed = false;
    void load.current<Usage>({ type: "metrics", id }).then(m => {
      if (!disposed && typeof m?.attempts === "number") setUsage(m);
    }).catch(() => {});
    return () => { disposed = true; };
  }, [id, version]);
  useEffect(() => {
    if (!workspace) return;
    let disposed = false;
    void load.current<Storage>({ type: "workspace", action: "inspect", id, version }).then(s => {
      if (!disposed && typeof s?.bytes === "number") setStorage(s);
    }).catch(() => { if (!disposed) setError(true); });
    return () => { disposed = true; };
  }, [id, version, workspace, flow.status]);
  async function perform(action: "keep" | "release" | "archive" | "restore") {
    setBusy(true);
    setError(false);
    try { setStorage(await request<Storage>({ type: "workspace", action, id, version })); }
    catch { setError(true); }
    finally { setBusy(false); }
  }
  return <>
    {usage && <div>
      <span>{[
        usage.executionMs != null && c.executionTime + " " + (usage.executionMs / 1000).toFixed(1) + " s",
        usage.automatic > 0 && c.routedSteps(usage.automatic),
        usage.switches > 0 && c.switches(usage.switches),
        (!!usage.leadUsage?.length || !!usage.workerUsage?.length) &&
          `${c.observedTokens} · ${c.leadUsage} ${observedTokens(usage.leadUsage, c.unknownUsage)} · Worker ${observedTokens(usage.workerUsage, c.unknownUsage)}`,
        usage.waitMs != null && c.queueTime + " " + (usage.waitMs / 1000).toFixed(1) + " s",
        usage.workerCostUsd != null && c.workerCost + " $" +
          usage.workerCostUsd.toFixed(4) + " (" + usage.priced + "/" + usage.attempts + ")",
      ].filter(Boolean).join(" · ")}</span>
    </div>}
    {(flow.status === "completed" || flow.status === "cancelled") &&
      <WorkerQuestions key={id} id={id} request={request} active={false} />}
    {storage && <div className="br-storage">
      <span>{storage.archived ? c.archived : c.workspace} · {(storage.bytes / 1048576).toFixed(1)} MB</span>
      {storage.archived
        ? <button disabled={busy} onClick={() => perform("restore")}>{c.restoreWorkspace}</button>
        : <>
          <button disabled={busy} onClick={() => perform(storage.kept ? "release" : "keep")}>
            {storage.kept ? c.unpin : c.pin}
          </button>
          {!storage.protected && !storage.kept && <button disabled={busy} onClick={() => perform("archive")}>
            {c.archiveWorkspace}
          </button>}
        </>}
    </div>}
    {error && <div role="status">{c.workspaceError}</div>}
  </>;
}
