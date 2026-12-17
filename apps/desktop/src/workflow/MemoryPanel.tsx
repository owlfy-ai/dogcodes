import { useEffect, useState } from "react";
import { ulid } from "ulid";
import { botCopy } from "../i18n/bot";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { ConfirmDialog } from "../AppDialog";
import type { MemoryEntry, WorkflowRequest } from "./types";

export function MemoryPanel({
  request,
  items,
  projectId,
  refresh,
}: {
  request: WorkflowRequest;
  items: MemoryEntry[];
  projectId: string | null;
  refresh: () => Promise<void>;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const [editing, setEditing] = useState<MemoryEntry | null>(null);
  const [remove, setRemove] = useState<MemoryEntry | null>(null);
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState(projectId ? "project" : "global");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [newId, setNewId] = useState(() => "mem_" + ulid());
  useEffect(() => {
    setError("");
    setEditing(null);
    setText("");
    setScope(projectId ? "project" : "global");
  }, [projectId]);
  async function save(deleting: MemoryEntry | null) {
    setBusy(true);
    setError("");
    const item = deleting ?? editing;
    try {
      await request({
        type: deleting ? "delete_memory" : "save_memory",
        id: item?.id ?? newId,
        version: item?.version ?? 0,
        projectId: item ? item.projectId : scope === "global" ? null : projectId,
        kind: item?.kind ?? (scope === "alias" ? "alias" : "note"),
        ...(deleting ? {} : { text: text.trim() }),
      });
      setRemove(null);
      setNewId("mem_" + ulid());
      setText("");
      setEditing(null);
      await refresh();
    } catch (e) {
      setRemove(null);
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="wf-memory">
      <input
        type="search"
        aria-label={c.search}
        placeholder={c.search}
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {!items.length && <p>{c.noNotes}</p>}
      {items
        .filter((m) => m.text.toLowerCase().includes(query.trim().toLowerCase()))
        .map((m) => (
          <div className="wf-memory-row" key={m.id}>
            <label>
              <span>
                <small>{m.kind === "alias" ? c.alias : m.projectId ? c.scoped : c.global}
                  {" · v"}{m.version}{" · "}{new Date(m.updatedAt).toLocaleDateString(resolvedLanguage)}
                  {m.meta?.source === "verified" && " · " + botCopy(resolvedLanguage).verified}
                  {m.meta?.source === "inferred" && " · " + botCopy(resolvedLanguage).inferred}
                  {m.meta?.expiresAt && (m.meta.expiresAt <= Date.now()
                    ? " · " + botCopy(resolvedLanguage).expiredMemory
                    : " → " + new Date(m.meta.expiresAt).toLocaleDateString(resolvedLanguage))}
                </small>
                {m.text}
              </span>
            </label>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setEditing(m);
                setText(m.text);
                setScope(m.kind === "alias" ? "alias" : m.projectId ? "project" : "global");
              }}
            >
              {c.edit}
            </button>
            <button type="button" disabled={busy} onClick={() => setRemove(m)}>
              {c.remove}
            </button>
          </div>
        ))}
      <div className="wf-memory-edit">
        <select
          aria-label={c.memory}
          value={scope}
          disabled={!!editing || busy}
          onChange={(e) => setScope(e.target.value)}
        >
          <option value="global">{c.global}</option>
          {projectId && (
            <>
              <option value="project">{c.scoped}</option>
              <option value="alias">{c.alias}</option>
            </>
          )}
        </select>
        <input
          aria-label={c.note}
          placeholder={scope === "alias" ? c.name : c.memoryHint}
          value={text}
          disabled={busy}
          onChange={(e) => setText(e.target.value)}
        />
        <button type="button" disabled={!text.trim() || busy} onClick={() => void save(null)}>
          {editing ? c.save : c.add}
        </button>
        {editing && (
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              setEditing(null);
              setText("");
            }}
          >
            {c.dismiss}
          </button>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
      {remove && (
        <ConfirmDialog
          title={c.confirmDelete}
          confirmLabel={c.remove}
          tone="danger"
          busy={busy}
          onConfirm={() => void save(remove)}
          onCancel={() => setRemove(null)}
        >
          {c.deleteHint}
        </ConfirmDialog>
      )}
    </section>
  );
}
