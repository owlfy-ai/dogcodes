import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import type { CoreClient, ProjectSummary } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import { FloatingPopover } from "../FloatingPopover";
import type { Workflow } from "./types";
import type { WorkflowRequest } from "./types";

import { BotAvatar } from "./BotAvatar";
const paths = {
  edit: "M13 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8M18 3a2.1 2.1 0 0 1 3 3L11 16l-4 1 1-4Z",
  history: "M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l3 2",
  memory: "M5 19a2 2 0 0 1 2-2h12V3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12m-9-13h5m-5 4h3",
  settings: "M3 7h5m4 0h9M3 17h9m4 0h5M12 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M16 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  plan: "M3 3h6v6H3zm12 12h6v6h-6zM6 9v7a2 2 0 0 0 2 2h7m-6-12h7a2 2 0 0 1 2 2v7",
  back: "M20 12H4m7-7-7 7 7 7",
  next: "m9 6 6 6-6 6",
  close: "m6 6 12 12M18 6 6 18",
};
export function BotIcon({ name }: { name: keyof typeof paths }) {
  return (
    <svg
      className="bot-icon"
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[name]} />
    </svg>
  );
}
export function BotTools({ target, children }: { target?: HTMLElement | null; children: ReactNode }) {
  const content = <div className="bot-toolbar">{children}</div>;
  return target ? createPortal(content, target) : content;
}

type Identity = { id: string | null; name: string; avatar?: number | null };

export function botRequest(client: CoreClient, botId?: string | null): WorkflowRequest {
  return <T,>(call: Record<string, unknown>) =>
    client.workflow!<T>(botId ? { type: "as_bot", botId, call } : call);
}

export function BotEntry({ client, active, name, onName, selected, open, create, createRef }: {
  client: CoreClient;
  active: boolean;
  name: string;
  selected: string | null;
  onName: (name: string) => void;
  open: (bot: Identity) => void;
  create: () => void;
  createRef?: RefObject<HTMLButtonElement | null>;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    const update = () => refresh(n => n + 1);
    window.addEventListener("dogcodes:bot-profile", update);
    return () => window.removeEventListener("dogcodes:bot-profile", update);
  }, []);
  const [bots, setBots] = useState<Identity[]>([{ id: null, name: "DogCodes" }]);
  useEffect(() => {
    let alive = true;
    void client.workflow?.<Identity[]>({ type: "bots" }).then((rows) => {
      if (!alive || !Array.isArray(rows) || !rows.length) return;
      setBots(rows);
      const current = rows.find((row) => row.id === selected);
      if (current) onName(current.name);
    }).catch(() => {});
    return () => { alive = false; };
  }, [client, selected, revision, onName]);
  return (
    <section className="history-section bot-section" aria-label={c.bots}>
      <header className="history-section-header">
        <h2 className="history-section-label">{c.bots}</h2>
        <button ref={createRef} type="button" className="history-section-action bot-section-add" data-tooltip={c.addBot} aria-label={c.addBot} onClick={create}>
          <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden="true"><path d="M10 4.5v11M4.5 10h11" /></svg>
        </button>
      </header>
      {bots.map((bot) => <BotRow key={bot.id ?? "default"} client={client} botId={bot.id} avatar={bot.avatar ?? undefined}
        active={active && selected === bot.id} name={selected === bot.id ? name : bot.name}
        open={() => open(bot)} />)}
    </section>
  );
}

function BotRow({ client, active, botId, name, open, avatar }: {
  avatar?: number;
  client: CoreClient; active: boolean; botId: string | null; name: string; open: () => void;
}) {
  const { resolvedLanguage } = useI18n(),
    c = botCopy(resolvedLanguage),
    a = assistantCopy(resolvedLanguage);
  const [status, setStatus] = useState({ running: 0, attention: 0 });
  useEffect(() => {
    if (!client.workflow) return;
    let alive = true,
      timer: ReturnType<typeof setTimeout>;
    let cursor = 0;
    const states = new Map<string, Workflow["status"]>();
    const request = botRequest(client, botId);
    async function refresh() {
      let delay = active ? 4000 : 15000;
      try {
        const page = await request<{ cursor: number; rows: Workflow[]; more: boolean }>({
          type: "changes",
          after: cursor,
        });
        if (!alive) return;
        for (const row of page.rows) states.set(row.id, row.status);
        cursor = page.cursor;
        if (page.more) delay = 0;
        if (page.rows.length) {
          const current = Array.from(states.values());
          setStatus({
            running: current.filter((s) => s === "active").length,
            attention: current.filter((s) => s === "needs_attention").length,
          });
        }
      } catch {
        /* The assistant shows connection errors when opened. */
      }
      if (alive) timer = setTimeout(() => void refresh(), delay);
    }
    void refresh();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [client, botId, active]);
  return (
      <button type="button" className="bot-entry" aria-current={active ? "page" : undefined} onClick={open}>
        <BotAvatar avatar={avatar} />
        <span>
          <strong>{name}</strong>
          <small>
            {status.attention
              ? status.attention + " " + c.needs
              : status.running
              ? status.running + " " + c.active
              : a.assistant}
          </small>
        </span>
        {status.attention > 0 && <i />}
        <BotIcon name="next" />
      </button>
  );
}

export function BotHistory({
  rows,
  projects,
  select,
  disabled,
}: {
  rows: Workflow[];
  projects: ProjectSummary[];
  select: (id: string) => void;
  disabled: boolean;
}) {
  const { resolvedLanguage } = useI18n(),
    a = assistantCopy(resolvedLanguage),
    labels = pickCopy(resolvedLanguage);
  const [open, setOpen] = useState(false),
    [query, setQuery] = useState("");
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  const name = (w: Workflow) => projects.find((p) => p.projectId === w.plan.projectId)?.displayName ?? "";
  const filtered = rows.filter((w) =>
    (w.plan.goal + " " + name(w)).toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())
  );
  return (
    <div
      ref={root}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          setOpen(false);
          root.current?.querySelector("button")?.focus();
        }
      }}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
    >
      <button
        type="button"
        className="bot-plain"
        aria-label={a.history}
        data-tooltip={a.history}
        disabled={disabled}
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
          setQuery("");
        }}
      >
        <BotIcon name="history" />
      </button>
      {open && (
        <FloatingPopover
          placement="bottom"
          className="project-picker-menu bot-history"
          role="dialog"
          aria-label={a.history}
        >
          <label className="project-picker-search">
            <input
              autoFocus
              aria-label={a.history}
              placeholder={a.history}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          <div className="project-picker-list">
            {!filtered.length && <p className="project-picker-empty">{a.empty}</p>}
            {filtered.map((w) => (
              <button
                type="button"
                key={w.id}
                onClick={() => {
                  setOpen(false);
                  select(w.id);
                }}
              >
                <span className="project-picker-copy">
                  {w.plan.goal}
                  <small>
                    {name(w)} · {labels.statusLabel[w.status]}
                  </small>
                </span>
              </button>
            ))}
          </div>
        </FloatingPopover>
      )}
    </div>
  );
}
