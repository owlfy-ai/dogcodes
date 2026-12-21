import { useCallback, useEffect, useRef, useState } from "react";
import type { CoreClient, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { LoadingStatus } from "../LoadingStatus";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { WorkflowDetail } from "./WorkflowDetail";
import { MemoryPanel } from "./MemoryPanel";
import type { MemoryEntry, Workflow, WorkflowRequest } from "./types";
import "./assistant.css";
import { ProjectPicker } from "../ProjectPicker";
import { BotTools, BotIcon, botRequest } from "./BotNavigation";
import { TaskCenter } from "./TaskCenter";
import { BotHome } from "./BotHome";
import { botCopy } from "../i18n/bot";

export function WorkflowAssistant({
  focus, onFocused, reveal, onRevealed, botId,
  client,
  projects,
  tasks,
  onOpenTask,
  page,
  tools, heading,
  onName,
  onOpenFolder,
}: {
  page?: number;
  focus?: {id:string};
  botId?: string | null;
  onFocused?: () => void;
  /** A chat message to open and mark. */
  reveal?: { thread: number; sequence: number };
  onRevealed?: () => void;
  heading?: HTMLElement | null;
  tools?: HTMLElement | null;
  onName?: (name: string) => void;
  onOpenFolder?: () => void;
  client: CoreClient;
  projects: ProjectSummary[];
  tasks?: TaskSummary[];
  onOpenTask: (id: string, flowId?:string) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const b = botCopy(resolvedLanguage);
  const request: WorkflowRequest = useCallback(
    <T,>(call: Record<string, unknown>) => botRequest(client, botId)<T>(call),
    [client, botId]
  );
  const returnKey = botId ? "dogcodes.workflow.return." + botId : "dogcodes.workflow.return";
  const [container,setContainer] = useState<HTMLElement | null>(null);
  const [history, setHistory] = useState<Workflow[]>([]);
  const [id, setId] = useState<string | null>(() => {
    try {
      return sessionStorage.getItem(returnKey);
    } catch {
      return null;
    }
  });
  const [home, setHome] = useState(!id);
  useEffect(() => {
    try {
      sessionStorage.removeItem(returnKey);
    } catch {
      /* No tab storage. */
    }
  }, []);
  const [scope, setScope] = useState("");
  const [linked, setLinked] = useState<string | null>(null);
  function openWorkflow(id: string) {
    setId(id);
    setHome(false);
    setMemory(false);
    setError("");
  }
  function chat() {
    setId(null);
    setHome(true);
    setMemory(false);
    setError("");
  }
  const [chatDraft, setChatDraft] = useState("");
  const [projectId, selectProject] = useState("");
  const [error, setError] = useState("");
  const [historyReady, setHistoryReady] = useState(false);
  const [historyError, setHistoryError] = useState("");
  const [memory, setMemory] = useState(false);
  const [notes, setNotes] = useState<MemoryEntry[]>([]);
  const [loadingNotes, setLoadingNotes] = useState(false);
  const loading = useLoadingVisibility(loadingNotes);
  const project = projects.find((p) => p.projectId === projectId);
  const selected = history.find((w) => w.id === id);
  const scroll = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = 0;
  }, [selected?.id, memory]);
  const noteRead = useRef(0);
  const cursor = useRef(0);
  const refreshNotes = useCallback(async () => {
    const generation = ++noteRead.current;
    setLoadingNotes(true);
    try {
      const rows = await request<MemoryEntry[]>({ type: "memories", projectId: projectId || null });
      if (generation === noteRead.current) setNotes(rows);
    } finally {
      if (generation === noteRead.current) setLoadingNotes(false);
    }
  }, [request, projectId]);
  useEffect(() => {
    if (!memory) return;
    setNotes([]);
    void refreshNotes().catch((e) => setError(String(e)));
    return () => {
      noteRead.current++;
    };
  }, [refreshNotes, memory]);
  const merge = useCallback((rows: Workflow[]) => {
    setHistory((prev) => {
      const byId = new Map(prev.map((w) => [w.id, w]));
      for (const w of rows) if ((byId.get(w.id)?.version ?? 0) < w.version) byId.set(w.id, w);
      return Array.from(byId.values()).sort((a, b) => b.updatedAt - a.updatedAt);
    });
  }, []);
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const page = await request<{ cursor: number; more: boolean; rows: Workflow[] }>({
          type: "changes",
          after: cursor.current,
        });
        if (stopped) return;
        setHistoryError("");
        if (page.rows.length) merge(page.rows);
        cursor.current = page.cursor;
        if (page.more) {
          timer = setTimeout(() => void read(), 0);
          return;
        }
        setHistoryReady(true);
      } catch (e) {
        if (!stopped) setHistoryError(String(e));
      }
      if (!stopped) timer = setTimeout(() => void read(), id || home ? 1800 : 6000);
    }
    void read();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [request, merge, id, home]);
  const previousPage = useRef(page);
  useEffect(() => {
    if (!focus) return;
    openWorkflow(focus.id);
    onFocused?.();
  }, [focus, onFocused]);
  useEffect(() => {
    if (reveal) chat();
  }, [reveal]);
  useEffect(() => {
    if (page !== previousPage.current) {
      previousPage.current = page;
      chat();
    }
  }, [page]);

  function showMemory(projectId: string) {
    selectProject(projectId);
    setId(null);
    setHome(false);
    setError("");
    setMemory(true);
  }
  return (
    <section ref={setContainer} className="wf-assistant">
      <BotTools target={tools}>
        {container && <TaskCenter target={container} rows={history} projects={projects} tasks={tasks}
          adjust={chatDraft.trim() ? undefined : (row) => {
            chat();
            setLinked(row.id);
            setScope(row.plan.projectId);
            requestAnimationFrame(() => container.querySelector<HTMLTextAreaElement>(".bot-composer textarea")?.focus());
          }}
          select={openWorkflow} request={request} merge={merge} loading={!historyReady} error={historyError}/>}
      </BotTools>
      <BotHome botId={botId}
          tools={tools} heading={heading} home={home} showChat={chat}
          onName={onName}
          onOpenFolder={onOpenFolder}
          page={page}
          reveal={reveal}
          onRevealed={onRevealed}
          text={chatDraft}
          setText={setChatDraft}
          client={client}
          request={request}
          workflows={history}
          projects={projects}
          tasks={tasks}
          linked={linked}
          scope={scope}
          setScope={setScope}
          link={setLinked}
          open={openWorkflow}
          merge={merge}
          historyReady={historyReady}
          onOpenTask={taskId => onOpenTask(taskId, history.find(row =>
            Object.values(row.attempts).some(attempts=>attempts.some(item=>item.taskId===taskId)))?.id)}
          historyError={historyError}
          editMemory={showMemory}
        />
      {!home && (
        <div className="wf-main" ref={scroll}>
          <button className="bot-plain bot-nav" aria-label={b.chat} data-tooltip={b.chat}
            onClick={chat}><BotIcon name="back" /></button>
          <div className="wf-content">
            {historyError && <p role="alert">{historyError}</p>}
            {error && <p role="alert">{error}</p>}
            {selected ? (
              <WorkflowDetail
                request={request}
                key={selected.id}
                workflow={selected}
                tasks={tasks}
                projectName={projects.find((p) => p.projectId === selected.plan.projectId)?.displayName}
                onOpenTask={(taskId) => {
                  try {
                    sessionStorage.setItem(returnKey, selected.id);
                  } catch {
                    /* History stays available. */
                  }
                  onOpenTask(taskId, selected.id);
                }}
                readReport={(nodeId, attempt) =>
                  request<string>({ type: "report", id: selected.id, nodeId, attempt })
                }
                onControl={async (control) =>
                  merge([
                    await request<Workflow>({
                      type: "control",
                      id: selected.id,
                      version: selected.version,
                      control,
                    }),
                  ])
                }
              />
            ) : memory ? (
              <>
                <div className="wf-page-title">
                  <h2>{c.memory}</h2>
                </div>
                <div className="wf-project-line">
                  <ProjectPicker
                    projects={projects}
                    selectedProject={project ?? null}
                    disabled={false}
                    onSelect={(id) => {
                      selectProject(id);
                      setError("");
                    }}
                    onOpenFolder={onOpenFolder}
                    onClear={() => selectProject("")}
                    emptyLabel={b.noProject}
                  />
                </div>
                {loading.pending ? (
                  loading.visible && <LoadingStatus layout="panel">{c.loading}</LoadingStatus>
                ) : (
                  <MemoryPanel
                    key={projectId}
                    items={notes}
                    projectId={projectId}
                    request={request}
                    refresh={refreshNotes}
                  />
                )}
              </>
            ) : (
              <LoadingStatus layout="panel">{c.loading}</LoadingStatus>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
