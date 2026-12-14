import { useCallback, useEffect, useRef, useState } from "react";
import type { CoreClient, ExecutorRef, ProjectSummary, TaskSummary } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { ComposerVoiceInput } from "../ComposerVoiceInput";
import { LoadingStatus } from "../LoadingStatus";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { WorkflowDetail } from "./WorkflowDetail";
import { ulid } from "ulid";
import { Planner } from "./Planner";
import { providerLabel } from "../agentPresentation";
import { NodeEditor } from "./NodeEditor";
import { MemoryPanel } from "./MemoryPanel";
import type {
  IntentNode,
  NodeKind,
  MemoryEntry,
  Plan,
  Preview,
  Workflow,
  WorkflowNode,
  WorkflowRequest,
} from "./types";
import "./assistant.css";
import { BotHome } from "./BotHome";
import { botCopy } from "../i18n/bot";

export function WorkflowAssistant({
  client,
  projects,
  current,
  tasks,
  onOpenTask,
}: {
  client: CoreClient;
  projects: ProjectSummary[];
  tasks?: TaskSummary[];
  current: ProjectSummary | null;
  onOpenTask: (id: string) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const labels = pickCopy(resolvedLanguage);
  const request: WorkflowRequest = useCallback(
    <T,>(call: Record<string, unknown>) => client.workflow!<T>(call),
    [client]
  );
  const [history, setHistory] = useState<Workflow[]>([]);
  const [planner, setPlanner] = useState(false);
  const [id, setId] = useState<string | null>(() => {
    try {
      return sessionStorage.getItem("dogcodes.workflow.return");
    } catch {
      return null;
    }
  });
  const [home, setHome] = useState(!id);
  useEffect(() => {
    try {
      sessionStorage.removeItem("dogcodes.workflow.return");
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
    setPreview(null);
  }
  function chat(link: string | null) {
    setLinked(link);
    setId(null);
    setHome(true);
    setMemory(false);
    setError("");
    setPreview(null);
  }
  const [text, setText] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [projectId, selectProject] = useState<string>(current?.projectId ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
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
  }, [selected?.id, preview?.id, memory]);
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
    if (home) return;
    setNotes([]);
    void refreshNotes().catch((e) => setError(String(e)));
    return () => {
      noteRead.current++;
    };
  }, [refreshNotes, home]);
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
  function newFlow() {
    setHome(false);
    setPlanner(false);
    setMemory(false);
    setId(null);
    setPreview(null);
    setError("");
    setText("");
  }
  function manual() {
    setError("");
    setPreview({
      id: "wfl_" + ulid(),
      project: { match: "missing", ids: [] },
      intent: {
        projectMention: null,
        goal: text.trim(),
        nodes: [{ id: "n1", kind: "research", agent: "choose", instruction: "", inputs: [] }],
      },
    });
  }
  async function parse(executor?: ExecutorRef, model?: string | null, allowWrite = false) {
    setError("");
    setBusy(true);
    try {
      const draft = await request<Preview>(
        executor
          ? { type: "propose", text, executor, model, allowWrite }
          : { type: "preview", text, projectId: projectId || null }
      );
      selectProject(draft.project.match === "unique" ? draft.project.ids[0] ?? "" : "");
      setPreview(draft);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const candidates =
    preview && ["ambiguous", "unique"].includes(preview.project.match)
      ? projects.filter((p) => preview.project.ids.includes(p.projectId))
      : projects;
  return (
    <section className="wf-assistant">
      <aside className="wf-history">
        <button className="bot-nav" aria-pressed={home} disabled={busy} onClick={() => chat(id ?? linked)}>
          {botCopy(resolvedLanguage).chat}
        </button>
        <button className="wf-new" disabled={busy} onClick={newFlow}>
          ＋ {c.newFlow}
        </button>
        <button
          disabled={busy}
          aria-pressed={memory}
          onClick={() => {
            if (home) selectProject(history.find((w) => w.id === linked)?.plan.projectId ?? scope);
            else if (selected) selectProject(selected.plan.projectId);
            newFlow();
            setMemory(true);
          }}
        >
          {c.memory}
        </button>
        <h3>{c.history}</h3>
        {!history.length && <p>{c.empty}</p>}
        {history.map((w) => (
          <button key={w.id} disabled={busy} aria-pressed={w.id === id} onClick={() => openWorkflow(w.id)}>
            <strong>{w.plan.goal}</strong>
            <small>
              {projects.find((p) => p.projectId === w.plan.projectId)?.displayName} · {labels.statusLabel[w.status]}
            </small>
          </button>
        ))}
      </aside>
      {home ? (
        <BotHome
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
          historyError={historyError}
          plan={(message, scope, draft) => {
            newFlow();
            setText(message);
            selectProject(draft ? (draft.project.match === "unique" ? draft.project.ids[0] ?? "" : "") : scope);
            setPreview(draft ?? null);
          }}
          editMemory={(scope) => {
            newFlow();
            selectProject(scope);
            setMemory(true);
          }}
        />
      ) : (
        <div className="wf-main" ref={scroll}>
          <div className="wf-content">
            {historyError && <p role="alert">{historyError}</p>}
            {error && <p role="alert">{error}</p>}
            {selected ? (
              <WorkflowDetail
                key={selected.id}
                workflow={selected}
                tasks={tasks}
                projectName={projects.find((p) => p.projectId === selected.plan.projectId)?.displayName}
                onOpenTask={(taskId) => {
                  try {
                    sessionStorage.setItem("dogcodes.workflow.return", selected.id);
                  } catch {
                    /* History stays available. */
                  }
                  onOpenTask(taskId);
                }}
                readReport={(nodeId, attempt) =>
                  request<string>({ type: "report", id: selected.id, nodeId, attempt })
                }
                onControl={async (control) =>
                  merge([
                    await request<Workflow>({ type: "control", id: selected.id, version: selected.version, control }),
                  ])
                }
              />
            ) : (
              <>
                <h2>{memory ? c.memory : preview ? c.preview : c.prompt}</h2>
                {!preview && !memory && <p>{c.intro}</p>}
                <label>
                  {c.project}
                  <select
                    value={projectId}
                    disabled={busy}
                    onChange={(e) => {
                      selectProject(e.target.value);
                      setError("");
                    }}
                  >
                    <option value="">{c.choose}</option>
                    {candidates.map((p) => (
                      <option key={p.projectId} value={p.projectId}>
                        {p.displayName} · {p.targetId ?? c.dev} · {p.path}
                      </option>
                    ))}
                  </select>
                </label>
                {memory ? (
                  loading.pending ? (
                    loading.visible && <LoadingStatus layout="panel">{c.loading}</LoadingStatus>
                  ) : (
                    <MemoryPanel
                      key={projectId}
                      items={notes}
                      projectId={projectId || null}
                      request={request}
                      refresh={refreshNotes}
                    />
                  )
                ) : preview ? (
                  <>
                    <blockquote>{text}</blockquote>
                    {!project && <p className="wf-notice">{c.chooseProject}</p>}
                    <button
                      disabled={busy}
                      onClick={() => {
                        setPreview(null);
                        setError("");
                      }}
                    >
                      ← {c.back}
                    </button>
                    {project && (
                      <PlanEditor
                        key={preview.id + project.projectId + project.streamVersion}
                        client={client}
                        project={project}
                        draft={preview}
                        notes={notes}
                        request={request}
                        refreshNotes={refreshNotes}
                        busy={busy}
                        setBusy={setBusy}
                        onStart={(w) => {
                          merge([w]);
                          chat(w.id);
                          setPreview(null);
                          setText("");
                        }}
                      />
                    )}
                  </>
                ) : (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      if (text.trim() && !busy) void parse();
                    }}
                  >
                    <textarea
                      aria-label={c.prompt}
                      placeholder={c.inputPlaceholder}
                      rows={5}
                      value={text}
                      disabled={busy}
                      onChange={(e) => setText(e.target.value)}
                    />
                    <div className="wf-actions">
                      <button
                        type="button"
                        disabled={busy}
                        aria-pressed={planner}
                        onClick={() => setPlanner(!planner)}
                      >
                        {c.planner}
                      </button>
                      <button type="button" disabled={busy} onClick={manual}>
                        {c.manual}
                      </button>
                      <span className="composer-controls">
                        <ComposerVoiceInput
                          lang={resolvedLanguage}
                          disabled={busy}
                          onTranscript={(s) => setText((t) => (t ? t + " " + s : s))}
                        />
                      </span>
                      <button className="wf-primary" disabled={busy || !text.trim()}>
                        {busy ? <LoadingStatus>{c.loading}</LoadingStatus> : c.preview + " →"}
                      </button>
                    </div>
                    {planner && (
                      <Planner
                        request={request}
                        client={client}
                        busy={busy}
                        empty={!text.trim()}
                        propose={(e, m, a) => void parse(e, m, a)}
                      />
                    )}
                    <button type="button" className="wf-example" disabled={busy} onClick={() => setText(c.example)}>
                      {c.example}
                    </button>
                  </form>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

function PlanEditor({
  client,
  request,
  project,
  draft,
  notes,
  refreshNotes,
  busy,
  setBusy,
  onStart,
}: {
  client: CoreClient;
  request: WorkflowRequest;
  project: ProjectSummary;
  draft: Preview;
  notes: MemoryEntry[];
  refreshNotes: () => Promise<void>;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  onStart: (w: Workflow) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const labels = pickCopy(resolvedLanguage);
  const [goal, setGoal] = useState(draft.intent.goal);
  const [steps, setSteps] = useState(draft.intent.nodes);
  function edit(next: IntentNode[]) {
    setConsent(false);
    setSteps(next);
  }
  function addStep() {
    let i = steps.length + 1;
    while (steps.some((n) => n.id === "n" + i)) i++;
    const used = new Set(steps.flatMap((n) => n.inputs));
    edit([
      ...steps,
      {
        id: "n" + i,
        kind: "plan",
        agent: "choose",
        instruction: "",
        inputs: steps.filter((n) => !used.has(n.id)).map((n) => n.id),
      },
    ]);
  }
  const used = new Set(steps.flatMap((n) => n.inputs));
  const connected = steps.slice(0, -1).every((n) => used.has(n.id));
  const [options, setOptions] = useState<ExecutorRef[] | null>(null);
  const [nodes, setNodes] = useState<Record<string, WorkflowNode | null>>({});
  const [consent, setConsent] = useState(false);
  const [checked, setChecked] = useState<string[]>([]);
  const [parallel, setParallel] = useState(3);
  const [attempts, setAttempts] = useState(3);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let alive = true;
    setError("");
    setOptions(null);
    setNodes({});
    setConsent(false);
    void request<ExecutorRef[]>({ type: "candidates", projectId: project.projectId })
      .then((available) => {
        if (alive) setOptions(available.filter((e) => e.providerId !== "fake"));
      })
      .catch((e) => {
        if (alive) {
          setOptions([]);
          setError(String(e));
        }
      });
    return () => {
      alive = false;
    };
  }, [request, project.projectId, retry]);
  const change = useCallback((id: string, node: WorkflowNode | null) => {
    setNodes((prev) => ({ ...prev, [id]: node }));
    setConsent(false);
  }, []);
  const configured = steps
    .map((n) => (Object.hasOwn(nodes, n.id) ? nodes[n.id] : null))
    .filter((n): n is WorkflowNode => !!n);
  const depth = new Map<string, number>();
  const stages: IntentNode[][] = [];
  for (const step of steps) {
    const level = step.inputs.reduce((max, id) => Math.max(max, (depth.get(id) ?? 0) + 1), 0);
    depth.set(step.id, level);
    (stages[level] ??= []).push(step);
  }
  const risk = configured.some((n) => n.access !== "read_only");
  const memories = notes.filter((m) => checked.includes(m.id)).map(({ id, version }) => ({ id, version }));
  const ready =
    goal.trim() &&
    configured.length > 0 &&
    connected &&
    configured.length === steps.length &&
    (!risk || consent) &&
    !busy &&
    checked.length === memories.length &&
    !!project.streamVersion;
  async function run() {
    if (!ready) return;
    const plan: Plan = {
      revision: 1,
      goal: goal.trim(),
      projectId: project.projectId,
      projectVersion: project.streamVersion!,
      parentTaskId: null,
      targetId: project.targetId ?? null,
      deliverable: configured[configured.length - 1]!.id,
      maxParallel: parallel,
      maxAttempts: attempts,
      nodes: configured,
      memories,
    };
    setBusy(true);
    setError("");
    try {
      onStart(await request<Workflow>({ type: "start", id: draft.id, plan }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="wf-plan">
      <label>
        {c.goal}
        <input
          disabled={busy}
          value={goal}
          placeholder={c.missingGoal}
          onChange={(e) => {
            setGoal(e.target.value);
            setConsent(false);
          }}
        />
      </label>
      <ol className="wf-overview">
        {stages.map((group, i) => (
          <li key={i}>
            {group.map((step) => {
              const binding = configured.find((n) => n.id === step.id);
              const label = binding
                ? providerLabel(binding.executor.providerId)
                : step.agent === "choose"
                ? c.chooseExecutor
                : step.agent;
              return (
                <span key={step.id}>
                  {label} · {labels.kind[step.kind]}
                </span>
              );
            })}
          </li>
        ))}
      </ol>
      {options === null ? (
        <LoadingStatus>{c.loading}</LoadingStatus>
      ) : !options.length ? (
        <p role="alert">
          {c.noAgent} <button onClick={() => setRetry((r) => r + 1)}>{c.retry}</button>
        </p>
      ) : (
        steps.map((n, index) => (
          <section className="wf-config" key={n.id}>
            <div className="wf-structure">
              <strong>{n.id}</strong>
              <select
                disabled={busy}
                aria-label={n.id}
                value={n.kind}
                onChange={(e) => {
                  const kind = e.target.value as NodeKind;
                  change(n.id, null);
                  edit(steps.map((s) => (s === n ? { ...s, kind, instruction: "" } : s)));
                }}
              >
                {(Object.keys(labels.kind) as NodeKind[]).map((kind) => (
                  <option
                    key={kind}
                    value={kind}
                    disabled={kind === "implement" && steps.some((s) => s !== n && s.kind === kind)}
                  >
                    {labels.kind[kind]}
                  </option>
                ))}
              </select>
              {index > 0 && (
                <details>
                  <summary>{c.dependencies}</summary>
                  {steps.slice(0, index).map((prior) => (
                    <label key={prior.id}>
                      <input
                        type="checkbox"
                        disabled={busy}
                        checked={n.inputs.includes(prior.id)}
                        onChange={(e) => {
                          const inputs = e.target.checked
                            ? [...n.inputs, prior.id]
                            : n.inputs.filter((id) => id !== prior.id);
                          change(n.id, null);
                          edit(steps.map((s) => (s === n ? { ...s, inputs } : s)));
                        }}
                      />
                      {prior.id} · {labels.kind[prior.kind]}
                    </label>
                  ))}
                </details>
              )}
              {steps.length > 1 && (
                <button
                  disabled={busy}
                  onClick={() => {
                    change(n.id, null);
                    edit(
                      steps
                        .filter((s) => s !== n)
                        .map((s) =>
                          s.inputs.includes(n.id) ? { ...s, inputs: s.inputs.filter((id) => id !== n.id) } : s
                        )
                    );
                  }}
                >
                  {c.removeStep}
                </button>
              )}
            </div>
            <NodeEditor key={n.kind} options={options} spec={n} client={client} onChange={change} disabled={busy} />
          </section>
        ))
      )}
      <div>
        <button disabled={busy || steps.length >= 8} onClick={addStep}>
          ＋ {c.addStep}
        </button>{" "}
        <small>{c.lastStep}</small>
      </div>
      {!connected && <p role="alert">{c.unconnected}</p>}
      <details>
        <summary>
          {c.memory} · {checked.length}
        </summary>
        <MemoryPanel
          request={request}
          projectId={project.projectId}
          items={notes}
          refresh={refreshNotes}
          checked={checked}
          onCheck={(ids) => {
            setChecked(ids);
            setConsent(false);
          }}
        />
      </details>
      <div className="wf-limits">
        <label>
          {c.parallel}
          <select value={parallel} disabled={busy} onChange={(e) => setParallel(Number(e.target.value))}>
            {[1, 2, 3, 4, 5, 6, 7, 8].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label>
          {c.attempts}
          <select value={attempts} disabled={busy} onChange={(e) => setAttempts(Number(e.target.value))}>
            {[1, 2, 3, 4, 5].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
      </div>
      {risk && (
        <div className="wf-notice">
          <p>{c.privacy}</p>
          <label>
            <input type="checkbox" disabled={busy} checked={consent} onChange={(e) => setConsent(e.target.checked)} />
            {c.confirmRisk}
          </label>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="wf-actions">
        <button className="wf-primary" disabled={!ready} onClick={() => void run()}>
          {busy ? <LoadingStatus>{c.loading}</LoadingStatus> : c.run}
        </button>
      </div>
    </div>
  );
}
