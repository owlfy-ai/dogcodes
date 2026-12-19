import { lanCall } from "../lanApi";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { providerLabel } from "../agentPresentation";
import { disabledKey, notes, noteEntry } from "./library";
import type { Entry, Env } from "./context";
import { order, preferences, skillEntry, skillId, skillList, searchFiles, bots, selectable } from "./context";
import { changes, commands, type Command } from "../i18n/composer";
import { rank, type Trigger } from "./syntax";

export type MenuItem = Omit<Entry, "ref"> & { key: string; ref?: Entry["ref"]; command?: Command };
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
export function suggestions(ctx: Env, trigger: Trigger, provide: (rows: MenuItem[], loading: boolean, error: string) => void) {
  let alive = true;
  const term = trigger.query;
  const command = trigger.kind === "/" ? commandRows(ctx, term) : [];
  const entries = trigger.kind === "@" ? selectable(ctx) : [];
  const tasks: (() => Promise<Entry[]>)[] = [];
  if (trigger.kind === "@") {
    if (ctx.project || ctx.remote) tasks.push(() => searchFiles(ctx, term));
    if (!ctx.remote) tasks.push(() => bots(ctx));
    if (ctx.project && !ctx.bot) tasks.push(async () => (await notes(ctx)).map(noteEntry));
    const peers = ctx.lan?.catalogs;
    if (peers)
      for (const [key, catalog] of peers)
        for (const p of catalog.projects) {
          if (!p.allowed) continue;
          const task = ctx.lan?.histories.get(key)?.find((t) => t.project === p.id);
          const revision = ctx.lan?.status?.enabled ? ctx.lan.status.links.find((l) => l.key === key)?.revision : undefined;
          const ref = { kind: "peer" as const, key, id: p.id, version: p.version, task: task?.id, revision };
          entries.push({
            label: p.machine + " · " + p.name + " · " + changes(),
            category: "machine",
            hint: p.target ? "SSH" : "LAN",
            disabled: catalog.error,
            ref,
          });
          if (!catalog.error && term && [p.machine, p.name].some((label) => Number.isFinite(rank(label, term.split("·")[0]))))
            tasks.push(async () => {
              const { Project } = await lanCall<{ Project: { agents: string[] } }>({ type: "read", key, project: p.id });
              return enabledAgents(Project.agents, (v) => v, readAgentPreferences()).map((provider) => ({
                label: p.machine + " · " + p.name + " · " + providerLabel(provider),
                category: "machine" as const,
                ref: { ...ref, provider },
              }));
            });
        }
  } else if ((ctx.project || ctx.remote) && (trigger.kind === "$" || term.length > 0)) {
    tasks.push(async () => {
      const disabled = preferences(disabledKey(ctx));
      return (await skillList(ctx)).filter((s) => !disabled.includes(skillId(s))).map((s) => skillEntry(ctx, s));
    });
  }
  let waiting = tasks.length,
    error = "";
  // Rank each batch independently. A slow project or LAN response must
  // never move a visible row out from under the pointer or keyboard cursor.
  let shown = [...command, ...refRows(entries, term)];
  const publish = () => {
    if (alive) provide(shown, !!waiting, error);
  };
  publish();
  const timer = setTimeout(() => {
    for (const load of tasks)
      void load()
        .then((rows) => {
          if (alive && rows.length) shown = shown.concat(refRows(rows, term));
        })
        .catch(() => {
          error = "⚠ " + (ctx.remote?.machine ?? ctx.project?.displayName ?? "");
        })
        .finally(() => {
          waiting--;
          publish();
        });
  }, 110);
  return () => {
    alive = false;
    clearTimeout(timer);
  };
}
