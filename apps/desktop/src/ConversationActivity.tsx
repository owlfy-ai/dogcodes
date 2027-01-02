import { ConversationRows } from "./ConversationRows";
import { TurnChangeScope } from "./TurnChangeScope";
import { InlineError } from "./InlineError";
import { LoadingStatus } from "./LoadingStatus";
import { loadingShowDelayMs } from "./useLoadingVisibility";
import { TurnProcess } from "./TurnProcess";
import { TurnActions } from "./TurnActions";
import { DeferredDetails } from "./DeferredDetails";
import { AgentPlan, collectPlans, TranscriptModeContext } from "./AgentPlan";
import { AgentPending, type PendingAgent } from "./AgentPending";
import { ThinkingTicker } from "./ThinkingTicker";
import { useToolRunEdits } from "./toolRunEdits";
import { ActivityIcon } from "./ActivityIcon";
import { ComputerUseActivity } from "./ComputerUseActivity";
import { ForkOrigin } from "./ForkOrigin";
import { useI18n } from "./i18n";
import { Fragment, memo, useMemo, useContext, useEffect, useState } from "react";
import { invoke } from "./projectRuntime";
import type {
  ArtifactMetadata,
  CoreClient,
  TaskId,
  TimelineItem,
} from "@dogcodes/protocol";
import { editPatch, reportedPatch } from "./conversationDiff";
import { MarkdownMessage, StreamingMarkdownMessage } from "./MarkdownMessage";
import { confirmedTurnPaths, isWriteTool } from "./turnEditPaths";
import { TurnFiles } from "./TurnFiles";
import { RemoteConversationContext, messageFileMenu } from "./workspaceFileMenu";
import { parseGitDiff } from "./diffView";
import { InlineFileEdit } from "./InlineFileEdit";
import { terminalCommand, terminalOutput, truncateTerminalOutput } from "./terminalPresentation";
import { activityMcpTool, isComputerUseServer, mcpToolLabel } from "./mcpToolName";

export type Activity = {
  entries?: unknown;
  planSessionId?: string;
  planTaskId?: string;
  planTasks?: unknown;
  partial?: boolean;
  artifact?: ArtifactMetadata;
  type: string;
  name?: string;
  title?: string;
  status?: string;
  input?: unknown;
  output?: unknown;
  content?: unknown;
  category?: string;
  text?: string;
  parentId?: string;
  sessionId?: string;
  childSessionId?: string;
  childId?: string;
  details?: string;
  liveText?: string;
  /** Saved thinking text was cut at the store's bound. */
  textTruncated?: boolean;
  startedAt?: string;
  durationMs?: number;
  changes?: { path: string; diff?: string }[];
};
// Streaming batches replace changed rows. Reuse the decoded payload across
// grouping, plan replay and rendering, especially for long command outputs.
const decoded = new WeakMap<TimelineItem, { text: string; value: Activity | null }>();
export function activityOf(item: TimelineItem): Activity | null {
  if (item.kind !== "activity") return null;
  const cached = decoded.get(item);
  if (cached?.text === item.text) return cached.value;
  try {
    const d = JSON.parse(item.text);
    const value = d && typeof d.type === "string" ? d : null;
    decoded.set(item, { text: item.text, value });
    return value;
  } catch {
    return null;
  }
}
const nativeId = (i: TimelineItem) =>
  i.itemId.replace(`tool:${i.taskId}:${i.turnId}:`, "");
export function isSubagent(a: Activity) {
  return (
    a.type === "subagent" ||
    /^(agent|task)$/i.test(a.name ?? "") ||
    /^Task:/.test(a.name ?? "")
  );
}
export type ActivityCategory = "subagent" | "edit" | "webSearch" | "read" | "search" | "terminal" | "fetch" | "tool";
export function categoryOf(a: Activity): ActivityCategory {
  if (isSubagent(a)) return "subagent";
  const name = (a.name ?? "").toLowerCase();
  if (isWriteTool(name, a.category)) return "edit";
  if (/^(websearch|web_search|search_web)$/.test(name)) return "webSearch";
  if (
    a.category === "read" ||
    /^(read|read_file|view_file|readfile)$/.test(name)
  )
    return "read";
  if (
    a.category === "search" ||
    /^(grep|glob|find_by_name|grep_search|search_files)$/.test(name)
  )
    return "search";
  if (
    a.category === "execute" ||
    /^(bash|terminal|commandexecution|command_execution|run_command|shell|exec_command)$/.test(
      name,
    )
  )
    return "terminal";
  if (
    a.category === "fetch" ||
    /^(webfetch|web_fetch|read_url_content)$/.test(name)
  )
    return "fetch";
  return "tool";
}
const printable = (v: unknown) =>
  typeof v === "string" ? v : v == null ? "" : JSON.stringify(v, null, 2);
function outputText(value: unknown): string {
  if (Array.isArray(value)) return value.map(outputText).join("\n");
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    if (typeof record.text === "string") return record.text;
    if (record.content != null) return outputText(record.content);
  }
  return printable(value);
}
function inputPath(a: Activity) {
  const i = a.input as Record<string, unknown> | undefined;
  return i && typeof i === "object"
    ? String(i.file_path ?? i.path ?? i.target_file ?? i.AbsolutePath ?? "")
    : "";
}
// Status ids map to activity.status.* keys.
const states: Record<string, string> = {
  pending: "pending",
  running: "running",
  started: "running",
  in_progress: "running",
  completed: "done",
  succeeded: "done",
  failed: "failed",
  interrupted: "interrupted",
  cancelled: "cancelled",
  unknown: "unknown",
};
function statusText(t: (key: string) => string, status: string | undefined): string {
  const key = states[status ?? ""] ?? "unknown";
  return key ? t(`activity.status.${key}`) : "";
}
const isRunning = (a: Activity, active: boolean) => active && ["running", "started", "in_progress"].includes(a.status ?? "");
/** "Thinking · about 3s" while it runs, "Thought · took about 4s" after; ticks each second while running. */
function useThoughtLabel(a: Activity, running: boolean) {
  const { t } = useI18n();
  const [, tick] = useState(0);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, [running]);
  const seconds =
    typeof a.durationMs === "number"
      ? Math.round(a.durationMs / 1000)
      : running && a.startedAt
        ? Math.max(0, Math.floor((Date.now() - Date.parse(a.startedAt)) / 1000))
        : null;
  return t(running
    ? "activity.thinking"
    : a.status === "interrupted"
      ? "activity.thinkingInterrupted"
      : "activity.thought") + (seconds !== null
    ? ` · ${t(running ? "activity.aboutSeconds" : "activity.lastedSeconds", { seconds })}`
    : ` · ${t("activity.timeNotRecorded")}`);
}
function Thought({ a, active, itemId, client }: { a: Activity; active: boolean; itemId: string; client?: CoreClient }) {
  const { t } = useI18n();
  const running = isRunning(a, active);
  const text = useThoughtLabel(a, running);
  const label = (
    <span>
      <ActivityIcon kind="think" />
      <span className="activity-text">{text}</span>
    </span>
  );
  // A finished segment keeps its text: collapsed like a tool step, opened on demand.
  if (!running && a.text?.trim()) {
    return (
      <details className="conversation-activity thought-history">
        <summary className="activity-line">{label}</summary>
        <div className="activity-detail thought-detail">
          <MarkdownMessage text={a.text} />
          {a.textTruncated && <p className="subagent-notice">{t("activity.thoughtTruncated")}</p>}
        </div>
      </details>
    );
  }
  return (
    <div className={`thought-line${running ? " activity-running" : ""}`}>
      {label}
      {running && <ThinkingTicker key={itemId} itemId={itemId} client={client} text={a.liveText} />}
    </div>
  );
}
function activityEdits(a: Activity) {
  const input = a.input as Record<string, unknown> | undefined;
  return a.changes?.length
    ? a.changes
    : inputPath(a)
      ? [
          {
            path: inputPath(a),
            diff:
              input &&
              typeof input.old_string === "string" &&
              typeof input.new_string === "string"
                ? editPatch(inputPath(a), input.old_string, input.new_string)
                : undefined,
          },
        ]
      : [];
}
function FileEdits({ taskId, a, running, status }: { taskId: string; a: Activity; running: boolean; status: string }) {
  const remote = useContext(RemoteConversationContext);
  const files = activityEdits(a);
  return (
    <>
      {files.map((f, index) => {
        const parsed = f.diff
          ? parseGitDiff(
              new TextEncoder().encode(reportedPatch(f.path, f.diff)),
            )
          : null;
        return (
          <InlineFileEdit key={`${f.path}:${index}`} path={f.path}
            file={parsed?.kind === "structured" ? parsed.diff.files.find(file => (file.newPath || file.oldPath) === f.path) ?? parsed.diff.files[0] : undefined}
            rawPatch={parsed?.kind === "structured" ? undefined : f.diff}
            truncated={parsed?.kind === "structured" && parsed.diff.truncated}
            menu={() => messageFileMenu({ taskId, path: f.path, remote })}
            running={running} status={status} />
        );
      })}
    </>
  );
}
/** Icon, label and title of a tool call's one-line summary. */
function activityHeadline(a: Activity, t: (key: string, values?: Record<string, string | number>) => string) {
  const category = categoryOf(a);
  const mcp = category === "tool" ? activityMcpTool(a) : null;
  const computerTool = mcp && isComputerUseServer(mcp.server) ? mcp.tool : null;
  const computerLabel = computerTool ? t(`computerUse.tools.${computerTool}`) : "";
  const title = (category === "terminal" ? terminalCommand(a.input) : "") ||
    (computerTool && (computerLabel === `computerUse.tools.${computerTool}` ? computerTool : computerLabel)) ||
    inputPath(a) ||
    (category === "edit" ? a.changes?.map((change) => change.path).join(", ") : "") ||
    (typeof a.input === "string"
      ? a.input
      : ((a.input as { command?: string; pattern?: string })?.command ??
        (a.input as { pattern?: string })?.pattern)) ||
    (mcp ? mcpToolLabel(mcp) : a.name) || "";
  return {
    icon: computerTool ? "computer" : category,
    label: computerTool ? t("computerUse.action") : t(`activity.category.${category}`),
    title,
  };
}
export function ActivityRow({
  item,
  a,
  active,
  onSubagent,
  client,
}: {
  item: TimelineItem;
  a: Activity;
  active: boolean;
  client?: CoreClient;
  onSubagent: (id: string) => void;
}) {
  const { t } = useI18n();
  // Native agents may finish a turn without sending a terminal tool update.
  // Preserve the uncertainty instead of showing an inactive tool as still waiting.
  const statusLabel = !active && ["pending", "running", "started", "in_progress"].includes(a.status ?? "")
    ? t("activity.resultUnconfirmed")
    : statusText(t, a.status);
  const running = isRunning(a, active);
  if (a.type === "status") return null;
  // A batch/progress notification with no display fields is not a tool row.
  if (a.type === "tool" && !a.name && !a.title && !a.status &&
      !a.artifact &&
      a.input == null && a.output == null && a.content == null &&
      !a.text && !a.changes?.length) return null;
  if (a.type === "thought") return <Thought a={a} active={active} itemId={item.itemId} client={item.turnId ? client : undefined} />;
  if (a.type === "message")
    return (
      <article className="message assistant-message">
        <StreamingMarkdownMessage text={a.text ?? ""} streaming={active} taskId={item.taskId} />
      </article>
    );
  if (isSubagent(a))
    return (
      <button
        type="button"
        className={`activity-line${running ? " activity-running" : ""}`}
        onClick={() => onSubagent(item.itemId)}
      >
        <span className="activity-label"><ActivityIcon kind="subagent" /><span className="activity-text">{t("activity.category.subagent")}</span></span>
        <span className="activity-title activity-text">
          {a.title ||
            (a.input as { description?: string })?.description ||
            a.name ||
            t("activity.delegatedTask")}
        </span>
        <small className="activity-text">{statusLabel} ›</small>
      </button>
    );
  if (a.artifact && client)
    return (
      <>
        {categoryOf(a) !== "edit" && (
          <ActivityRow
            item={item}
            a={{ ...a, artifact: undefined }}
            active={active}
            onSubagent={onSubagent}
            client={client}
          />
        )}
        <TurnFiles
          taskId={item.taskId}
          metadata={a.artifact}
          client={client}
          operation
        />
      </>
    );
  if (categoryOf(a) === "edit" && (a.changes?.length || inputPath(a)))
    return <FileEdits taskId={item.taskId} a={a} running={running} status={statusLabel} />;
  const terminal = categoryOf(a) === "terminal";
  const command = terminal ? terminalCommand(a.input) : "";
  const preview = terminal ? truncateTerminalOutput(terminalOutput(a.output ?? a.content)) : null;
  const { icon, label, title } = activityHeadline(a, t);
  return (
    <details className="conversation-activity">
      <summary
        className={`activity-line${running ? " activity-running" : ""}`}
      >
        <span className="activity-label">
          <ActivityIcon kind={icon} /><span className="activity-text">{label}</span>
        </span>
        <span className="activity-title activity-text" data-tooltip={title}>
          {title}
        </span>
        {statusLabel && <small className={`activity-text${a.status === "failed" ? " activity-status-failed" : ""}`}>{statusLabel}</small>}
      </summary>
      {terminal ? <div className="activity-detail terminal-activity-detail">
        {a.partial && <p className="subagent-notice">{t("activity.partial")}</p>}
        {command && <div className="terminal-activity-command"><span aria-hidden="true">$</span><pre>{command}</pre></div>}
        {preview?.text ? <pre className="terminal-activity-output">{preview.text}</pre> : <p className="terminal-activity-empty">{t("activity.noCommandOutput")}</p>}
        {preview?.truncated && <p className="terminal-activity-truncated">… {t("activity.outputTruncated")}</p>}
      </div> : <div className="activity-detail">
        {a.partial && <p className="subagent-notice">{t("activity.partial")}</p>}
        {a.input != null && <pre>{printable(a.input)}</pre>}
        {a.output != null || a.content != null ? (
          <pre>{outputText(a.output ?? a.content)}</pre>
        ) : (
          <p>{t("activity.noToolOutput")}</p>
        )}
      </div>}
    </details>
  );
}
// The core records every computer-use call that reaches its server as a
// `computer_use` item. The agent's own row for that call is a duplicate, unless
// it failed: then it may be the only trace (refused before reaching the server)
// and carries the error text.
function duplicateComputerUse(a: Activity | null) {
  if (!a || a.type !== "tool" || categoryOf(a) !== "tool") return false;
  const mcp = activityMcpTool(a);
  return !!mcp && isComputerUseServer(mcp.server) &&
    !["failed", "cancelled", "interrupted"].includes(a.status ?? "");
}
const TimelineActivityRow = memo(function TimelineActivityRow(props: Omit<Parameters<typeof ActivityRow>[0], "a">) {
  const a = activityOf(props.item);
  return a ? <ActivityRow {...props} a={a} /> : null;
});

const emptyTool = (a: Activity) => a.type === "tool" && !a.name && !a.title && !a.status &&
  !a.artifact &&
  a.input == null && a.output == null && a.content == null && !a.text && !a.changes?.length;
/** Rows that render nothing; they neither count in nor break a run of tool calls. */
function silentActivity(item: TimelineItem) {
  const a = activityOf(item);
  return !!a && (a.type === "status" || emptyTool(a));
}
/** A plain tool-call row: one call to an agent tool, counted in a run's header. */
export function foldableCall(item: TimelineItem) {
  if (item.kind.startsWith("tool.")) return true;
  const a = activityOf(item);
  return !!a && a.type === "tool" && !isSubagent(a) && !emptyTool(a);
}
/**
 * A one-line step of the agent's work: a thought, a tool call, a computer-use
 * action or a subagent. Steps between two pieces of text fold into one run.
 */
export function foldableStep(item: TimelineItem) {
  if (item.kind === "computer_use" || foldableCall(item)) return true;
  const a = activityOf(item);
  return !!a && (a.type === "thought" || isSubagent(a));
}
const approvalStates = ["awaiting_approval", "waiting_approval", "needs_approval", "pending_approval"];
/** Only calls waiting for a decision stay outside a collapsed run. */
export function keepCallVisible(item: TimelineItem) {
  return approvalStates.includes(activityOf(item)?.status ?? "");
}
function stepRunning(item: TimelineItem, active: boolean) {
  const a = activityOf(item);
  return a ? isRunning(a, active) : active && item.kind === "tool.started";
}
function unsuccessfulStep(item: TimelineItem) {
  return item.kind === "tool.failed" || ["failed", "interrupted", "cancelled"].includes(activityOf(item)?.status ?? "");
}
type LiveStatus = { icon?: string; text: string };

function liveToolStatus(item: TimelineItem, t: ReturnType<typeof useI18n>["t"]): LiveStatus {
  const a = activityOf(item);
  if (!a) return { icon: "tool", text: t("transcript.currentTask", { task: item.text }) };
  const { icon, title, label } = activityHeadline(a, t);
  const description = (a.input as { description?: unknown })?.description;
  if (typeof description === "string" && description.trim())
    return { icon, text: t("transcript.currentTask", { task: description.trim() }) };
  const command = icon === "terminal" && terminalCommand(a.input).trim();
  if (command) {
    // Keep scripts and heredocs in the expandable details, including on hover.
    const preview = command.slice(0, 240).split(/[\r\n]/, 1)[0];
    return { icon, text: t("transcript.runningCommand", { command: preview === command ? command : preview + "…" }) };
  }
  const target = a.title || title;
  const task = target && target !== label ? `${label} · ${target}` : label;
  return { icon, text: t("transcript.currentTask", { task }) };
}

function StatusText({ status }: { status: LiveStatus }) {
  return <>
    {status.icon && <ActivityIcon kind={status.icon} />}
    <span className="activity-title activity-text" data-tooltip={status.text} data-tooltip-overflow="">{status.text}</span>
  </>;
}

// Only a pause in the displayed reply starts the generic indicator. Metadata
// updates and unrelated renders must not keep postponing it.
function ConversationStatus({ status, text }: { status?: LiveStatus; text?: string }) {
  const { t } = useI18n();
  const [pausedText, setPausedText] = useState<string>();
  useEffect(() => {
    if (!text || status) return;
    const timer = setTimeout(() => setPausedText(text), loadingShowDelayMs);
    return () => clearTimeout(timer);
  }, [text, status]);
  if (!status && (!text || text !== pausedText)) return null;
  return <div className="conversation-working activity-line activity-running" role="status">
    <StatusText status={status ?? { text: t("turnProcess.working") }} />
  </div>;
}

function ToolRun({ calls, render, active, working, status, client }: {
  calls: TimelineItem[];
  render: (item: TimelineItem) => React.ReactNode;
  active: boolean;
  working: boolean;
  status?: LiveStatus;
  client: CoreClient;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  let current: TimelineItem | undefined;
  const categories = new Map<string, Activity[]>();
  const edits = useToolRunEdits(calls.map(call => {
    const a = activityOf(call) ?? { type: "tool", status: call.kind === "tool.failed" ? "failed" : undefined };
    if (stepRunning(call, active)) current = call;
    const category = call.kind === "computer_use" ? "computer" : categoryOf(a);
    const group = categories.get(category) ?? [];
    group.push(a);
    categories.set(category, group);
    const edited = category === "edit" && states[a.status ?? ""] === "done";
    return { taskId: call.taskId, artifact: a.artifact, files: edited ? activityEdits(a) : [] };
  }), client);
  const running = !!current || (working && !unsuccessfulStep(calls[calls.length - 1]));
  const live = working && running ? (current ? liveToolStatus(current, t) : status) : undefined;
  const parts = [...categories].map(([category, entries]) => {
    const count = entries.length;
    const label = category === "computer" ? t("computerUse.action") : t("activity.category." + category);
    if (category === "terminal" && count === 1 && calls.length === 1) {
      const description = (entries[0].input as { description?: unknown })?.description;
      if (typeof description === "string" && description.trim()) return description.trim();
    }
    if (entries.every(a => states[a.status ?? ""] === "done")) {
      if (category === "terminal") return t("transcript.commands", { count });
      if (category === "search") return t("transcript.searches", { count });
      if (category === "read" && entries.every(inputPath))
        return t("transcript.read", { count: new Set(entries.map(inputPath)).size });
      if (category === "edit" && edits.files) {
        const paths = new Set(entries.flatMap(a => a.artifact ? [] : activityEdits(a).map(f => f.path)));
        const file = paths.size === 1 && edits.files === 1 ? [...paths][0].split(/[\\/]/).pop() : null;
        return file ? t("transcript.edited", { file }) : t(edits.files === 1 ? "activity.toolRun.fileEdited" : "activity.toolRun.filesEdited", { count: edits.files });
      }
    }
    if (category === "tool" && count === 1 && entries[0].name) return activityHeadline(entries[0], t).title;
    return t("activity.categoryCount", { category: label, count });
  });
  const summary = parts.join(" · ");
  const failed = calls.filter(call => call.kind === "tool.failed" || activityOf(call)?.status === "failed").length;
  return <>
    <button type="button" className={`activity-line tool-run-toggle${running ? " activity-running" : ""}`} aria-expanded={open}
      aria-description={running ? t("turnProcess.working") : undefined}
      data-hidden-calls={open ? 0 : calls.length - 1} onClick={() => setOpen(value => !value)}>
      <StatusText status={live ?? { text: summary }} />
      {!live && edits.files > 0 && edits.hasDiff && <span className="tool-run-edits turn-summary-counts" data-tooltip={edits.partial ? t("turnFiles.partialStats") : undefined}>
        <span className="additions">+{edits.additions}</span><span className="deletions">−{edits.deletions}</span>{edits.partial && " …"}
      </span>}
      {failed > 0 && <span className="activity-status-failed">{t("activity.categoryCount", { category: t("activity.status.failed"), count: failed })}</span>}
      <svg className="tool-run-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6" /></svg>
    </button>
    {open && <div className="tool-run-list">{calls.map(render)}</div>}
  </>;
}

export function belongsTo(item: TimelineItem, parent: TimelineItem) {
  const a = activityOf(item);
  const p = activityOf(parent);
  return (
    !!a &&
    !!p &&
    item.turnId === parent.turnId &&
    item.itemId !== parent.itemId &&
    ((!!a.parentId && a.parentId === nativeId(parent)) ||
      (!!a.sessionId && a.sessionId === (p.childSessionId || p.childId)))
  );
}
export function ConversationContent({
  pendingAgent,
  items,
  client,
  activeTurnId,
  onSubagent,
  renderEntry,
  renderAgent,
  onReviewFile,
  onForked,
  taskTitle,
  onOpenTask,
}: {
  items: TimelineItem[];
  pendingAgent?: PendingAgent;
  client?: CoreClient;
  activeTurnId?: string;
  onSubagent: (id: string) => void;
  renderEntry: (i: TimelineItem) => React.ReactNode;
  renderAgent?: (providerId: string) => React.ReactNode;
  onReviewFile?: (path: string) => void;
  onForked?: (taskId: TaskId) => Promise<void> | void;
  /** Titles of other conversations, to name the one a fork came from. */
  taskTitle?: (taskId: TaskId) => string | undefined;
  onOpenTask?: (taskId: TaskId) => void;
}) {
  const turnPaths = useMemo(() => confirmedTurnPaths(items), [items]);
  const parents = items.filter((i) => {
    const a = activityOf(i);
    return a && isSubagent(a);
  });
  const mode = useContext(TranscriptModeContext);
  const roots = items.filter((i) => {
    const a = activityOf(i);
    const emptyMessage = i.kind === "assistant_message" ? !i.text.trim() : a?.type === "message" && !a.text?.trim();
    return i.kind !== "review_result" && !emptyMessage && !duplicateComputerUse(a) && !parents.some((p) => belongsTo(i, p));
  });
  const { plans, consumed } = collectPlans(roots, activityOf);
  const visible = roots.filter(item => {
    const a = activityOf(item);
    if (a?.type === "plan") return false;
    if (mode === "detailed") return true;
    if (a?.type === "thought" || consumed.has(item.itemId)) return false;
    if (a?.name === "TaskGet" && a.status === "completed" && item.turnId && plans.has(item.turnId)) return false;
    return !(activeTurnId && item.turnId === activeTurnId && a?.type === "tool" && a.status === "running" &&
      ["TaskCreate", "TaskList", "TaskGet", "TaskUpdate", "TodoWrite"].includes(a.name ?? ""));
  });
  const groups: TimelineItem[][] = [];
  // Hidden thoughts do not split runs. Approvals always get their own row.
  let inRun = false;
  for (const item of visible) {
    const previous = groups.at(-1);
    const call = mode !== "detailed" && foldableStep(item) && !keepCallVisible(item);
    if (previous && inRun && previous[0].turnId === item.turnId && (call || silentActivity(item)))
      previous.push(item);
    else {
      groups.push([item]);
      inRun = call;
    }
  }
  const firstResponse = new Map<string, string>();
  const turnProviders = new Map<string, string>();
  for (const item of visible) {
    if (!item.turnId) continue;
    if (item.providerId && item.kind !== "user_message") {
      turnProviders.set(item.turnId, item.providerId);
    }
    const a = activityOf(item);
    const response = item.kind === "assistant_message" || item.kind === "computer_use" || (a && a.type !== "status"
      && (a.type !== "tool" || a.name || a.title || a.status || a.input != null
        || a.output != null || a.content != null || a.text || a.changes?.length || a.artifact));
    if (response && !firstResponse.has(item.turnId)) firstResponse.set(item.turnId, item.itemId);
  }
  if (pendingAgent?.turnId && !turnProviders.has(pendingAgent.turnId)) {
    turnProviders.set(pendingAgent.turnId, pendingAgent.providerId);
  }
  const render = (item: TimelineItem) => {
    if (item.kind === "computer_use") return <ComputerUseActivity key={item.itemId} item={item} />;
    if (item.kind === "fork_context") return <ForkOrigin key={item.itemId} item={item} alone={items.length === 1} sourceTitle={taskTitle} onOpenTask={onOpenTask} />;

    if (item.kind === "turn_files") {
      if (!client) return null;
      // A saved change list is still the turn summary when no write tool reported a path.
      // Confirmed paths only narrow that list; they do not decide whether it loads.
      const paths = item.turnId ? turnPaths.get(item.turnId) : undefined;
      try {
        return (
          <TurnFiles
            key={item.itemId}
            taskId={item.taskId}
            confirmedPaths={paths}
            providerId={item.turnId ? turnProviders.get(item.turnId) : undefined}
            onReviewFile={onReviewFile}
            metadata={JSON.parse(item.text)}
            client={client}
          />
        );
      } catch {
        return null;
      }
    }
    const a = activityOf(item);
    return a ? (
      <TimelineActivityRow
        key={item.itemId}
        item={item}
        active={!!activeTurnId && item.turnId === activeTurnId}
        onSubagent={onSubagent}
        client={client}
      />
    ) : (
      renderEntry(item)
    );
  };
  const summaryCalls = (group: TimelineItem[], live = false) => {
    const first = group[0];
    if (mode === "detailed" || keepCallVisible(first)) return null;
    const calls = group.filter(foldableStep);
    if (calls.length > 1) return calls;
    const single = activityOf(first);
    if (!calls.length || unsuccessfulStep(first)) return null;
    if (live && foldableCall(first) && !single?.artifact) return calls;
    if (!single) return null;
    return ["read", "terminal", "search", "edit"].includes(categoryOf(single)) ? calls : null;
  };
  const pendingId = pendingAgent?.turnId;
  const awaitingResponse = pendingAgent && (!pendingId || (!plans.get(pendingId)?.steps.length &&
    !firstResponse.has(pendingId) && !visible.some(item => item.turnId === pendingId && item.kind.startsWith("tool."))));
  // Reuse the latest tool heading as the status line. Earlier groups keep
  // their summaries, and opening a group always shows the actual call states.
  const { t } = useI18n();
  const tail = groups.at(-1);
  const working = mode === "standard" && !!pendingId && pendingId === activeTurnId && !pendingAgent.connecting;
  const liveTail = working && !awaitingResponse && tail?.[0].turnId === pendingId;
  const tailCalls = tail && summaryCalls(tail, liveTail);
  const last = roots.at(-1);
  const thinking = working && last?.turnId === pendingId &&
    activityOf(last)?.type === "thought" && stepRunning(last, true);
  const plan = working ? plans.get(pendingId) : undefined;
  const step = plan?.steps.find(s => s.status === "in_progress");
  const status: LiveStatus | undefined = thinking ? { text: t("transcript.thinking") }
    : step ? { icon: "terminal", text: t("transcript.currentTask", { task: step.activeTitle || step.title }) }
    : undefined;
  const liveGroup = liveTail && tailCalls ? tail : undefined;
  let lastOutput: TimelineItem | undefined;
  if (working && !liveGroup && !awaitingResponse) {
    for (let i = visible.length - 1; i >= 0 && visible[i].turnId === pendingId; i--) {
      if (!silentActivity(visible[i])) { lastOutput = visible[i]; break; }
    }
  }
  const output = lastOutput && activityOf(lastOutput);
  const replyText = lastOutput?.kind === "assistant_message" ? lastOutput.text
    : output?.type === "message" ? output.text : undefined;
  const standaloneActivity = lastOutput && (keepCallVisible(lastOutput) ||
    (foldableStep(lastOutput) && stepRunning(lastOutput, true)));
  // A plan can arrive before any text. Keep the badge above it when the first
  // tool takes over the bottom slot instead of inserting it below the plan.
  const planFirst = !!plan?.steps.length && !!pendingId &&
    (!firstResponse.has(pendingId) || firstResponse.get(pendingId) === liveGroup?.[0].itemId);
  const renderGroup = (group: TimelineItem[], hideAgent = false) => {
    const first = group[0];
    const provider = first.turnId ? turnProviders.get(first.turnId) : undefined;
    const showAgent = !hideAgent && !(planFirst && group === liveGroup) &&
      first.turnId && firstResponse.get(first.turnId) === first.itemId && provider && renderAgent;
    const calls = group === tail ? tailCalls : summaryCalls(group);
    const content = calls && client ? (
      <ToolRun key={first.itemId} calls={calls} render={render}
        client={client}
        active={!!activeTurnId && first.turnId === activeTurnId}
        working={group === liveGroup}
        status={group === liveGroup ? status : undefined}
      />
    ) : group.map(item => <Fragment key={item.itemId}>{render(item)}</Fragment>);
    return (
      <div className={showAgent ? "response-agent-anchor" : "conversation-entry"} key={first.itemId} data-timeline-item={first.itemId}
        data-live-tools={group === liveGroup || undefined}>
        {showAgent && <span className="response-agent-badge">{renderAgent(provider)}</span>}
        {content}
      </div>
    );
  };
  const completions = new Map(items.flatMap(item => item.turnId && item.turnCompletion
    ? [[item.turnId, item.turnCompletion] as const] : []));
  const renderedTurns = new Set<string>();
  const groupsByTurn = new Map<string, TimelineItem[][]>();
  for (const group of groups) {
    const turnId = group[0].turnId;
    if (!turnId) continue;
    const entries = groupsByTurn.get(turnId);
    if (entries) entries.push(group); else groupsByTurn.set(turnId, [group]);
  }
  const isAnswer = (item: TimelineItem) => item.kind === "assistant_message"
    ? Boolean(item.text.trim()) : activityOf(item)?.type === "message" && Boolean(activityOf(item)?.text?.trim());
  const planFor = (id: string) => {
    const plan = plans.get(id);
    const active = id === activeTurnId;
    if (!plan?.steps.length) return null;
    // Preserve manual collapse across updates, reset on completion.
    const live = active && (plan.partial || plan.steps.some(s => s.status !== "completed"));
    return <AgentPlan key={id + (live ? "-live" : "-done")} plan={plan} active={active}/>;
  };
  const entries = groups.map(group => {
    const turnId = group[0].turnId;
    const completion = turnId && completions.get(turnId);
    if (!turnId || turnId === activeTurnId) return renderGroup(group);
    if (!completion) {
      if (groupsByTurn.get(turnId)?.at(-1) !== group) return renderGroup(group);
      return <Fragment key={group[0].itemId}>{renderGroup(group)}{planFor(turnId)}</Fragment>;
    }
    if (renderedTurns.has(turnId)) return null;
    renderedTurns.add(turnId);
    const turnGroups = groupsByTurn.get(turnId)!;
    let finalIndex = -1;
    for (let index = turnGroups.length - 1; index >= 0; index--) {
      if (turnGroups[index].some(isAnswer)) { finalIndex = index; break; }
    }
    // Do not hide a turn that has no final answer to leave on screen.
    const process = turnGroups.slice(0, Math.max(0, finalIndex)).filter(entry =>
      entry[0].kind !== "user_message" && entry[0].kind !== "turn_files"
      && !(entry.length === 1 && activityOf(entry[0])?.type === "status"));
    const plan = planFor(turnId);
    const actions = (hasChanges: boolean) => client && <TurnActions hasChanges={hasChanges} client={client} items={turnGroups.flat()} turnId={turnId} completedAt={completion.completedAt} startedAt={completion.startedAt} onReviewFile={onReviewFile} onForked={onForked}/>;
    // A turn without a final answer, or one that was steered, stays fully expanded.
    if (finalIndex < 0 || turnGroups.some(group => group[0].itemId.startsWith("steer-") || group[0].kind.startsWith("followup_"))) return <TurnChangeScope key={turnId} actions={actions}>{turnGroups.map(entry => renderGroup(entry))}{plan}</TurnChangeScope>;
    const provider = turnProviders.get(turnId);
    // A direct answer still gets the worked-for heading; only steps fold under it.
    return <TurnChangeScope key={turnId} actions={actions}>
      {turnGroups.filter(entry => entry[0].kind === "user_message").map(entry => renderGroup(entry))}
      <TurnProcess key={`${turnId}-process`} turnId={turnId} startedAt={completion.startedAt} completedAt={completion.completedAt} agent={provider && renderAgent ? renderAgent(provider) : undefined}>
        {process.length || plan ? () => <>{process.map(entry => renderGroup(entry, true))}{plan}</> : undefined}
      </TurnProcess>
      {turnGroups.slice(finalIndex).filter(entry => entry[0].kind !== "turn_files" && entry[0].kind !== "user_message").map(entry => renderGroup(entry, true))}
      {turnGroups.filter(entry => entry[0].kind === "turn_files").map(entry => renderGroup(entry))}
    </TurnChangeScope>;
  });
  const rows = entries.flatMap((content, i) => {
    if (!content) return [];
    const first = groups[i][0];
    const completed = first.turnId && first.turnId !== activeTurnId && completions.has(first.turnId);
    const targets = completed ? groupsByTurn.get(first.turnId!)!.flat() : groups[i];
    return [{ id: String(content.key), content, targets: targets.map(item => item.itemId),
      keep: targets.some(item => item.kind === "lan_mention") }];
  });
  return <><ConversationRows rows={rows} />
    {planFirst && renderAgent && <span className="response-agent-badge">{renderAgent(pendingAgent.providerId)}</span>}
    {activeTurnId && planFor(activeTurnId)}
    {!awaitingResponse && !liveGroup && !standaloneActivity && !lastOutput?.turnCompletion && (status || replyText) && (
      <ConversationStatus key={lastOutput?.itemId} status={status} text={replyText} />
    )}
    {awaitingResponse && <AgentPending providerId={pendingAgent.providerId} connecting={pendingAgent.connecting} thinking={thinking} renderAgent={renderAgent}/>}
  </>;

}
export function SubagentPanel({
  item,
  items,
  activeTurnId,
  onClose,
  client,
}: {
  item: TimelineItem;
  items: TimelineItem[];
  activeTurnId?: string;
  client?: CoreClient;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const a = activityOf(item)!;
  const children = items.filter((i) => belongsTo(i, item));
  const [drill, setDrill] = useState<string | null>(null);
  const [unsupported, setUnsupported] = useState(false);
  const [history, setHistory] = useState<Activity[] | null>(null);
  const [error, setError] = useState(false);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let valid = true;
    setHistory(null);
    setError(false);
    if (!a.details?.startsWith("history")) return;
    void invoke<Activity[]>("core_subagent_history", {
      taskId: item.taskId,
      itemId: item.itemId,
    }).then(
      (data) => {
        if (valid) setHistory(data);
      },
      () => {
        if (valid) setError(true);
      },
    );
    return () => {
      valid = false;
    };
  }, [item.taskId, item.itemId, a.details, retry]);
  const nested = drill
    ? items.find((i) => i.itemId === drill && i.itemId !== item.itemId)
    : undefined;
  if (nested)
    return (
      <SubagentPanel
        key={nested.itemId}
        item={nested}
        items={items}
        activeTurnId={activeTurnId}
        client={client}
        onClose={() => setDrill(null)}
      />
    );
  return (
    <aside className="subagent-panel" aria-label={t("activity.subagentProcess")}>
      <header>
        <ActivityIcon kind="subagent" />
        <b>{a.title || a.name || t("activity.category.subagent")}</b>
        <button type="button" aria-label={t("activity.closeSubagent")} onClick={onClose}>
          ✕
        </button>
      </header>
      <div className="subagent-content">
        <p className="subagent-notice">
          {statusText(t, history?.find((entry) => entry.type === "status")?.status ?? a.status)}
        </p>
        {error ? (
          <InlineError onRetry={() => setRetry((n) => n + 1)}>{t("activity.subagentLoadFailed")}</InlineError>
        ) : a.details?.startsWith("history") && history === null ? (
          <LoadingStatus layout="panel">{t("activity.loadingRecords")}</LoadingStatus>
        ) : null}
        {children.length === 0 && !a.details?.startsWith("history") && (
          <p className="subagent-notice">
            {t(a.details === "live_only" ? "activity.liveOnly"
              : a.details === "result_only" ? "activity.resultOnly"
              : a.details === "available" ? "activity.noRecords"
              : "activity.detailsUnsupported")}
          </p>
        )}
        {history !== null && (
          <p className="subagent-notice">
            {t(a.details === "history_partial"
              ? "activity.partialRecords"
              : "activity.records")}{" "}
            <button type="button" onClick={() => setRetry((n) => n + 1)}>
              {t("activity.refresh")}
            </button>
          </p>
        )}
        {children.map((i) => (
          <ActivityRow
            key={i.itemId}
            item={i}
            a={activityOf(i)!}
            active={!!activeTurnId && i.turnId === activeTurnId}
            onSubagent={setDrill}
            client={client}
          />
        ))}
        {history?.map((data, index) => (
          <ActivityRow
            key={index}
            item={item}
            a={data}
            active={false}
            onSubagent={() => setUnsupported(true)}
          />
        ))}
        {history?.length === 0 && (
          <p className="subagent-notice">{t("activity.noRecords")}</p>
        )}
        {unsupported && (
          <p className="subagent-notice">
            {t("activity.subagentDetailsUnsupported")}
          </p>
        )}
        {a.details === "result_only" && a.input != null && <MarkdownMessage text={outputText(a.input)} />}
        {a.output != null && <MarkdownMessage text={outputText(a.output)} />}
      </div>
    </aside>
  );
}
