import { moveJobs } from "./composer/mentionJobs";
import { attachmentMime, exceedsAttachmentLimit, useAttachments } from "./attachments";
import { discardSentDraft } from "./composer/draftStorage";
import { uploadFiles } from "./lanAttachments";
import { translate as t } from "./i18n";
import { useEffect, useRef, useState } from "react";
import type { ExecutorRef, ModelCatalog, PendingApproval, QuestionAnswer, QuotaSnapshot, RunId, TaskSummary, TimelineItem, TurnId } from "@dogcodes/protocol";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { lanCall, lanError, type LanTurn } from "./lanApi";
import { lanSummary, lanTaskId, useLan, type LanProject } from "./LanProjects";
import type { LanCopy } from "./i18n/lan";

type Preview = { chat: boolean; asking: boolean; agents: string[] };
type Conversation = {
  task: string; version: number; title: string; provider: string; running: boolean;
  active?: { run: RunId; turn: TurnId; started: string; provider: string };
  before?: string; approvals?: PendingApproval[];
  waiting: boolean; failed: boolean; truncated: boolean; messages: TimelineItem[];
};
type Choice = { provider: string; model?: string; thinking?: string };
const executor = (providerId: string): ExecutorRef => ({ providerId, installationId: null });
const emptyCatalog = { models: [], defaultModel: null };

// Each installation can have a slow or unavailable quota source. Publish
// each reading independently and keep the menu usable while others load.
function useHostQuotas(project: LanProject, agents: string[], enabled: boolean, running: boolean) {
  const [quotas, setQuotas] = useState(new Map<string, QuotaSnapshot>());
  const refresh = useRef<() => void>(() => {});
  const providers = JSON.stringify(agents);
  const task = project.task?.id;
  useEffect(() => {
    if (!enabled) { setQuotas(new Map()); return; }
    let stopped = false;
    const pending = new Set<string>();
    const last = new Map<string, number>();
    const publish = (provider: string, quota?: QuotaSnapshot | null) => {
      if (stopped) return;
      setQuotas(previous => {
        if (quota) return new Map(previous).set(provider, quota);
        if (!previous.has(provider)) return previous;
        const next = new Map(previous);
        next.delete(provider);
        return next;
      });
    };
    const load = () => {
      for (const provider of JSON.parse(providers) as string[]) {
        if (pending.has(provider) || Date.now() - (last.get(provider) ?? -Infinity) < 15000) continue;
        pending.add(provider);
        void lanCall<{ Quota: QuotaSnapshot | null }>({ type: "quota", key: project.key, project: project.id, provider, task })
          .then(({ Quota }) => publish(provider, Quota))
          .catch(() => publish(provider))
          .finally(() => { pending.delete(provider); last.set(provider, Date.now()); });
      }
    };
    refresh.current = load;
    load();
    const timer = setInterval(load, 60000);
    return () => { stopped = true; clearInterval(timer); refresh.current = () => {}; };
  }, [project.key, project.id, providers, enabled, task, running]);
  return { quotas, refreshQuota: () => refresh.current() };
}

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
  const files = useAttachments(undefined, lan.drafts.get(scope)?.files);
  const [responding, setResponding] = useState<string>();
  const [paging, setPaging] = useState(false);
  const [draft, setDraft] = useState(() => lan.drafts.get(scope)?.text ?? "");
  const [choice, setChoice] = useState<Choice | undefined>(() => lan.drafts.get(scope)?.choice);
  const [failure, setFailure] = useState("");
  const [readError, setReadError] = useState("");
  const [syncing, setSyncing] = useState(false);
  const [sending, setSending] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [retry, setRetry] = useState<LanTurn | undefined>(() => lan.drafts.get(scope)?.retry);
  useEffect(() => {
    if (draft || choice || files.items.length) lan.drafts.set(scope, { text: draft, choice, retry, files: files.items });
    else lan.drafts.delete(scope);
  }, [scope, draft, choice, retry, lan.drafts, files.items]);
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
        setFailure(old => old === "Network" ? "" : old);
        if (!result.chat) setConversation(undefined);
        if (result.chat) {
          if (asked) lan.refreshHistory();
          setAsked(false);
          // The owner can connect or disconnect an SSH target while this view stays open.
          if (project.target) timer = setTimeout(poll, result.agents.length ? 30000 : 5000);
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
        if (String(e) === "Network") timer = setTimeout(poll, 3000);
      }
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [project.key, project.id, !!current, current?.allowed, linked, asked, revision, project.target, offline]);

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
        setConversation(old => {
          if (!old || !state.before) return state;
          const index = old.messages.findIndex(m => m.itemId === state.before);
          if (index <= 0) return state;
          return { ...state, before: old.before, messages: [...old.messages.slice(0, index), ...state.messages] };
        });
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

  async function loadOlder() {
    const before = conversation?.before;
    if (!id || !before || paging || !allowed) return;
    setPaging(true);
    try {
      const { Conversation: page } = await lanCall<{ Conversation: Conversation }>({ type: "conversation", project: project.id, key: project.key, task: id, before });
      if (page.task !== id || page.before === before) throw "Denied";
      setConversation(current => current?.before === before
        ? { ...current, before: page.before, messages: [...page.messages, ...current.messages] } : current);
    } catch (e) { setFailure(String(e)); }
    finally { setPaging(false); }
  }

  async function answer(approval: PendingApproval, optionId: string, value?: QuestionAnswer) {
    if (!lan.runtime || !allowed || !conversation || !id || responding || offline || flight.current) return;
    flight.current = true;
    setResponding(approval.approvalId);
    setFailure("");
    try {
      await lan.runtime.call("answer", { expected: conversation.version, response: { taskId: id,
        approvalId: approval.approvalId, turnId: approval.turnId, requestedAtSequence: approval.requestedAtSequence, optionId, answer: value } });
      setConversation(current => current && ({ ...current, approvals: current.approvals?.filter(a => a.requestedAtSequence !== approval.requestedAtSequence) }));
    } catch (e) { setFailure(e instanceof Error ? e.message : String(e)); }
    finally { flight.current = false; setResponding(undefined); refresh(); }
  }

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
  const previous = choice?.provider ?? conversation?.provider ?? row?.provider ?? project.task?.provider;
  const provider = previous && agents.includes(previous) ? previous : agents[0] ?? "";
  const active = conversation?.active;
  const task: TaskSummary = {
    taskId: lanTaskId(project.key, id ?? "draft"), projectId: lanSummary(project).projectId,
    title: conversation?.title ?? row?.title ?? project.name, streamVersion: conversation?.version ?? 0,
    preferredExecutor: executor(provider), activePrimaryRun: active ? { runId: active.run, turnId: active.turn,
      executor: executor(active.provider), state: "running", startedAt: active.started } : null,
  };
  const models = useRemoteModels(project, provider, allowed && !offline);
  const quota = useHostQuotas(project, agents, allowed && !offline, !!active);
  const tooLong = new TextEncoder().encode(draft).length > 12000;
  const overLimit = exceedsAttachmentLimit(files.items);
  const blocked = overLimit || !allowed || !!offline || sending || syncing || cancelling || tooLong || !provider
    || (!!id && (!conversation || !!readError || conversation.running));
  // A delayed acknowledgment is ambiguous. Reconcile against the owner's
  // durable, fingerprint-checked receipt without creating a task or a turn.
  useEffect(() => {
    if (!retry || !allowed || sending || offline) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function check(turn: LanTurn) {
      try {
        const receipt = await lanCall<"Unconfirmed" | { Sent: { task: string } }>({ type: "send", key: project.key, turn, check: true });
        if (stopped || flight.current || receipt === "Unconfirmed") return;
        lan.drafts.delete(scope);
        discardSentDraft(scope, draft);
        lan.refreshHistory();
        setFailure(""); setRetry(undefined); setDraft(""); files.clear();
        if (!id) moveJobs(scope, JSON.stringify([project.key, link?.revision, project.id, project.version, receipt.Sent.task]));
        if (!id) lan.open({ ...project, task: { id: receipt.Sent.task, title: turn.prompt.slice(0, 72),
          project: project.id, provider: turn.provider, version: 1, running: true } });
        else { setChoice(old => old?.provider === turn.provider ? old : undefined); refresh(); }
      } catch (cause) {
        if (!stopped && String(cause) === "Network") timer = setTimeout(() => void check(turn), 5000);
      }
    }
    timer = setTimeout(() => void check(retry), 1500);
    return () => { stopped = true; clearTimeout(timer); };
  }, [retry, sending, offline, allowed, scope]);

  async function send(composed?: string, handoff?: string) {
    if (handoff && (!agents.includes(handoff) || (retry && (retry.provider !== handoff || retry.prompt !== composed)) || active)) { setFailure("Denied"); return; }
    if (blocked || (!draft.trim() && !files.items.length) || files.pending || flight.current) return;
    flight.current = true;
    setSending(true);
    setFailure("");
    const turn: LanTurn = retry ?? {
      operation: crypto.randomUUID(), project: project.id, version: project.version, task: id,
      expected: conversation?.version, provider: handoff ?? provider, prompt: composed ?? (draft.trim() || t("app.attachment")),
      ...(!handoff && choice?.provider === provider && choice.model ? { model: choice.model, thinking: choice.thinking } : {}),
    };
    try {
      if (files.items.length && !turn.attachments) turn.attachments = await uploadFiles(project, files.items, attachmentMime);
      const { Sent } = await lanCall<{ Sent: { task: string } }>({ type: "send", key: project.key, turn });
      lan.refreshHistory();
      lan.drafts.delete(scope);
      discardSentDraft(scope, draft);
      if (!id) moveJobs(scope, JSON.stringify([project.key, link?.revision, project.id, project.version, Sent.task]));
      if (!id && choice?.provider === turn.provider) {
        const next = JSON.stringify([project.key, link?.revision, project.id, project.version, Sent.task]);
        lan.drafts.set(next, { text: "", choice });
      }
      if (!mounted.current) return;
      setRetry(undefined);
      files.clear();
      setDraft("");
      if (!id) lan.open({ ...project, task: { id: Sent.task, title: turn.prompt.slice(0, 72),
        project: project.id, provider: turn.provider, version: 1, running: true } });
      else { setChoice(old => old?.provider === turn.provider ? old : undefined); setSyncing(true); refresh(); }
    } catch (e) {
      setFailure(String(e));
      if (String(e) === "Network") lan.drafts.set(scope, { text: draft, choice, files: files.items, retry: turn });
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
    : overLimit ? t("attachments.limit") : tooLong ? copy.tooLong : failure || readError ? lanError(copy, failure || readError)
    : allowed && !provider ? copy.noAgents : conversation?.failed ? copy.failedTurn : "";
  return { ...quota, files, responding, answer, paging, loadOlder,
    addFiles: (items: File[]) => { if (!sending && items.length) { setRetry(undefined); void files.add(items); } },
    removeFile: (file: string) => { setRetry(undefined); files.remove(file); },
    scope, missing, offline, preview, allowed, conversation, task, agents, provider, models, draft, error,
    blocked, sending, syncing, cancelling, asked, asking, request, send, cancel, choice, retry,
    refresh: () => { setFailure(""); setReadError(""); refresh(); },
    select: (next: ExecutorRef, model?: string, thinking?: string | null) => {
      setChoice({ provider: next.providerId, model, thinking: thinking ?? undefined }); setRetry(undefined);
    },
    edit: (value: string) => { setDraft(value); setRetry(undefined); setFailure(""); } };
}
