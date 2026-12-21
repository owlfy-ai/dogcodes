import { useEffect, useState } from "react";
import { AppDialog, DialogButton } from "../AppDialog";
import { LoadingStatus } from "../LoadingStatus";
import { identity, material, preferences, remember, skillEntry, skillId, skillList, type Skill } from "./context";
import { disabledKey, noteEntry, notes, saveNote } from "./library";
import { cancel, commands, phrase, unavailable } from "../i18n/composer";
import type { ActionProps } from "./ToolsDialog";

const add = () => phrase.insertReference();
const refresh = () => phrase.refresh();
export function LibraryDialog({ ctx, name, close, insert, args, manageMemory }: ActionProps) {
  const [list, setList] = useState<Skill[]>([]);
  const [memory, setMemory] = useState<Awaited<ReturnType<typeof notes>>>([]);
  const [revision, reload] = useState(0);
  const [query, search] = useState(name === "skills" ? args : "");
  const [disabled, toggle] = useState(() => preferences(disabledKey(ctx)));
  const [active, select] = useState<string>();
  const [text, edit] = useState(name === "memory" ? args : "");
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [confirm, remove] = useState(false);
  const note = memory.find((n) => n.id === active);
  const skill = list.find((s) => skillId(s) === active);
  useEffect(() => {
    let live = true;
    setBusy(true);
    setError("");
    (name === "skills"
      ? skillList(ctx).then((rows) => {
          if (live) setList(rows);
        })
      : notes(ctx).then((rows) => {
          if (live) setMemory(rows);
        })
    )
      .catch(() => {
        if (live) setError(unavailable());
      })
      .finally(() => {
        if (live) setBusy(false);
      });
    return () => {
      live = false;
    };
  }, [revision]);
  function reset() {
    select(undefined);
    edit("");
    remove(false);
    reload((n) => n + 1);
  }
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch {
      setError(unavailable());
    } finally {
      setBusy(false);
    }
  }
  const filtered = list.filter((s) => [s.source, s.name, s.description].join(" ").toLowerCase().includes(query.toLowerCase()));
  return (
    <AppDialog
      wide
      title={commands()[name]}
      onCancel={close}
      actions={
        <>
          {name === "skills" && manageMemory && <DialogButton onClick={manageMemory}>{commands().memory}</DialogButton>}
          <DialogButton onClick={close}>{cancel()}</DialogButton>
          <DialogButton disabled={busy} onClick={reset} icon="refresh">
            {refresh()}
          </DialogButton>
          {name === "skills" ? (
            <DialogButton
              tone="primary"
              disabled={busy || !skill || !text || disabled.includes(active!)}
              onClick={() => insert(skillEntry(ctx, skill!))}
            >
              {add()}
            </DialogButton>
          ) : (
            <>
              {note && (
                <DialogButton
                  disabled={busy}
                  tone="danger"
                  onClick={() =>
                    confirm
                      ? void run(async () => {
                          await saveNote(ctx, note);
                          reset();
                        })
                      : remove(true)
                  }
                >
                  {confirm ? phrase.confirmDeletion() : phrase.delete()}
                </DialogButton>
              )}
              {note && (
                <DialogButton disabled={busy || text !== note.text} onClick={() => insert(noteEntry(note))}>
                  {add()}
                </DialogButton>
              )}
              <DialogButton
                tone="primary"
                disabled={busy || !text.trim() || text === note?.text}
                onClick={() =>
                  void run(async () => {
                    await saveNote(ctx, note, text.trim());
                    reset();
                  })
                }
              >
                {phrase.save()}
              </DialogButton>
            </>
          )}
        </>
      }
    >
      <div className="composer-tool">
        <small>{[ctx.remote?.machine, ctx.project?.displayName, ctx.current?.providerId].filter(Boolean).join(" · ")}</small>
        {name === "skills" ? (
          <>
            <input type="search" value={query} onChange={(e) => search(e.target.value)} placeholder={commands().skills} />
            {!busy && !filtered.length && <p>{phrase.noMatchingSkillMd()}</p>}
            <div className="composer-choice-list">
              {filtered.map((s) => {
                const id = skillId(s);
                return (
                  <div key={id}>
                    <button
                      type="button"
                      disabled={busy || disabled.includes(id)}
                      aria-pressed={active === id}
                      onClick={() =>
                        void run(async () => {
                          select(id);
                          edit("");
                          const entry = skillEntry(ctx, s);
                          edit((await material(ctx, { ...entry, scope: identity(ctx), token: "" })).text);
                        })
                      }
                    >
                      <b>{s.name}</b> · {id}
                      <small>{s.description}</small>
                    </button>
                    <input
                      type="checkbox"
                      aria-label={phrase.enable() + " " + s.name}
                      checked={!disabled.includes(id)}
                      onChange={(e) => {
                        const next = e.target.checked ? disabled.filter((k) => k !== id) : [...disabled, id];
                        toggle(next);
                        remember(disabledKey(ctx), next);
                      }}
                    />
                  </div>
                );
              })}
            </div>
            {text && <pre className="composer-review-data">{text}</pre>}
          </>
        ) : (
          <>
            {ctx.remote && <p>{phrase.localNotes()}</p>}
            <div className="composer-choice-list">
              <button
                type="button"
                onClick={() => {
                  select(undefined);
                  edit("");
                  remove(false);
                }}
              >
                ＋ {phrase.new()}
              </button>
              {memory.map((n) => (
                <button
                  type="button"
                  key={n.id}
                  aria-pressed={active === n.id}
                  onClick={() => {
                    select(n.id);
                    edit(n.text);
                    remove(false);
                  }}
                >
                  {n.text.slice(0, 120)}
                </button>
              ))}
            </div>
            <textarea
              aria-label={commands().memory}
              rows={5}
              value={text}
              onChange={(e) => {
                edit(e.target.value);
                remove(false);
              }}
            />
          </>
        )}
        {busy && <LoadingStatus layout="panel">{phrase.loading()}</LoadingStatus>}
        {error && <p role="alert">{error}</p>}
      </div>
    </AppDialog>
  );
}
