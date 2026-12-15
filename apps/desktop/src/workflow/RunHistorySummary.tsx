import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { Workflow, WorkflowRequest } from "./types";

interface Usage {
  attempts: number; switches: number; priced: number; workerCostUsd: number | null;
  waitMs: number | null; timed: number; automatic: number;
}
interface Storage { bytes: number; archived: boolean; kept: boolean; protected: boolean }

export function RunHistorySummary({ flow, request }: { flow: Workflow; request: WorkflowRequest }) {
  const zh = useI18n().resolvedLanguage.startsWith("zh");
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
        zh ? "自动选人 " + usage.automatic + " 步" : usage.automatic + " auto-routed",
        zh ? "交接 " + usage.switches + " 次" : usage.switches + " switches",
        usage.waitMs != null && (zh ? "累计等待 " : "Queue ") + (usage.waitMs / 1000).toFixed(1) + " s",
        usage.workerCostUsd != null && (zh ? "已知执行费用 " : "Reported worker cost ") + "$" +
          usage.workerCostUsd.toFixed(4) + " (" + usage.priced + "/" + usage.attempts + ")",
      ].filter(Boolean).join(" · ")}</span>
    </div>}
    {storage && <div className="br-storage">
      <span>{storage.archived ? zh ? "已归档" : "Archived" : zh ? "任务副本" : "Workspace"} · {(storage.bytes / 1048576).toFixed(1)} MB</span>
      {storage.archived
        ? <button disabled={busy} onClick={() => perform("restore")}>{zh ? "恢复工作区" : "Restore workspace"}</button>
        : <>
          <button disabled={busy} onClick={() => perform(storage.kept ? "release" : "keep")}>
            {storage.kept ? zh ? "取消保留" : "Unpin" : zh ? "保留副本" : "Pin workspace"}
          </button>
          {!storage.protected && !storage.kept && <button disabled={busy} onClick={() => perform("archive")}>
            {zh ? "压缩归档" : "Archive workspace"}
          </button>}
        </>}
    </div>}
    {error && <div role="status">{zh ? "工作区暂时不可用，请重新打开执行记录。" : "Workspace unavailable. Reopen the log to refresh."}</div>}
  </>;
}
