import { BotResult, askBot } from "./BotCall";
import { Consultations } from "./Consultations";
import { filterTests } from "./runFilter";
import type { ExecutorRef } from "@dogcodes/protocol";
import { InlinePrompt, readEditor, setCaret } from "./InlinePrompt";
import {
  type HTMLAttributes,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { ComposerInput } from "../ComposerInput";
import { AppDialog, DialogButton } from "../AppDialog";
import { executorKey } from "../agentOptions";
import { useLan } from "../LanProjects";
import { ComposerMenu } from "./ComposerMenu";
import {
  material,
  identity,
  preferences,
  remember,
  type Env,
  type Context,
  type Binding,
  type Material,
  type Entry,
} from "./context";
import { available, suggestions, type FileSearch, type MenuItem } from "./menu";
import { marker, markers, parseCommand, replaceAt, triggerAt, type Trigger } from "./syntax";
import { cancel, choose, commands, keepText, preview, proceed, phrase, unavailable, type Command } from "../i18n/composer";
import { ToolsDialog, type ActionProps } from "./ToolsDialog";
import "./composer.css";

type FormProps = {
  draft: string;
  edit: (text: string) => void;
  disabled?: boolean;
  context: Context;
  inputRef?: RefObject<HTMLElement | null>;
  placeholder?: string;
  label?: string;
  before?: ReactNode;
  children: ReactNode;
  submit: (event: Pick<FormEvent, "preventDefault">, text?: string, executor?: ExecutorRef) => void;
};
type Dialog =
  | { kind: "view"; offset: number; ref: Binding; data: Material }
  | { kind: "confirm"; draft: string; target: string; prompt: string; data?: Material[] }
  | { kind: "action"; name: Command; args: string };
function read(scope: string): Binding[] {
  try {
    return JSON.parse(sessionStorage.getItem("dogcodes.references." + scope) ?? "[]");
  } catch {
    return [];
  }
}
export function ComposerForm({
  draft,
  edit,
  disabled,
  context,
  submit,
  inputRef,
  placeholder,
  label,
  before,
  children,
}: FormProps) {
  const ctx: Env = { ...context, lan: useLan() };
  const scope = identity(ctx);
  const form = useRef<HTMLFormElement>(null);
  const ownInput = useRef<HTMLElement>(null);
  const input = inputRef ?? ownInput;
  const menuId = useId();
  const [token, setToken] = useState<Trigger | null>(null);
  const fileSearch = useRef<FileSearch | null>(null);
  const [items, setItems] = useState<MenuItem[]>([]);
  const [active, setActive] = useState(0);
  const highlighted = useRef<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [menuError, setMenuError] = useState("");
  const [bindings, setBindings] = useState(() => read(scope));
  const previous = useRef(scope);
  const savedKey = (key: string) => "dogcodes.ref-draft." + key;
  const lastDraft = useRef<string | null>(null);
  const undo = useRef<{ before: string; after: string; cursor: number } | undefined>(undefined);
  const [dialog, setDialog] = useState<Dialog>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const composing = useRef(false);
  const live = useRef(true);
  const current = useRef({ ctx, draft, submit });
  current.current = { ctx, draft, submit };
  const signature = ctx.agents.map((x) => executorKey(x.executor)).join(",") + executorKey(ctx.current);
  useLayoutEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useLayoutEffect(() => {
    const last = fileSearch.current;
    const continuing = token?.kind === "@" && last?.scope === scope && last.start === token.start;
    if (!continuing) {
      highlighted.current = null;
      fileSearch.current = token?.kind === "@" && (ctx.project || ctx.remote) ? { scope, start: token.start, files: [] } : null;
    }
    if (!token) return;
    return suggestions(
      current.current.ctx,
      token,
      (rows, waiting, error) => {
        setItems(rows);
        setLoading(waiting);
        setMenuError(error);
        setActive(
          Math.max(
            0,
            rows.findIndex((row) => row.key === highlighted.current)
          )
        );
      },
      fileSearch.current ?? undefined
    );
  }, [token, signature, scope]);

  useLayoutEffect(() => {
    // Changing task or host invalidates the previous reference bindings.
    const changed = previous.current !== scope;
    const first = lastDraft.current === null;
    if (changed) {
      previous.current = scope;
      setBindings(read(scope));
      setDialog(undefined);
      setToken(null);
      setError("");
      setBusy(false);
      undo.current = undefined;
    }
    const carried = changed && draft === lastDraft.current && markers(draft).length > 0;
    lastDraft.current = draft;
    if ((first || changed) && (carried || !draft)) {
      let restored = "";
      try {
        restored = sessionStorage.getItem(savedKey(scope)) ?? "";
      } catch {
        /* session storage disabled */
      }
      if (restored !== draft) edit(restored);
      return;
    }
    try {
      if (markers(draft).length) sessionStorage.setItem(savedKey(scope), draft);
      else sessionStorage.removeItem(savedKey(scope));
    } catch {
      /* optional draft recovery */
    }
  }, [scope, draft]);
  const tokens = markers(draft);
  const selected = tokens.flatMap((t) => bindings.filter((row) => row.token === t && row.scope === scope));
  useEffect(() => {
    if (bindings.some((b) => b.scope !== scope)) return;
    try {
      if (selected.length) sessionStorage.setItem("dogcodes.references." + scope, JSON.stringify(selected));
      else if (draft && !markers(draft).length) sessionStorage.removeItem("dogcodes.references." + scope);
    } catch {
      /* storage disabled */
    }
  }, [draft, bindings, scope]);
  const detect = (element: HTMLElement) => {
    const el = readEditor(element);
    if (composing.current || el.selectionStart !== el.selectionEnd) {
      setToken(null);
      return;
    }
    const next = triggerAt(el.value, el.selectionStart);
    setToken((old) =>
      old?.start === next?.start && old?.end === next?.end && old?.query === next?.query && old?.kind === next?.kind
        ? old
        : next
    );
  };
  // Apply insertion offsets after the inline editor has rendered its atoms,
  // before the browser paints or accepts the next keystroke.
  const pendingCaret = useRef<number | null>(null);
  useLayoutEffect(() => {
    const caret = pendingCaret.current;
    pendingCaret.current = null;
    if (caret === null || !input.current) return;
    input.current.focus({ preventScroll: true });
    setCaret(input.current, caret);
  });
  function put(text: string, caret = text.length) {
    undo.current = {
      before: draft,
      after: text,
      cursor: input.current ? readEditor(input.current).selectionStart : draft.length,
    };
    setError("");
    setToken(null);
    edit(text);
    pendingCaret.current = caret;
  }
  function insert(row: Entry, at: Trigger | null = token) {
    const key = JSON.stringify(row.ref);
    const label =
      row.ref.kind === "file"
        ? "#" + (row.ref.file.root + 1) + "/" + row.ref.file.path
        : row.ref.kind === "skill"
        ? row.label + " · " + row.ref.skill.source
        : row.label;
    let name = marker(label),
      n = 1;
    while (bindings.some((b) => b.token === name && JSON.stringify(b.ref) !== key)) name = marker(label + " · " + ++n);
    const ref = { ...row, token: name, scope };
    setBindings((old) => [ref, ...old.filter((b) => b.token !== name)].filter((b, i) => i < 64 || draft.includes(b.token)));
    remember("recent", [key, ...preferences("recent").filter((k) => k !== key)].slice(0, 12));
    const text = at
      ? replaceAt(draft, at, name + " ")
      : { text: draft + " " + name + " ", caret: draft.length + name.length + 2 };
    put(text.text, text.caret);
  }
  function change(t: string, replace: boolean, i: number) {
    setDialog(undefined);
    if (!draft.startsWith(t, i)) return;
    const end = i + t.length;
    const value = draft.slice(0, i) + (replace ? "@" : "") + draft.slice(end + Number(draft[end] === " "));
    put(value, i + Number(replace));
    if (replace) setToken({ kind: "@", query: "", start: i, end: i + 1 });
  }
  async function guard(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      if (live.current) setError(e instanceof Error ? e.message : unavailable());
    } finally {
      if (live.current) setBusy(false);
    }
  }
  const highlight = (index: number) => {
    highlighted.current = items[index]?.key ?? null;
    setActive(index);
  };
  const dispatch = (name: Command, args: string) => {
    setToken(null);
    if (tokens.length !== selected.length) {
      setError(unavailable());
      return;
    }
    if (["review", "compare", "handoff", "side", "btw"].includes(name) && /(?:^|\s)@(?!【)/.test(args)) {
      setError(phrase.selectFromMenu());
      return;
    }
    if (!available(ctx).includes(name)) {
      setError(unavailable());
      return;
    }
    if (name === "agent" && selected.length === 1 && selected[0].ref.kind === "agent" && ctx.switchAgent) {
      const { executor } = selected[0].ref;
      if (!ctx.agents.some((e) => executorKey(e.executor) === executorKey(executor))) {
        setError(unavailable());
        return;
      }
      ctx.switchAgent(executor);
      put(args.replace(selected[0].token, "").trim());
      return;
    }
    if (name === "agent" || name === "model" || name === "usage") {
      const btn = form.current?.querySelector<HTMLElement>(".composer-model-trigger,.bot-model,.agent-picker summary");
      if (!btn || btn.matches(":disabled")) {
        setError(unavailable());
        return;
      }
      edit(args);
      btn.click();
      return;
    }
    if (name === "new") {
      edit("");
      ctx.start?.();
      return;
    }
    if (name === "memory" && ctx.memory) {
      edit(args);
      ctx.memory();
      return;
    }
    if (name === "test" || name === "run") filterTests(name === "test" ? ctx.task ?? null : null);
    if (name === "test") {
      edit("");
      ctx.open?.("run");
      return;
    }
    if (
      name === "diff" ||
      name === "commit" ||
      name === "terminal" ||
      name === "run" ||
      name === "browser" ||
      name === "phone"
    ) {
      edit(args);
      ctx.open?.(name === "diff" ? "changes" : name);
      return;
    }
    setDialog({ kind: "action", name, args });
  };
  const pick = (item: MenuItem) => {
    if (!token || item.stale || item.disabled || busy || draft.slice(token.start, token.end) !== token.kind + token.query)
      return;
    if (item.command) {
      const command = item.command;
      const rest = draft.slice(token.end).trimStart();
      if (["side", "btw", "handoff", "compare", "review", "verify", "fix"].includes(command)) {
        const prefix = "/" + command + " ";
        put(prefix + rest, prefix.length);
      } else dispatch(command, rest);
    } else if (item.ref) insert({ ...item, ref: item.ref });
  };
  function send(text: string, executor?: ExecutorRef) {
    if (!live.current || scope !== identity(current.current.ctx) || draft !== current.current.draft)
      throw new Error(unavailable());
    if (ctx.remote && new TextEncoder().encode(text).length > 12000) throw new Error(phrase.approachingLimit());
    setDialog(undefined);
    current.current.submit({ preventDefault() {} }, text, executor);
  }
  const target = executorKey(ctx.current);
  const bot = selected.filter((b) => b.ref.kind === "bot");
  const prepare = async (confirm?: Extract<Dialog, { kind: "confirm" }>, invite = false) => {
    if (selected.length !== tokens.length) throw new Error(unavailable());
    const data = await Promise.all(selected.map((b) => material(ctx, b)));
    const request = selected.reduce(
      (text, b, i) => (b.ref.kind === "skill" ? text.replaceAll(b.token, data[i].text.split(" ")[0]) : text),
      draft.trim()
    );
    const prompt = request + "\n\n" + data.map((d, i) => tokens[i] + "\n" + d.text).join("\n\n");
    if (
      !live.current ||
      scope !== identity(current.current.ctx) ||
      current.current.draft !== draft ||
      executorKey(current.current.ctx.current) !== target
    )
      return;
    if (
      confirm &&
      confirm.draft === draft &&
      confirm.target === target &&
      JSON.stringify(confirm.data) === JSON.stringify(data)
    ) {
      if (invite) {
        await askBot(ctx, bot[0], prompt);
        if (live.current && draft === current.current.draft && identity(current.current.ctx) === scope) put("");
        setDialog(undefined);
      } else send(prompt);
    } else setDialog({ kind: "confirm", draft, target, data, prompt });
  };
  function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (disabled || busy || composing.current || dialog) return;
    setToken(null);
    setError("");
    const command = parseCommand(draft);
    if (command) {
      if (!Object.hasOwn(commands(), command.name)) {
        setDialog({ kind: "confirm", draft, target, prompt: draft });
        return;
      }
      dispatch(command.name as Command, command.args);
    } else if (tokens.length) void guard(() => prepare());
    else submit(event);
  }
  const dismiss = () => {
    setDialog(undefined);
    setError("");
    input.current?.focus();
  };
  const cancelButton = (
    <DialogButton disabled={busy} onClick={dismiss}>
      {cancel()}
    </DialogButton>
  );
  const alert = error && (
    <div className="composer-action-error" role="alert">
      {error}
    </div>
  );
  const actions: ActionProps | undefined =
    dialog?.kind === "action"
      ? {
          ctx,
          name: dialog.name,
          args: dialog.args,
          selected,
          close: dismiss,
          edit: (text) => {
            dismiss();
            put(text);
          },
          insert: (row) => {
            dismiss();
            const prefix = /^\s*\/[^\s]*\s*/.exec(draft);
            insert(row, prefix ? { kind: "/", query: dialog.name, start: 0, end: prefix[0].length } : null);
          },
          send,
        }
      : undefined;
  const events: HTMLAttributes<HTMLElement> = {
    onPaste: (e) => {
      const pasted = markers(e.clipboardData.getData("text/plain"));
      if (pasted.length) setBindings((old) => old.filter((b) => !pasted.includes(b.token) || tokens.includes(b.token)));
    },
    "aria-autocomplete": "list",
    "aria-controls": token ? menuId : undefined,
    "aria-activedescendant": token && items[active] ? menuId + "-" + active : undefined,
    onInput: (e) => {
      setError("");
      detect(e.currentTarget);
    },
    onClick: (e) => detect(e.currentTarget),
    onBlur: () => setToken(null),
    onCompositionStart: () => {
      composing.current = true;
      setToken(null);
    },
    onCompositionEnd: (e) => {
      composing.current = false;
      detect(e.currentTarget);
    },
    onKeyUp: (e) => {
      if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) detect(e.currentTarget);
    },
    onKeyDown: (e) => {
      if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || composing.current) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z" && undo.current) {
        const last = undo.current;
        if (draft === (e.shiftKey ? last.before : last.after)) {
          e.preventDefault();
          setToken(null);
          edit(e.shiftKey ? last.after : last.before);
          pendingCaret.current = e.shiftKey ? last.after.length : last.cursor;
          return;
        }
      }
      if (!token || e.metaKey || e.altKey || e.ctrlKey || e.shiftKey) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        setToken(null);
        return;
      }
      if (["ArrowDown", "ArrowUp"].includes(e.key) && items.length) {
        e.preventDefault();
        highlight((active + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length);
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        if (items[active] || loading) {
          e.preventDefault();
          if (items[active] && !e.repeat) pick(items[active]);
        }
      }
    },
  };
  const inputProps = {
    draft,
    label,
    disabled,
    events,
    inputRef: (el: HTMLElement | null) => {
      input.current = el;
    },
  };
  return (
    <>
      <form className={ctx.bot ? "bot-composer composer" : "composer"} ref={form} onSubmit={onSubmit}>
        {before}
        <BotResult key={"bot" + scope} ctx={ctx} insert={(answer) => put([draft, answer].filter(Boolean).join("\n"))} />
        {ctx.task && <Consultations key={scope} ctx={ctx} draft={draft} edit={edit} />}
        {selected.length ? (
          <InlinePrompt
            {...inputProps}
            selected={selected}
            edit={edit}
            put={put}
            remove={(t, i) => change(t, false, i)}
            view={(ref, offset) =>
              void guard(async () => setDialog({ kind: "view", ref, offset, data: await material(ctx, ref) }))
            }
          />
        ) : (
          <ComposerInput {...inputProps} setDraft={edit} placeholder={placeholder} />
        )}
        {token && (
          <ComposerMenu
            id={menuId}
            trigger={token}
            anchor={form}
            items={items}
            active={active}
            loading={loading}
            error={menuError}
            pick={pick}
            hover={highlight}
          />
        )}
        {!dialog && alert}
        {children}
      </form>
      {dialog?.kind === "view" && (
        <AppDialog
          title={dialog.ref.label}
          onCancel={dismiss}
          actions={
            <>
              {cancelButton}
              <DialogButton onClick={() => change(dialog.ref.token, true, dialog.offset)}>{choose()}</DialogButton>
              {dialog.ref.ref.kind === "history" && ctx.openTask && (
                <DialogButton
                  onClick={() => {
                    dismiss();
                    if (dialog.ref.ref.kind === "history") ctx.openTask?.(dialog.ref.ref.id);
                  }}
                >
                  {phrase.openChat()}
                </DialogButton>
              )}
              {dialog.data.panel && ctx.open && (
                <DialogButton
                  onClick={() => {
                    dismiss();
                    ctx.open?.(dialog.data.panel!);
                  }}
                >
                  {phrase.openSource()}
                </DialogButton>
              )}
            </>
          }
        >
          <pre className="composer-review-data">{dialog.data.text}</pre>
          {dialog.data.preview && <pre className="composer-review-data">{dialog.data.preview}</pre>}
        </AppDialog>
      )}
      {dialog?.kind === "confirm" && (
        <AppDialog
          title={dialog.data ? preview() : phrase.unknownCommand()}
          onCancel={dismiss}
          actions={
            <>
              {cancelButton}
              <DialogButton
                tone="primary"
                disabled={busy}
                onClick={() =>
                  void guard(async () => {
                    if (!dialog.data) {
                      if (target !== dialog.target) throw new Error(unavailable());
                      send(dialog.prompt);
                    } else await prepare(dialog);
                  })
                }
              >
                {dialog.data
                  ? selected.some((b) => ["agent", "bot", "peer"].includes(b.ref.kind))
                    ? phrase.sendAsReferenceOnly()
                    : proceed()
                  : keepText()}
              </DialogButton>
            </>
          }
        >
          <p>{[ctx.remote?.machine, ctx.project?.displayName, ctx.current?.providerId].filter(Boolean).join(" · ")}</p>
          <pre className="composer-review-data">{dialog.prompt}</pre>
          {dialog.data && bot.length === 1 && (
            <DialogButton disabled={busy} onClick={() => void guard(() => prepare(dialog, true))}>
              {phrase.sendToBotChat() + " · " + bot[0].label}
            </DialogButton>
          )}
          {dialog.data && ctx.task && selected.some((b) => b.ref.kind === "agent" || b.ref.kind === "peer") && (
            <div className="composer-agent-choice">
              <DialogButton onClick={() => dispatch("review", draft)}>{commands().review}</DialogButton>
              {!selected.some((b) => b.ref.kind === "peer") && (
                <DialogButton onClick={() => dispatch("handoff", draft)}>{commands().handoff}</DialogButton>
              )}
            </div>
          )}
          {alert}
        </AppDialog>
      )}
      {actions && <ToolsDialog {...actions} />}
    </>
  );
}
