import { useEffect, useRef, useState } from "react";
import type { TurnReviewRun } from "@dogcodes/protocol";
import { providerLabel } from "../agentPresentation";
import { reviewStartOperations } from "../reviewStartOperations";
import { AppDialog, DialogButton } from "../AppDialog";
import { commands, phrase, unavailable } from "../i18n/composer";
import { clean, type Env } from "./context";
import { destination, readRun, ready, save, tickets, type Ticket } from "./consult";

type Props = { ctx: Env; edit: (text: string) => void; draft: string };
export function Consultations(props: Props) {
  const [rows, set] = useState(() => tickets(props.ctx));
  const [compare, show] = useState<{ source: string; results: TurnReviewRun[] }>();
  const [error, warn] = useState("");
  const groups = Array.from(new Set(rows.filter((t) => t.mode === "compare").map((t) => t.source)));
  async function view(source: string) {
    warn("");
    try {
      const runs = await Promise.all(rows.filter((r) => r.source === source).map((t) => readRun(props.ctx, t)));
      show({ source, results: runs.filter((r): r is TurnReviewRun => !!r) });
    } catch {
      warn(unavailable());
    }
  }
  useEffect(() => {
    const update = () => set(tickets(props.ctx));
    window.addEventListener("dogcodes-consultation", update);
    return () => window.removeEventListener("dogcodes-consultation", update);
  }, [props.ctx]);
  if (!rows.length) return null;
  return (
    <div className="composer-results">
      {groups.map((source) => (
        <button type="button" key={source} onClick={() => void view(source)}>
          {phrase.compareResults()} · {source.slice(-8)}
        </button>
      ))}
      {rows.map((ticket) => (
        <Card key={ticket.id} {...props} ticket={ticket} />
      ))}
      {error && <div role="alert">{error}</div>}
      {compare && (
        <AppDialog
          wide
          title={phrase.compareResults()}
          onCancel={() => show(undefined)}
          actions={
            <>
              <DialogButton onClick={() => show(undefined)}>{phrase.close()}</DialogButton>
              <DialogButton onClick={() => void view(compare.source)}>{phrase.refresh()}</DialogButton>
            </>
          }
        >
          <small>{compare.source}</small>
          <div className="composer-comparison">
            {compare.results.map((run) => (
              <section key={run.request.runId}>
                <strong>{providerLabel(run.request.executor.providerId)}</strong> · {run.status}
                {run.finishedAt && " · " + Math.round((Date.parse(run.finishedAt) - Date.parse(run.createdAt)) / 1000) + "s"}
                <pre className="composer-review-data">{run.error || run.result || "…"}</pre>
                {run.result && (
                  <DialogButton
                    onClick={() => {
                      props.edit([props.draft, clean(run.result, 9000)].filter(Boolean).join("\n"));
                      show(undefined);
                    }}
                  >
                    {phrase.insertInDraft()}
                  </DialogButton>
                )}
              </section>
            ))}
          </div>
        </AppDialog>
      )}
    </div>
  );
}
function Card({ ctx, ticket, edit, draft }: Props & { ticket: Ticket }) {
  const [run, set] = useState<TurnReviewRun>();
  const [error, warn] = useState("");
  const [open, show] = useState(false);
  const [retry, reload] = useState(0);
  const [busy, lock] = useState(false);
  const current = useRef(ctx);
  current.current = ctx;
  const status = ctx.lan?.status;
  const revision = ticket.peer && status?.enabled ? status.links.find((l) => l.key === ticket.peer?.key)?.revision : null;
  const valid = ticket.peer
    ? ctx.lan?.catalogs
        .get(ticket.peer.key)
        ?.projects.some((p) => p.id === ticket.peer?.id && p.version === ticket.peer.version && p.allowed)
    : true;
  useEffect(() => {
    let live = true,
      timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const result = await readRun(current.current, ticket);
        if (!live) return;
        set(result);
        warn(result ? "" : phrase.dispatchUnconfirmed());
        if (result && result.finishedAt) return;
      } catch {
        if (live) {
          set(undefined);
          warn(unavailable());
        }
      }
      if (live) timer = setTimeout(poll, 2500);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [ticket.id, retry, revision, valid]);
  const label = commands()[ticket.mode] + " · " + ticket.name + " · " + providerLabel(ticket.agent);
  const result = run?.result;
  const state = error || run?.status || "…";
  async function recover() {
    if (busy) return;
    lock(true);
    try {
      const target = destination(ctx, ticket.peer);
      if (run) await target.client.cancelTurnReview?.(target.task, run.request.runId);
      else {
        const request = reviewStartOperations.read(ticket.task, ticket.id);
        if (!request) throw new Error(unavailable());
        await ready(target);
        await reviewStartOperations.resend(target.client, ticket.id, request);
      }
      reload((n) => n + 1);
    } catch (e) {
      warn(String(e));
    } finally {
      lock(false);
    }
  }
  const forget = () => {
    const pending = reviewStartOperations.read(ticket.task, ticket.id);
    if (pending) reviewStartOperations.forget(ticket.id, pending);
    save(
      ctx,
      tickets(ctx).filter((t) => t.id !== ticket.id)
    );
  };
  return (
    <>
      <button type="button" onClick={() => show(true)}>
        <bdi>{label}</bdi>
        <small>{state}</small>
      </button>
      {open && (
        <AppDialog
          wide
          title={label}
          onCancel={() => show(false)}
          actions={
            <>
              <DialogButton onClick={() => show(false)}>{phrase.close()}</DialogButton>
              {run?.finishedAt || !run ? (
                <DialogButton disabled={busy} onClick={forget}>
                  {phrase.dismissCard()}
                </DialogButton>
              ) : null}
              {!run?.finishedAt && (
                <DialogButton disabled={busy} onClick={() => void recover()}>
                  {run ? phrase.stop() : phrase.checkAndRetry()}
                </DialogButton>
              )}
              {result && ticket.mode === "side" && (
                <DialogButton
                  onClick={() => {
                    show(false);
                    edit("/side " + draft + "\n" + phrase.chatExcerpts() + "\n" + clean(result, 2800));
                  }}
                >
                  {phrase.followUp()}
                </DialogButton>
              )}
              {result && run?.status === "completed" && (
                <DialogButton
                  tone="primary"
                  onClick={() => {
                    show(false);
                    const body = label + "\n" + clean(result, 9000);
                    if (ticket.mode === "compact") ctx.fresh?.(body);
                    else edit([draft, body].filter(Boolean).join("\n\n"));
                  }}
                >
                  {ticket.mode === "compact" ? phrase.newChatWithSummary() : phrase.insertInDraft()}
                </DialogButton>
              )}
            </>
          }
        >
          <small>
            {state} · {ticket.source}{" "}
            {run?.finishedAt && " · " + Math.round((Date.parse(run.finishedAt) - Date.parse(run.createdAt)) / 1000) + "s"}
          </small>
          <pre className="composer-review-data">{run?.error || result || run?.request.consultation?.question || error}</pre>
        </AppDialog>
      )}
    </>
  );
}
