import { reviewClient } from "../reviewClient";
import { fingerprint } from "./consult";
import { useEffect, useState } from "react";
import { AppDialog, DialogButton } from "../AppDialog";
import { clean, identity, preferences, remember, recentError } from "./context";
import { cancel, commands, phrase, unavailable } from "../i18n/composer";
import type { ActionProps } from "./ToolsDialog";
export async function versionOf(task: string) {
  const snapshot = await reviewClient.query({ taskId: task, mode: "uncommitted" });
  if (snapshot.roots.some((root) => root.error)) throw new Error(unavailable());
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(fingerprint(snapshot)));
  return [...new Uint8Array(hash)].map((x) => x.toString(16).padStart(2, "0")).join("");
}
type Check = { version?: string; goal: string; method: string; proof: string; status: number };
const empty = (goal = ""): Check => ({ goal, method: "", proof: "", status: 0 });
export function Verification({ ctx, args, close, edit }: ActionProps) {
  const key = "verification." + identity(ctx);
  const [rows, set] = useState<Check[]>(() => {
    const saved = preferences(key).map((s) => JSON.parse(s) as Check);
    const text = args || (!saved.length && ctx.timeline.find((m) => m.kind === "user_message")?.text) || "";
    return [
      ...saved,
      ...(text
        ? text
            .split("\n")
            .filter(Boolean)
            .slice(0, 24)
            .map((s) => empty(clean(s, 400)))
        : saved.length
        ? []
        : [empty()]),
    ];
  });
  const [version, bind] = useState("");
  const [busy, lock] = useState(true);
  const [history] = useState(() => preferences(key + ".history"));
  useEffect(() => {
    let live = true;
    void versionOf(ctx.task!)
      .then((value) => {
        if (!live) return;
        bind(value);
        set((old) => old.map((row) => (row.version === value ? row : { ...row, status: 0 })));
      })
      .catch(() => {
        if (live) {
          warn(unavailable());
          set((old) => old.map((row) => ({ ...row, status: 0 })));
        }
      })
      .finally(() => {
        if (live) lock(false);
      });
    return () => {
      live = false;
    };
  }, []);
  const [error, warn] = useState("");
  const update = (i: number, patch: Partial<Check>) =>
    set((old) => old.map((r, k) => (k === i ? { ...r, status: 0, ...patch } : r)));
  const options = [phrase.unverified(), phrase.manuallyVerified(), phrase.failed()];
  const result = rows
    .filter((r) => r.goal.trim())
    .map((r) => ({ ...r, proof: clean(r.proof), status: r.proof.trim() && r.method.trim() ? r.status : 0 }));
  async function save() {
    lock(true);
    try {
      if (version && version !== (await versionOf(ctx.task!))) {
        set((old) => old.map((r) => ({ ...r, status: 0 })));
        bind("");
        warn(phrase.changed());
        return;
      }
      const report = result.map((r) => [options[r.status], r.goal, r.method, r.proof].filter(Boolean).join(" · ")).join("\n");
      remember(
        key,
        result.map((r) => JSON.stringify({ ...r, version }))
      );
      if (report)
        remember(
          key + ".history",
          [new Date().toISOString() + " · " + version.slice(0, 12) + "\n" + clean(report, 4000), ...history].slice(0, 8)
        );
      edit(report);
    } catch {
      warn(unavailable());
    } finally {
      lock(false);
    }
  }
  return (
    <AppDialog
      wide
      title={commands().verify}
      onCancel={close}
      actions={
        <>
          <DialogButton onClick={close}>{cancel()}</DialogButton>
          <DialogButton onClick={() => set([...rows, empty()])}>＋</DialogButton>
          <DialogButton tone="primary" disabled={busy} onClick={() => void save()}>
            {phrase.saveAndInsertInDraft()}
          </DialogButton>
        </>
      }
    >
      <div className="composer-tool">
        {history.length > 0 && (
          <details>
            <summary>{phrase.previousEvidence()}</summary>
            {history.map((entry, i) => (
              <pre key={i} className="composer-review-data">
                {entry}
              </pre>
            ))}
          </details>
        )}
        {rows.map((r, i) => (
          <fieldset key={i} disabled={busy}>
            <input value={r.goal} onChange={(e) => update(i, { goal: e.target.value })} placeholder={phrase.requirement()} />
            <input value={r.method} onChange={(e) => update(i, { method: e.target.value })} placeholder={phrase.method()} />
            <textarea value={r.proof} onChange={(e) => update(i, { proof: e.target.value })} placeholder={phrase.evidence()} />
            <select value={r.status} onChange={(e) => update(i, { status: Number(e.target.value) })}>
              {options.map((s, v) => (
                <option key={s} value={v} disabled={!!v && (!version || !r.proof.trim() || !r.method.trim())}>
                  {s}
                </option>
              ))}
            </select>
            <DialogButton
              onClick={() =>
                void recentError(ctx)
                  .then((proof) => update(i, { proof }))
                  .catch(() => warn(unavailable()))
              }
            >
              {phrase.importFailure()}
            </DialogButton>
            <DialogButton onClick={() => set(rows.filter((_, k) => k !== i))}>−</DialogButton>
          </fieldset>
        ))}
        {error && <div role="alert">{error}</div>}
      </div>
    </AppDialog>
  );
}
