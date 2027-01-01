import { useContext, useEffect, useRef, useState } from "react";
import { BotAvatar } from "../workflow/BotAvatar";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { ConversationPageVisible } from "../ConversationPages";
import { useI18n } from "../i18n";
import { phrase } from "../i18n/composer";
import { lanCopy } from "../i18n/lan";
import { lanError } from "../lanApi";
import { useLan } from "../LanProjects";
import { LoadingStatus } from "../LoadingStatus";
import { MarkdownMessage } from "../MarkdownMessage";
import { lanMention, replaceJob, useJobs, type Job } from "./mentionJobs";

export type Reply = { question: string; answer: string; running: boolean; waiting: boolean; failed: boolean };

export function LanReply({ job, origin }: { job: Job; origin: string }) {
  const { resolvedLanguage, t } = useI18n();
  const copy = lanCopy(resolvedLanguage);
  const visible = useContext(ConversationPageVisible);
  const lan = useLan();
  const status = lan?.status;
  const linked = status?.enabled && status.links.some((v) => v.key === job.key && v.revision === job.revision);
  const catalog = lan?.catalogs.get(job.key);
  const target = job.target;
  const bot = target.kind === "bot" ? catalog?.bots?.find((b) => b.id === target.id) : undefined;
  const allowed =
    linked &&
    !!catalog &&
    !catalog.error &&
    (target.kind === "machine" ||
      !!bot ||
      (target.kind === "project" && catalog.projects.some((v) => v.id === target.id && v.version === target.version)));
  const [reply, update] = useState<Reply>();
  const [error, warn] = useState("");
  const [retry, refresh] = useState(0);
  const [stopping, stop] = useState(false);
  useEffect(() => {
    if (!allowed) {
      update(undefined);
      return;
    }
    if (!visible) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    let failures = 0;
    const poll = async () => {
      try {
        const { Mention } = await lanMention<{ Mention: Reply }>(job, { kind: "result" });
        if (!live) return;
        failures = 0;
        warn("");
        update(Mention);
        if (!Mention.running) return;
      } catch (e) {
        if (!live) return;
        update(undefined);
        warn(String(e));
        if (String(e) !== "Network" || ++failures >= 4) return;
      }
      timer = setTimeout(poll, failures ? 4500 : 1500);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [job.operation, visible, allowed, retry]);

  const retryOperation = useRef("");
  async function retryBot() {
    if (!allowed || target.kind !== "bot" || !reply?.failed || reply.running || stopping) return;
    stop(true);
    retryOperation.current ||= crypto.randomUUID();
    const next = { ...job, operation: retryOperation.current };
    try {
      if ((await lanMention(next, { kind: "askBot", prompt: reply.question })) !== "BotStarted") throw "Network";
      replaceJob(origin, job.operation, next);
    } catch (e) {
      warn(String(e));
    } finally {
      stop(false);
    }
  }
  async function cancel() {
    stop(true);
    try {
      await lanMention(job, { kind: "cancel" });
      refresh((n) => n + 1);
    } catch (e) {
      warn(String(e));
    } finally {
      stop(false);
    }
  }
  const problem = !status
    ? lan?.error
    : !status.enabled
    ? "Disabled"
    : !linked
    ? "Denied"
    : !catalog
    ? ""
    : !allowed
    ? catalog.error || "Denied"
    : error;
  const state = allowed ? reply : undefined;
  const botHome = origin.startsWith("bot:");
  return (
    <div className="lan-reply">
      {state && (
        <article className={botHome ? "bot-user" : "message user-message"}>
          <p>
            <bdi>@{job.label}</bdi> {state.question}
          </p>
        </article>
      )}
      <article className={botHome ? "bot-reply" : "message assistant-message"}>
        <div className="lan-reply-heading">
          {target.kind === "bot" ? (
            <BotAvatar avatar={bot?.avatar ?? 0} />
          ) : (
            job.provider && <AgentIcon providerId={job.provider} size="small" />
          )}
          <bdi>{job.label}</bdi> · {job.provider ? providerLabel(job.provider) : "Bot"}
          {target.kind !== "bot" && state?.running && (
            <button type="button" disabled={stopping} onClick={() => void cancel()}>
              {phrase.remoteStop()}
            </button>
          )}
          {target.kind !== "bot" && state?.answer && !state.running && (
            <button
              type="button"
              onClick={() =>
                window.dispatchEvent(
                  new CustomEvent("dogcodes:insert-lan-answer", { detail: { origin, text: state.answer } })
                )
              }
            >
              {phrase.insertInDraft()}
            </button>
          )}
        </div>
        {state?.answer && <MarkdownMessage text={state.answer} streaming={state.running} />}
        {problem ? (
          <div role="alert">
            {lanError(copy, problem)}{" "}
            <button
              type="button"
              onClick={() => {
                if (!allowed) lan?.refresh();
                refresh((n) => n + 1);
              }}
            >
              {t("welcome.retry")}
            </button>
          </div>
        ) : state?.failed ? (
          <div role="alert">
            {copy.failedTurn}{" "}
            {target.kind === "bot" && !state.running && (
              <button type="button" disabled={stopping} onClick={() => void retryBot()}>
                {t("welcome.retry")}
              </button>
            )}
          </div>
        ) : state?.waiting ? (
          <div role="status">{copy.waiting}</div>
        ) : (
          (!state || state.running) && <LoadingStatus>{state ? phrase.remoteRunning() : copy.loading}</LoadingStatus>
        )}
      </article>
    </div>
  );
}

// Fresh LAN drafts do not yet have a transcript.
export function DraftReplies({ scope }: { scope: string }) {
  const rows = useJobs(scope).filter((job): job is Job => !("botId" in job));
  if (!rows.length) return null;
  return (
    <div className="lan-draft-replies">
      {rows.map((job) => (
        <LanReply job={job} origin={scope} key={job.operation} />
      ))}
    </div>
  );
}
