import { useEffect, useRef, useState, type Ref } from "react";
import { AgentPickerMenu } from "./AgentPickerMenu";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { LoadingStatus } from "./LoadingStatus";
import type { LanProject } from "./LanProjects";
import { lanCall, lanError, type LanTurn } from "./lanApi";
import type { LanCopy } from "./i18n/lan";
import "./lanChat.css";

type Conversation = {
  task: string; version: number; provider: string; running: boolean; waiting: boolean;
  failed: boolean; truncated: boolean; messages: { user: boolean; text: string }[];
};

export function LanChat({ project, copy, providers, initialTask, back, offline, inputRef }: {
  inputRef: Ref<HTMLTextAreaElement>; project: LanProject; copy: LanCopy; providers: string[]; offline: boolean; initialTask?: string; back: () => void;
}) {
  const [task, setTask] = useState(initialTask);
  const [conversation, setConversation] = useState<Conversation>();
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const [retry, setRetry] = useState<LanTurn>();
  const [revision, setRevision] = useState(0);
  const [selection, setSelection] = useState("");
  const [picker, setPicker] = useState(false);
  const menu = useRef<HTMLDivElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const inFlight = useRef(false);
  const agents = enabledAgents(providers, p => p, useAgentPreferences());
  const provider = conversation?.provider ?? (agents.includes(selection) ? selection : agents[0]);
  const tooLong = new TextEncoder().encode(prompt).length > 12000;
  const ready = !offline && !sending && !tooLong && !!prompt.trim() && agents.includes(provider)
    && (!task || (!!conversation && !conversation.running));

  useEffect(() => {
    if (!picker) return;
    function dismiss(e: PointerEvent) { if (!menu.current?.contains(e.target as Node)) setPicker(false); }
    function escape(e: KeyboardEvent) { if (e.key === "Escape") setPicker(false); }
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("keydown", escape);
    return () => { document.removeEventListener("pointerdown", dismiss); document.removeEventListener("keydown", escape); };
  }, [picker]);

  useEffect(() => {
    if (!task || sending || offline) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll(id: string) {
      try {
        const { Conversation: result } = await lanCall<{ Conversation: Conversation }>({
          type: "conversation", key: project.key, project: project.id, task: id,
        });
        if (stopped) return;
        setConversation(result);
        if (result.running) timer = setTimeout(() => void poll(id), 1200);
      } catch (e) {
        if (stopped) return;
        setConversation(undefined);
        setError(String(e));
      }
    }
    void poll(task);
    return () => { stopped = true; clearTimeout(timer); };
  }, [task, project.id, project.key, revision, sending, offline]);

  useEffect(() => {
    if (log.current && stick.current) log.current.scrollTop = log.current.scrollHeight;
  }, [conversation]);

  async function send() {
    if (!ready || inFlight.current) return;
    inFlight.current = true;
    setSending(true);
    setError("");
    const turn: LanTurn = retry ?? {
      operation: crypto.randomUUID(), project: project.id, version: project.version,
      task, expected: conversation?.version, provider, prompt: prompt.trim(),
    };
    try {
      const { Sent } = await lanCall<{ Sent: { task: string } }>({ type: "send", key: project.key, turn });
      setTask(Sent.task);
      setConversation(undefined);
      setRevision(n => n + 1);
      setPrompt("");
      setRetry(undefined);
      stick.current = true;
    } catch (e) {
      const reason = String(e);
      setError(reason);
      setRetry(reason === "Network" ? turn : undefined);
    } finally {
      inFlight.current = false;
      setSending(false);
    }
  }

  return <section className="workspace remote-page lan-page lan-chat">
    <div className="remote-page-content">
      <header className="lan-row">
        <button disabled={sending} onClick={back}>‹ {copy.back}</button>
        <span className="lan-grow">{copy.runOn} <bdi>{project.machine}</bdi> · <bdi>{project.name}</bdi></span>
        {task && <button disabled={sending} onClick={() => { setError(""); setRevision(n => n + 1); }}>{copy.refresh}</button>}
      </header>
      <div className="lan-log" ref={log} onScroll={event => {
        const el = event.currentTarget;
        stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
      }}>
        {!task && <div className="lan-chat-empty"><h2>{copy.newChat}</h2><p>{project.name} · {project.machine}</p></div>}
        {task && !conversation && !error && <LoadingStatus>{copy.loading}</LoadingStatus>}
        {conversation?.truncated && <small>{copy.truncated}</small>}
        {conversation?.messages.map((message, index) =>
          <article key={index} className={message.user ? "from-user" : "from-agent"}>
            <small>{message.user ? copy.user : providerLabel(conversation.provider)}</small>
            <div>{message.text}</div>
          </article>)}
        {conversation?.waiting ? <p role="status">{copy.waiting}</p> :
          conversation?.running ? <LoadingStatus>{copy.running}</LoadingStatus> :
          conversation?.failed && <p role="alert">{copy.failedTurn}</p>}
      </div>
      <form className="lan-compose" onSubmit={event => { event.preventDefault(); void send(); }}>
        {offline ? <p role="alert">{copy.errors.Network}</p> : error && <p role="alert">{retry ? copy.retryNote : lanError(copy, error)}</p>}
        {tooLong && <p role="alert">{copy.tooLong}</p>}
        {(!agents.length || (conversation && !agents.includes(conversation.provider))) && <p role="alert">{copy.noAgents}</p>}
        <textarea ref={inputRef} autoFocus aria-label={copy.prompt} rows={3} value={prompt} readOnly={sending} placeholder={copy.prompt}
          onChange={e => { setPrompt(e.target.value); setRetry(undefined); }}
          onKeyDown={event => {
            if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
              event.preventDefault();
              if (!event.repeat) void send();
            }
          }} />
        <div className="lan-row">
          <div className="lan-grow lan-agent" ref={menu}>
            {provider && <button type="button" aria-label={copy.agent} disabled={!!task || sending || !!retry} aria-expanded={picker}
              onClick={() => setPicker(!picker)}>
              <AgentIcon providerId={provider} size="small" />{providerLabel(provider)}{!task && " ▾"}
            </button>}
            {picker && <AgentPickerMenu options={agents.map(id => ({ key: id, executor: { providerId: id, installationId: null } }))}
              selectedKey={provider} label={copy.agent} title={copy.agent} quotas={[]} onSelect={option => {
                setSelection(option.key); setPicker(false);
              }} />}
          </div>
          <button className="lan-primary" type="submit" disabled={!ready}>{sending ? copy.sending : retry ? copy.retry : copy.send}</button>
        </div>
      </form>
    </div>
  </section>;
}
