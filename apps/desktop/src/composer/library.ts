import { ulid } from "ulid";
import { executorKey } from "../agentOptions";
import { fail, preferences, type Context, type Entry } from "./context";
import { commands } from "../i18n/composer";

type Note = { id: string; version: number; kind: string; projectId: string; text: string };
export function projectKey(ctx: Context) {
  return JSON.stringify([ctx.remote?.key, ctx.remote?.id, ctx.project?.projectId, ctx.project?.targetId]);
}
export const disabledKey = (ctx: Context) => "disabled." + projectKey(ctx) + "." + executorKey(ctx.current);
const localKey = (ctx: Context) => "notes." + projectKey(ctx);
export async function notes(ctx: Context): Promise<Note[]> {
  if (!ctx.project) return [];
  if (ctx.remote) return preferences(localKey(ctx)).map((row) => JSON.parse(row));
  const rows = await ctx.client?.workflow?.<Note[]>({ type: "memories", projectId: ctx.project.projectId });
  return rows?.filter((n) => n.kind === "note" && n.projectId === ctx.project?.projectId) ?? [];
}
export function noteEntry(n: Note): Entry {
  return {
    category: "context",
    label: n.text.slice(0, 44),
    hint: commands().memory,
    ref: { kind: "memory", id: n.id, version: n.version },
  };
}
export async function saveNote(ctx: Context, previous: Note | undefined, text?: string) {
  const projectId = ctx.project?.projectId;
  if (!projectId) return fail();
  const note = { id: previous?.id ?? "mem_" + ulid(), version: previous?.version ?? 0, kind: "note", text, projectId };
  if (!ctx.remote) {
    if (!ctx.client?.workflow) return fail();
    await ctx.client.workflow({ type: text ? "save_memory" : "delete_memory", ...note });
    return;
  }
  // The LAN protocol does not grant access to the owner's private Bot memory.
  const list = await notes(ctx);
  if (previous && !list.some((n) => n.id === previous.id && n.version === previous.version)) return fail();
  const next = list.filter((n) => n.id !== note.id);
  if (text) next.unshift({ ...note, text, version: note.version + 1 });
  localStorage.setItem("dogcodes.composer." + localKey(ctx), JSON.stringify(next.map((n) => JSON.stringify(n))));
}
