export type Trigger = { kind: "@" | "/" | "$"; start: number; end: number; query: string };
export function triggerAt(value: string, position: number): Trigger | null {
  const left = value.slice(0, position);
  // Don't interpret inline or fenced code, URLs, e-mail or scoped package versions.
  if ((left.match(/^```/gm)?.length ?? 0) % 2 || (left.split("\n").at(-1)!.match(/`/g)?.length ?? 0) % 2) return null;
  const match = /([@/$])([^\s@$【】`，。！？；]*)$/u.exec(left);
  if (!match || !match[1]) return null;
  const start = match.index;
  const before = left.slice(0, start);
  const kind = match[1] as Trigger["kind"];
  const query = match[2];
  if (kind === "/") {
    if (before.trim() || !/^[a-z\d_.:-]*$/i.test(query)) return null;
  } else if (/[a-z\d_.%+\-/:\\@]$/i.test(before) || /(?:https?:\/\/|\S+@)[^\s]*$/i.test(before.split(/\s/).at(-1) ?? ""))
    return null;
  if (kind === "$" && /[{}()]/.test(query)) return null;
  return { kind, start, end: position, query };
}

export function parseCommand(value: string) {
  const hit = /^\s*\/([a-zA-Z][\w:.-]*)(?:\s+([\s\S]*))?$/.exec(value);
  if (hit && !["tmp", "usr", "opt", "home", "Users", "etc", "root", "bin", "dev", "var"].includes(hit[1])) {
    return { name: hit[1].toLowerCase(), args: (hit[2] ?? "").trim() };
  }
  return null;
}
export const marker = (label: string) => "@【" + label.replace(/[【】\r\n]/g, " ") + "】";
export const markerPattern = /@【[^【】\r\n]+】/gu;
export const markers = (text: string) => Array.from(new Set(text.match(markerPattern) ?? []));
export function rank(label: string, query: string) {
  const q = query.trim().toLowerCase(),
    name = label.toLowerCase();
  if (!q) return 1;
  if (name === q) return 0;
  if (name.startsWith(q)) return 1;
  if (name.includes(q)) return 2;
  let from = 0;
  for (const c of q) {
    const index = name.indexOf(c, from);
    if (index < 0) return Infinity;
    from = index + 1;
  }
  return 3;
}
export function replaceAt(text: string, token: Trigger, inserted: string) {
  const left = text.slice(0, token.start) + inserted;
  return { text: left + text.slice(token.end), caret: left.length };
}

const contextStart = "\n\n<dogcodes-context>\n";
const contextEnd = "\n</dogcodes-context>";
export function withContext(message: string, context: string) {
  return context ? message + contextStart + context + contextEnd : message;
}
export function splitContext(text: string) {
  const index = text.indexOf(contextStart);
  if (index <= 0 || !text.endsWith(contextEnd)) return { message: text };
  return { message: text.slice(0, index), context: text.slice(index + contextStart.length, -contextEnd.length) };
}
