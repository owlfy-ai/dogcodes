import { useEffect, useState } from "react";
import { ulid } from "ulid";
import { botRequest } from "../workflow/BotNavigation";
import type { Item } from "../workflow/BotHome";
import type { Settings } from "../workflow/BotSettings";
import { AppDialog, DialogButton } from "../AppDialog";
import { fail, identity, material, type Binding, type Env } from "./context";
import { cancel, phrase, unavailable } from "../i18n/composer";

type Job = { id: string; bot: string | null; label: string };
const key = (ctx: Env) => "dogcodes.botCall." + identity(ctx);
function pending(ctx: Env): Job | null {
  try {
    return JSON.parse(localStorage.getItem(key(ctx)) ?? "null");
  } catch {
    return null;
  }
}
function save(ctx: Env, job: Job | null) {
  if (job) localStorage.setItem(key(ctx), JSON.stringify(job));
  else localStorage.removeItem(key(ctx));
  window.dispatchEvent(new Event("dogcodes-bot-call"));
}
export async function askBot(ctx: Env, bot: Binding, text: string, current: () => Env) {
  const hub = ctx.hub ?? ctx.client;
  if (!hub?.workflow || bot.ref.kind !== "bot" || pending(ctx)) return fail();
  const request = botRequest(hub, bot.ref.id);
  const settings = await request<Settings>({ type: "bot", request: { action: "profile" } });
  await material(current(), bot);
  if (current().hasAttachments || pending(ctx)) return fail();
  const job = { id: "cmd_" + ulid(), bot: bot.ref.id, label: bot.label };
  await request({
    type: "bot",
    request: {
      action: "send",
      text,
      version: settings.version,
      projectId: ctx.remote ? null : ctx.project?.projectId ?? null,
      workflowId: null,
      requestId: job.id,
    },
  });
  save(ctx, job);
}
export function BotResult({ ctx, insert }: { ctx: Env; insert: (text: string) => void }) {
  const [job, set] = useState(() => pending(ctx));
  const [answer, update] = useState("");
  const [error, warn] = useState("");
  const [open, show] = useState(false);
  useEffect(() => {
    const refresh = () => set(pending(ctx));
    window.addEventListener("dogcodes-bot-call", refresh);
    return () => window.removeEventListener("dogcodes-bot-call", refresh);
  }, [ctx]);
  useEffect(() => {
    update("");
    warn("");
    const hub = ctx.hub ?? ctx.client;
    if (!job || !hub?.workflow) return;
    const request = botRequest(hub, job.bot);
    let live = true,
      after = 0,
      timer: ReturnType<typeof setTimeout>,
      attempts = 0;
    const poll = async () => {
      try {
        const page = await request<{ cursor: number; items: Item[] }>({ type: "bot", request: { action: "inbox", after } });
        if (!live) return;
        const item = page.items.find((i) => i.event === "bot.reply" && i.data.requestId === job.id);
        if (item) {
          update(item.data.response?.text || item.data.response?.error || unavailable());
          return;
        }
        after = page.cursor;
        if (++attempts > 80) {
          warn(unavailable());
          return;
        }
      } catch {
        if (live) warn(unavailable());
      }
      if (live) timer = setTimeout(poll, 2000);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [job?.id]);
  if (!job) return null;
  function dismiss() {
    show(false);
    save(ctx, null);
  }
  return (
    <div className="composer-results">
      <button type="button" onClick={() => show(true)}>
        <bdi>{job.label}</bdi>
        {answer ? phrase.viewReply() : error || "…"}
      </button>
      {open && (
        <AppDialog
          title={job.label}
          onCancel={() => show(false)}
          actions={
            <>
              <DialogButton onClick={() => show(false)}>{cancel()}</DialogButton>
              <DialogButton onClick={dismiss}>{phrase.dismissCard()}</DialogButton>
              {answer && (
                <DialogButton
                  onClick={() => {
                    insert(answer);
                    dismiss();
                  }}
                >
                  {phrase.insertInDraft()}
                </DialogButton>
              )}
            </>
          }
        >
          <pre className="composer-review-data">{answer || error || "…"}</pre>
        </AppDialog>
      )}
    </div>
  );
}
