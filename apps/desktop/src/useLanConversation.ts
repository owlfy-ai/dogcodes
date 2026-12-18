import { useEffect, useRef, useState } from "react";
import type { ExecutorRef, ModelCatalog, RunId, TaskSummary, TimelineItem, TurnId } from "@dogcodes/protocol";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { lanCall, lanError, type LanTurn } from "./lanApi";
import { lanSummary, lanTaskId, useLan, type LanProject } from "./LanProjects";
import type { LanCopy } from "./i18n/lan";

type Preview = { chat: boolean; asking: boolean; agents: string[] };
type Conversation = {
  task: string; version: number; title: string; provider: string; running: boolean;
  active?: { run: RunId; turn: TurnId; started: string; provider: string };
  waiting: boolean; failed: boolean; truncated: boolean; messages: TimelineItem[];
};
type Choice = { provider: string; model?: string; thinking?: string };
const executor = (providerId: string): ExecutorRef => ({ providerId, installationId: null });
const emptyCatalog = { models: [], defaultModel: null };

function useRemoteModels(project: LanProject, provider: string, enabled: boolean) {
  const [revision, reload] = useState(0);
  const [models, setModels] = useState<{ provider: string; catalog: ModelCatalog; failed: boolean }>();
  useEffect(() => {
    if (!enabled || !provider) return;
    let stopped = false;
    setModels(undefined);
    void lanCall<{ Models: ModelCatalog }>({ type: "models", project: project.id, key: project.key, provider })
      .then(({ Models }) => { if (!stopped) setModels({ provider, catalog: Models, failed: false }); })
      .catch(() => { if (!stopped) setModels({ provider, catalog: emptyCatalog, failed: true }); });
    return () => { stopped = true; };
  }, [project.id, project.key, provider, enabled, revision]);
  const result = provider === models?.provider ? models : undefined;
  return { catalog: result?.catalog ?? emptyCatalog, loading: !!provider && enabled && !result,
    failed: result?.failed, retry: () => reload(n => n + 1) };
}

// The view owns no transport. Keep native project and task IDs on the wire,
// and use the host-qualified IDs only for the shared React components.
export function useLanConversation(project: LanProject, copy: LanCopy) {
  const lan = useLan()!;
  const host = lan.catalogs.get(project.key);
  const current = host?.projects.find(p => p.id === project.id);
  const link = lan.status?.enabled ? lan.status.links.find(l => l.key === project.key) : undefined;
  const linked = !!link;
  const offline = linked && host?.error === "Network";
  const missing = !linked || (!!host && !current && !offline);
  const id = project.task?.id;
  const row = lan.histories.get(project.key)?.find(t => t.id === id && t.project === project.id);
  const [preview, setPreview] = useState<Preview>();
  const [conversation, setConversation] = useState<Conversation>();
  const scope = JSON.stringify([project.key, link?.revision, project.id, project.version, id]);
  const [draft, setDraft] = useState(() => lan.drafts.get(scope)?.text ?? "");
  const [choice, setChoice] = useState<Choice | undefined>(() => lan.drafts.get(scope)?.choice);
  const [failure, setFailure] = useState("");
  const [readError, setReadError] = useState("");
  const [syncing, setSyncing] = useState(false);
  const [sending, setSending] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [retry, setRetry] = useState<LanTurn | undefined>(() => lan.drafts.get(scope)?.retry);
  useEffect(() => {
    if (draft || choice) lan.drafts.set(scope, { text: draft, choice, retry });
    else lan.drafts.delete(scope);
  }, [scope, draft, choice, retry, lan.drafts]);
  const [asking, setAsking] = useState(false);
  const [asked, setAsked] = useState(false);
  const [revision, reload] = useState(0);
  const flight = useRef(false);
  const mounted = useRef(false);
  const refresh = () => reload(n => n + 1);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  useEffect(() => {
    if (!current || !linked) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const { Project: result } = await lanCall<{ Project: Preview }>({ type: "read", project: project.id, key: project.key });
        if (stopped) return;
        setPreview(result);
        if (!result.chat) setConversation(undefined);
        if (result.chat) {
          if (asked) lan.refreshHistory();
          setAsked(false);
        } else if (result.asking) {
          setAsked(true);
          timer = setTimeout(poll, 2000);
        } else if (asked) {
          setFailure("Rejected");
          setAsked(false);
        }
      } catch (e) {
        if (stopped) return;
        setPreview(undefined);
        setFailure(String(e));
      }
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [project.key, project.id, !!current, current?.allowed, linked, asked, revision]);

  const allowed = !!preview?.chat && !missing;
  useEffect(() => {
    if (!allowed || !id || sending || offline || cancelling) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll(task: string) {
      try {
        const { Conversation: state } = await lanCall<{ Conversation: Conversation }>({ type: "conversation", project: project.id, key: project.key, task });
        if (stopped) return;
        if (state.task !== task) throw "Denied";
        setReadError("");
        setConversation(state);
        setSyncing(false);
        // A single subscription per open task. Re-read the canonical timeline
        // after reconnect or a missed event, never append untrusted event data.
        const changed = await lan.runtime?.call<boolean>("wait", state.version).catch(() => false);
        if (stopped) return;
        timer = setTimeout(() => void poll(task), changed ? 140 : state.running ? 1200 : 6000);
      } catch (e) {
        if (stopped) return;
        if (String(e) !== "Network") setConversation(undefined);
        else timer = setTimeout(() => void poll(task), 3000);
        setSyncing(false);
        setReadError(String(e));
      }
    }
    void poll(id);
    return () => { stopped = true; clearTimeout(timer); };
  }, [allowed, id, project.id, project.key, row?.version, row?.running, revision, sending, cancelling, offline]);

  async function request() {
    setAsking(true);
    setFailure("");
    try {
      await lanCall({ type: "ask", key: project.key, project: project.id, version: project.version });
      setAsked(true);
    } catch (e) { setFailure(String(e)); }
    finally { setAsking(false); }
  }

  const agents = enabledAgents(preview?.agents ?? [], p => p, useAgentPreferences());
  const previous = choice?.provider ?? conversation?.provider ?? row?.provider;
  const provider = previous && agents.includes(previous) ? previous : agents[0] ?? "";
  const active = conversation?.active;
  const task: TaskSummary = {
    taskId: lanTaskId(project.key, id ?? "draft"), projectId: lanSummary(project).projectId,
    title: conversation?.title ?? row?.title ?? project.name, streamVersion: conversation?.version ?? 0,
    preferredExecutor: executor(provider), activePrimaryRun: active ? { runId: active.run, turnId: active.turn,
      executor: executor(active.provider), state: "running", startedAt: active.started } : null,
  };
  const models = useRemoteModels(project, provider, allowed && !offline);
  const tooLong = new TextEncoder().encode(draft).length > 12000;
  const blocked = !allowed || !!offline || sending || syncing || cancelling || tooLong || !provider
    || (!!id && (!conversation || !!readError || conversation.running));
  async function send() {
    if (blocked || !draft.trim() || flight.current) return;
    flight.current = true;
    setSending(true);
    setFailure("");
    const turn: LanTurn = retry ?? {
      operation: crypto.randomUUID(), project: project.id, version: project.version, task: id,
      expected: conversation?.version, provider, prompt: draft.trim(),
      ...(choice?.provider === provider && choice.model ? { model: choice.model, thinking: choice.thinking } : {}),
    };
    try {
      const { Sent } = await lanCall<{ Sent: { task: string } }>({ type: "send", key: project.key, turn });
      lan.refreshHistory();
      lan.drafts.delete(scope);
      if (!id && choice) {
        const next = JSON.stringify([project.key, link?.revision, project.id, project.version, Sent.task]);
        lan.drafts.set(next, { text: "", choice });
      }
      if (!mounted.current) return;
      setRetry(undefined);
      setDraft("");
      if (!id) lan.open({ ...project, task: { id: Sent.task, title: turn.prompt.slice(0, 72),
        project: project.id, provider, version: 1, running: true } });
      else { setSyncing(true); refresh(); }
    } catch (e) {
      setFailure(String(e));
      if (String(e) === "Network") lan.drafts.set(scope, { text: draft, choice, retry: turn });
      setRetry(String(e) === "Network" ? turn : undefined);
    } finally { flight.current = false; setSending(false); }
  }

  async function cancel() {
    if (!id || !active || !allowed || cancelling || offline) return;
    setCancelling(true);
    try {
      await lanCall({ type: "cancel", key: project.key, project: project.id, task: id, run: active.run });
      lan.refreshHistory();
    } catch (e) { setFailure(String(e)); }
    finally { setCancelling(false); }
  }

  const error = missing ? copy.errors.Denied : offline ? copy.errors.Network : retry ? copy.retryNote
    : tooLong ? copy.tooLong : failure || readError ? lanError(copy, failure || readError)
    : allowed && !provider ? copy.noAgents : conversation?.failed ? copy.failedTurn : "";
  return { missing, offline, preview, allowed, conversation, task, agents, provider, models, draft, error,
    blocked, sending, syncing, cancelling, asked, asking, request, send, cancel, choice, retry,
    refresh: () => { setFailure(""); setReadError(""); refresh(); },
    select: (next: ExecutorRef, model?: string, thinking?: string | null) => {
      setChoice({ provider: next.providerId, model, thinking: thinking ?? undefined }); setRetry(undefined);
    },
    edit: (value: string) => { setDraft(value); setRetry(undefined); setFailure(""); } };
}
