import { useEffect, useRef, useState } from "react";
import type { CoreClient, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { ulid } from "ulid";
import { BotTools, BotIcon, botLogo } from "./BotNavigation";
import { ProjectPicker } from "../ProjectPicker";
import { ComposerInput } from "../ComposerInput";
import { ComposerVoiceInput } from "../ComposerVoiceInput";
import { ConfirmDialog } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { BotSettings, type Settings } from "./BotSettings";
import type { Plan, Workflow, WorkflowControl, WorkflowRequest } from "./types";
import { useProjectHint, type ProjectHint } from "./useProjectHint";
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
      dispatch?: { id: string; plan: Plan };
      started?: string;
      agent?: string;
      model?: string;
      mention?: string;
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
  merge,
  editMemory,
  historyError,
  tools,
  onName,
  onOpenFolder,
  page,
  text,
  setText,
}: {
  tools?: HTMLElement | null;
  onName?: (name: string) => void;
  onOpenFolder?: () => void;
  page?: number;
  text: string;
  setText: React.Dispatch<React.SetStateAction<string>>;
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
  const input = useRef<HTMLTextAreaElement>(null);
  const [unresolved, setUnresolved] = useState<{
    message: string;
    mention: string;
    project: ProjectHint["project"];
  } | null>(null);
  const [override, setOverride] = useState<string | null>(null);
  useEffect(() => {
    setEditing(false);
  }, [page]);
  useEffect(() => {
    setOverride(null);
    setUnresolved(null);
  }, [text]);
  const [error, setError] = useState("");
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
  const detected = useProjectHint(override === text.trim() ? "" : text, request);
  const resolved =
    detected?.project.match === "unique" ? projects.find((p) => p.projectId === detected.project.ids[0]) : undefined;
  const shownProject = detected || unresolved ? resolved : projects.find((p) => p.projectId === projectId);
  const profile = settings?.profile;
  useEffect(() => {
    if (profile?.name) onName?.(profile.name);
  }, [profile?.name, onName]);
  const choose = (id: string) => {
    connect(null);
    setScope(id);
    setUnresolved(null);
    setOverride(id ? text.trim() : null);
    input.current?.focus();
  };
  const fill = (message: string) => {
    setText(message);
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
      // The Bot interprets the message in one turn. Local hints only scope
      // context. No browser keyword gate or separate planning request.
      let destination = projectId;
      if (
        override !== message &&
        !/^(?:请?记住|remember )/i.test(message) &&
        /项目|的|^(?:请)?(?:帮我)?(?:在|给|为)/.test(message)
      ) {
        const found = await request<ProjectHint | null>({
          type: "resolve_project",
          text: message,
        });
        if (found?.mention) {
          const match = found.project.ids[0];
          if (found.project.match === "missing") {
            // A free-form clause can look like a name. Let the model
            // extract it, without attaching an unrelated prior scope.
            destination = "";
          } else if (found.project.match !== "unique" || !match || !projects.some((p) => p.projectId === match)) {
            setUnresolved({ ...found, message });
            return;
          } else destination = match;
          if (destination !== projectId) {
            connect(null);
            setScope(destination);
          }
        }
      }
      const body = {
        action: "send",
        text: message,
        version: settings.version,
        projectId: destination || null,
        workflowId: workflow?.plan.projectId === destination ? workflow.id : null,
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
  async function authorize(dispatch: { id: string; plan: Plan }) {
    if (busy || pending) return;
    setBusy(true);
    setError("");
    try {
      const started = await request<Workflow>({ type: "start", ...dispatch });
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
  function renderDispatch(item: Item, dispatch: { id: string; plan: Plan }) {
    const { id, plan } = dispatch;
    const started = workflows.some((w) => w.id === id);
    const target = projects.find((p) => p.projectId === plan.projectId);
    const active = item === lastTurn && !started;
    const write = plan.nodes.some((n) => n.access === "write");
    const supervised = plan.nodes.some((n) => n.access === "supervised");
    return (
      <div className="bot-dispatch">
        <strong>{plan.goal}</strong>
        <small>
          {target?.displayName} · {target?.targetId ?? a.dev} · {target?.path}
          {!!plan.additionalDeliverables?.length && " · " + c.independent}
        </small>
        {plan.nodes.map((step) => (
          <div className="bot-assignment" key={step.id}>
            <AgentIcon providerId={step.executor.providerId} size="small" />
            <span>
              <b>{providerLabel(step.executor.providerId)}</b> {step.model} · {detail.accessLabel[step.access]}
              <br />
              {step.instruction}
            </span>
          </div>
        ))}
        {started ? (
          <button type="button" onClick={() => open(id)}>
            {c.open}
          </button>
        ) : active ? (
          <>
            {write && <p>{c.editPermission}</p>}
            {supervised && <p>{a.privacy}</p>}
            <button
              className="wf-primary"
              type="button"
              disabled={busy || pending || !target}
              onClick={() => void authorize(dispatch)}
            >
              {write ? c.allowEdit : c.allow}
            </button>
          </>
        ) : (
          <small>{c.expired}</small>
        )}
      </div>
    );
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
    const done =
      data.node &&
      flow?.status === "completed" &&
      (data.node === flow.plan.deliverable || flow.plan.additionalDeliverables?.includes(data.node)) &&
      data.result === "succeeded";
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
          {reply?.dispatch && renderDispatch(item, reply.dispatch)}
          {reply?.started && (
            <button onClick={() => open(reply.started!)}>
              {c.started} · {c.open}
            </button>
          )}
          {reply?.error && (
            <p role="alert">
              {reply.error === "not_saved"
                ? c.notSaved
                : reply.error === "project_required"
                ? [reply.mention, c.projectRequired].filter(Boolean).join(" · ")
                : reply.error === "agent_required"
                ? [reply.agent, reply.model, c.agentRequired].filter(Boolean).join(" · ")
                : reply.error === "invalid_dispatch"
                ? c.invalidDispatch
                : c.unavailable}
            </p>
          )}
          {reply?.error && lastTurn === item && (
            <button
              type="button"
              onClick={() => {
                const msg = items.find((row) => row.event === "bot.user" && row.data.requestId === data.requestId);
                if (msg?.data.text) fill(msg.data.text);
              }}
            >
              {c.revise}
            </button>
          )}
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
    <section className={"bot-home" + (!items.length && !spinner.pending && !pending ? " bot-start" : "")}>
      <BotTools target={tools}>
        <button
          className="bot-plain"
          type="button"
          data-tooltip={c.settings}
          aria-label={c.settings}
          disabled={!profile || busy || pending}
          onClick={() => setEditing(true)}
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
            <img className="welcome-logo" src={botLogo} alt="" />
            <h2>{c.welcome}</h2>
            <p>{c.hint}</p>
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
      <div className="bot-dock">
        {unresolved && (
          <div role="status" className="bot-uncertain">
            <strong>{unresolved.mention}</strong> ·{" "}
            {unresolved.project.match === "missing"
              ? c.missing
              : unresolved.project.match === "ambiguous"
              ? c.ambiguous
              : c.suggestions}
            {projects
              .filter((p) => unresolved.project.ids.includes(p.projectId))
              .map((p) => (
                <button type="button" key={p.projectId} onClick={() => choose(p.projectId)}>
                  {p.displayName} · {p.targetId ?? a.dev} · {p.path}
                </button>
              ))}
          </div>
        )}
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
            {resolved && (
              <small className="bot-recognized" role="status">
                {c.matched} · {detected?.mention}
              </small>
            )}
            {!!workflows.length && (!detected || resolved?.projectId === projectId) && (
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
          </div>
          <form
            className="bot-composer composer"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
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
                  </>
                )}
              </div>
            )}
            <ComposerInput
              inputRef={input}
              draft={text}
              setDraft={setText}
              label={c.chat}
              placeholder={c.placeholder}
              disabled={busy}
            />
            <footer className="composer-controls">
              <button
                className="bot-mode bot-model"
                type="button"
                disabled={!profile || busy || pending}
                data-tooltip={c.settings}
                onClick={() => setEditing(true)}
              >
                {profile?.model ?? (profile?.executor ? providerLabel(profile.executor.providerId) : a.defaultModel)}
              </button>
              <span className="spacer" />
              <button
                type="button"
                className="bot-info"
                aria-label={c.help}
                data-tooltip={c.scope + " " + c.privacy}
                onClick={() => setEditing(true)}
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
                disabled={busy || pending || !settings || !text.trim()}
              >
                <svg viewBox="0 0 20 20" aria-hidden="true">
                  <path d="M10 16V4m-5 5 5-5 5 5" />
                </svg>
              </button>
            </footer>
          </form>
        </div>
      </div>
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
