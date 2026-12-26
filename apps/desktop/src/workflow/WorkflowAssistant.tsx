import { useCallback, useEffect, useRef, useState } from "react";
import type { CoreClient, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { LoadingStatus } from "../LoadingStatus";
import { userFacingError } from "../userFacingError";
import { WorkflowDetail } from "./WorkflowDetail";
import { MemoryPanel } from "./MemoryPanel";
import type { Workflow, WorkflowRequest } from "./types";
import "../pageKit.css";
import "./assistant.css";
import { BotTools, BotIcon, botRequest } from "./BotNavigation";
import { TaskCenter } from "./TaskCenter";
import { BotHome } from "./BotHome";
import { botCopy } from "../i18n/bot";

export function WorkflowAssistant({
  focus, onFocused, reveal, onRevealed, command, onCommand, botId,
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
  /** Chosen in the sidebar for this Bot. */
  command?: { kind: "chat" | "memory" };
  onCommand?: () => void;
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
  }
  function chat() {
    setId(null);
    setHome(true);
    setMemory(false);
  }
  const [chatDraft, setChatDraft] = useState("");
  const [projectId, selectProject] = useState("");
  const [historyReady, setHistoryReady] = useState(false);
  const [historyError, setHistoryError] = useState("");
  const [memory, setMemory] = useState(false);
  const selected = history.find((w) => w.id === id);
  const scroll = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = 0;
  }, [selected?.id, memory]);
  const cursor = useRef(0);
  const copy = useRef(c);
  copy.current = c;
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
        if (!stopped) setHistoryError(userFacingError(e, copy.current.refreshFailed));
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
    setMemory(true);
  }
  useEffect(() => {
    if (command?.kind === "chat") chat();
    else if (command) {
      showMemory(scope);
      onCommand?.();
    }
  }, [command]);
  const back = (
    <button type="button" className="wf-back" onClick={chat}>
      <BotIcon name="back" />{b.backToChat}
    </button>
  );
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
          newChat={command?.kind === "chat" ? command : undefined}
          onNewChat={onCommand}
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
        <div className="wf-main wf-page" ref={scroll}>
          <div className="wf-content">
            {historyError && !memory && <p className="page-alert" role="alert">{historyError}</p>}
            {selected ? (
              <WorkflowDetail
                back={back}
                request={request}
                workflow={selected}
                tasks={tasks}
                projects={projects}
                workflows={history}
                projectName={projects.find((p) => p.projectId === selected.plan.projectId)?.displayName}
                onOpen={openWorkflow}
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
              <MemoryPanel back={back} projects={projects} projectId={projectId} onProject={selectProject}
                onOpenFolder={onOpenFolder} request={request} />
            ) : (
              <>
                {back}
                <LoadingStatus layout="panel">{c.loading}</LoadingStatus>
              </>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
