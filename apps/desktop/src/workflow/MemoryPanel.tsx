import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ulid } from "ulid";
import type { ProjectSummary } from "@dogcodes/protocol";
import { AppDialog, ConfirmDialog, DialogButton } from "../AppDialog";
import { InlineError } from "../InlineError";
import { LoadingStatus } from "../LoadingStatus";
import { ProjectPicker } from "../ProjectPicker";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { BotIcon } from "./BotNavigation";
import type { MemoryEntry, WorkflowRequest } from "./types";
import "./MemoryPanel.css";

type Kind = "global" | "project" | "alias";
interface Draft { id: string; entry?: MemoryEntry; kind: Kind; text: string }

// The limits Core enforces, in bytes.
const MAX_NOTE = 4096;
const MAX_ALIAS = 128;
const kindOf = (entry: MemoryEntry): Kind => (entry.kind === "alias" ? "alias" : entry.projectId ? "project" : "global");

function RowIcon({ name }: { name: "edit" | "trash" | "search" }) {
  const path = {
    edit: "M4 20h4L19 9a2.1 2.1 0 0 0-3-3L5 17zM14 8l3 3",
    trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
    search: "M17 11a6 6 0 1 1-12 0 6 6 0 0 1 12 0Zm-1.7 4.3L20 20",
  }[name];
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={path} /></svg>;
}

/** What a Bot remembers: the global notes, and those of the chosen project. */
export function MemoryPanel({ request, back, projects, projectId, onProject, onOpenFolder }: {
  request: WorkflowRequest;
  back?: ReactNode;
  projects: ProjectSummary[];
  /** Empty for the global notes alone. */
  projectId: string;
  onProject: (id: string) => void;
  onOpenFolder?: () => void;
}) {
  const { resolvedLanguage: lang } = useI18n();
  const c = assistantCopy(lang);
  const b = botCopy(lang);
  const [items, setItems] = useState<MemoryEntry[]>();
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState("");
  const [draft, setDraft] = useState<Draft>();
  const [removing, setRemoving] = useState<MemoryEntry>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const trigger = useRef<HTMLElement | null>(null);
  const reads = useRef(0);
  const project = projects.find((p) => p.projectId === projectId);

  const refresh = useCallback(async () => {
    const read = ++reads.current;
    setFailed(false);
    try {
      const rows = await request<MemoryEntry[]>({ type: "memories", projectId: projectId || null });
      if (read === reads.current) setItems(rows);
    } catch {
      if (read === reads.current) setFailed(true);
    }
  }, [request, projectId]);
  useEffect(() => {
    setItems(undefined);
    setQuery("");
    void refresh();
    return () => { reads.current++; };
  }, [refresh]);
  const loading = useLoadingVisibility(!items && !failed);

  const bytes = new TextEncoder().encode(draft?.text.trim() ?? "").length;
  const invalid = !draft ? ""
    : draft.kind === "alias" ? (bytes > MAX_ALIAS || /[/\\]/.test(draft.text) ? c.aliasInvalid : "")
    : bytes > MAX_NOTE ? c.tooLong : "";

  async function write(call: Record<string, unknown>, failure: string) {
    setBusy(true);
    setError("");
    try {
      await request(call);
      setDraft(undefined);
      setRemoving(undefined);
      await refresh();
    } catch (reason) {
      setError(String(reason).includes("sensitive data") ? b.noSecrets : failure);
    } finally {
      setBusy(false);
    }
  }
  function save() {
    if (!draft || busy || invalid || !draft.text.trim()) return;
    const { entry, kind } = draft;
    void write({
      type: "save_memory",
      id: draft.id,
      version: entry?.version ?? 0,
      projectId: entry ? entry.projectId : kind === "global" ? null : projectId,
      kind: kind === "alias" ? "alias" : "note",
      text: draft.text.trim(),
    }, c.saveFailed);
  }
  function edit(element: HTMLElement, entry?: MemoryEntry) {
    trigger.current = element;
    setError("");
    setDraft(entry
      ? { id: entry.id, entry, kind: kindOf(entry), text: entry.text }
      : { id: "mem_" + ulid(), kind: projectId ? "project" : "global", text: "" });
  }

  const add = <button type="button" className="send" onClick={(e) => edit(e.currentTarget)}>{c.note}</button>;
  const kinds: [Kind, string, string][] = [
    ["project", c.scoped, project?.displayName ?? ""],
    ["global", c.global, c.globalHint],
    ["alias", c.alias, c.aliasHint],
  ];
  const day = (at: number) => new Date(at).toLocaleDateString(lang, { year: "numeric", month: "short", day: "numeric" });
  const found = items?.filter((item) => item.text.toLowerCase().includes(query.trim().toLowerCase())) ?? [];
  const groups = [
    { label: c.scoped, rows: found.filter((item) => item.projectId) },
    { label: c.global, rows: found.filter((item) => !item.projectId) },
  ].filter((group) => group.rows.length);

  function row(item: MemoryEntry) {
    const source = item.meta && { inferred: b.inferred, verified: b.verified, conversation: c.fromChat, manual: "" }[item.meta.source];
    const expires = item.meta?.expiresAt;
    const expired = expires != null && expires <= Date.now();
    return (
      <li className="page-row wm-row" key={item.id}>
        <div className="page-row-main">
          <p className="wm-text">{item.text}</p>
          <span className="page-row-meta">
            {item.kind === "alias" && <span className="page-badge">{c.alias}</span>}
            {expired && <span className="page-badge" data-tone="warn">{b.expiredMemory}</span>}
            {source && <span>{source}</span>}
            <span>{day(item.updatedAt)}</span>
            {expires != null && !expired && <span>{c.expires.replace("{date}", day(expires))}</span>}
          </span>
        </div>
        <div className="page-row-actions">
          <button type="button" className="page-button" data-tone="ghost" disabled={busy} aria-label={c.edit} data-tooltip={c.edit}
            onClick={(e) => edit(e.currentTarget, item)}><RowIcon name="edit" /></button>
          <button type="button" className="page-button" data-tone="ghost" disabled={busy} aria-label={c.remove} data-tooltip={c.remove}
            onClick={(e) => { trigger.current = e.currentTarget; setError(""); setRemoving(item); }}><RowIcon name="trash" /></button>
        </div>
      </li>
    );
  }

  return (
    <section className="wf-memory" aria-label={c.memory}>
      <header className="wf-page-header">
        {back}
        <div className="wf-page-heading">
          <h2>{c.memory}</h2>
          {!!items?.length && add}
        </div>
        <p className="wm-intro">{c.memoryIntro}</p>
      </header>
      <div className="wm-tools">
        <ProjectPicker
          projects={projects}
          selectedProject={project ?? null}
          disabled={false}
          onSelect={onProject}
          onOpenFolder={onOpenFolder}
          onClear={() => onProject("")}
          emptyLabel={b.noProject}
        />
        {!!items?.length && (
          <label className="wm-search">
            <RowIcon name="search" />
            <input type="search" className="page-input" aria-label={c.search} placeholder={c.search}
              value={query} onChange={(e) => setQuery(e.target.value)} />
          </label>
        )}
      </div>
      {failed ? (
        <InlineError onRetry={() => void refresh()}>{c.loadFailed}</InlineError>
      ) : loading.pending || !items ? (
        loading.visible && <LoadingStatus layout="panel">{c.loading}</LoadingStatus>
      ) : !items.length ? (
        <div className="page-empty wm-empty">
          <span className="page-empty-icon"><BotIcon name="memory" /></span>
          <strong>{c.noNotes}</strong>
          <p>{c.noNotesHint}</p>
          {add}
        </div>
      ) : !groups.length ? (
        <p className="wm-none" role="status">{c.noMatch}</p>
      ) : groups.map(({ label, rows }) => (
        <section className="page-section" key={label} aria-label={label}>
          <header className="page-section-header"><h3>{label}</h3><span className="page-count">{rows.length}</span></header>
          <ul className="page-list">{rows.map(row)}</ul>
        </section>
      ))}

      {draft && (
        <AppDialog
          title={draft.entry ? c.editNote : c.note}
          returnFocus={trigger}
          onCancel={() => { if (!busy) setDraft(undefined); }}
          onSubmit={save}
          actions={<>
            <DialogButton disabled={busy} onClick={() => setDraft(undefined)}>{c.dismiss}</DialogButton>
            <DialogButton type="submit" tone="primary" disabled={busy || !!invalid || !draft.text.trim()}>{draft.entry ? c.save : c.add}</DialogButton>
          </>}
        >
          <div className="wm-form">
            {!draft.entry && projectId && (
              <fieldset disabled={busy}>
                <legend>{c.scope}</legend>
                {kinds.map(([kind, label, hint]) => (
                  <label key={kind}>
                    <input type="radio" name="memory-scope" value={kind} checked={draft.kind === kind}
                      onChange={() => setDraft({ ...draft, kind })} />
                    <span><b>{label}</b><small>{hint}</small></span>
                  </label>
                ))}
              </fieldset>
            )}
            <label className="wm-field">
              <span>{draft.kind === "alias" ? c.alias : c.content}</span>
              {draft.kind === "alias"
                ? <input className="page-input" data-dialog-default value={draft.text} placeholder={c.name} disabled={busy}
                    aria-invalid={!!invalid} onChange={(e) => setDraft({ ...draft, text: e.target.value })} />
                : <textarea className="page-input" data-dialog-default rows={4} value={draft.text} placeholder={c.memoryHint} disabled={busy}
                    aria-invalid={!!invalid} onChange={(e) => setDraft({ ...draft, text: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.nativeEvent.isComposing) { e.preventDefault(); save(); }
                    }} />}
            </label>
            {(invalid || error) && <p role="alert">{invalid || error}</p>}
          </div>
        </AppDialog>
      )}
      {removing && (
        <ConfirmDialog
          title={c.confirmDelete}
          confirmLabel={c.remove}
          tone="danger"
          icon="trash"
          busy={busy}
          returnFocus={trigger}
          onConfirm={() => void write({
            type: "delete_memory", id: removing.id, version: removing.version, projectId: removing.projectId, kind: removing.kind,
          }, c.removeFailed)}
          onCancel={() => setRemoving(undefined)}
        >
          <p className="wm-quote">{removing.text}</p>
          <p>{c.deleteHint}</p>
          {error && <p role="alert">{error}</p>}
        </ConfirmDialog>
      )}
    </section>
  );
}
