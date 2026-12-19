import { useEffect, useRef, useState } from "react";
import type { CoreClient, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { ulid } from "ulid";
import { BotAvatar } from "./BotAvatar";
import { BotTools, BotIcon } from "./BotNavigation";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { ProjectPicker } from "../ProjectPicker";
import { SentPrompt } from "../composer/SentPrompt";
import { ComposerForm } from "../composer/ComposerForm";
import { ComposerVoiceInput } from "../ComposerVoiceInput";
import { ConfirmDialog } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { useI18n } from "../i18n";
import { runCopy } from "../i18n/botRun";
import { botCopy, dispatchIssue } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { BotModelPicker, useBotRuntimes } from "./BotModelPicker";
import { BotSettings, type Settings } from "./BotSettings";
import type { MemoryEntry, Plan, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import "./bot.css";
import { deliveryIssue } from "../i18n/delivery";
import { BotRun } from "./BotRun";

type MemoryChange = { projectId: string | null } & (
  | { action: "alias"; text: string }
  | { action: "update"; id: string; version: number; text: string }
  | { action: "forget"; id: string; version: number }
);

export type Item = {
  sequence: number;
  at: number;
  event: string;
  data: {
    requestId?: string;
    text?: string;
    name?: string;
    node?: string;
    result?: string;
    attempt?: number;
    excerpt?: string;
    reason?: string;
    instruction?: string;
    projectId?: string;
    workflowId?: string;
    response?: {
      text?: string;
      dispatch?: { id: string; plan: Plan; directory?: ProjectSummary };
      directoryLink?: string;
      memoryChange?: MemoryChange;
      readDirectories?: string[];
      started?: string;
      tools?: string[];
      readProjectId?: string;
      decision?: { id: string; version: number; control: Decision["control"] };
      orchestrator?: string;
      takenOverFrom?: string;
      agent?: string;
      model?: string;
      error?: string;
      reason?: string;
      saved?: { id: string; projectId: string | null };
      recalled?: { id: string; version: number }[];
    };
  };
};
type Page = { cursor: number; pending: boolean; items: Item[]; more: boolean };
type Decision = {
  flow: Workflow;
  control: WorkflowControl | { action: "instruct"; nodeId: string; text: string; requestId: string };
};
const commandId = () => "cmd_" + ulid();

export function BotHome({
  botId,
  request,
  client,
  workflows,
  projects,
  tasks,
  linked,
  scope,
  setScope,
  link,
  open,
  merge,
  editMemory,
  historyError,
  historyReady,
  onOpenTask,
  tools,
  onName,
  onOpenFolder,
  page,
  text,
  setText,
}: {
  botId?: string | null;
  tools?: HTMLElement | null;
  onName?: (name: string) => void;
  onOpenFolder?: () => void;
  page?: number;
  text: string;
  setText: React.Dispatch<React.SetStateAction<string>>;
  historyError: string;
  historyReady: boolean;
  onOpenTask: (taskId: string) => void;
  request: WorkflowRequest;
  client: CoreClient;
  workflows: Workflow[];
  projects: ProjectSummary[];
  tasks?: TaskSummary[];
  linked: string | null;
  scope: string;
  setScope: (project: string) => void;
  link: (id: string | null) => void;
  open: (id: string) => void;
  merge: (rows: Workflow[]) => void;
  editMemory: (project: string) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const run = runCopy(resolvedLanguage);
  const c = botCopy(resolvedLanguage),
    a = assistantCopy(resolvedLanguage),
    detail = pickCopy(resolvedLanguage);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [editing, setEditing] = useState<"main" | "memory" | "agent" | null>(null);
  const editTrigger = useRef<HTMLButtonElement>(null);
  const memoryTrigger = useRef<HTMLButtonElement>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [more, setMore] = useState(false);
  const [pending, setPending] = useState(false);
  const [busy, setBusy] = useState(false);
  const [savedLink, setSavedLink] = useState("");
  const [memoryDialog, setMemoryDialog] = useState<{ sequence: number; change: MemoryChange; old?: string } | null>(null);
  const [appliedChange, setAppliedChange] = useState<number | null>(null);
  const input = useRef<HTMLElement>(null);
  useEffect(() => {
    setEditing(null);
  }, [page]);
  const [error, setError] = useState("");
  const [profileError, setProfileError] = useState("");
  const [inboxError, setInboxError] = useState("");
  const notice = error || profileError || inboxError || historyError;
  const [refresh, reload] = useState(0);
  const [confirm, setConfirm] = useState<Decision | null>(null);
  const [reset, setReset] = useState(false);
  const [loading, setLoading] = useState(true);
  const spinner = useLoadingVisibility(loading);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const cursor = useRef(0);
  const workflow = workflows.find((w) => w.id === linked);
  const projectId = workflow?.plan.projectId ?? scope;
  const shownProject = projects.find((p) => p.projectId === projectId);
  const profile = settings?.profile;
  const runtimes = useBotRuntimes(request, client);
  useEffect(() => {
    if (profile?.name) onName?.(profile.name);
  }, [profile?.name, onName]);
  const choose = (id: string) => {
    connect(null);
    setScope(id);
    input.current?.focus();
  };
  const submitted = useRef<string | null>(null);
  const sending = useRef<{ key: string; id: string } | null>(null);
  const lastTurn = items
    .slice()
    .reverse()
    .find((item) => ["bot.user", "bot.reply", "bot.reset"].includes(item.event));
  useEffect(() => {
    if (lastTurn?.data.requestId !== submitted.current || !lastTurn?.data.response?.started) return;
    const started = workflows.find((w) => w.id === lastTurn.data.response?.started);
    if (!started) return;
    submitted.current = null;
    setScope(started.plan.projectId);
    link(started.id);
  }, [lastTurn, workflows, setScope, link]);
  const activeDecision = lastTurn?.data.response?.decision;
  const decisionFlow =
    activeDecision && workflows.find((w) => w.id === activeDecision.id && w.version === activeDecision.version);
  useEffect(() => {
    // Only a reply to this window's send may open a confirmation. Inbox
    // replay can display a proposal, but never applies or pops it up.
    if (!activeDecision || !decisionFlow || !submitted.current || submitted.current !== lastTurn?.data.requestId)
      return;
    submitted.current = null;
    setConfirm({ flow: decisionFlow, control: activeDecision.control });
  }, [activeDecision, decisionFlow, lastTurn]);
  function connect(id: string | null) {
    setError("");
    setScope(workflows.find((w) => w.id === id)?.plan.projectId ?? workflow?.plan.projectId ?? scope);
    link(id);
  }
  function add(rows: Item[]) {
    if (!rows.length) return;
    setItems((prev) =>
      Array.from(new Map([...prev, ...rows].map((row) => [row.sequence, row])).values()).sort(
        (x, y) => x.sequence - y.sequence
      )
    );
  }
  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function loadProfile() {
      try {
        const next = await request<Settings>({ type: "bot", request: { action: "profile" } });
        if (!active) return;
        setSettings(next);
        setProfileError("");
      } catch (e) {
        if (!active) return;
        setProfileError(String(e));
        timer = setTimeout(loadProfile, 5000);
      }
    }
    void loadProfile();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [request, refresh]);
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      let delay = 2400;
      try {
        const page = await request<Page>({
          type: "bot",
          request: { action: "inbox", after: cursor.current },
        });
        if (!alive) return;
        setInboxError("");
        if (!cursor.current) setMore(page.more);
        else if (page.more) delay = 0;
        cursor.current = page.cursor;
        add(page.items);
        setPending(page.pending);
        if (page.pending && delay) delay = 800;
      } catch (e) {
        if (alive) setInboxError(String(e));
      }
      if (alive) {
        setLoading(false);
        timer = setTimeout(() => void poll(), delay);
      }
    }
    void poll();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [request, refresh]);
  useEffect(() => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [items, pending, editing, workflows]);
  async function older() {
    const panel = list.current;
    const height = panel?.scrollHeight ?? 0;
    setError("");
    setBusy(true);
    try {
      const page = await request<Page>({
        type: "bot",
        request: { action: "inbox", before: items[0]?.sequence },
      });
      follow.current = false;
      add(page.items);
      setMore(page.more);
      requestAnimationFrame(() => {
        if (panel) panel.scrollTop += panel.scrollHeight - height;
      });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function apply(decision: Decision) {
    if (busy) return;
    const { flow, control } = decision;
    if (byId.get(flow.id)?.version !== flow.version) {
      setError(c.changed);
      setConfirm(null);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const next = await request<Workflow>(
        control.action === "instruct"
          ? { type: "bot", request: { ...control, id: flow.id, version: flow.version } }
          : { type: "control", id: flow.id, version: flow.version, control }
      );
      merge([next]);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      setConfirm(null);
      reload((r) => r + 1);
    }
  }
  async function chooseRuntime(next: Settings["profile"]) {
    if (!settings || busy || pending) return;
    setBusy(true);
    setError("");
    try {
      setSettings(
        await request<Settings>({
          type: "bot",
          request: { action: "save", version: settings.version, profile: next },
        })
      );
    } catch {
      setError(c.runtimeUnavailable);
    } finally {
      setBusy(false);
    }
  }
  async function send(composed?: string) {
    const message = composed ?? text.trim();
    if (!message || busy || pending || !settings || runtimes.loading) return;
    const primary = settings.profile.executor ?? runtimes.automatic;
    if (!primary) {
      setError(runtimes.enabled.length ? c.chooseHint : c.noAgent);
      return;
    }
    if (!enabledAgents([primary], e => e.providerId, readAgentPreferences()).length) {
      setError(c.runtimeUnavailable);
      return;
    }
    setError("");
    setBusy(true);
    try {
      const body = {
        action: "send",
        text: message,
        version: settings.version,
        projectId: projectId || null,
        workflowId: workflow?.id ?? null,
      };
      const key = JSON.stringify(body);
      if (sending.current?.key !== key) sending.current = { key, id: commandId() };
      submitted.current = sending.current.id;
      await request({ type: "bot", request: { ...body, requestId: sending.current.id } });
      sending.current = null;
      setText("");
      setPending(true);
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError(c.notSent + " " + String(e));
      reload((r) => r + 1);
    } finally {
      setBusy(false);
    }
  }
  async function startTopic() {
    setBusy(true);
    try {
      await request({ type: "bot", request: { action: "reset", requestId: commandId() } });
      connect(null);
      setScope("");
      setText("");
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError(String(e));
    } finally {
      setReset(false);
      setBusy(false);
    }
  }
  function memoryTitle(change: MemoryChange) {
    return change.action === "forget" ? c.forgetMemory : change.action === "alias" ? c.aliasMemory : c.changeMemory;
  }
  async function previewMemory(sequence: number, change: MemoryChange) {
    setBusy(true);
    setError("");
    try {
      const rows = await request<MemoryEntry[]>({ type: "memories", projectId: change.projectId });
      const old = change.action === "alias" ? undefined : rows.find((n) =>
        n.id === change.id && n.version === change.version && n.kind === "note" && n.projectId === change.projectId);
      if (change.action !== "alias" && !old) return setError(c.changed);
      if (change.action === "alias" && rows.some(n => n.kind === "alias" && n.text === change.text))
        return setAppliedChange(sequence);
      setMemoryDialog({ sequence, change, old: old?.text });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function confirmMemory() {
    if (!memoryDialog || busy || pending || memoryDialog.sequence !== lastTurn?.sequence) return;
    const { change, sequence } = memoryDialog;
    setBusy(true);
    try {
      await request({
        type: change.action === "forget" ? "delete_memory" : "save_memory",
        projectId: change.projectId,
        ...(change.action === "alias"
          ? { id: "mem_" + ulid(), version: 0, kind: "alias" }
          : { id: change.id, version: change.version, kind: "note" }),
        ...(change.action !== "forget" ? { text: change.text } : {}),
      });
      setAppliedChange(sequence);
    } catch (e) {
      setError(String(e));
    } finally {
      setMemoryDialog(null);
      setBusy(false);
    }
  }
  async function rememberDirectory(text: string) {
    if (busy || pending) return;
    setBusy(true);
    setError("");
    try {
      const notes = await request<{ text: string; projectId?: string }[]>({ type: "memories", projectId: null });
      if (!notes.some((n) => !n.projectId && n.text === text)) {
        await request({ type: "save_memory", id: "mem_" + ulid(), version: 0, projectId: null, kind: "note", text });
      }
      setSavedLink(text);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function authorize(dispatch: { id: string; plan: Plan; directory?: ProjectSummary }, requestId?: string) {
    if (busy || pending) return;
    setBusy(true);
    setError("");
    try {
      const started = await request<Workflow>(dispatch.directory
        ? { type: "bot", request: { action: "start_directory", requestId } }
        : { type: "start", ...dispatch });
      merge([started]);
      setScope(started.plan.projectId);
      link(started.id);
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  // Automatic starts can precede the Bot reply. Prefer the reply as the
  // anchor even when an earlier page arrives after the run's results.
  const anchors = new Map<string, Item>();
  const events = new Map<string, Item[]>();
  for (const item of items) {
    const { workflowId, response } = item.data;
    const id = response?.dispatch?.id ?? response?.started;
    if (id) anchors.set(id, item);
    if (workflowId && (item.event.startsWith("workflow.") || item.event === "bot.steered")) {
      if (!anchors.has(workflowId)) anchors.set(workflowId, item);
      if (!events.has(workflowId)) events.set(workflowId, []);
      events.get(workflowId)!.push(item);
    }
  }
  const byId = new Map(workflows.map((row) => [row.id, row]));
  function locate(id: string) {
    const card = Array.from(list.current?.querySelectorAll<HTMLElement>("[data-bot-run]") ?? []).find(
      (el) => el.dataset.botRun === id
    );
    if (!card) return open(id);
    follow.current = false;
    card.scrollIntoView({
      block: "start",
      behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth",
    });
    card.focus({ preventScroll: true });
  }
  function renderRun(item: Item, id: string) {
    const flow = byId.get(id);
    const reply = item.data.response;
    const dispatch = reply?.dispatch;
    const plan = flow?.plan ?? dispatch?.plan;
    const timeline = events.get(id) ?? [];
    if (!plan) {
      if (historyError) return null;
      return historyReady ? <p>{reply?.started ? c.started : c.changed}</p> : <LoadingStatus>{a.loading}</LoadingStatus>;
    }
    const target = projects.find((p) => p.projectId === plan.projectId) ?? dispatch?.directory;
    return (
      <BotRun
        projects={projects}
        workflows={workflows}
        openProjectRun={open}
        key={id}
        id={id}
        plan={plan}
        flow={flow}
        project={target}
        registerDirectory={!!dispatch?.directory}
        allowPublish={profile?.autonomy === "deliver"}
        planner={reply?.orchestrator}
        events={timeline}
        tasks={tasks}
        request={request}
        linked={linked === id}
        busy={busy || pending}
        authorize={
          dispatch && !flow && !timeline.length && item === lastTurn
            ? () => void authorize(dispatch, item.data.requestId)
            : undefined
        }
        ready={historyReady && !historyError}
        onAsk={(summarize) => {
          connect(id);
          if (summarize)
            setText((value) =>
              value.endsWith(run.summarize) ? value : [value, run.summarize].filter(Boolean).join("\n")
            );
          input.current?.focus();
        }}
        onOpen={() => open(id)}
        onOpenTask={onOpenTask}
        onControl={(action) => flow && void apply({ flow, control: { action } })}
        onRetry={(nodeId) => flow && setConfirm({ flow, control: { action: "retry", nodeId } })}
      />
    );
  }
  function render(item: Item) {
    const { event, data, sequence } = item;
    const flow = data.workflowId ? byId.get(data.workflowId) : undefined;
    const runId = data.response?.dispatch?.id ?? data.response?.started;
    const targetId =
      data.response?.dispatch?.plan.projectId ??
      data.response?.readProjectId ??
      data.response?.memoryChange?.projectId ??
      data.response?.saved?.projectId ??
      workflows.find((w) => w.id === data.response?.decision?.id)?.plan.projectId ??
      (data.response?.started && workflows.find((w) => w.id === data.response?.started)?.plan.projectId) ??
      data.projectId ??
      flow?.plan.projectId;
    const project = projects.find((p) => p.projectId === targetId);
    const time = new Date(item.at).toLocaleTimeString(resolvedLanguage, {
      hour: "2-digit",
      minute: "2-digit",
    });
    const reply = data.response;
    const sources = new Set(reply?.readDirectories);
    if (project && (!sources.size || reply?.readProjectId)) sources.add(project.displayName);
    const toolNames: Record<string, string> = {
      inspect_project: c.projectRead,
      list_models: c.modelsRead,
      list_workflows: c.flowsRead,
      read_report: c.reportRead,
    };
    const toolLabels = [...new Set(reply?.tools?.map((t) => toolNames[t]).filter(Boolean))];
    if (event === "bot.reset")
      return (
        <div key={sequence} className="bot-separator">
          {c.fresh}
        </div>
      );
    if (event === "bot.user" || event === "bot.reply")
      return (
        <article key={sequence} className={event === "bot.user" ? "bot-user" : "bot-reply"}>
          <small>
            {event === "bot.user" ? c.you : data.name}
            {reply?.orchestrator && " · " + (reply.takenOverFrom
              ? c.handoff(providerLabel(reply.takenOverFrom), providerLabel(reply.orchestrator))
              : providerLabel(reply.orchestrator))} ·{" "}
            {[...sources].join(" + ") || c.noProject} · {time}
          </small>
          {data.text && (event === "bot.user" ? <SentPrompt text={data.text} /> : <p>{data.text}</p>)}
          {!!toolLabels.length && <small>{toolLabels.join(" · ")}</small>}
          {reply?.error && reply.saved && <small>{c.saved} · {reply.saved.projectId ? a.scoped : a.global}</small>}
          {reply?.decision && (
            <button
              disabled={item !== lastTurn || !decisionFlow || busy || pending}
              onClick={() => decisionFlow && setConfirm({ flow: decisionFlow, control: reply.decision!.control })}
            >
              {reply.decision.control.action === "instruct" ? c.check : detail[reply.decision.control.action]} ·{" "}
              {workflows.find((w) => w.id === reply.decision!.id)?.plan.goal ?? c.changed}
            </button>
          )}
          {reply?.memoryChange && (appliedChange === sequence ? <small>{c.memoryDone}</small> :
            item === lastTurn ? (
              <button ref={memoryTrigger} disabled={busy || pending} onClick={() => void previewMemory(sequence, reply.memoryChange!)}>
                {memoryTitle(reply.memoryChange)}
              </button>
            ) : <small>{memoryTitle(reply.memoryChange)}</small>)}
          {reply?.directoryLink && (
            <>
              <p>{reply.directoryLink}</p>
              {savedLink === reply.directoryLink ? <small>{c.saved}</small> : item === lastTurn && (
                <button disabled={busy || pending} onClick={() => void rememberDirectory(reply.directoryLink!)}>
                  {c.rememberDirectory}
                </button>
              )}
            </>
          )}
          {reply?.text && <MarkdownMessage text={reply.text} />}
          {runId && renderRun(item, runId)}
          {reply?.error && (
            <p role="alert">
              {reply.error === "not_saved"
                ? c.notSaved
                : reply.error === "quota_exhausted" ? c.quotaExhausted
                : reply.error === "runtime_unavailable"
                ? c.runtimeUnavailable
                : reply.error === "project_changed"
                ? deliveryIssue(resolvedLanguage, "project_changed")
                : reply.error === "project_required"
                ? c.projectRequired
                : reply.error === "agent_required"
                ? [reply.agent, reply.model, c.agentRequired].filter(Boolean).join(" · ")
                : reply.error === "scope_conflict"
                ? c.scopeConflict
                : reply.error === "workflow_changed"
                ? c.changed
                : reply.error === "response_format"
                ? c.responseFormat
                : reply.error === "tool_limit"
                ? c.toolLimit
                : reply.error === "delivery_unavailable" ? deliveryIssue(resolvedLanguage, reply.reason)
                : reply.error === "invalid_dispatch"
                ? dispatchIssue(resolvedLanguage, reply.reason)
                : c.unavailable}
            </p>
          )}
          {!reply?.error && reply?.saved && (
            <button onClick={() => editMemory(reply.saved!.projectId ?? "")}>
              {c.saved} · {reply.saved.projectId ? a.scoped : a.global}
            </button>
          )}
          {!reply?.error && !!reply?.recalled?.length && (
            <button onClick={() => editMemory(data.projectId ?? "")}>
              {c.used} {reply.recalled.length} {c.items}
            </button>
          )}
        </article>
      );
    if (!data.workflowId || anchors.get(data.workflowId) !== item) return null;
    return (
      <article className="bot-event" key={data.workflowId}>
        <small>
          {project?.displayName} · {time}
        </small>
        {renderRun(item, data.workflowId)}
      </article>
    );
  }
  const selected = confirm?.control;
  const confirmationValid =
    !!confirm && byId.get(confirm.flow.id)?.version === confirm.flow.version;
  const liveStep = selected?.action === "instruct" && confirm?.flow.attempts[selected.nodeId]?.at(-1);
  const activeRun = liveStep ? tasks?.find((t) => t.taskId === liveStep.taskId)?.activePrimaryRun : undefined;
  const canSteer =
    !liveStep ||
    (activeRun &&
      (activeRun.supportsSteering || !!confirm?.flow.delivery) &&
      activeRun.state === "running" &&
      activeRun.runId === liveStep.binding?.runId &&
      activeRun.turnId === liveStep.binding?.turnId);
  const title = selected?.action === "instruct" ? c.check : selected ? detail[selected.action] : c.control;
  return (
    <section className={"bot-home" + (!items.length && !spinner.pending && !pending ? " bot-start" : "")}>
      {editing && settings && (
        <BotSettings client={client} initial={settings} request={request} section={editing}
          returnFocus={editTrigger}
          onClose={(saved) => {
            if (saved) setSettings(saved);
            setEditing(null);
          }}
        />
      )}
      <BotTools target={tools}>
        <button
          className="bot-plain"
          type="button"
          data-tooltip={c.settings}
          aria-label={c.settings}
          disabled={!profile || busy || pending}
          onClick={event => { editTrigger.current = event.currentTarget; setEditing("main"); }}
        >
          <BotIcon name="settings" />
        </button>
        <button
          className="bot-plain"
          type="button"
          data-tooltip={c.reset}
          aria-label={c.reset}
          disabled={busy || pending}
          onClick={() => setReset(true)}
        >
          <BotIcon name="edit" />
        </button>
      </BotTools>
      <div
        role="log"
        aria-label={c.chat}
        className="bot-log"
        ref={list}
        onClickCapture={(e) => {
          // The next background change must not scroll past a report the user just opened.
          if (e.target instanceof Element && e.target.closest(".bot-dispatch summary, .br-report-trigger")) {
            follow.current = false;
          }
        }}
        onScroll={(e) => {
          const el = e.currentTarget;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
        }}
      >
        {more && (
          <button disabled={busy} onClick={() => void older()}>
            {c.more}
          </button>
        )}
        {spinner.visible && <LoadingStatus layout="panel">{a.loading}</LoadingStatus>}
        {!spinner.pending && !items.length && !pending && (
          <div className="bot-empty welcome-stage">
            <BotAvatar className="welcome-logo" avatar={profile?.avatar} />
            <h2>{c.welcome}</h2>
            <p>{c.hint}</p>
          </div>
        )}
        {items.map(render)}
        {pending ? (
          <div className="bot-thinking">
            {profile?.executor && <AgentIcon providerId={profile.executor.providerId} size="small" />}
            <LoadingStatus>{run.thinking}</LoadingStatus>
          </div>
        ) : (
          items.at(-1)?.event === "bot.user" && <p>{c.interrupted}</p>
        )}
      </div>
      {notice && <div role="alert">{notice}</div>}
      <div className="bot-dock">
        <div className="welcome-composer">
          <div className="welcome-project-bar bot-selects">
            <ProjectPicker
              projects={projects}
              selectedProject={shownProject ?? null}
              onSelect={choose}
              onClear={() => choose("")}
              onOpenFolder={onOpenFolder}
              emptyLabel={c.autoProject}
              disabled={busy}
            />
            {!!workflows.length && (
              <label className="bot-topic" data-tooltip={workflow?.plan.goal ?? c.topic}>
                <BotIcon name="plan" />
                <span>{workflow?.plan.goal ?? c.topic}</span>
                <select
                  disabled={busy}
                  aria-label={c.topic}
                  value={workflow?.id ?? ""}
                  onChange={(e) => connect(e.target.value || null)}
                >
                  <option value="">{c.noFlow}</option>
                  {workflows
                    .filter((w) => !projectId || w.plan.projectId === projectId)
                    .map((w) => (
                      <option key={w.id} value={w.id}>
                        {w.plan.goal} · {detail.statusLabel[w.status]}
                      </option>
                    ))}
                </select>
              </label>
            )}
            {workflow && (
              <button className="bot-locate" type="button" onClick={() => locate(workflow.id)}>
                {anchors.has(workflow.id) ? run.locate : run.details}
              </button>
            )}
          </div>
          <ComposerForm context={{
              scope: "bot:" + (botId ?? "default") + ":" + projectId, bot: true, project: shownProject, projects, tasks, timeline: [], client,
              botMessages: items.filter(item=>item.event==="bot.user" || item.event==="bot.reply")
                .map(item=>({id:String(item.sequence),text:item.data.response?.text ?? item.data.text ?? ""})),
              agents: runtimes.options, current: profile?.executor ?? runtimes.automatic, start: () => setReset(true),
              memory: () => setEditing("memory"),
            }}
            submit={(event, message) => { event.preventDefault(); void send(message); }}
            inputRef={input} draft={text} edit={setText} label={c.chat} placeholder={c.placeholder} disabled={busy}>
            <footer className="composer-controls">
              {profile && (
                <BotModelPicker
                  runtimes={runtimes}
                  profile={profile}
                  disabled={busy || pending}
                  edit={() => { editTrigger.current = null; setEditing("agent"); }}
                  choose={(next) => void chooseRuntime(next)}
                />
              )}
              <span className="spacer" />
              <button
                type="button"
                className="bot-info"
                aria-label={c.help}
                data-tooltip={c.scope + " " + c.privacy}
                onClick={event => { editTrigger.current = event.currentTarget; setEditing("memory"); }}
                disabled={!profile || busy || pending}
              >
                ⓘ
              </button>
              <ComposerVoiceInput
                disabled={busy}
                lang={resolvedLanguage}
                onTranscript={(s) => setText((t) => (t ? t + " " + s : s))}
              />
              <button
                className="send composer-submit"
                type="submit"
                aria-label={c.send}
                data-tooltip={c.send}
                disabled={busy || pending || !settings || runtimes.loading || !text.trim()}
              >
                <svg viewBox="0 0 20 20" aria-hidden="true">
                  <path d="M10 16V4m-5 5 5-5 5 5" />
                </svg>
              </button>
            </footer>
          </ComposerForm>
        </div>
      </div>
      {memoryDialog && (
        <ConfirmDialog
          returnFocus={memoryTrigger}
          title={memoryTitle(memoryDialog.change)}
          confirmLabel={memoryTitle(memoryDialog.change)}
          busy={busy}
          disabled={pending || memoryDialog.sequence !== lastTurn?.sequence}
          onCancel={() => setMemoryDialog(null)}
          onConfirm={() => void confirmMemory()}
          tone={memoryDialog.change.action === "forget" ? "danger" : "primary"}
        >
          <small>{memoryDialog.change.projectId
            ? projects.find(p => p.projectId === memoryDialog.change.projectId)?.displayName ?? a.scoped
            : a.global}</small>
          {memoryDialog.old && <p>{memoryDialog.old}</p>}
          {memoryDialog.change.action !== "forget" && <p>{memoryDialog.old && "→ "}{memoryDialog.change.text}</p>}
        </ConfirmDialog>
      )}
      {confirm && selected && (
        <ConfirmDialog
          title={title}
          confirmLabel={c.go}
          busy={busy}
          disabled={!confirmationValid || !canSteer}
          onCancel={() => setConfirm(null)}
          onConfirm={() => void apply(confirm)}
          tone={selected.action === "cancel" ? "danger" : "primary"}
        >
          <p>
            {projects.find((p) => p.projectId === confirm.flow.plan.projectId)?.displayName} ·{" "}
            {confirm.flow.plan.goal}
            {"nodeId" in selected ? " · " + selected.nodeId : ""}
          </p>
          {!confirmationValid || !canSteer ? (
            <p role="alert">{c.changed}</p>
          ) : selected.action === "instruct" ? (
            <>
              <p>{selected.text}</p>
              <p>{liveStep ? activeRun?.supportsSteering ? c.live : c.mailbox : c.later}</p>
            </>
          ) : (
            <p>
              {selected.action === "cancel"
                ? detail.cancelBody
                : selected.action === "pause"
                ? detail.pauseBody
                : selected.action === "resume"
                ? detail.resumeBody
                : detail.retryBody}
            </p>
          )}
        </ConfirmDialog>
      )}
      {reset && (
        <ConfirmDialog
          title={c.reset}
          confirmLabel={c.go}
          busy={busy}
          onCancel={() => setReset(false)}
          onConfirm={() => void startTopic()}
        >
          <p>{c.resetBody}</p>
        </ConfirmDialog>
      )}
    </section>
  );
}
