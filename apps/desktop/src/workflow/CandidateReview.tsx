import { SelectField } from "../ChoiceControls";
import { useRef, useState, type PointerEvent } from "react";
import { AppDialog, ConfirmDialog, DialogButton } from "../AppDialog";
import { providerLabel } from "../agentPresentation";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { pickCopy } from "../i18n/workflowDetail";
import type { Workflow, WorkflowRequest } from "./types";

type Rect = [number, number, number, number];
type Anchor = { kind: "line"; row: number } | { kind: "region"; tag: string; digest: string; rect: Rect };
type Target = { anchor: Anchor; label: string; owner: string };
type Note = Target & { text: string };
export type Review = {
  notes: Note[];
  ownerFor: (path?: string) => string;
  add: (trigger: HTMLElement, target: Target) => void;
};

export function useCandidateReview(flow?: Workflow, request?: WorkflowRequest) {
  const { resolvedLanguage: lang } = useI18n();
  const a = assistantCopy(lang),
    d = pickCopy(lang);
  const trigger = useRef<HTMLElement>(null);
  const [notes, setNotes] = useState<Note[]>([]);
  const [draft, setDraft] = useState<Note>();
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [sent, setSent] = useState(false);
  const delivery = flow?.delivery,
    policy = flow?.plan.delivery;
  if (
    !request ||
    !flow ||
    flow.status !== "completed" ||
    flow.actor.kind !== "local_user" ||
    !delivery?.ready ||
    !policy ||
    delivery.head === policy.base ||
    delivery.adopted ||
    policy.candidates ||
    flow.desk?.publication ||
    flow.plan.supervision?.parent
  )
    return {};
  const owners = flow.plan.nodes.filter(
    (n) => n.access === "write" && (n.kind === "implement" || n.kind === "test")
  );
  if (!owners.length) return {};
  if (delivery.round > policy.maxReworks || (flow.desk && flow.desk.deadline <= Date.now()))
    return { footer: <small>{a.limit}</small> };
  const label = (id: string) => {
    const node = owners.find((n) => n.id === id)!;
    return (
      providerLabel(flow.attempts[id]?.at(-1)?.executor?.providerId ?? node.executor.providerId, lang) +
      " · " +
      d.kind[node.specialty ?? node.kind] +
      " · " +
      id
    );
  };
  const review: Review = {
    notes,
    ownerFor(path) {
      const revision =
        path &&
        [...delivery.revisions]
          .reverse()
          .find((r) => r.files.includes(path) && owners.some((n) => n.id === r.node));
      return revision ? revision.node : (owners.find((n) => n.kind === "implement") ?? owners[0]!).id;
    },
    add(element, target) {
      trigger.current = element;
      setDraft({ ...target, text: "" });
    },
  };
  function save() {
    if (!draft?.text.trim()) return;
    setNotes((prev) => [...prev, { ...draft, text: draft.text.trim() }]);
    setDraft(undefined);
  }
  const submit = async () => {
    if (busy || sent || !notes.length) return;
    setBusy(true);
    setFailed(false);
    try {
      await request<Workflow>({
        type: "review_candidate",
        id: flow.id,
        head: delivery.head,
        version: flow.version,
        notes: notes.map(({ anchor, text, owner }) => ({ anchor, text, owner })),
      });
      setSent(true);
      setConfirm(false);
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };
  return {
    review: sent || busy || notes.length >= 12 ? undefined : review,
    footer: (
      <>
        {draft && (
          <AppDialog
            title={a.annotate}
            returnFocus={trigger}
            onCancel={() => setDraft(undefined)}
            onSubmit={save}
            actions={
              <>
                <DialogButton onClick={() => setDraft(undefined)}>{a.dismiss}</DialogButton>
                <DialogButton type="submit" tone="primary" disabled={!draft.text.trim()}>
                  {a.add}
                </DialogButton>
              </>
            }
          >
            <div className="br-note-form">
              <strong>{draft.label}</strong>
              <textarea
                data-dialog-default
                rows={4}
                maxLength={500}
                placeholder={a.instruction}
                aria-label={a.instruction}
                value={draft.text}
                onChange={(e) => setDraft({ ...draft, text: e.target.value })}
              />
              <label>
                {a.owner}{" "}
                <SelectField compact value={draft.owner} onChange={value => setDraft({ ...draft, owner: value })}>
                  {owners.map((n) => (
                    <option key={n.id} value={n.id}>
                      {label(n.id)}
                    </option>
                  ))}
                </SelectField>
              </label>
            </div>
          </AppDialog>
        )}
        {notes.length > 0 && !sent && (
          <div className="br-review-notes">
            <strong>
              {a.notes} · {notes.length}
            </strong>
            {notes.map((note, i) => (
              <div key={i}>
                <button
                  disabled={busy}
                  aria-label={a.removeNote}
                  data-tooltip={a.removeNote}
                  onClick={() => setNotes(notes.filter((n) => n !== note))}
                >
                  ×
                </button>
                <small>
                  #{i + 1} · {note.label} → {label(note.owner)}
                </small>
                <p>{note.text}</p>
              </div>
            ))}
            <button
              className="wf-primary"
              disabled={busy}
              onClick={(e) => {
                trigger.current = e.currentTarget;
                setFailed(false);
                setConfirm(true);
              }}
            >
              {a.revise}
            </button>
          </div>
        )}
        {confirm && (
          <ConfirmDialog
            title={a.revise}
            confirmLabel={a.revise}
            returnFocus={trigger}
            onCancel={() => setConfirm(false)}
            onConfirm={() => void submit()}
            busy={busy}
          >
            <p>{a.revisionHint}</p>
            <p>{[...new Set(notes.map((n) => label(n.owner)))].join(" · ")}</p>
            {failed && <p role="alert">{a.revisionFailed}</p>}
          </ConfirmDialog>
        )}
      </>
    ),
  };
}

// Git quotes non-ASCII filenames as octal bytes when core.quotePath is set.
function filename(value: string) {
  value = value.replace(/\t$/, "");
  if (!value.startsWith('"')) return value.slice(2);
  try {
    const path = JSON.parse(
      value.replace(/(?:\\[0-7]{3})+/g, (s) =>
        new TextDecoder().decode(Uint8Array.from(s.split("\\").slice(1), (v) => parseInt(v, 8)))
      )
    );
    return String(path).slice(2);
  } catch {
    return value;
  }
}
/** The path a file's diff is about, read ahead from its preamble. */
function patchPath(lines: string[], row: number) {
  let path = "";
  for (let i = row + 1; i < lines.length && !/^(diff --git |@@ )/.test(lines[i]); i++) {
    const text = lines[i];
    if (/^(--- |\+\+\+ )/.test(text) && text.slice(4) !== "/dev/null") path = filename(text.slice(4));
    else if (text.startsWith("rename to ")) path = text.slice(10);
  }
  return path || lines[row].slice(11).replace(/^.* b\//, "");
}
/** A diff by file with line numbers. With a review, each line takes a note. */
export function ReviewPatch({ diff, review }: { diff: string; review?: Review }) {
  const a = assistantCopy(useI18n().resolvedLanguage);
  const [limit, setLimit] = useState(600);
  const lines = diff.split("\n");
  let file = "",
    old = 0,
    next = 0,
    hunk = false;
  return (
    <div className="br-patch">
      {lines.slice(0, limit).map((text, row) => {
        const header = text.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/);
        if (text.startsWith("diff --git ")) {
          hunk = false;
          file = "";
        }
        if (!hunk && /^(--- |\+\+\+ )/.test(text) && text.slice(4) !== "/dev/null") file = filename(text.slice(4));
        if (header) {
          old = Number(header[1]);
          next = Number(header[2]);
          hunk = true;
        }
        if (text.startsWith("diff --git ")) return <div key={row} className="br-file">{patchPath(lines, row)}</div>;
        if (!hunk && diff.startsWith("diff ") && /^(index |--- |\+\+\+ |(new|deleted) file mode |similarity index )/.test(text)) return null;
        if (!hunk || !file || !/^[+ -]/.test(text)) return <div key={row}>{text}</div>;
        const from = text[0] === "+" ? "" : old++;
        const to = text[0] === "-" ? "" : next++;
        const path = file;
        const label = path + ":" + (to || from) + (to ? "" : " (−)");
        if (!review) return (
          <div key={row} data-change={text[0]}>
            <span className="br-gutter"><span>{from}</span><span>{to}</span></span>
            {text}
          </div>
        );
        const marked = review.notes.some((n) => n.anchor.kind === "line" && n.anchor.row === row);
        return (
          <div key={row} data-change={text[0]}>
            <button
              data-tooltip={a.annotate}
              aria-label={a.annotate + " · " + label}
              onClick={(e) =>
                review.add(e.currentTarget, { label, anchor: { kind: "line", row }, owner: review.ownerFor(path) })
              }
            >
              <span>{marked ? "●" : "+"}</span>
              <span>{from}</span>
              <span>{to}</span>
            </button>
            {text}
          </div>
        );
      })}
      {lines.length > limit && (
        <button type="button" className="br-more" onClick={() => setLimit((n) => n + 600)}>
          {a.loadLines}
        </button>
      )}
    </div>
  );
}

export function ReviewImage({
  image,
  label,
  tag,
  digest,
  review,
}: {
  image: string;
  label: string;
  tag: string;
  digest: string;
  review: Review;
}) {
  const a = assistantCopy(useI18n().resolvedLanguage);
  const [rect, setRect] = useState<Rect>();
  const start = useRef<{ id: number; x: number; y: number } | undefined>(undefined);
  const point = (e: PointerEvent) => {
    const box = e.currentTarget.getBoundingClientRect();
    const scale = (n: number) => Math.max(0, Math.min(10000, Math.round(n * 10000)));
    return { x: scale((e.clientX - box.left) / box.width), y: scale((e.clientY - box.top) / box.height) };
  };
  const draw = (e: PointerEvent): Rect | undefined => {
    const p = start.current;
    if (!p || p.id !== e.pointerId) return;
    const { x, y } = point(e);
    return [Math.min(x, p.x), Math.min(y, p.y), Math.abs(x - p.x), Math.abs(y - p.y)];
  };
  const mark = (el: HTMLElement, box: Rect) =>
    review.add(el, {
      anchor: { kind: "region", tag, digest, rect: box },
      owner: review.ownerFor(),
      label,
    });
  const boxes = review.notes.flatMap((n, i) =>
    n.anchor.kind === "region" && n.anchor.tag === tag && n.anchor.digest === digest
      ? [{ box: n.anchor.rect, index: i + 1 }]
      : []
  );
  return (
    <>
      <small>{a.region}</small>
      <button
        type="button"
        className="br-region"
        aria-label={a.annotate + " · " + tag}
        onClick={(e) => {
          if (e.detail === 0) mark(e.currentTarget, [0, 0, 10000, 10000]);
        }}
        onPointerDown={(e) => {
          if (e.button !== 0 || start.current) return;
          start.current = { id: e.pointerId, ...point(e) };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (start.current) setRect(draw(e));
        }}
        onLostPointerCapture={() => {
          start.current = undefined;
          setRect(undefined);
        }}
        onPointerUp={(e) => {
          const box = draw(e);
          if (!box) return;
          start.current = undefined;
          setRect(undefined);
          if (box[2] > 0 && box[3] > 0) mark(e.currentTarget, box);
        }}
      >
        <img alt={label} draggable={false} src={"data:image/jpeg;base64," + image} />
        {[...boxes, { box: rect, index: 0 }].map(
          ({ box: b, index }) =>
            b && (
              <span
                key={index}
                style={{
                  left: b[0] / 100 + "%",
                  top: b[1] / 100 + "%",
                  width: b[2] / 100 + "%",
                  height: b[3] / 100 + "%",
                }}
              >
                {index > 0 && <b>{index}</b>}
              </span>
            )
        )}
      </button>
    </>
  );
}
