import { useEffect, useRef, useState } from "react";
import type { CoreClient, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { ulid } from "ulid";
import { ComposerVoiceInput } from "../ComposerVoiceInput";
import { ConfirmDialog } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { providerLabel } from "../agentPresentation";
import { BotSettings, type Settings } from "./BotSettings";
import type { Preview, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import "./bot.css";

type Item = {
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
      error?: string;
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

export function chatControl(text: string): WorkflowControl | null {
  const input = text.trim().replace(/[。！!]+$/u, "");
  if (/^(?:请)?暂停(?:一下|当前工作流|工作流)?$|^pause$/i.test(input)) return { action: "pause" };
  if (/^(?:请)?(?:继续|恢复)(?:执行|当前工作流|工作流)?$|^resume$/i.test(input)) return { action: "resume" };
  if (/^(?:请)?取消(?:当前)?(?:工作流|任务|运行)$|^cancel workflow$/i.test(input)) return { action: "cancel" };
  const match = input.match(/^(?:请)?(?:重试|retry)\s*([a-zA-Z0-9_-]+)$/i);
  return match ? { action: "retry", nodeId: match[1]! } : null;
}

export function BotHome({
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
  plan,
  merge,
  editMemory,
  historyError,
}: {
  historyError: string;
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
  plan: (text: string, projectId: string, preview?: Preview) => void;
  merge: (rows: Workflow[]) => void;
  editMemory: (project: string) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage),
    a = assistantCopy(resolvedLanguage),
    detail = pickCopy(resolvedLanguage);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [editing, setEditing] = useState(false);
  const [items, setItems] = useState<Item[]>([]);
  const [more, setMore] = useState(false);
  const [pending, setPending] = useState(false);
  const [busy, setBusy] = useState(false);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [node, setNode] = useState("");
  const [refresh, reload] = useState(0);
  const [confirm, setConfirm] = useState<Decision | null>(null);
  const [reset, setReset] = useState(false);
  const [adjust, setAdjust] = useState(false);
  const [loading, setLoading] = useState(true);
  const spinner = useLoadingVisibility(loading);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const cursor = useRef(0);
  const workflow = workflows.find((w) => w.id === linked);
  const projectId = workflow?.plan.projectId ?? scope;
  const profile = settings?.profile;
  const sending = useRef<{ key: string; id: string } | null>(null);
  const canEdit = workflow && !["completed", "cancelled", "cancelling"].includes(workflow.status);
  const steps = canEdit
    ? workflow.plan.nodes.filter((n) => {
        const attempt = workflow.attempts[n.id]?.at(-1);
        if (!attempt) return true;
        const active = tasks?.find((t) => t.taskId === attempt.taskId)?.activePrimaryRun;
        return (
          !!active?.supportsSteering &&
          active.state === "running" &&
          active.runId === attempt.binding?.runId &&
          active.turnId === attempt.binding?.turnId
        );
      })
    : [];
  useEffect(() => {
    if (!canEdit) {
      setAdjust(false);
      setNode("");
    }
  }, [canEdit]);
  const target = steps.find((n) => n.id === node);
  function connect(id: string | null) {
    setNode("");
    setAdjust(false);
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
    void request<Settings>({ type: "bot", request: { action: "profile" } })
      .then((s) => {
        if (active) setSettings(s);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [request, refresh]);
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      let delay = 2400;
      try {
        const page = await request<Page>({ type: "bot", request: { action: "inbox", after: cursor.current } });
        if (!alive) return;
        if (!cursor.current) setMore(page.more);
        else if (page.more) delay = 0;
        cursor.current = page.cursor;
        add(page.items);
        setPending(page.pending);
        if (page.pending && delay) delay = 800;
      } catch (e) {
        if (alive) setError(String(e));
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
  }, [items, pending, editing]);
  async function older() {
    const panel = list.current;
    const height = panel?.scrollHeight ?? 0;
    setBusy(true);
    try {
      const page = await request<Page>({ type: "bot", request: { action: "inbox", before: items[0]?.sequence } });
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
  function decide(control: Decision["control"]) {
    if (!workflow) {
      setError(c.selectFlow);
      return;
    }
    if (control.action === "retry") {
      const attempt = workflow.attempts[control.nodeId]?.at(-1);
      if (
        !attempt ||
        !["unknown", "failed"].includes(attempt.phase.state) ||
        attempt.number >= workflow.plan.maxAttempts ||
        !["active", "needs_attention"].includes(workflow.status)
      ) {
        setError(c.changed);
        return;
      }
    }
    setConfirm({ flow: workflow, control });
  }
  async function apply() {
    if (!confirm) return;
    const { flow, control } = confirm;
    if (flow.version !== workflow?.version || flow.id !== workflow.id) {
      setError(c.changed);
      setConfirm(null);
      return;
    }
    setBusy(true);
    try {
      const next = await request<Workflow>(
        control.action === "instruct"
          ? { type: "bot", request: { ...control, id: flow.id, version: flow.version } }
          : { type: "control", id: flow.id, version: flow.version, control }
      );
      merge([next]);
      setText("");
      setAdjust(false);
      setNode("");
      follow.current = true;
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      setConfirm(null);
      reload((r) => r + 1);
    }
  }
  async function send() {
    const message = text.trim();
    if (!message || busy || pending || !settings) return;
    setError("");
    if (adjust) {
      if (!target) {
        setError(c.chooseStep);
        return;
      }
      decide({ action: "instruct", nodeId: target.id, text: message, requestId: commandId() });
      return;
    }
    const amendment = message.match(
      /^(?:请)?(?:给|向)\s*([a-zA-Z0-9_-]+)\s*(?:补充|追加)(?:要求)?[：:]\s*([\s\S]+)$/u
    );
    if (amendment) {
      if (!workflow) {
        setError(c.selectFlow);
        return;
      }
      const step = steps.find((s) => s.id === amendment[1]);
      if (!step) {
        setError(c.chooseStep);
        return;
      }
      decide({ action: "instruct", nodeId: step.id, text: amendment[2]!, requestId: commandId() });
      return;
    }
    const control = /^继续[。！!]*$/u.test(message) && workflow?.status !== "paused" ? null : chatControl(message);
    if (control) {
      decide(control);
      return;
    }
    setBusy(true);
    try {
      // Only the user's current message is routed. Questions, quotations,
      // prior model replies and incoming reports never enter this branch.
      if (
        !/^(?:请?记住|remember )/i.test(message) &&
        !/[？?`“”"\n]/u.test(message) &&
        /(?:claude|codex|gpt|gemini|克劳德|克洛德|双子座)/i.test(message) &&
        /调研|研究|调查|方案|提案|写计划|汇总|评选|修改|改代码|写代码|编码|开发|审查|审核|复审|评审|实现|review/i.test(
          message
        )
      ) {
        try {
          const draft = await request<Preview>({ type: "preview", text: message, projectId: projectId || null });
          if (draft.intent?.nodes?.length) {
            plan(message, projectId, draft);
            return;
          }
        } catch {
          if (/让|派给|然后|一起|并行|分别|各自/.test(message)) {
            plan(message, projectId);
            return;
          }
        }
      }
      const body = {
        action: "send",
        text: message,
        version: settings.version,
        projectId: projectId || null,
        workflowId: workflow?.id ?? null,
      };
      const key = JSON.stringify(body);
      if (sending.current?.key !== key) sending.current = { key, id: commandId() };
      await request({ type: "bot", request: { ...body, requestId: sending.current.id } });
      sending.current = null;
      setText("");
      setPending(true);
      follow.current = true;
      reload((r) => r + 1);
    } catch (e) {
      setError(c.notSent + " " + String(e));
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
  function render(item: Item) {
    const { event, data, sequence } = item;
    const flow = workflows.find((w) => w.id === data.workflowId);
    const project = projects.find((p) => p.projectId === (data.projectId ?? flow?.plan.projectId));
    const time = new Date(item.at).toLocaleTimeString(resolvedLanguage, { hour: "2-digit", minute: "2-digit" });
    const reply = data.response;
    const info = flow?.plan.nodes.find((n) => n.id === data.node);
    const label = event === "workflow.settled" ? data.result : event.split(".")[1];
    const notice = label && Object.hasOwn(c, label) ? c[label as keyof typeof c] : label;
    const done = data.node && data.node === flow?.plan.deliverable && data.result === "succeeded";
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
            {event === "bot.user" ? c.you : data.name} · {project?.displayName ?? c.noProject} · {time}
          </small>
          {data.text && <p>{data.text}</p>}
          {reply?.text && <MarkdownMessage text={reply.text} />}
          {reply?.error && <p role="alert">{reply.error === "not_saved" ? c.notSaved : c.unavailable}</p>}
          {reply?.saved && (
            <button onClick={() => editMemory(reply.saved!.projectId ?? "")}>
              {c.saved} · {reply.saved.projectId ? a.scoped : a.global}
            </button>
          )}
          {!!reply?.recalled?.length && (
            <button onClick={() => editMemory(data.projectId ?? "")}>
              {c.used} {reply.recalled.length} {c.items}
            </button>
          )}
        </article>
      );
    return (
      <article className="bot-event" key={sequence}>
        <small>
          {project?.displayName} · {flow?.plan.goal ?? data.workflowId} · {time}
        </small>
        <strong>
          {done ? c.final : notice}
          {data.node && " · " + data.node}
          {info && " · " + providerLabel(info.executor.providerId)}
        </strong>
        {data.reason && <p>{data.reason}</p>}
        {(data.instruction || data.text) && <p>{data.instruction ?? data.text}</p>}
        {data.excerpt && (
          <>
            <p>{data.excerpt}</p>
            {data.excerpt.endsWith("…") && <small>{c.limit}</small>}
          </>
        )}
        {flow && (
          <div>
            <button onClick={() => open(flow.id)}>{c.open}</button>
            <button aria-pressed={linked === flow.id} onClick={() => connect(flow.id)}>
              {c.ask}
            </button>
          </div>
        )}
      </article>
    );
  }
  const selected = confirm?.control;
  const title = selected?.action === "instruct" ? c.check : selected ? detail[selected.action] : c.control;
  if (editing && settings)
    return (
      <BotSettings
        client={client}
        initial={settings}
        request={request}
        onClose={(s) => {
          if (s) setSettings(s);
          setEditing(false);
          reload((r) => r + 1);
        }}
      />
    );
  return (
    <section className="bot-home">
      <header>
        <div>
          <h2>{profile?.name ?? c.chat}</h2>
          <small>
            {profile?.executor ? providerLabel(profile.executor.providerId) : c.automatic} ·{" "}
            {profile?.model ?? a.defaultModel}
          </small>
        </div>
        <button disabled={busy || pending} onClick={() => setReset(true)}>
          {c.reset}
        </button>
        <button disabled={!profile || busy || pending} onClick={() => setEditing(true)}>
          {c.settings}
        </button>
      </header>
      <div
        role="log"
        aria-label={c.chat}
        className="bot-log"
        ref={list}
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
        {!spinner.pending && !items.length && (
          <div className="bot-empty">
            <h3>{c.welcome}</h3>
            <p>{c.scope}</p>
            <p>{c.privacy}</p>
            <button disabled={busy} onClick={() => setText(a.example)}>
              {a.example}
            </button>
          </div>
        )}
        {items.map(render)}
        {pending ? (
          <LoadingStatus>{c.sending}</LoadingStatus>
        ) : (
          items.at(-1)?.event === "bot.user" && <p>{c.interrupted}</p>
        )}
      </div>
      {historyError && <div role="alert">{historyError}</div>}
      {error && (
        <div role="alert">
          {error}{" "}
          <button
            onClick={() => {
              setError("");
              reload((r) => r + 1);
            }}
          >
            {a.retry}
          </button>
        </div>
      )}
      <form
        className="bot-composer"
        onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        <div className="bot-selects">
          <select
            disabled={busy}
            aria-label={a.project}
            value={projectId}
            onChange={(e) => {
              connect(null);
              setScope(e.target.value);
            }}
          >
            <option value="">{c.noProject}</option>
            {projects.map((p) => (
              <option value={p.projectId} key={p.projectId}>
                {p.displayName} · {p.path}
              </option>
            ))}
          </select>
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
        </div>
        {workflow && (
          <div className="bot-tools">
            <button type="button" onClick={() => open(workflow.id)}>
              {c.open}
            </button>
            {canEdit && (
              <>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => decide({ action: workflow.status === "paused" ? "resume" : "pause" })}
                >
                  {workflow.status === "paused" ? detail.resume : detail.pause}
                </button>
                <button type="button" disabled={busy} onClick={() => decide({ action: "cancel" })}>
                  {detail.cancel}
                </button>
                <button type="button" disabled={busy} aria-pressed={adjust} onClick={() => setAdjust(!adjust)}>
                  {c.adjust}
                </button>
              </>
            )}
          </div>
        )}
        {adjust ? (
          <label>
            {c.step}
            <select aria-label={c.step} value={node} onChange={(e) => setNode(e.target.value)}>
              <option value="">{c.chooseStep}</option>
              {steps.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.id} · {detail.kind[n.kind]} · {providerLabel(n.executor.providerId)}
                </option>
              ))}
            </select>
          </label>
        ) : (
          canEdit && <small>{c.shortcut}</small>
        )}
        <textarea
          rows={3}
          placeholder={c.placeholder}
          value={text}
          aria-label={c.chat}
          disabled={busy}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void send();
            }
          }}
        />
        <div className="wf-actions">
          <button type="button" disabled={busy} onClick={() => plan(text, projectId)}>
            {c.plan}
          </button>
          <span className="composer-controls">
            <ComposerVoiceInput
              disabled={busy}
              lang={resolvedLanguage}
              onTranscript={(s) => setText((t) => (t ? t + " " + s : s))}
            />
          </span>
          <button
            className="wf-primary"
            disabled={busy || pending || !settings || !text.trim() || (adjust && !target)}
          >
            {adjust ? c.adjust : c.send}
          </button>
        </div>
      </form>
      {confirm && selected && (
        <ConfirmDialog
          title={title}
          confirmLabel={c.go}
          busy={busy}
          disabled={confirm.flow.version !== workflow?.version}
          onCancel={() => setConfirm(null)}
          onConfirm={() => void apply()}
          tone={selected.action === "cancel" ? "danger" : "primary"}
        >
          <p>
            {confirm.flow.plan.goal}
            {"nodeId" in selected ? " · " + selected.nodeId : ""}
          </p>
          {confirm.flow.version !== workflow?.version ? (
            <p role="alert">{c.changed}</p>
          ) : selected.action === "instruct" ? (
            <>
              <p>{selected.text}</p>
              <p>{confirm.flow.attempts[selected.nodeId]?.length ? c.live : c.later}</p>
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
