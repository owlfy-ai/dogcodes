import { useWorkspaceSender } from "./workspaceAttachments";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { BootstrapSnapshot, QuotaSnapshotView, TaskId } from "@dogcodes/protocol";
import { useAgentAccounts } from "./agentAccounts";
import { AgentAccountsContext } from "./agentPickerOptions";
import { quotaBelongsTo } from "./agentOptions";
import { AgentQuotaContext } from "./AgentQuotaRing";
import { TargetOfflinePanel } from "./ExecutionTargets";
import { GitCredentialPrompt } from "./GitCredentialPrompt";
import { InlineError } from "./InlineError";
import { userFacingError } from "./userFacingError";
import { projectAnalysisClient } from "./ProjectReviewActions";
import { createQuotaRefresh } from "./quotaRefresh";
import { BrowserPanel } from "./BrowserPanel";
import { PhoneDocks } from "./PhonePanel";
import { WorkspaceShell, useWorkspacePage, type WindowView } from "./WorkspaceShell";
import { ReviewDock } from "./ReviewPanel";
import { translate as t } from "./i18n";

const ignoreAgentOpen = () => {};

export function DetachedReview({ taskId }: { taskId: string }) {
  const [running, setRunning] = useState(true);
  const [error, setError] = useState("");
  const accounts = useAgentAccounts(projectAnalysisClient);
  const [quotas, setQuotas] = useState<QuotaSnapshotView[]>([]);
  const [view] = useState(() => (window as Window & { __REVIEW_VIEW__?: WindowView }).__REVIEW_VIEW__);
  const initialView = view && !("preview" in view) ? view : undefined;
  const { page, select } = useWorkspacePage(taskId, view && "preview" in view ? view.preview : initialView?.tab);
  const [project, setProject] = useState<string>();
  // This window has no App provider. Load independently of menu interactions,
  // publishing each provider as it completes instead of waiting for all of them.
  useEffect(() => {
    setQuotas([]);
    const reader = createQuotaRefresh(projectAnalysisClient, taskId as TaskId, view => {
      setQuotas(previous => [...previous.filter(old => !quotaBelongsTo(old, view)), view]);
    });
    const load = () => { void reader.refresh().catch(() => {}); };
    load();
    const timer = setInterval(load, 30_000);
    return () => { clearInterval(timer); reader.dispose(); };
  }, [taskId]);
  useEffect(() => {
    let active = true; let pending = false;
    const check = async () => {
      if (pending) return; pending = true;
      try { const value = await invoke<boolean>("core_review_window_running", { taskId }); if (active) { setRunning(value); setError(""); } }
      catch (e) { if (active) { setRunning(true); setError(userFacingError(e, t("detachedReview.statusFailed"))); } }
      finally { pending = false; }
    };
    void check(); const timer = setInterval(() => void check(), 2000);
    const theme = () => {
      const preferred = localStorage.getItem("dogcodes.ui.theme");
      document.documentElement.dataset.theme = preferred === "light" || preferred === "dark" ? preferred : matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
    };
    theme(); const media = matchMedia("(prefers-color-scheme: light)");
    window.addEventListener("storage", theme); media.addEventListener("change", theme);
    return () => { active = false; clearInterval(timer); window.removeEventListener("storage", theme); media.removeEventListener("change", theme); };
  }, [taskId]);
  // Undefined until known, so a server's project never starts reading while offline.
  const [target, setTarget] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let active = true;
    void invoke<BootstrapSnapshot>("core_bootstrap").then(snapshot => {
      const projectId = snapshot.tasks.find(task => task.taskId === taskId)?.projectId;
      if (active) setProject(projectId);
      if (active) setTarget(snapshot.projects.find(project => project.projectId === projectId)?.targetId ?? null);
    }).catch(() => { if (active) setTarget(null); });
    return () => { active = false; };
  }, [taskId]);
  const close = () => { void invoke("core_review_window_close", { taskId }).catch(e => setError(userFacingError(e, t("detachedReview.closeFailed")))); };
  const onAttach = useWorkspaceSender(taskId, () => setError(t("attachments.addFailed")));
  const closeRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    const listener = getCurrentWindow().onCloseRequested(event => {
      if (!closeRef.current) return;
      event.preventDefault();
      closeRef.current();
    });
    return () => { void listener.then(stop => stop()); };
  }, []);
  const panel = <WorkspaceShell closeRef={closeRef} task={taskId} desktop open standalone page={page} select={select} onClose={close}>
    <ReviewDock workspaceNavigation open={page !== "browser" && page !== "phone"} remote={!!target} taskId={taskId}
      running={running} initialView={initialView} onClose={close} standalone />
    <PhoneDocks onAttach={onAttach} tasks={[taskId]} selectedTaskId={taskId} open={page === "phone"} onClose={close}
      onBrowser={() => select("browser")} onWorkspaceTab={(_, tab) => select(tab)} />
    <BrowserPanel onAttach={onAttach} taskId={taskId} projectId={project} remote={!!target} open={page === "browser"} running={running}
      onHide={close} onAgentOpen={ignoreAgentOpen} />
  </WorkspaceShell>;
  return <main className="detached-review-shell">
    {error && <InlineError>{error}</InlineError>}
    <GitCredentialPrompt taskId={taskId} />
    <AgentAccountsContext.Provider value={accounts}>
    <AgentQuotaContext.Provider value={quotas}>
      {target === undefined ? null : target
        ? <TargetOfflinePanel targetId={target} visible standalone onClose={close}>{panel}</TargetOfflinePanel>
        : panel}
    </AgentQuotaContext.Provider>
    </AgentAccountsContext.Provider>
  </main>;
}
