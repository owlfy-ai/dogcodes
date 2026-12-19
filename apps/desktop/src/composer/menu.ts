import { lanCopy } from "../i18n/lan";
import { getGlobalResolvedLanguage } from "../i18n";
import { lanCall } from "../lanApi";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { providerLabel } from "../agentPresentation";
import { disabledKey, notes, noteEntry } from "./library";
import type { Entry, Env } from "./context";
import { order, preferences, skillEntry, skillId, skillList, searchFiles, bots, selectable } from "./context";
import { phrase, commands, type Command } from "../i18n/composer";
import { rank, type Trigger } from "./syntax";

export type MenuItem = Omit<Entry, "ref"> & { key: string; ref?: Entry["ref"]; command?: Command; stale?: boolean };
export type FileSearch = { start: number; scope: string; files: MenuItem[] };
export function available(ctx: Env): Command[] {
  const list: Command[] = ["agent", "model", "usage"];
  if (ctx.start) list.unshift("new");
  if (ctx.project || ctx.remote) list.push("skills", "memory");
  else if (ctx.memory) list.push("memory");
  if (ctx.task && ctx.open)
    list.push(
      "diff",
      "run",
      "commit",
      "terminal",
      "browser",
      "phone",
      "review",
      "fork",
      "side",
      "btw",
      "compare",
      "test",
      "fix",
      "verify",
      "compact",
      "handoff"
    );
  return list;
}
export function commandRows(ctx: Env, term: string): MenuItem[] {
  const names = commands();
  return available(ctx)
    .map((command) => ({ key: command, command, label: "/" + command, hint: names[command], category: "command" as const }))
    .filter((r) => Number.isFinite(rank(r.command, term)) || r.hint.toLowerCase().includes(term.toLowerCase()))
    .sort((a, b) => rank(a.command, term) - rank(b.command, term));
}
export function refRows(all: Entry[], term: string) {
  const groups = new Map<string, MenuItem[]>();
  for (const row of order(all, term)) {
    const list = groups.get(row.category) ?? [];
    list.push({ ...row, key: JSON.stringify(row.ref) });
    groups.set(row.category, list);
  }
  return Array.from(groups.values()).flat();
}
export function suggestions(
  ctx: Env,
  trigger: Trigger,
  provide: (rows: MenuItem[], loading: boolean, error: string) => void,
  search?: FileSearch
) {
  let alive = true;
  const term = trigger.query;
  const command = trigger.kind === "/" ? commandRows(ctx, term) : [];
  const entries = trigger.kind === "@" ? selectable(ctx) : [];
  const tasks: (() => Promise<Entry[]>)[] = [];
  const loadFiles = () => searchFiles(ctx, term);
  if (trigger.kind === "@") {
    if (ctx.project || ctx.remote) tasks.push(loadFiles);
    if (!ctx.remote) tasks.push(() => bots(ctx));
    if (ctx.project && !ctx.bot) tasks.push(async () => (await notes(ctx)).map(noteEntry));
    const peers = ctx.lan?.catalogs;
    if (peers)
      for (const [key, catalog] of peers) {
        const revision = ctx.lan?.status?.enabled ? ctx.lan.status.links.find((l) => l.key === key)?.revision : undefined;
        if (!revision || catalog.error) continue;
        if (catalog.name && catalog.assistants) {
          const ready = enabledAgents(catalog.assistants, (id) => id, readAgentPreferences());
          const disabled = ready.length ? undefined : lanCopy(getGlobalResolvedLanguage()).noAgents;
          entries.push({
            label: catalog.name,
            category: "machine",
            hint: disabled ?? phrase.machineChat(),
            disabled,
            ref: { kind: "machine", key, revision },
          });
          for (const bot of catalog.bots ?? []) {
            entries.push({
              label: catalog.name + " · " + bot.name,
              category: "machine",
              hint: phrase.remoteBot(),
              ref: { kind: "remoteBot", key, revision, id: bot.id },
            });
          }
        }
        for (const p of catalog.projects) {
          const task = ctx.lan?.histories.get(key)?.find((t) => t.project === p.id);
          const ref = { kind: "peer" as const, key, id: p.id, version: p.version, task: task?.id, revision };
          entries.push({
            label: p.machine + " · " + p.name,
            category: "machine",
            hint: phrase.remoteChat(),
            ref,
          });
          if (term && [p.machine, p.name].some((label) => Number.isFinite(rank(label, term.split("·")[0]))))
            tasks.push(async () => {
              const { Project } = await lanCall<{ Project: { agents: string[] } }>({ type: "read", key, project: p.id });
              return enabledAgents(Project.agents, (v) => v, readAgentPreferences()).map((provider) => ({
                label: p.machine + " · " + p.name + " · " + providerLabel(provider),
                hint: phrase.remoteChat(),
                category: "machine" as const,
                ref: { ...ref, provider },
              }));
            });
        }
      }
  } else if ((ctx.project || ctx.remote) && (trigger.kind === "$" || term.length > 0)) {
    tasks.push(async () => {
      const disabled = preferences(disabledKey(ctx));
      return (await skillList(ctx)).filter((s) => !disabled.includes(skillId(s))).map((s) => skillEntry(ctx, s));
    });
  }
  let waiting = tasks.length;
  let error = "";
  const immediate = [...command, ...refRows(entries, term)];
  // Map preserves arrival order. Replacing the file batch in place won't
  // move another source above it when e.g. bots finish first.
  const batches = new Map<typeof loadFiles, MenuItem[]>();
  if (search?.files.length) {
    const matches = search.files.filter(
      (row) => Number.isFinite(rank(row.label, term)) || Number.isFinite(rank(row.hint ?? "", term))
    );
    if (matches.length) {
      // A subsequent keystroke can arrive before the next request even
      // starts. Never bring already filtered-out rows back as placeholders.
      search.files = matches;
      batches.set(loadFiles, matches);
    }
  }
  const publish = () => {
    let rows = immediate.concat(...batches.values());
    // The previous page may not contain the next match. Keep it painted
    // through debounce and I/O, but don't allow picking an unrelated file.
    if (!rows.length && search?.files.length && !batches.has(loadFiles))
      rows = search.files.map((row) => ({ ...row, stale: true }));
    provide(rows, !!waiting, error);
  };
  async function run(load: typeof loadFiles) {
    let batch: MenuItem[] = [];
    try {
      const rows = await load();
      if (!alive) return;
      batch = refRows(rows, term);
    } catch {
      if (!alive) return;
      error = "⚠ " + (ctx.remote?.machine ?? ctx.project?.displayName ?? "");
    }
    if (load === loadFiles && search) search.files = batch;
    batches.set(load, batch);
    waiting--;
    publish();
  }
  publish();
  const timer = setTimeout(() => {
    for (const load of tasks) void run(load);
  }, 110);
  return () => {
    alive = false;
    clearTimeout(timer);
  };
}
