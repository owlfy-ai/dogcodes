import {isTest} from "./composer/runFilter";
import {projectHost} from "./projectRuntime";
import type {OutputBatch, TerminalInfo} from "./terminalClient";
import {phrase} from "./i18n/composer";
import { useWorkspaceStatus } from "./WorkspaceShell";
import { RunOutputResize, RunServer } from "./RunOutputTools";
import { TabBar } from "./TabBar";
import { copyText } from "./clipboard";
import { RunOperationRejected } from "./projectRunOperations";
import { useEnabledAgents } from "./agentPreferences";
import { ProjectRunItem, RunAnalysisConfirmation, RunCloseConfirmation } from "./ProjectRunItem";
import { AuxiliaryModelPicker, type AgentModelChoice } from "./AuxiliaryModelPicker";
import { sameExecutor } from "./agentOptions";
import type { TaskId } from "@dogcodes/protocol";
import { useEffect, useRef, useState } from "react";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { LoadingStatus } from "./LoadingStatus";
import { InlineError } from "./InlineError";
import { displayBackendText } from "./backendText";
import { userFacingError } from "./userFacingError";
import { TerminalPane } from "./TerminalDock";
import { projectRunClient, type ProjectRunApi, type ProjectRunCatalog, type ProjectRunCommand, type ProjectRunEdit, type RunProcess } from "./projectRunClient";
import "./projectRun.css";
import { terminalEnded } from "./terminalClient";
import { translate as t } from "./i18n";

type Execution = { key: string; directoryIndex: number; path: string; command: ProjectRunCommand; process: RunProcess; projectId: string; exited: boolean; failure?: TerminalInfo; uncertain?: boolean; pending?: boolean; /** Closed by the person: kept so polling cannot bring it back while it ends. */ closed?: boolean };
const directoryName = (path: string) => path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || path;
function failedRun(info?: TerminalInfo) {
  return info && (info.status === "failed" || (info.exitCode != null && info.exitCode !== 0)) ? info : undefined;
}
export function ProjectRunPanel({ taskId, visible, api = projectRunClient, onEditProject }: { taskId: string; visible: boolean; api?: ProjectRunApi; onEditProject?: () => void }) {
  const [testTask, setTestTask] = useState<string>();
  const testsOnly = testTask === taskId;
  const [catalog, setCatalog] = useState<ProjectRunCatalog | null>(null);
  const [discoveredAgents, setAgents] = useState<Awaited<ReturnType<ProjectRunApi["executors"]>>>([]);
  const agents = useEnabledAgents(discoveredAgents);
  const [agent, setAgent] = useState<AgentModelChoice>();
  const selectedAgent = agents.find(executor => sameExecutor(executor, agent?.executor)) ?? agents[0];
  const choice = sameExecutor(selectedAgent, agent?.executor) ? agent : selectedAgent && { executor: selectedAgent };
  const [agentMenu, setAgentMenu] = useState(false);
  const initializedAgentTask = useRef<string | null>(null);
  useEffect(() => { setAgentMenu(false); }, [taskId, visible]);
  const [confirmGeneration, setConfirmGeneration] = useState<string | null>(null);
  const [confirmClose, setConfirmClose] = useState<string | null>(null);
  useEffect(() => { if (!visible) { setConfirmGeneration(null); setConfirmClose(null); } }, [visible]);
  const [error, setError] = useState("");
  const [loadError, setLoadError] = useState("");
  useEffect(() => { setError(""); setLoadError(""); }, [taskId]);
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const [executions, setExecutions] = useState<Execution[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [resourcesLoaded, setResourcesLoaded] = useState(false);
  const mounted = useRef(true);
  const isVisible = useRef(visible);
  isVisible.current = visible;
  const request = useRef(0);
  const submitting = useRef(false);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; request.current++; }; }, []);
  useEffect(() => {
    if (!visible) return;
    let valid = true, loading = false, dirty = false;
    void api.executors(taskId).then(value => { if (valid) setAgents(value.filter(executor => executor.providerId !== "fake")); }).catch(() => {});
    let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      if (!valid) return;
      clearTimeout(timer);
      if (loading) { dirty = true; return; }
      if (submitting.current) { timer = setTimeout(load, 1200); return; }
      loading = true; dirty = false;
      // An earlier operation whose reply was lost is settled quietly first.
      if (api.hasPending(taskId)) await api.settlePending(taskId).catch(() => { /* checked again on the next load */ });
      let delay = 10000;
      const token = ++request.current;
      try {
        const value = await api.get(taskId);
        const resources = await api.list(value.projectId);
        if (!valid) return;
        if (token !== request.current || dirty) { delay = 0; return; }
        setCatalog(value); setLoadError(""); setResourcesLoaded(true);
        setExecutions(items => {
          const next = [...items];
          for (const info of resources.filter(info => info.taskId === taskId && info.commandId)) {
            const existing = next.findIndex(item => item.key === info.id);
            if (existing >= 0) { next[existing] = { ...next[existing], exited: terminalEnded(info), failure: failedRun(info), uncertain: info.status === "unknown" }; continue; }
            if (terminalEnded(info)) continue;
            next.push({ key: info.id, directoryIndex: info.directoryIndex, path: info.cwd, projectId: info.projectId,
              command: { id: info.commandId!, label: info.label, command: info.command ?? "", cwd: info.cwd, source: "restored" },
              exited: false, uncertain: info.status === "unknown", process: api.restore(info, result => {
                if (mounted.current) setExecutions(current => current.map(item => item.key === info.id ? { ...item, exited: true, failure: failedRun(result) } : item));
              }),
            });
          }
          return next;
        });
        if (initializedAgentTask.current !== taskId) {
          initializedAgentTask.current = taskId;
          setAgent(value.executor ? { executor: value.executor, model: value.model, thinking: value.thinking } : undefined);
        }
        delay = value.directories.some(d => d.status === "analyzing") ? 1200 : 10000;
      } catch (cause) { if (valid) { if (token === request.current) { setLoadError(userFacingError(cause, t("projectRun.loadFailed"))); setResourcesLoaded(false); } } }
      finally { loading = false; if (valid) timer = setTimeout(load, dirty ? 0 : delay); }
    };
    const stop = api.watch(taskId, () => { void load(); }, message => { if (valid) setLoadError(message); });
    const focus = () => { void load(); };
    window.addEventListener("focus", focus);
    void load();
    return () => { valid = false; stop(); window.removeEventListener("focus", focus); clearTimeout(timer); request.current++; };
  }, [taskId, visible, api, revision]);
  const analyze = async (overwriteGeneration?: string) => {
    if (submitting.current || !selectedAgent || !catalog) return;
    submitting.current = true; setBusy(true); setError(""); request.current++;
    try {
      const value = await api.analyze(taskId, selectedAgent, overwriteGeneration, catalog.generation, choice?.model ? { model: choice.model, thinking: choice.thinking } : undefined);
      if (mounted.current) { setCatalog(value); }
    } catch (cause) {
      if (cause instanceof RunOperationRejected && cause.code === "confirmation_required") {
        try { const fresh = await api.get(taskId); if (mounted.current) { setCatalog(fresh); if (isVisible.current) setConfirmGeneration(fresh.generation); } }
        catch (error) { if (mounted.current) setError(userFacingError(error, t("projectRun.reloadFailed"))); }
      } else if (mounted.current) setError(userFacingError(cause, t("projectRun.analyzeFailed")));
    }
    finally { submitting.current = false; if (mounted.current) { setBusy(false); setRevision(n => n + 1); } }
  };
  const edit = async (directoryIndex: number, commandId: string, change: ProjectRunEdit): Promise<boolean> => {
    if (!catalog || submitting.current) return false;
    submitting.current = true; setBusy(true); setError(""); request.current++;
    try {
      const value = await api.edit(taskId, catalog.generation, directoryIndex, commandId, change);
      if (mounted.current) {
        setCatalog(value);
        if (change.action === "rename") setExecutions(items => items.map(item => item.command.id === commandId ? { ...item, command: { ...item.command, label: change.label } } : item));
      }
      return true;
    } catch (cause) {
      if (cause instanceof RunOperationRejected && cause.code === "version_conflict") {
        try { const fresh = await api.get(taskId); if (mounted.current) setCatalog(fresh); }
        catch (refreshError) { if (mounted.current) setLoadError(userFacingError(refreshError, t("projectRun.refreshFailed"))); }
      }
      if (mounted.current) setError(userFacingError(cause, t("projectRun.saveFailed")));
      return false;
    }
    finally { submitting.current = false; if (mounted.current) setBusy(false); }
  };
  const requestAnalysis = () => {
    if (catalog?.directories.some(directory => directory.userModified)) setConfirmGeneration(catalog.generation);
    else void analyze();
  };
  const launch = (catalog: ProjectRunCatalog, command: ProjectRunCommand, directoryIndex: number, replaceKey?: string) => {
    let key = "";
    const process = api.launch(taskId, catalog, directoryIndex, command.id, result => {
      if (mounted.current) setExecutions(items => items.map(item => item.key === key ? { ...item, exited: true, failure: failedRun(result) } : item));
    });
    key = process.id;
    const next = { key, directoryIndex, path: catalog.directories[directoryIndex].path, command, process, projectId: catalog.projectId, exited: false };
    if (replaceKey) request.current++; // Discard any list read that still saw the old process running.
    setExecutions(items => replaceKey ? items.map(item => item.key === replaceKey ? next : item) : [...items, next]);
    setSelected(current => !replaceKey || current === replaceKey ? key : current);
  };
  const run = (command: ProjectRunCommand, directoryIndex: number) => {
    if (!catalog || !resourcesLoaded) return;
    const existing = executions.find(item => item.command.id === command.id && (!item.exited || item.pending) && !item.closed);
    if (existing) { setSelected(existing.key); if (existing.uncertain) setRevision(n => n + 1); return; }
    launch(catalog, command, directoryIndex);
  };
  const repairRun = async (info: TerminalInfo) => {
    try {
      const result = await projectHost(taskId).output<OutputBatch>(info.id, Math.max(0, info.outputEnd - 4096));
      if (!mounted.current || !isVisible.current) return;
      if (result.info.epoch !== info.epoch || result.info.id !== info.id || result.info.taskId !== taskId)
        throw new Error(t("runClient.identityChanged"));
      const output = new TextDecoder().decode(new Uint8Array(result.bytes)).replace(/\x1b\[[0-9;]*[a-z]/gi, "").slice(-2000);
      const text = [phrase.fixPrompt(), info.command ?? info.label, info.error, output].filter(Boolean).join("\n");
      window.dispatchEvent(new CustomEvent("dogcodes:repair-run", { detail: { task: taskId, text } }));
    } catch (cause) {
      if (mounted.current) setError(userFacingError(cause, t("projectRun.loadFailed")));
    }
  };
  const outputs = executions.filter(item => !item.closed);
  const [maximized, setMaximized] = useState(false);
  const [height, setHeight] = useState(45);
  const expanded = maximized && outputs.length > 0;
  const live = outputs.some(item => !item.exited);
  const shell = useWorkspaceStatus("run", visible, outputs.some(item => item.uncertain) ? "error" : live ? "active" : undefined, undefined, taskId);
  useEffect(() => { if (!outputs.length) setMaximized(false); }, [outputs.length]);
  const removeOutput = (key: string) => {
    const index = outputs.findIndex(item => item.key === key);
    const remaining = outputs.filter(item => item.key !== key);
    setExecutions(items => items.map(item => item.key === key ? { ...item, closed: true } : item));
    setSelected(current => current === key ? remaining[Math.min(index, remaining.length - 1)]?.key ?? null : current);
  };
  const analyzing = busy || catalog?.directories.some(d => d.status === "analyzing");
  const restartCommand = (item: Execution) => {
    if (item.exited || item.uncertain || item.pending || analyzing || !resourcesLoaded || catalog?.projectId !== item.projectId) return;
    return catalog.directories[item.directoryIndex]?.commands.find(command => command.id === item.command.id && command.command === item.command.command);
  };
  /** Keep the tab until stopping succeeds so failures can be retried. */
  const stopExecution = async (item: Execution, action: "close" | "restart") => {
    const command = action === "restart" ? restartCommand(item) : undefined;
    if (item.pending || (action === "restart" && !command)) return;
    setError("");
    setExecutions(items => items.map(entry => entry.key === item.key ? { ...entry, pending: true } : entry));
    try {
      if (action === "restart") await item.process.stop({ waitForExit: true });
      else await item.process.stop();
      if (!mounted.current) return;
      if (command && catalog) launch(catalog, command, item.directoryIndex, item.key);
      else removeOutput(item.key);
    } catch (cause) {
      if (!mounted.current) return;
      setExecutions(items => items.map(entry => entry.key === item.key ? { ...entry, pending: false } : entry));
      setError(userFacingError(cause, t("projectRun.stopFailed")));
    }
  };
  const requestClose = (item: Execution) => {
    if (item.exited) removeOutput(item.key);
    // Nothing can be signalled when its process cannot be confirmed: only the tab goes.
    else if (item.uncertain) void stopExecution(item, "close");
    else setConfirmClose(item.key);
  };
  const closing = outputs.find(item => item.key === confirmClose);
  useEffect(() => { if (!outputs.some(item => item.key === selected)) setSelected(outputs[0]?.key ?? null); }, [executions, selected]);
  const emptyCatalog = catalog && !error && !loadError && !analyzing
    && catalog.directories.every(directory => directory.status === "ready" && !directory.error && directory.commands.length === 0);
  const hasDirectories = Boolean(catalog?.directories.length);
  const canAnalyze = hasDirectories && !analyzing && Boolean(selectedAgent);
  const emptyDescription = t(!hasDirectories ? "projectRun.emptyNoDirectories"
    : !selectedAgent ? "projectRun.emptyNoAgent"
    : catalog?.directories.some(directory => directory.userModified) ? "projectRun.emptyCleared"
    : "projectRun.emptyNoCommands");
  return <div className="project-run-panel" data-expanded={expanded || undefined}>
    {closing && <RunCloseConfirmation label={closing.command.label} onCancel={() => setConfirmClose(null)} onConfirm={() => { setConfirmClose(null); void stopExecution(closing, "close"); }} />}
    {confirmGeneration && <RunAnalysisConfirmation onCancel={() => setConfirmGeneration(null)} onConfirm={() => { const generation = confirmGeneration; setConfirmGeneration(null); void analyze(generation); }} />}
    <div className="project-run-controls workspace-toolbar">
      <span className="project-run-label" data-tooltip={t("projectRun.analyzeLabel")} data-tooltip-overflow="">{t("projectRun.analyzeLabel")}</span>
      <div className="project-run-agent">
        <AuxiliaryModelPicker taskId={taskId as TaskId} executors={agents} choice={choice}
          onChoose={next => { initializedAgentTask.current = taskId; setAgent(next); }} cache={api.modelCache}
          label={t("projectRun.analysisAgent")} open={agentMenu} onOpenChange={setAgentMenu} placement="bottom" disabled={busy || !visible} />
      </div>
      <button type="button" className="turn-action project-run-refresh" aria-label={t("projectRun.reanalyzeCommands")} data-tooltip={t("projectRun.reanalyze")} disabled={!canAnalyze} onClick={requestAnalysis}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M20 7v5h-5M4 17v-5h5M6.1 6.1A8 8 0 0 1 20 12M4 12a8 8 0 0 0 13.9 5.9" /></svg></button>
    </div>
    {error && <InlineError>{error}</InlineError>}
    {loadError && <InlineError onRetry={() => setRevision(n => n + 1)}>{loadError}</InlineError>}
    {!catalog && !error && !loadError && <LoadingStatus layout="panel">{t("projectRun.loading")}</LoadingStatus>}
    {!testsOnly && catalog?.directories.some(d => d.commands.some(isTest)) && <div className="composer-test-filter">
      <button type="button" onClick={() => setTestTask(taskId)}>{phrase.testsOnly()}</button>
    </div>}
    {testsOnly && <div className="composer-test-filter">
      <span>{catalog?.directories.some(d=>d.commands.some(isTest)) ? phrase.testsOnly() :
        phrase.noTestsFoundReanalyzeProjectCommands()}</span>
      <button type="button" onClick={()=>setTestTask(undefined)}>{phrase.showAll()}</button>
    </div>}
    <div className={`project-run-directories${emptyCatalog ? " project-run-directories--empty" : ""}`}>
      {emptyCatalog ? <ReviewEmptyState kind="run" title={t(hasDirectories ? "projectRun.emptyTitle" : "projectRun.noDirectoriesTitle")}
        description={emptyDescription} compact={executions.length > 0}
        action={canAnalyze ? <button type="button" className="review-empty-action" onClick={requestAnalysis}>{t("projectRun.reanalyze")}</button> : !hasDirectories && onEditProject ? <button type="button" className="review-empty-action" onClick={onEditProject}>{t("projectRun.addDirectory")}</button> : undefined} /> : catalog?.directories.map((directory, index) => <section key={directory.path} className="project-run-directory" aria-label={directory.path}>
        <h3 data-tooltip={directory.path}>{directoryName(directory.path)}</h3>
        {directory.status === "analyzing" && <LoadingStatus className="project-run-analyzing">{t("projectRun.analyzing")}</LoadingStatus>}
        {directory.error && <p role="alert">{displayBackendText(directory.error)}</p>}
        {directory.status === "ready" && !directory.error && directory.commands.length === 0 && <ReviewEmptyState kind="run" compact
          description={t(directory.userModified ? "projectRun.directoryEmpty" : "projectRun.directoryNoCommands")} />}
        {directory.commands.filter(command=>!testsOnly||isTest(command)).sort((a, b) => Number(Boolean(b.pinned)) - Number(Boolean(a.pinned))).map(command => <ProjectRunItem visible={visible} key={command.id} command={command} path={directory.path}
          disabled={Boolean(analyzing) || !resourcesLoaded} running={executions.some(item => item.command.id === command.id && !item.exited && !item.uncertain && !item.closed)}
          uncertain={executions.some(item => item.command.id === command.id && item.uncertain && !item.exited && !item.closed)}
          onRun={() => run(command, index)} onEdit={change => edit(index, command.id, change)} />)}
      </section>)}
    </div>
    {outputs.length > 0 && <section className="project-run-output" style={{ height: expanded ? "100%" : height + "%" }} aria-label={t("projectRun.output")}>
      {!expanded && <RunOutputResize value={height} set={setHeight} />}
      <TabBar className="project-run-output-tabs" label={t("projectRun.runningCommands")} selected={selected} onSelect={setSelected} items={outputs.map(item => ({
        id: item.key, label: `${item.command.label}${item.exited ? ` · ${t("projectRun.exited")}` : item.uncertain ? ` · ${t("projectRun.uncertain")}` : ""}`,
        tooltip: `${item.path}\n${item.command.command}`,
        close: { label: t("projectRun.closeOutput", { label: item.command.label }), disabled: item.pending, onClose: () => requestClose(item) },
        menu: () => [
          { label: t("contextMenu.copyCommand"), onSelect: () => copyText(item.command.command) },
          !item.exited && !item.uncertain && { label: t("projectRun.restart"), disabled: !restartCommand(item), onSelect: () => stopExecution(item, "restart") },
          !item.exited && { label: t("projectRun.stopRun"), disabled: item.pending, onSelect: () => item.process.stop() },
          "separator",
          { label: t("contextMenu.close"), disabled: item.pending, onSelect: () => requestClose(item) },
        ],
      }))} />
      {outputs.map(item => <div className="project-run-console" key={item.key} hidden={selected !== item.key}>
        <div className="project-run-console-bar"><code data-tooltip={item.command.command}>{item.command.command}</code>
          {item.failure && <button type="button" className="composer-run-repair" onClick={() => void repairRun(item.failure!)}>{phrase.fixRun()}</button>}
          {visible && item.key === selected && shell?.task === taskId && shell.openServer && !item.exited && !item.uncertain &&
            <RunServer taskId={taskId} id={item.key} open={shell.openServer} />}
          <button type="button" className="project-run-stop" aria-label={t(expanded ? "windowControls.restore" : "windowControls.maximize")}
            data-tooltip={t(expanded ? "windowControls.restore" : "windowControls.maximize")} onClick={() => setMaximized(value => !value)}>
            <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6">
              <path d={expanded ? "M3 9h6V3m12 12h-6v6M9 9 3 3m12 12 6 6" : "M9 3H3v6m12 12h6v-6M3 3l6 6m12 12-6-6"} />
            </svg>
          </button>
          {!item.exited && !item.uncertain && <button type="button" className="project-run-stop" aria-label={t("projectRun.restart")} data-tooltip={t("projectRun.restart")}
            disabled={!restartCommand(item)} onClick={() => void stopExecution(item, "restart")}>
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path fill="none" d="M3 4v6h6M3.5 10a8.5 8.5 0 1 1 2 8" />
            </svg>
          </button>}
          {!item.exited && <button type="button" className="project-run-stop" disabled={item.pending} aria-label={t("projectRun.stop")} data-tooltip={t("projectRun.stopRun")} onClick={() => void item.process.stop().catch(cause => setError(userFacingError(cause, t("projectRun.stopFailed"))))}><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="2" /></svg></button>}
        </div>
        <TerminalPane operationId={item.key} projectId={item.projectId} directoryIndex={item.directoryIndex} visible={visible && selected === item.key} api={item.process.api} />
      </div>)}
    </section>}
  </div>;
}
