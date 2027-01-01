import { useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { executorKey } from "../agentOptions";
import { enabledAgents, useAgentPreferences } from "../agentPreferences";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { showContextMenu, type ContextMenuEntry } from "../ContextMenu";
import { UserFacingError } from "../userFacingError";
import { useI18n, type ResolvedLanguage } from "../i18n";
import { botCopy, botFailure } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { FloatingPopover } from "../FloatingPopover";
import { BotSettings, type Settings } from "./BotSettings";
import type { Workflow, WorkflowRequest } from "./types";

import { BotAvatar } from "./BotAvatar";
const paths = {
  edit: "M13 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8M18 3a2.1 2.1 0 0 1 3 3L11 16l-4 1 1-4Z",
  tasks: "M9 6h12M9 12h12M9 18h12M2 5l1.6 1.6L6 4M2 11l1.6 1.6L6 10M2 17l1.6 1.6L6 16",
  memory: "M5 19a2 2 0 0 1 2-2h12V3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12m-9-13h5m-5 4h3",
  settings: "M3 7h5m4 0h9M3 17h9m4 0h5M12 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M16 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  plan: "M3 3h6v6H3zm12 12h6v6h-6zM6 9v7a2 2 0 0 0 2 2h7m-6-12h7a2 2 0 0 1 2 2v7",
  back: "M20 12H4m7-7-7 7 7 7",
  next: "m9 6 6 6-6 6",
  close: "m6 6 12 12M18 6 6 18",
  more: "M5 12h.01M12 12h.01M19 12h.01",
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

export type Identity = { id: string | null; name: string; avatar?: number | null };
type BotSummary = { purpose: string; providerId: string | null; model: string | null };

function summarizeProfile(profile?: Settings["profile"]): BotSummary {
  const purpose = [profile?.persona, profile?.systemPrompt]
    .map((part) => (typeof part === "string" ? part.trim() : ""))
    .filter(Boolean)
    .join(" ")
    .replace(/\s+/g, " ");
  const providerId = profile?.executor?.providerId ?? null;
  const model = providerId && typeof profile?.model === "string" && profile.model.trim() ? profile.model.trim() : null;
  return { purpose, providerId, model };
}

export function botRequest(client: CoreClient, botId?: string | null): WorkflowRequest {
  return <T,>(call: Record<string, unknown>) =>
    client.workflow!<T>(botId ? { type: "as_bot", botId, call } : call);
}

/** A Bot's actions, the same wherever its name is right-clicked. */
export function botActions(language: ResolvedLanguage, request: WorkflowRequest, on: {
  chat: () => void; memory: () => void; settings: () => void | Promise<unknown>; disabled?: boolean;
}): ContextMenuEntry[] {
  const c = botCopy(language);
  // The menu stays open while these run and shows this text if they fail.
  const run = async (action: "home" | "export_template", failure: string) => {
    try { await request({ type: "bot", request: { action } }); }
    catch (cause) { throw new UserFacingError(botFailure(language, cause, failure)); }
  };
  return [
    { label: c.reset, disabled: on.disabled, onSelect: on.chat },
    "separator",
    { label: c.settings, disabled: on.disabled, onSelect: on.settings },
    { label: c.memory, onSelect: on.memory },
    "separator",
    { label: c.openHome, tooltip: c.homeHint, disabled: on.disabled, onSelect: () => run("home", c.homeError) },
    { label: c.exportBot, tooltip: c.exportHint, disabled: on.disabled, onSelect: () => run("export_template", c.exportError) },
  ];
}

export function BotEntry({ client, active, name, onName, selected, open, openChat, openMemory, create, createRef }: {
  client: CoreClient;
  active: boolean;
  name: string;
  selected: string | null;
  onName: (name: string) => void;
  open: (bot: Identity) => void;
  /** Opens the Bot on a new chat. */
  openChat: (bot: Identity) => void;
  openMemory: (bot: Identity) => void;
  create: () => void;
  createRef?: RefObject<HTMLButtonElement | null>;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage);
  const preferences = useAgentPreferences();
  const [editing, setEditing] = useState<{ bot: Identity; settings: Settings }>();
  const editorRequest = useMemo(() => botRequest(client, editing?.bot.id), [client, editing?.bot.id]);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    const update = () => refresh(n => n + 1);
    window.addEventListener("dogcodes:bot-profile", update);
    return () => window.removeEventListener("dogcodes:bot-profile", update);
  }, []);
  const [bots, setBots] = useState<Identity[]>([{ id: null, name: "DogCodes" }]);
  const [summaries, setSummaries] = useState<Record<string, BotSummary>>({});
  const [automaticProvider, setAutomaticProvider] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void Promise.all([
      client.workflow?.<Identity[]>({ type: "bots" }).catch(() => null),
      client.workflow?.<{ choices?: ExecutorRef[]; automatic?: ExecutorRef | null }>({
        type: "bot",
        request: { action: "runtimes" },
      }).catch(() => null),
    ]).then(async ([rows, runtimes]) => {
      if (!alive) return;
      const choices = Array.isArray(runtimes?.choices) ? runtimes.choices : [];
      const enabled = enabledAgents(choices, (item) => item.providerId, preferences);
      const automatic = enabled.find((item) => executorKey(item) === executorKey(runtimes?.automatic)) ?? null;
      const nextAutomatic = automatic?.providerId ?? null;
      const list = Array.isArray(rows) && rows.length ? rows : null;
      const targets = list ?? [{ id: null, name: "DogCodes" }];
      const profiles = await Promise.all(
        targets.map((bot) =>
          botRequest(client, bot.id)<{ profile?: Settings["profile"] }>({
            type: "bot",
            request: { action: "profile" },
          }).catch(() => null)
        )
      );
      if (!alive) return;
      const nextSummaries: Record<string, BotSummary> = {};
      targets.forEach((bot, index) => {
        const entry = profiles[index];
        if (entry && typeof entry === "object" && entry.profile) {
          nextSummaries[bot.id ?? "default"] = summarizeProfile(entry.profile);
        }
      });
      setAutomaticProvider(nextAutomatic);
      setSummaries(nextSummaries);
      if (list) {
        setBots(list);
        const current = list.find((row) => row.id === selected);
        if (current) onName(current.name);
      }
    });
    return () => { alive = false; };
  }, [client, selected, revision, preferences, onName]);
  const actions = (bot: Identity) => {
    const request = botRequest(client, bot.id);
    return botActions(resolvedLanguage, request, {
      chat: () => openChat(bot),
      memory: () => openMemory(bot),
      settings: async () => {
        try {
          const settings = await request<Settings>({ type: "bot", request: { action: "profile" } });
          setEditing({ bot, settings });
        } catch (cause) {
          throw new UserFacingError(botFailure(resolvedLanguage, cause, c.actionFailed));
        }
      },
    });
  };
  return (
    <section className="history-section bot-section" aria-label={c.bots}>
      <header className="history-section-header">
        <h2 className="history-section-label">{c.bots}</h2>
        <button ref={createRef} type="button" className="history-section-action bot-section-add" data-tooltip={c.addBot} aria-label={c.addBot} onClick={create}>
          <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden="true"><path d="M10 4.5v11M4.5 10h11" /></svg>
        </button>
      </header>
      {bots.map((bot) => <BotRow key={bot.id ?? "default"} client={client} botId={bot.id} avatar={bot.avatar ?? undefined}
        summary={summaries[bot.id ?? "default"]} automaticProvider={automaticProvider}
        active={active && selected === bot.id} name={selected === bot.id ? name : bot.name}
        open={() => open(bot)} actions={() => actions(bot)} />)}
      {editing && <BotSettings key={editing.bot.id ?? "default"} client={client} initial={editing.settings}
        request={editorRequest} onClose={() => setEditing(undefined)} />}
    </section>
  );
}

function BotRow({ client, active, botId, name, open, actions, avatar, summary, automaticProvider }: {
  avatar?: number;
  summary?: BotSummary;
  automaticProvider?: string | null;
  client: CoreClient; active: boolean; botId: string | null; name: string; open: () => void;
  actions: () => ContextMenuEntry[];
}) {
  const { resolvedLanguage: lang } = useI18n(),
    c = botCopy(lang),
    a = assistantCopy(lang);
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
  const agentId = summary?.providerId ?? automaticProvider ?? null;
  const detail = status.attention
    ? status.attention + " " + c.needs
    : status.running
    ? status.running + " " + c.active
    : summary?.purpose || (agentId ? summary?.model ?? providerLabel(agentId, lang) : a.assistant);
  return (
    <div className="bot-row" onContextMenu={(event) => showContextMenu(event, actions())}>
      <button type="button" className="bot-entry" aria-current={active ? "page" : undefined} onClick={open}>
        <BotAvatar avatar={avatar} />
        <span>
          <strong>{name}</strong>
          <small>
            {agentId && <AgentIcon providerId={agentId} size="small" />}
            <span className="bot-entry-summary" data-tooltip={detail} data-tooltip-overflow="">{detail}</span>
          </small>
        </span>
        {status.attention > 0 && <i />}
      </button>
      <button type="button" className="bot-row-more" aria-haspopup="menu" aria-label={c.actions(name)} data-tooltip={c.actions(name)}
        onClick={(event) => showContextMenu(event, actions(), event.currentTarget)}>
        <BotIcon name="more" />
      </button>
    </div>
  );
}

/** The Bot's name above its chat. It switches between recent chats; a right click offers the Bot's actions. */
export function BotTitle({ target, name, disabled, actions, recent, more, older }: {
  target?: HTMLElement | null;
  name: string;
  disabled: boolean;
  actions: ContextMenuEntry[];
  recent: { id: number; label: string; current: boolean; select: () => void }[];
  more: boolean;
  older: () => void;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const a = assistantCopy(lang),
    c = botCopy(lang);
  const [open, toggle] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    function close(e: PointerEvent) {
      if (!root.current?.contains(e.target as Node)) toggle(false);
    }
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  const content = (
    <div
      className="bot-menu"
      ref={root}
      onContextMenu={(e) => {
        if (e.target instanceof Element && e.target.closest(".bot-menu-list")) return;
        toggle(false);
        showContextMenu(e, actions);
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          toggle(false);
          button.current?.focus();
        }
      }}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) toggle(false);
      }}
    >
      {recent.length > 0 || more ? (
        <button
          ref={button}
          type="button"
          className="bot-menu-trigger"
          aria-label={name + " · " + a.recent}
          data-tooltip={a.recent}
          aria-expanded={open}
          onClick={() => toggle(!open)}
        >
          <strong>{name}</strong>
          <BotIcon name="next" />
        </button>
      ) : (
        <h1 className="bot-title">{name}</h1>
      )}
      {open && (
        <FloatingPopover placement="bottom" align="start" className="project-picker-menu bot-menu-list">
          <small>{a.recent}</small>
          {recent.map((chat) => (
            <button
              key={chat.id}
              type="button"
              aria-current={chat.current || undefined}
              disabled={disabled}
              onClick={() => {
                toggle(false);
                chat.select();
              }}
            >
              <span data-tooltip={chat.label} data-tooltip-overflow="">
                {chat.label}
              </span>
            </button>
          ))}
          {more && (
            <button type="button" className="bot-menu-more" disabled={disabled} onClick={older}>
              {c.more}
            </button>
          )}
        </FloatingPopover>
      )}
    </div>
  );
  return target ? createPortal(content, target) : content;
}
