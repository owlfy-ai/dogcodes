import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import type { CoreClient, ProjectSummary, PromptAttachment, TaskSummary } from "@dogcodes/protocol";
import { ulid } from "ulid";
import { RemoteTask, type RemoteProposal } from "./RemoteTask";
import { BotAvatar } from "./BotAvatar";
import { BotTools, BotIcon, BotTitle, botActions } from "./BotNavigation";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { ProjectPicker } from "../ProjectPicker";
import { SentPrompt } from "../composer/SentPrompt";
import { ComposerForm } from "../composer/ComposerForm";
import { ComposerControls } from "../composer/ComposerControls";
import { useFileDrop } from "../composer/useFileDrop";
import { ComposerVoiceInput } from "../ComposerVoiceInput";
import { useVoiceDraft } from "../voiceDraft";
import { AttachmentPreviews, SentAttachments, useAttachments, type Attachment } from "../attachments";
import { AttachmentUploadRecovery } from "../AttachmentUploadRecovery";
import { userFacingError } from "../userFacingError";
import { InlineError } from "../InlineError";
import { ConfirmDialog } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { revealTimelineItem } from "../ConversationSearch";
import { useI18n } from "../i18n";
import { runCopy } from "../i18n/botRun";
import { botCopy, botFailure, botReplyError } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { BotModelPicker, useBotRuntimes } from "./BotModelPicker";
import { BotPermissionPicker } from "./BotPermissionPicker";
import { BotSettings, type Settings } from "./BotSettings";
import type { WorkflowNode, MemoryEntry, Plan, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import "./bot.css";
import { MentionReply } from "../composer/BotCall";
import { jobs, useJobs } from "../composer/mentionJobs";
import { BotRun } from "./BotRun";

type MemoryChange = { projectId: string | null } & (
  | { action: "alias"; text: string }
  | { action: "update"; id: string; version: number; text: string }
  | { action: "forget"; id: string; version: number }
);

type DraftNode = Pick<WorkflowNode, "id" | "kind" | "inputs">;

function draftStages(nodes: DraftNode[]) {
  const levels = new Map<string, number>();
  const stages: DraftNode[][] = [];
  for (const node of nodes) {
    const level = Math.max(0, ...node.inputs.map(id => (levels.get(id) ?? -1) + 1));
    levels.set(node.id, level);
    (stages[level] ??= []).push(node);
  }
  return stages;
}

export type Item = {
  thread?:number;
  sequence: number;
  at: number;
  event: string;
  data: {
    requestId?: string;
    supplementTo?: string;
    author?: { kind: string };
    profileVersion?: number;
    nodes?: DraftNode[];
    text?: string;
    attachments?: PromptAttachment[];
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
      remoteTask?: RemoteProposal;
      dispatch?: { id: string; plan: Plan; directory?: ProjectSummary };
      /** Core starts the dispatched plan as soon as this reply is stored. */
      autoStart?: boolean;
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
type ReplyStream = { revision?: number; requestId: string; orchestrator: string; text: string; tool?: string | null };
type Page = { activeRequests?: string[]; streams?: ReplyStream[]; stream?: ReplyStream; context?:Item[]; cursor: number; pending: boolean; items: Item[]; more: boolean };
type Decision = {
  flow: Workflow;
  control: WorkflowControl | { action: "instruct"; nodeId: string; text: string; requestId: string };
};
const commandId = () => "cmd_" + ulid();
const botItemId = (sequence: number) => "bot:" + sequence;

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
  tools, heading, home, showChat,
  onName,
  onOpenFolder,
  page,
  reveal,
  onRevealed,
  newChat,
  onNewChat,
  text,
  setText,
}: {
  botId?: string | null;
  heading?:HTMLElement|null; home:boolean; showChat:()=>void;
  tools?: HTMLElement | null;
  onName?: (name: string) => void;
  onOpenFolder?: () => void;
  page?: number;
  /** A message found by search, possibly in an older chat or not loaded yet. */
  reveal?: { thread: number; sequence: number };
  onRevealed?: () => void;
  /** Asked for from the sidebar: start a new chat once this one is loaded. */
  newChat?: object;
  onNewChat?: () => void;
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
  const [editing, setEditing] = useState<"main" | "memory" | null>(null);
  const memoryTrigger = useRef<HTMLButtonElement>(null);
  const [feed, setItems] = useState<Item[]>([]);
  const thread = feed.at(-1)?.thread ?? 0;
  const { chats, items } = useMemo(() => {
    const chats = new Map<number, Item>();
    const runs = new Set<string>();
    for (const row of feed) {
      const key = row.thread ?? 0;
      if (row.event === "bot.user") {
        const first = chats.get(key) ?? row;
        chats.delete(key);
        chats.set(key, first);
      }
      if (key !== thread) continue;
      const reply = row.data.response;
      const id = reply?.dispatch?.id ?? reply?.started;
      if (id) runs.add(id);
    }
    const items = feed.filter((row) => {
      if (row.event === "bot.reset") return false;
      if (row.event.startsWith("workflow.") || row.event === "bot.steered" || row.event === "bot.summary")
        return runs.has(row.data.workflowId ?? "") || (thread === 0 && row.thread === undefined);
      return (row.thread ?? 0) === thread;
    });
    return { chats, items };
  }, [feed, thread]);
  const [more, setMore] = useState(false);
  const [pending, setPending] = useState(false);
  const [streams, setStreams] = useState<ReplyStream[]>([]);
  const [activeRequests, setActiveRequests] = useState<string[]>([]);
  // undefined follows the latest request, an empty string starts a separate task.
  const [target, setTarget] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [savedLink, setSavedLink] = useState("");
  const [memoryDialog, setMemoryDialog] = useState<{ sequence: number; change: MemoryChange; old?: string } | null>(null);
  const [appliedChange, setAppliedChange] = useState<number | null>(null);
  const input = useRef<HTMLElement>(null);
  useEffect(() => {
    setEditing(null);
  }, [page]);
  const attachments = useAttachments(client);
  const fileDrop = useFileDrop({ lang: resolvedLanguage, disabled: busy, add: attachments.add, insertText: (more) => setText((value) => value + more) });
  const dictate = useVoiceDraft(text, setText);
  const [error, setError] = useState("");
  const [profileError, setProfileError] = useState("");
  const [inboxError, setInboxError] = useState("");
  const notice = error || profileError || inboxError || historyError;
  const [refresh, reload] = useState(0);
  const [profileRevision, reloadProfile] = useState(0);
  useEffect(() => {
    // Settings can also be saved from the sidebar.
    const update = () => reloadProfile((n) => n + 1);
    window.addEventListener("dogcodes:bot-profile", update);
    return () => window.removeEventListener("dogcodes:bot-profile", update);
  }, []);
  const [confirm, setConfirm] = useState<Decision | null>(null);

  const [loading, setLoading] = useState(true);
  const spinner = useLoadingVisibility(loading);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const cursor = useRef(0);
  const oldest = useRef<number | undefined>(undefined);
  const workflow = workflows.find((w) => w.id === linked);
  const projectId = workflow?.plan.projectId ?? scope;
  // The project picker changes the next request, not the visible chat.
  const mentionPrefix = "bot:" + (botId ?? "default") + ":";
  const mentionScope = mentionPrefix + thread + ":";
  const mentions = useJobs(mentionScope);
  const guestTopics = useMemo(() => {
    // A topic containing only guest replies has no host bot.user event.
    const topics = new Map<number, string>();
    const ids = new Set([0, thread, ...feed.filter(row => row.event === "bot.reset").map(row => row.thread ?? 0)]);
    for (const id of ids) {
      if (chats.has(id)) continue;
      const first = (id === thread ? mentions : jobs(mentionPrefix + id + ":"))[0];
      if (first) topics.set(id, "@" + first.label);
    }
    return topics;
  }, [chats, feed, thread, mentions, mentionPrefix]);
  const conversation = useMemo(() => {
    const rows: (Item | typeof mentions[number])[] = [];
    let i = 0;
    for (const job of mentions) {
      while (i < items.length && items[i].sequence <= job.after) rows.push(items[i++]);
      rows.push(job);
    }
    return rows.concat(items.slice(i));
  }, [items, mentions]);
  const shownProject = projects.find((p) => p.projectId === projectId);
  const profile = settings?.profile;
  const runtimes = useBotRuntimes(request, client);
  useEffect(() => {
    if (profile?.name) onName?.(profile.name);
  }, [profile?.name, onName]);
  const choose = (id: string) => {
    connect(null);
    if (target === "") setTarget("");
    setScope(id);
    input.current?.focus();
  };
  const submitted = useRef<string | null>(null);
  const sending = useRef<{ key: string; id: string } | null>(null);
  const lastTurn = feed
    .slice()
    .reverse()
    .find((item) => ["bot.user", "bot.reply", "bot.reset"].includes(item.event));
  // Replies in the same batch may finish in either order. Keep each
  // local proposal actionable until the next message or profile change.
  const lastQuestion = items.slice().reverse().find(row => row.event === "bot.user");
  function currentProposal(item: Item) {
    return item === lastTurn || (!!lastQuestion && item.sequence > lastQuestion.sequence
      && item.data.author?.kind === "local_user" && item.data.profileVersion === settings?.version);
  }
  const active = items.filter(row => row.event === "bot.user" && row.data.requestId
    && activeRequests.includes(row.data.requestId)
    && (row.data.projectId ?? "") === projectId && (row.data.workflowId ?? null) === (workflow?.id ?? null));
  const latest = active.at(-1)?.data.requestId;
  const destination = target ?? latest;
  const ended = !!destination && !active.some(row => row.data.requestId === destination);
  const hasDraft = !!text.trim() || !!attachments.items.length;
  useEffect(() => {
    // Don't silently move a half-written correction to another active request.
    if (hasDraft && latest && target === undefined) setTarget(latest);
    if (!hasDraft && ended) setTarget(undefined);
  }, [hasDraft, ended, latest, target]);
  const toolNames: Record<string, string> = {
    inspect_project: c.projectRead,
    summarize_project: c.projectSummary,
    list_models: c.modelsRead,
    list_workflows: c.flowsRead,
    read_report: c.reportRead,
  };
  useEffect(() => {
    const reply = lastTurn?.data.requestId === submitted.current ? lastTurn?.data.response : undefined;
    const id = reply?.dispatch?.id ?? reply?.started;
    const started = id && workflows.find((w) => w.id === id);
    if (!started) return;
    submitted.current = null;
    if (hasDraft || activeRequests.length || target !== undefined) return;
    setScope(started.plan.projectId);
    link(started.id);
  }, [lastTurn, workflows, setScope, link, hasDraft, activeRequests, target]);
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
  function requestLabel(row: Item) {
    return (row.data.text || row.data.attachments?.[0]?.name || c.chat).slice(0, 48);
  }
  function routeTo(id: string) {
    setTarget(id);
    setError("");
    input.current?.focus();
  }
  function connect(id: string | null) {
    setTarget(undefined);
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
        setProfileError(botFailure(resolvedLanguage, e, c.actionFailed));
        timer = setTimeout(loadProfile, 5000);
      }
    }
    void loadProfile();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [request, refresh, profileRevision]);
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
        if (!cursor.current) {
          setMore(page.more);
          oldest.current = page.items.at(-1)?.sequence;
        }
        else if (page.more) delay = 0;
        cursor.current = page.cursor;
        add([...(page.context ?? []), ...page.items]);
        setPending(page.pending);
        const next = page.pending ? page.stream : undefined;
        const ids = page.pending ? page.activeRequests ?? [] : [];
        const previews = page.pending ? page.streams ?? (next ? [next] : []) : [];
        setActiveRequests(prev => prev.length === ids.length && prev.every((id, i) => id === ids[i]) ? prev : ids);
        setStreams(prev => prev.length === previews.length && prev.every((value, i) => {
          const current = previews[i];
          return value.requestId === current.requestId && value.orchestrator === current.orchestrator
            && value.tool === current.tool && value.text === current.text;
        }) ? prev : previews);
        if (delay && home && next?.revision != null && ids.length < 2 && previews.length < 2) {
          setLoading(false);
          await request({ type: "bot", request: { action: "wait_reply", requestId: next.requestId, revision: next.revision } });
          delay = 40;
        } else if (page.pending && delay) delay = !home ? 800 : next?.text ? 120 : 320;
      } catch (e) {
        if (alive) setInboxError(botFailure(resolvedLanguage, e, c.chatFailed));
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
  }, [request, refresh, home]);
  useEffect(() => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [items, pending, streams, editing, workflows, mentions]);
  async function older(until?: number) {
    const panel = list.current;
    const height = panel?.scrollHeight ?? 0;
    setError("");
    setBusy(true);
    const rows: Item[] = [];
    try {
      let page: Page;
      do {
        page = await request<Page>({
          type: "bot",
          request: { action: "inbox", before: oldest.current },
        });
        oldest.current = page.items.at(-1)?.sequence;
        rows.push(...page.items);
      } while (until !== undefined && page.more && oldest.current !== undefined && oldest.current > until);
      follow.current = false;
      setMore(page.more);
      requestAnimationFrame(() => {
        if (panel) panel.scrollTop += panel.scrollHeight - height;
      });
    } catch (e) {
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
    } finally {
      add(rows);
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
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
    } finally {
      setBusy(false);
      setConfirm(null);
      reload((r) => r + 1);
    }
  }
  async function saveProfile(next: Settings["profile"], failure: string) {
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
      window.dispatchEvent(new Event("dogcodes:bot-profile"));
    } catch {
      setError(failure);
      // Another window may have saved first. Show what is actually in force.
      reload((r) => r + 1);
    } finally {
      setBusy(false);
    }
  }
  async function send(composed?: string) {
    const message = composed ?? text.trim();
    const files = attachments.items.map((item) => item.id);
    if ((!message && !files.length) || attachments.pending || busy || ended || !settings || runtimes.loading) return;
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
      let prepared: PromptAttachment[];
      try {
        prepared = await attachments.prepare();
      } catch (e) {
        setError(userFacingError(e, c.notSent));
        return;
      }
      const body = {
        action: "send",
        text: message,
        version: settings.version,
        projectId: projectId || null,
        workflowId: destination === "" ? null : workflow?.id ?? null,
        ...(destination === "" ? { independent: true } : destination ? { supplementTo: destination } : {}),
        ...(prepared.length ? { attachments: prepared } : {}),
      };
      const key = JSON.stringify(body);
      if (sending.current?.key !== key) sending.current = { key, id: commandId() };
      submitted.current = sending.current.id;
      await request({ type: "bot", request: { ...body, requestId: sending.current.id } });
      sending.current = null;
      setTarget(undefined);
      if (destination === "") link(null);
      setText("");
      attachments.consume(files);
      setPending(true);
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError([c.notSent, botFailure(resolvedLanguage, e, "")].filter(Boolean).join(" "));
      reload((r) => r + 1);
    } finally {
      setBusy(false);
    }
  }
  const drafts = useRef(new Map<number, {text:string; files:Attachment[]; scope:string; linked:string|null}>());
  async function startTopic(resume?: number) {
    if (busy || pending) return false;
    setBusy(true);
    try {
      await request({ type: "bot", request: resume === undefined
        ? { action: "reset", requestId: commandId() }
        : { action: "resume_chat", requestId: commandId(), thread:resume } });
      drafts.current.set(thread,{text,files:attachments.items,scope,linked});
      const draft = resume === undefined ? undefined : drafts.current.get(resume);
      const previous = resume === undefined ? undefined :
        feed.slice().reverse().find(row=>(row.thread ?? 0)===resume && row.event==="bot.user");
      submitted.current = null;
      setTarget(undefined);
      sending.current = null;
      showChat();
      link(draft ? draft.linked : previous?.data.workflowId ?? null);
      setScope(draft?.scope ?? previous?.data.projectId ?? "");
      setText(draft?.text ?? "");
      attachments.replace(draft?.files ?? []);
      setError("");
      input.current?.focus();
      follow.current = true;
      reload((r) => r + 1);
      return true;
    } catch (e) {
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
      return false;
    } finally {
      setBusy(false);
    }
  }
  // One step per render: load back to the message, return to its chat, then mark it.
  const loadedFor = useRef<typeof reveal>(undefined);
  const resumedFor = useRef<typeof reveal>(undefined);
  useEffect(() => {
    if (!reveal || !home || loading || inboxError || busy) return;
    const finish = () => onRevealed?.();
    if (!feed.some((row) => row.sequence === reveal.sequence)) {
      if (!more || loadedFor.current === reveal) return finish();
      loadedFor.current = reveal;
      void older(reveal.sequence);
      return;
    }
    if (thread !== reveal.thread) {
      // The next inbox read brings the chat that was asked for.
      if (resumedFor.current === reveal) return;
      if (pending) {
        setError(c.replying);
        return finish();
      }
      resumedFor.current = reveal;
      void startTopic(reveal.thread).then((resumed) => {
        if (!resumed) finish();
      });
      return;
    }
    follow.current = false;
    return revealTimelineItem(botItemId(reveal.sequence), null, finish);
  }, [reveal, home, loading, inboxError, busy, feed, more, thread, pending]);
  const startedFor = useRef<typeof newChat>(undefined);
  useEffect(() => {
    if (!newChat || !home || loading || busy || startedFor.current === newChat) return;
    startedFor.current = newChat;
    onNewChat?.();
    if (inboxError) return;
    if (pending) return setError(c.replying);
    if (items.length) void startTopic();
    else input.current?.focus();
  }, [newChat, home, loading, busy]);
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
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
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
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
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
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
    } finally {
      setBusy(false);
    }
  }
  async function authorize(dispatch: { id: string; plan: Plan; directory?: ProjectSummary }, requestId?: string) {
    if (busy || (pending && dispatch.directory)) return;
    setBusy(true);
    setError("");
    try {
      const started = await request<Workflow>(dispatch.directory
        ? { type: "bot", request: { action: "start_directory", requestId } }
        : { type: "start", ...dispatch });
      merge([started]);
      if (!hasDraft && !pending && target === undefined) {
        setScope(started.plan.projectId);
        link(started.id);
      }
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError(botFailure(resolvedLanguage, e, c.actionFailed));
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
    if (workflowId && (item.event.startsWith("workflow.") || item.event === "bot.steered" || item.event === "bot.summary")) {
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
        planner={reply?.orchestrator}
        events={timeline}
        tasks={tasks}
        request={request}
        linked={linked === id}
        busy={busy}
        automatic={reply?.autoStart}
        starting={pending && item === lastTurn && !activeRequests.length}
        authorize={
          dispatch && !flow && !timeline.length && currentProposal(item)
            && (!dispatch.directory || (item === lastTurn && !pending)) && !(reply?.autoStart && pending)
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
    if (event === "bot.plan") return null;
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
    const proposed = reply?.decision;
    const proposedFlow = proposed && byId.get(proposed.id);
    const validDecision = proposedFlow && proposedFlow.version === proposed?.version && currentProposal(item);
    const prior = data.supplementTo ? questions.get(data.supplementTo)?.data.text : undefined;
    const sources = new Set(reply?.readDirectories);
    if (project && (!sources.size || reply?.readProjectId)) sources.add(project.displayName);
    const toolLabels = [...new Set(reply?.tools?.map((t) => toolNames[t]).filter(Boolean))];
    if (event === "bot.user" || event === "bot.reply")
      return (
        <article key={sequence} data-timeline-item={botItemId(sequence)} className={event === "bot.user" ? "bot-user" : "bot-reply"}>
          <small>
            {event === "bot.user" ? c.you : data.name}
            {data.supplementTo && <span data-tooltip={prior}> · {c.addendum}{prior && "「" + prior.slice(0, 18) + (prior.length > 18 ? "…" : "") + "」"}</span>}
            {reply?.orchestrator && " · " + (reply.takenOverFrom
              ? c.handoff(providerLabel(reply.takenOverFrom), providerLabel(reply.orchestrator))
              : providerLabel(reply.orchestrator))} ·{" "}
            {[...sources].join(" + ") || c.noProject} · {time}
          </small>
          {data.text && (event === "bot.user" ? <SentPrompt text={data.text} /> : <p>{data.text}</p>)}
          {!!data.attachments?.length && <SentAttachments items={data.attachments} />}
          {!!toolLabels.length && <small>{toolLabels.join(" · ")}</small>}
          {reply?.error && reply.saved && <small>{c.saved} · {reply.saved.projectId ? a.scoped : a.global}</small>}
          {reply?.decision && (
            <button
              disabled={!validDecision || busy}
              onClick={() => validDecision && setConfirm({ flow: proposedFlow, control: reply.decision!.control })}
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
          {reply?.remoteTask && <RemoteTask key={reply.remoteTask.operation} task={reply.remoteTask} language={resolvedLanguage} current={item === lastTurn && !busy && !pending} />}
          {reply?.text && <MarkdownMessage text={reply.text} />}
          {runId && renderRun(item, runId)}
          {reply?.error && (
            <p role="alert">
              {botReplyError(resolvedLanguage, reply)}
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
  // Keep progress and completed replies next to their own question, even
  // when a later request finishes first. Event cursors stay chronological.
  const questions = new Map(items.filter(row => row.event === "bot.user").map(row => [row.data.requestId, row]));
  const replies = new Map(items.filter(row => row.event === "bot.reply").map(row => [row.data.requestId, row]));
  const waiting = new Set([...activeRequests, ...streams.map(stream => stream.requestId)]
    .filter(id => questions.has(id) && !replies.has(id)));
  if (pending && !waiting.size && lastTurn?.event === "bot.user" && lastTurn.data.requestId)
    waiting.add(lastTurn.data.requestId);
  function renderProgress(id?: string) {
    const draft = id && items.slice().reverse().find(row => row.event === "bot.plan" && row.data.requestId === id);
    const live = !draft ? streams.find(stream => stream.requestId === id) : undefined;
    const activeProvider = live?.orchestrator ?? profile?.executor?.providerId;
    const toolStatus = live?.tool ? toolNames[live.tool] ?? c.sending : undefined;
    const stages = draftStages(draft ? draft.data.nodes ?? [] : []);
    return live?.text ? (
      <article className="bot-reply" aria-busy="true">
        <small>{profile?.name ?? "DogCodes"} · {providerLabel(live.orchestrator)} · {toolStatus ?? c.sending}</small>
        <MarkdownMessage text={live.text} streaming />
      </article>
    ) : (
      <div className="bot-thinking">
        {activeProvider && <AgentIcon providerId={activeProvider} size="small" />}
        <LoadingStatus>{draft ? run.planning : toolStatus ?? run.thinking}</LoadingStatus>
        {stages.length > 0 && (
          <ol className="br-draft" aria-live="polite" aria-label={run.planning}>
            {stages.map((stage, index) => (
              <li key={index}>
                {stage.map(node => <span key={node.id}>{detail.kind[node.kind]}</span>)}
              </li>
            ))}
          </ol>
        )}
      </div>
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
  const recent = new Map(Array.from(chats, ([id, row]) => [id, row.data.text || row.data.attachments?.[0]?.name || c.chat]));
  for (const [id, label] of guestTopics) recent.set(id, label);
  for (const [id, draft] of drafts.current) {
    const label = draft.text.trim() || draft.files[0]?.name;
    if (!recent.has(id) && id !== thread && label) recent.set(id, label);
  }
  const title = selected?.action === "instruct" ? c.check : selected ? detail[selected.action] : c.control;
  return (
    <>
    <BotTitle target={heading} name={profile?.name ?? "DogCodes"} disabled={!profile || busy || pending}
      actions={botActions(resolvedLanguage, request, {
        disabled: !profile || busy || pending,
        chat: () => void startTopic(),
        settings: () => setEditing("main"),
        memory: () => editMemory(projectId),
      })}
      recent={Array.from(recent, ([id,label])=>({id,label,current:thread===id && home,
        select:()=>id===thread ? showChat() : void startTopic(id)})).reverse()}
      more={more} older={()=>void older()}/>
    <section style={home ? undefined : {display:"none"}} className={"bot-home" + (!items.length && !mentions.length && !spinner.pending && !pending ? " bot-start" : "")} {...fileDrop.target}>
      {fileDrop.elements}
      <AttachmentUploadRecovery busy={busy} attachedIds={[...drafts.current.values()].flatMap((draft) => draft.files).concat(attachments.items).map((item) => item.id)} />
      {editing && settings && (
        <BotSettings client={client} initial={settings} request={request} section={editing}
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
          data-tooltip={c.reset}
          aria-label={c.reset}
          disabled={busy || pending}
          onClick={() => void startTopic()}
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
          if (e.target instanceof Element && e.target.closest(".bot-dispatch summary, .br-toggle, .br-report-trigger")) {
            follow.current = false;
          }
        }}
        onScroll={(e) => {
          const el = e.currentTarget;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
        }}
      >
        {more && (items.length>0 || !feed.some(row=>row.sequence===thread)) && (
          <button disabled={busy} onClick={() => void older()}>
            {c.more}
          </button>
        )}
        {spinner.visible && <LoadingStatus layout="panel">{a.loading}</LoadingStatus>}
        {!spinner.pending && !items.length && !mentions.length && !pending && (
          <div className="bot-empty welcome-stage">
            <BotAvatar className="welcome-logo" avatar={profile?.avatar} />
            <h2>{profile?.name ?? "DogCodes"}</h2>
            <p>{c.hint}</p>
          </div>
        )}
        {conversation.map(item => {
          if ("operation" in item) return <MentionReply key={item.operation} job={item} client={client} origin={mentionScope}
            onChange={() => { if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight; }} />;
          const id = item.data.requestId;
          if (!id || !questions.has(id)) return render(item);
          if (item.event === "bot.reply") return null;
          if (item.event !== "bot.user") return render(item);
          const reply = replies.get(id);
          return (
            <Fragment key={item.sequence}>
              {render(item)}
              {reply ? render(reply) : waiting.has(id) && renderProgress(id)}
            </Fragment>
          );
        })}
        {pending && !waiting.size && lastTurn?.event !== "bot.reply" && renderProgress()}
        {!pending && lastTurn?.event === "bot.user" && items.includes(lastTurn) && <p>{c.interrupted}</p>}
      </div>
      {notice && <InlineError className="bot-notice">{notice}</InlineError>}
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
            {!!workflows.length && destination !== "" && (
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
            {workflow && !latest && target === undefined && workflow.status === "active" && (
              <button className="bot-parallel" type="button" disabled={busy} onClick={() => routeTo("")}>
                ＋ {c.parallel}
              </button>
            )}
            {workflow && destination !== "" && (
              <button className="bot-locate" type="button" onClick={() => locate(workflow.id)}>
                {anchors.has(workflow.id) ? run.locate : run.details}
              </button>
            )}
          </div>
          {(latest || target !== undefined) && (
            <div className="bot-routing">
              <label className="bot-topic">
                <span>{ended ? c.ended : destination === "" ? c.parallel : c.supplement}
                  {!ended && destination && active.length > 1 && " · " + requestLabel(questions.get(destination)!)}
                </span>
                {(latest || ended) && <BotIcon name="next" />}
                {(latest || ended) && <select aria-label={c.route} value={destination} disabled={busy}
                  onChange={event => routeTo(event.target.value)}>
                  {ended && <option disabled value={destination}>{c.ended}</option>}
                  {active.map(row => (
                    <option key={row.sequence} value={row.data.requestId}>
                      {c.supplement} · {requestLabel(row)}
                    </option>
                  ))}
                  <option value="">{c.parallel}</option>
                </select>}
              </label>
              {ended && <button type="button" disabled={busy} onClick={() => {
                const reply = replies.get(destination)?.data.response;
                const id = reply?.dispatch?.id ?? reply?.started;
                connect(id && byId.has(id) ? id : workflow?.id ?? null);
                input.current?.focus();
              }}>{c.retarget}</button>}
              {destination === "" && <button type="button" disabled={busy} onClick={() => setTarget(undefined)}>{a.dismiss}</button>}
              {destination && !ended && <button type="button" disabled={busy}
                onClick={() => routeTo("")}>＋ {c.parallel}</button>}
            </div>
          )}
          <ComposerForm context={{
              scope: mentionScope, bot: true, botId: botId ?? null, botName: profile?.name, botAfter: items.at(-1)?.sequence ?? 0, hasAttachments: attachments.items.length > 0, project: shownProject, projects, tasks, timeline: [], client,
              botMessages: items.filter(item=>item.event==="bot.user" || item.event==="bot.reply")
                .map(item=>({id:String(item.sequence),projectId:item.data.projectId,role:item.event === "bot.user" ? "user" : item.data.name, text:item.data.response?.text ?? item.data.text ?? ""})),
              agents: runtimes.options, current: profile?.executor ?? runtimes.automatic, start: () => void startTopic(),
              memory: () => setEditing("memory"),
            }}
            submit={(event, message) => { event.preventDefault(); void send(message); }}
            inputRef={input} draft={text} edit={setText} label={c.chat} placeholder={destination && !ended ? c.supplementHint : c.placeholder} disabled={busy}
            before={<>
              <AttachmentPreviews items={attachments.items} remove={attachments.remove} disabled={busy} />
              {attachments.error && <p className="error" role="alert">{attachments.error}</p>}
            </>}>
            <ComposerControls
              lang={resolvedLanguage}
              onAddAttachment={fileDrop.choose}
              attachDisabled={busy}
              permission={profile && (
                <BotPermissionPicker
                  profile={profile}
                  disabled={busy || pending}
                  choose={(next) => void saveProfile(next, c.permissionFailed)}
                />
              )}
              voiceInput={isTauri() ? <ComposerVoiceInput key={thread} disabled={busy} lang={resolvedLanguage} onTranscript={dictate} /> : undefined}
              send={{ waiting: attachments.pending > 0, disabled: busy || ended || !settings || runtimes.loading || attachments.pending > 0 || (!text.trim() && !attachments.items.length) }}
            >
              {profile && (
                <BotModelPicker
                  runtimes={runtimes}
                  profile={profile}
                  disabled={busy || pending}
                  edit={() => setEditing("main")}
                  choose={(next) => void saveProfile(next, c.runtimeUnavailable)}
                />
              )}
            </ComposerControls>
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
    </section>
    </>
  );
}
