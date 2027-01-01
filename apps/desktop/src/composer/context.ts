import { disabledKey, notes } from "./library";
import type { CoreClient, ExecutorRef, ProjectSummary, TaskId, TaskSummary, TimelineItem } from "@dogcodes/protocol";
import { invoke } from "@tauri-apps/api/core";
import { executorKey } from "../agentOptions";
import { providerLabel } from "../agentPresentation";
import { lanCall } from "../lanApi";
import type { LanProject, useLan } from "../LanProjects";
import { projectHost } from "../projectRuntime";
import { reviewClient } from "../reviewClient";
import type { OutputBatch } from "../terminalClient";
import { changes, findings, group, issue, phrase, unavailable, type Panel } from "../i18n/composer";
import { rank, splitContext } from "./syntax";

export type Context = {
  scope: string;
  startMentionThread?: (title: string) => Promise<TaskId>;
  project?: ProjectSummary | null;
  projects: ProjectSummary[];
  task?: TaskId | null;
  features?: readonly string[];
  running?: boolean;
  tasks?: TaskSummary[];
  timeline: TimelineItem[];
  remote?: LanProject;
  client?: CoreClient;
  hub?: CoreClient;
  bot?: boolean;
  botId?: string | null;
  botAfter?: number;
  botName?: string;
  hasAttachments?: boolean;
  agents: { executor: ExecutorRef; detail?: string | null }[];
  current?: ExecutorRef | null;
  fresh?: (text: string) => void;
  start?: () => void;
  open?: (panel: Panel) => void;
  openTask?: (id: TaskId) => void;
  switchAgent?: (executor: ExecutorRef) => void;
  onFork?: (id: TaskId) => void | Promise<void>;
  memory?: () => void;
  botMessages?: { id: string; text: string; role?: string; projectId?: string }[];
};
export type Env = Context & { lan: ReturnType<typeof useLan> };
export type Skill = { root: number; name: string; description: string; path: string; source: string; version: string };
type Match = { root: number; path: string; directory: boolean };
export type Ref =
  | { kind: "file"; file: Match }
  | { kind: "skill"; skill: Skill; provider: string }
  | { kind: "changes" | "issue" | "findings" }
  | { kind: "history"; id: TaskId; version: number }
  | { kind: "memory"; id: string; version: number }
  | { kind: "message"; id: string }
  | { kind: "project"; id: string; version?: number; target?: string | null }
  | { kind: "bot"; id: string | null }
  | { kind: "agent"; executor: ExecutorRef }
  | { kind: "remoteBot"; key: string; revision: string; id: string | null }
  | { kind: "machine"; key: string; revision: string }
  | { kind: "peer"; key: string; id: string; version: number; task?: string; provider?: string; revision?: string };
export type Entry = { label: string; hint?: string; category: keyof ReturnType<typeof group>; ref: Ref; disabled?: string };
export type Binding = Entry & { token: string; scope: string };
export type Material = { title: string; text: string; preview?: string; digest?: string; panel?: Panel };
export const fail = (): never => {
  throw new Error(unavailable());
};
export function identity(ctx: Context) {
  const p = ctx.project,
    r = ctx.remote;
  return JSON.stringify([ctx.scope, r?.key, r?.id, r?.version, p?.projectId, p?.streamVersion, p?.targetId]);
}
export async function query<T>(ctx: Context, action: Record<string, unknown>): Promise<T> {
  const r = ctx.remote,
    p = ctx.project;
  if (r) {
    const answer = await lanCall<{ Composer: T }>({
      type: "composer",
      key: r.key,
      query: { project: r.id, version: r.version, task: r.task?.id, action },
    });
    return answer.Composer;
  }
  if (!p) return fail();
  return invoke<T>("core_composer_context", {
    query: { project: p.projectId, version: p.streamVersion ?? 0, task: ctx.task ?? undefined, action },
  });
}
export const skillList = (ctx: Context) => query<Skill[]>(ctx, { kind: "skills" });
export const skillId = (s: Skill) => s.source + "/" + s.path;
export function preferences(scope: string): string[] {
  try {
    const result = JSON.parse(localStorage.getItem("dogcodes.composer." + scope) ?? "[]");
    return Array.isArray(result) ? result : [];
  } catch {
    return [];
  }
}
export function remember(scope: string, value: string[]) {
  try {
    localStorage.setItem("dogcodes.composer." + scope, JSON.stringify(value));
  } catch {
    /* optional */
  }
}
export function skillEntry(ctx: Context, skill: Skill): Entry {
  return {
    category: "skill",
    label: skill.name,
    hint: skill.source + " · " + skill.description,
    ref: { kind: "skill", skill, provider: executorKey(ctx.current) },
  };
}
function msgLabel(item: TimelineItem) {
  return clean(splitContext(item.text).message.replace(/\s+/g, " ").trim(), 50);
}
export function selectable(ctx: Env, term = ""): Entry[] {
  const entries: Entry[] = [];
  for (const { executor, detail } of ctx.bot ? [] : ctx.agents)
    entries.push({
      label: providerLabel(executor.providerId),
      hint: [phrase.execution(), detail || ctx.remote?.machine || ctx.project?.displayName].filter(Boolean).join(" · "),
      category: "agent",
      ref: { kind: "agent", executor },
    });
  if (!ctx.remote)
    for (const p of ctx.projects.filter((p) => (p.targetId ?? null) === (ctx.project?.targetId ?? null)))
      entries.push({
        label: p.displayName,
        hint: phrase.reference() + " · " + p.path,
        category: "project",
        ref: { kind: "project", id: p.projectId, version: p.streamVersion, target: p.targetId },
      });
  for (const row of ctx.tasks ?? [])
    if (row.projectId === ctx.project?.projectId && row.taskId !== ctx.task)
      entries.push({
        label: row.title,
        category: "history",
        hint: row.updatedAt?.slice(0, 10),
        ref: { kind: "history", id: row.taskId, version: row.streamVersion },
      });
  if (ctx.remote)
    for (const row of ctx.lan?.histories.get(ctx.remote.key) ?? [])
      if (row.project === ctx.remote.id && row.id !== ctx.remote.task?.id)
        entries.push({
          label: row.title,
          hint: ctx.remote.machine,
          category: "history",
          ref: { kind: "history", id: row.id as TaskId, version: row.version },
        });
  if (!term) return entries;
  if (ctx.task) entries.push({ label: changes(), category: "context", ref: { kind: "changes" } });
  for (const m of ctx.botMessages?.slice().reverse() ?? [])
    if (m.text.trim()) entries.push({ label: clean(m.text, 50), category: "message", ref: { kind: "message", id: m.id } });
  for (const m of ctx.timeline.slice().reverse())
    if (["user_message", "assistant_message"].includes(m.kind) && m.text.trim())
      entries.push({
        label: msgLabel(m),
        hint: m.occurredAt?.slice(0, 16).replace("T", " "),
        category: "message",
        ref: { kind: "message", id: m.itemId },
      });
  return entries;
}

export async function searchFiles(ctx: Context, term: string): Promise<Entry[]> {
  if (!ctx.project && !ctx.remote) return [];
  const data = await query<{ files: Match[] }>(ctx, { kind: "files", query: term });
  return data.files.map((file) => fileEntry(ctx, file));
}
export function fileEntry(ctx: Context, file: Match): Entry {
  return {
    category: "file",
    label: (file.path.split("/").at(-1) ?? file.path) + (file.directory ? "/" : ""),
    hint: [ctx.remote?.machine, "#" + (file.root + 1), file.path].filter(Boolean).join(" · "),
    ref: { kind: "file", file: { root: file.root, path: file.path, directory: file.directory } },
  };
}
export async function bots(ctx: Context): Promise<Entry[]> {
  const hub = ctx.hub ?? ctx.client;
  const rows = await hub?.workflow?.<{ id: string | null; name: string }[]>({ type: "bots" });
  return (rows ?? [])
    .filter((b) => !ctx.bot || b.id !== (ctx.botId ?? null))
    .map((b) => ({ category: "bot", label: b.name, hint: phrase.askBot(), ref: { kind: "bot", id: b.id } }));
}
export function order(rows: Entry[], term: string, recent: string[] = []) {
  const weighted = rows
    .map((row, index) => {
      // Explanatory text such as "run with this Agent" is not a search key.
      const detail =
        row.ref.kind === "file"
          ? row.ref.file.path
          : row.ref.kind === "skill" || row.ref.kind === "project"
          ? row.hint
          : undefined;
      const score = Math.min(rank(row.label, term), detail ? rank(detail, term) + 1 : Infinity);
      const last = recent.indexOf(JSON.stringify(row.ref));
      return { score, index, row, last: last < 0 ? 100 : last };
    })
    .filter((r) => isFinite(r.score))
    .sort((a, b) => a.score - b.score || a.last - b.last || a.index - b.index);
  const counts = new Map<string, number>();
  return weighted.flatMap(({ row }) => {
    const num = counts.get(row.category) ?? 0;
    counts.set(row.category, num + 1);
    return num < (row.category === "file" ? 20 : term ? 40 : 8) ? [row] : [];
  });
}
export function clean(value: string, limit = 2200) {
  const out = value
    .replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "")
    .replace(/(bearer\s+|(?:token|secret|password|api[_-]?key|authorization)\s*[:=]\s*)[^\s,]+/gi, "$1***")
    .replace(/\b(?:sk-|ghp_|github_pat_)[A-Za-z0-9_-]{10,}/g, "***");
  return out.length > limit ? out.slice(0, limit) + " … " + phrase.truncated() : out;
}
export async function recentError(ctx: Context): Promise<string> {
  if (!ctx.task || !ctx.project) return fail();
  const host = projectHost(ctx.task);
  const all = await host.terminal().list(ctx.remote?.id ?? ctx.project.projectId);
  const row = all
    .filter((v) => v.taskId === ctx.task || v.taskId === ctx.remote?.task?.id || !v.taskId)
    .filter((v) => v.status === "failed" || (v.exitCode != null && v.exitCode !== 0))
    .sort((a, b) => b.createdAt - a.createdAt)[0];
  if (!row) throw new Error(phrase.noFailedRunAvailable());
  const batch = await host.output<OutputBatch>(row.id, Math.max(0, row.outputEnd - 4096));
  if (batch.info.epoch !== row.epoch) return fail();
  return clean(
    [
      row.label,
      new Date(row.createdAt).toLocaleString(),
      row.error,
      new TextDecoder().decode(new Uint8Array(batch.bytes)).slice(-1800),
    ]
      .filter(Boolean)
      .join("\n")
  );
}
export async function summary(items: TimelineItem[]) {
  return clean(
    items
      .filter((i) => ["user_message", "assistant_message"].includes(i.kind))
      .slice(-6)
      .map((i) => (i.kind === "user_message" ? "User: " : "Agent: ") + clean(splitContext(i.text).message, 450))
      .join("\n")
  );
}
function historyText(text: string) {
  if (!text.trim()) throw new Error(phrase.emptyHistory());
  return text;
}
// Keep references on the execution host. Reading their contents is an
// explicit action on a chip, never part of sending a normal turn.
function hostPath(base: string, path: string) {
  const separator = base.includes("\\") ? "\\" : "/";
  return base.replace(/[\\/]+$/, "") + separator + path.replaceAll("/", separator);
}
export async function material(ctx: Env, b: Binding, detail = false): Promise<Material> {
  if (b.scope !== identity(ctx)) return fail();
  const r = b.ref,
    title = b.label,
    task = ctx.task;
  switch (r.kind) {
    case "file": {
      const { root, path, directory } = r.file;
      if (!Number.isInteger(root) || root < 0 || !path || path.startsWith("/") || path.split(/[\\/]/).includes(".."))
        return fail();
      const local = ctx.remote ? undefined : ctx.project;
      const cwd = ctx.tasks?.find((t) => t.taskId === task && t.projectId === local?.projectId)?.workingDirectory;
      const base = local && [cwd || local.path, ...local.additionalDirectories][root];
      if (!ctx.remote && !base) return fail();
      const relative = path + (directory ? "/" : "");
      const text = base ? hostPath(base, relative) : (root ? "#" + (root + 1) + "/" : "./") + relative;
      if (!detail) return { title, text };
      const result = await query<{ text?: string | null; truncated?: boolean; count?: number }>(ctx, {
        kind: "inspect",
        root,
        path,
        directory,
      });
      return {
        title,
        text,
        panel: "files",
        preview:
          result.text == null
            ? phrase.unsupportedFile()
            : clean(result.text, 3000) + (result.truncated || (result.count ?? 0) > 32 ? "\n… " + phrase.truncated() : ""),
      };
    }
    case "skill": {
      const s = r.skill;
      if (r.provider !== executorKey(ctx.current) || preferences(disabledKey(ctx)).includes(skillId(s))) return fail();
      const current = (await skillList(ctx)).find(
        (row) => skillId(row) === skillId(s) && row.root === s.root && row.version === s.version
      );
      if (!current) return fail();
      const value = await query<{ text: string; version: string; truncated: boolean }>(ctx, {
        kind: "skill",
        root: s.root,
        path: s.path,
      });
      if (value.version !== s.version || !value.text) return fail();
      const native =
        ctx.current?.providerId === "codex" ? "$" + s.name : ctx.current?.providerId === "claude-code" ? "/" + s.name : s.name;
      if (value.truncated) return fail();
      return { title, text: native + " [" + skillId(s) + "]\n" + clean(value.text, 64000), digest: s.version };
    }
    case "changes": {
      if (!task) return fail();
      const snap = await reviewClient.query({ taskId: task, mode: "uncommitted" });
      if (snap.roots.some((root) => root.error)) return fail();
      const text = snap.roots
        .flatMap((root, i) => root.files.map((f) => "#" + (i + 1) + "/" + f.path + " (" + f.kind + ")"))
        .join("\n");
      return {
        title,
        text: clean(text || phrase.noChanges()),
        panel: "changes",
        digest: JSON.stringify(snap.roots.map((x) => x.files)),
      };
    }
    case "issue":
      return { title, text: await recentError(ctx), panel: "run" };
    case "findings": {
      if (!task) return fail();
      const runs = await ctx.client?.turnReviews?.(task);
      const run = runs
        ?.filter(
          (run) => (!run.request.consultation || run.request.consultation.mode === "review") && (run.result || run.report)
        )
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt))[0];
      if (!run) throw new Error(phrase.noReviewResults());
      return {
        title,
        text: clean(run.createdAt + " " + run.request.executor.providerId + "\n" + (run.result || JSON.stringify(run.report))),
        panel: "changes",
      };
    }
    case "agent": {
      if (!ctx.agents.some((x) => executorKey(x.executor) === executorKey(r.executor))) return fail();
      return { title, text: [title, b.hint].filter(Boolean).join(" · ") };
    }
    case "project": {
      const project = (await (ctx.hub ?? ctx.client)?.bootstrap())?.projects.find(
        (p) => p.projectId === r.id && p.streamVersion === r.version && p.targetId === r.target
      );
      if (!project) return fail();
      if (ctx.remote || (project.targetId ?? null) !== (ctx.project?.targetId ?? null)) return fail();
      return { title, text: [project.path, ...project.additionalDirectories].join("\n") };
    }
    case "bot": {
      if (!(await bots(ctx)).some((x) => x.ref.kind === "bot" && x.ref.id === r.id && x.label === title)) return fail();
      return { title, text: title };
    }
    case "memory": {
      const note = (await notes(ctx)).find((n) => n.id === r.id && n.version === r.version);
      if (!note) return fail();
      return { title, text: clean(note.text) };
    }
    case "message": {
      const message = ctx.bot ? ctx.botMessages?.find((i) => i.id === r.id) : ctx.timeline.find((i) => i.itemId === r.id);
      if (!message) return fail();
      return { title, text: clean(splitContext(message.text).message) };
    }
    case "history": {
      if (ctx.remote) {
        const { Conversation: c } = await lanCall<{ Conversation: { messages: TimelineItem[]; version: number } }>({
          type: "conversation",
          key: ctx.remote.key,
          project: ctx.remote.id,
          task: r.id,
        });
        if (c.version !== r.version) return fail();
        return { title, text: historyText(await summary(c.messages)) };
      }
      const client = ctx.hub ?? ctx.client;
      if (
        !client ||
        !(await client.bootstrap()).tasks.some(
          (t) => t.taskId === r.id && t.projectId === ctx.project?.projectId && t.streamVersion === r.version
        )
      )
        return fail();
      return { title, text: historyText(await summary(await client.timeline(r.id))) };
    }
    case "remoteBot":
      return { title, text: remoteBotLabel(ctx, r) + " · " + phrase.remoteBot() };
    case "machine": {
      const host = peerMachine(ctx, r);
      return { title, text: host.name + " · " + phrase.machineChat() };
    }
    case "peer": {
      const p = peerProject(ctx, r);
      return { title, text: [phrase.remoteChat(), p.machine, p.name, r.provider].filter(Boolean).join(" · ") };
    }
  }
}

export function peerMachine(ctx: Env, r: Extract<Ref, { kind: "machine" | "remoteBot" }>) {
  const catalog = ctx.lan?.catalogs.get(r.key);
  if (
    !catalog?.name ||
    !catalog.assistants ||
    catalog.error ||
    !ctx.lan?.status?.enabled ||
    !ctx.lan.status.links.some((l) => l.key === r.key && l.revision === r.revision)
  )
    return fail();
  return { name: catalog.name, agents: catalog.assistants, bots: catalog.bots };
}

export function remoteBotLabel(ctx: Env, r: Extract<Ref, { kind: "remoteBot" }>) {
  const host = peerMachine(ctx, r);
  const bot = host.bots?.find((b) => b.id === r.id);
  if (!bot) return fail();
  return host.name + " · " + bot.name;
}

export function peerProject(ctx: Env, r: Extract<Ref, { kind: "peer" }>) {
  const catalog = ctx.lan?.catalogs.get(r.key);
  const p = catalog?.projects.find((p) => p.id === r.id && p.version === r.version);
  if (
    !p ||
    catalog?.error ||
    !ctx.lan?.status?.enabled ||
    !ctx.lan.status.links.some((l) => l.key === r.key && l.revision === r.revision)
  )
    return fail();
  return p;
}
