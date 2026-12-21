import { recentWorkspacePaths } from "../recentWorkspaceFiles";
import { lanCopy } from "../i18n/lan";
import { getGlobalResolvedLanguage } from "../i18n";
import { lanCall } from "../lanApi";
import { enabledAgents, readAgentPreferences } from "../agentPreferences";
import { providerLabel } from "../agentPresentation";
import { disabledKey, projectKey } from "./library";
import type { Entry, Env, Ref } from "./context";
import {
  order,
  fileEntry,
  preferences,
  query,
  skillEntry,
  skillId,
  skillList,
  searchFiles,
  bots,
  selectable,
  peerProject,
} from "./context";
import { phrase, commands, unavailable, type Command } from "../i18n/composer";
import { rank, type Trigger } from "./syntax";

export type NativeCommand = { name: string; description: string; hint?: string | null };
type Branch = Extract<Ref, { kind: "machine" | "peer" }>;
export type MenuTrigger = Trigger & { branch?: Branch };
export type MenuItem = Omit<Entry, "ref"> & {
  key: string;
  ref?: Ref;
  command?: Command;
  native?: NativeCommand;
  stale?: boolean;
  branch?: Branch;
  back?: boolean;
  display?: string;
};
export type SlashSearch = {
  owner: string;
  commands?: Promise<NativeCommand[]>;
  resolved?: NativeCommand[];
  skills?: Promise<Entry[]>;
  matches?: Entry[];
};
export type FileSearch = { start: number; scope: string; files: MenuItem[] };
export const recentKey = (ctx: Env) => "recent." + projectKey(ctx);
const workspace = {
  diff: "changes",
  commit: "changes",
  run: "runs",
  terminal: "terminal",
  browser: "browser",
  phone: "phone",
} as const;
export function available(ctx: Env): Command[] {
  const list: Command[] = [];
  if (ctx.start) list.push("new");
  list.push("model");
  const supports = (feature: string) => !ctx.features || ctx.features.includes(feature);
  if (ctx.task && ctx.open) {
    if (ctx.onFork && supports("fork")) list.push("fork");
    if (supports("reviews")) list.push("side", "review");
    if (!ctx.running && ctx.agents.length > 1) list.push("handoff");
    if (ctx.fresh && supports("reviews")) list.push("compact");
  }
  if (ctx.project || ctx.remote) list.push("skills");
  if (ctx.task && ctx.open) {
    for (const name of Object.keys(workspace) as (keyof typeof workspace)[]) if (supports(workspace[name])) list.push(name);
    if (supports("reviews") && ctx.agents.length > 1) list.push("compare");
  }
  return list;
}
export const nativeOnly = new Set(["usage", "test", "verify", "fix"]);
export function alias(name: string) {
  return name === "btw" ? "side" : name === "agent" ? "model" : name;
}
export function commandRows(ctx: Env, term: string): MenuItem[] {
  const names = commands();
  const search = alias(term.toLowerCase());
  return available(ctx)
    .filter((name) => name !== "compare" || term)
    .map(
      (command): MenuItem => ({
        key: command,
        command,
        label: "/" + command,
        hint: names[command],
        category: Object.hasOwn(workspace, command) ? "workspace" : "command",
      })
    )
    .filter((r) => Number.isFinite(rank(r.command!, search)) || (term && r.hint?.toLowerCase().includes(term.toLowerCase())))
    .sort((a, b) => rank(a.command!, search) - rank(b.command!, search));
}

export async function nativeCommands(ctx: Env) {
  if (!ctx.task || ctx.running || ctx.bot || !ctx.current || !(ctx.project || ctx.remote)) return [];
  const rows = await query<NativeCommand[]>(ctx, { kind: "commands", executor: ctx.current });
  const seen = new Set<string>();
  return (Array.isArray(rows) ? rows : []).filter((row) => {
    if (!row || typeof row.name !== "string" || typeof row.description !== "string" || !/^[a-z][\w:.-]{0,79}$/i.test(row.name))
      return false;
    const name = row.name.toLowerCase();
    if (seen.has(name) || (Object.hasOwn(commands(), name) && name !== "compact")) return false;
    seen.add(name);
    return true;
  });
}
function nativeRows(ctx: Env, term: string, rows: NativeCommand[]): MenuItem[] {
  return rows
    .filter((r) => isFinite(rank(r.name, term)) || r.description.toLowerCase().includes(term.toLowerCase()))
    .map((native) => ({
      key: "native:" + native.name,
      category: "native",
      label: "/" + native.name,
      hint: [
        providerLabel(ctx.current!.providerId),
        native.hint,
        native.description || (native.name === "compact" ? phrase.nativeCompact() : ""),
      ]
        .filter(Boolean)
        .join(" · "),
      native,
    }));
}

export function refRows(all: Entry[], term: string, recent: string[] = []): MenuItem[] {
  const groups = new Map<string, MenuItem[]>();
  for (const row of order(all, term, recent)) {
    const key = JSON.stringify(row.ref);
    const category = !term && recent.includes(key) ? "recent" : row.category;
    const list = groups.get(category) ?? [];
    const branch = row.ref.kind === "machine" || (row.ref.kind === "peer" && !row.ref.provider) ? row.ref : undefined;
    list.push({ ...row, key, category, branch });
    groups.set(category, list);
  }
  return Array.from(groups.values()).flat();
}

function computers(ctx: Env, term: string, branch?: Branch) {
  const entries: Entry[] = [];
  if (!ctx.lan?.status?.enabled) return entries;
  for (const [key, catalog] of ctx.lan.catalogs) {
    if (branch && key !== branch.key) continue;
    const revision = ctx.lan.status.links.find((l) => l.key === key)?.revision;
    if (!revision || catalog.error || (branch && revision !== branch.revision)) continue;
    if (catalog.name && catalog.assistants) {
      const ready = enabledAgents(catalog.assistants, (id) => id, readAgentPreferences());
      const disabled = ready.length ? undefined : lanCopy(getGlobalResolvedLanguage()).noAgents;
      entries.push({
        label: catalog.name,
        category: "machine",
        hint: disabled ?? phrase.machineChat(),
        disabled: branch ? disabled : undefined,
        ref: { kind: "machine", key, revision },
      });
      if (term || branch)
        for (const bot of catalog.bots ?? []) {
          if (!branch && !Number.isFinite(rank(bot.name, term))) continue;
          entries.push({
            label: catalog.name + " · " + bot.name,
            category: "bot",
            hint: phrase.remoteBot(),
            ref: { kind: "remoteBot", key, revision, id: bot.id },
          });
        }
    }
    for (const p of catalog.projects) {
      if (!branch && (!term || !Number.isFinite(rank(p.name, term)))) continue;
      const task = ctx.lan.histories.get(key)?.find((t) => t.project === p.id);
      entries.push({
        label: p.machine + " · " + p.name,
        category: "project",
        hint: phrase.remoteChat(),
        ref: { kind: "peer", key, id: p.id, version: p.version, task: task?.id, revision },
      });
    }
  }
  return entries;
}
export function suggestions(
  ctx: Env,
  trigger: MenuTrigger,
  provide: (rows: MenuItem[], loading: boolean, error: string) => void,
  search?: FileSearch,
  slash?: SlashSearch
) {
  let alive = true;
  const { query: term, branch } = trigger;
  const visits =
    trigger.kind === "@" && !branch && (ctx.remote || ctx.project)
      ? recentWorkspacePaths(ctx.task ?? recentKey(ctx)).map((file) => fileEntry(ctx, file))
      : [];
  const recent = [...visits.map((row) => JSON.stringify(row.ref)), ...preferences(recentKey(ctx))];
  if (branch) {
    const rows = computers(ctx, "", branch);
    const parent = rows.find((r) => r.ref.kind === "machine");
    const title = parent?.label ?? "";
    const back: MenuItem = { key: "back", back: true, label: "‹ " + title, category: "machine", hint: phrase.back() };
    const asItem = (row: Entry, display: string, branch?: Branch): MenuItem => ({
      ...row,
      display,
      branch,
      key: JSON.stringify(row.ref),
    });
    if (branch.kind === "machine") {
      provide(
        [
          back,
          ...rows.map((row) =>
            asItem(
              row,
              row.ref.kind === "machine"
                ? phrase.runHere()
                : row.label.startsWith(title + " · ")
                ? row.label.slice(title.length + 3)
                : row.label,
              row.ref.kind === "peer" ? row.ref : undefined
            )
          ),
        ],
        false,
        ""
      );
    } else {
      const project = rows.find(
        (row) => row.ref.kind === "peer" && row.ref.id === branch.id && row.ref.version === branch.version
      );
      if (project) {
        back.label = "‹ " + project.label;
        const base = [back, asItem(project, phrase.defaultAgent())];
        provide(base, true, "");
        void lanCall<{ Project: { agents: string[] } }>({ type: "read", key: branch.key, project: branch.id })
          .then(({ Project }) => {
            if (!alive) return;
            peerProject(ctx, branch);
            const agents = enabledAgents(Project.agents, (id) => id, readAgentPreferences());
            if (!agents.length) {
              provide([back, { ...base[1], disabled: lanCopy(getGlobalResolvedLanguage()).noAgents }], false, "");
              return;
            }
            provide(
              [
                ...base,
                ...agents.map((provider) =>
                  asItem(
                    {
                      label: project.label + " · " + providerLabel(provider),
                      hint: phrase.remoteChat(),
                      category: "agent",
                      ref: { ...branch, provider },
                    },
                    providerLabel(provider)
                  )
                ),
              ],
              false,
              ""
            );
          })
          .catch(() => {
            if (alive) provide([back], false, unavailable());
          });
      } else provide([back], false, unavailable());
    }
    return () => {
      alive = false;
    };
  }

  const command = trigger.kind === "/" ? commandRows(ctx, term) : [];
  const entries = trigger.kind === "@" ? [...(term ? [] : visits), ...selectable(ctx, term), ...computers(ctx, term)] : [];
  const tasks: (() => Promise<Entry[]>)[] = [];
  const loadFiles = () => searchFiles(ctx, term);
  if (trigger.kind === "@") {
    if (ctx.project || ctx.remote) tasks.push(loadFiles);
    if (!ctx.remote && (ctx.hub ?? ctx.client)?.workflow) tasks.push(() => bots(ctx));
  } else if ((ctx.project || ctx.remote) && (trigger.kind === "$" || term.length > 0)) {
    const loadSkills = async () => {
      const disabled = preferences(disabledKey(ctx));
      return (await skillList(ctx)).filter((s) => !disabled.includes(skillId(s))).map((s) => skillEntry(ctx, s));
    };
    if (!slash?.matches)
      tasks.push(async () => {
        if (!slash) return loadSkills();
        const rows = await (slash.skills ??= loadSkills());
        slash.matches = rows;
        return rows;
      });
  }
  const loadNative = trigger.kind === "/" && !!ctx.task && !ctx.running && !!ctx.current && !slash?.resolved;
  let native: MenuItem[] = slash?.resolved ? nativeRows(ctx, term, slash.resolved) : [];
  let waiting = tasks.length + Number(loadNative);
  let error = "";
  const immediate = refRows(term && slash?.matches ? slash.matches : entries, term, recent);
  for (const item of immediate) {
    if (item.branch?.kind !== "machine") continue;
    const catalog = ctx.lan?.catalogs.get(item.branch.key);
    if (!catalog?.projects.length && !catalog?.bots?.length) {
      item.branch = undefined;
      if (!enabledAgents(catalog?.assistants ?? [], (id) => id, readAgentPreferences()).length) item.disabled = item.hint;
    }
  }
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
      batches.set(
        loadFiles,
        matches.filter((row) => !immediate.some((early) => early.key === row.key))
      );
    }
  }
  const publish = () => {
    const compact = native.find((r) => r.native?.name.toLowerCase() === "compact");
    const replace = compact && command.some((r) => r.command === "compact");
    const builtins = replace
      ? command.map((row) => (row.command === "compact" ? { ...compact, key: row.key, category: row.category } : row))
      : command;
    let rows = builtins.concat(
      native.filter((row) => !replace || row !== compact),
      immediate,
      ...batches.values()
    );
    if (trigger.kind === "/" && term) {
      const names = new Set(rows.filter((r) => !!r.command || !!r.native).map((r) => r.label.slice(1).toLowerCase()));
      rows = rows.filter((row) => row.ref?.kind !== "skill" || !names.has(row.label.toLowerCase()));
      rows.sort((a, b) => rank(a.label.replace(/^\//, ""), term) - rank(b.label.replace(/^\//, ""), term));
    }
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
      batch = refRows(rows, term, recent);
    } catch {
      if (!alive) return;
      error = "⚠ " + (ctx.remote?.machine ?? ctx.project?.displayName ?? "");
    }
    if (load === loadFiles && search) {
      search.files = batch;
      if (visits.length) batch = batch.filter((row) => !immediate.some((early) => early.key === row.key));
    }
    batches.set(load, batch);
    waiting--;
    publish();
  }
  publish();
  const timer = setTimeout(() => {
    if (loadNative) {
      // One lookup per open menu. Revalidate the command at submission.
      const commands = slash ? (slash.commands ??= nativeCommands(ctx)) : nativeCommands(ctx);
      void commands
        .then((rows) => {
          if (slash) slash.resolved = rows;
          if (alive) native = nativeRows(ctx, term, rows);
        })
        .catch(() => {})
        .finally(() => {
          if (alive) {
            waiting--;
            publish();
          }
        });
    }
    for (const load of tasks) void run(load);
  }, 110);
  return () => {
    alive = false;
    clearTimeout(timer);
  };
}
