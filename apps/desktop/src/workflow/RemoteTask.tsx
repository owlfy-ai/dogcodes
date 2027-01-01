import { PageButton } from "../PageButton";
import { useEffect, useState } from "react";
import { useLan } from "../LanProjects";
import { type MentionAddress, lanError } from "../lanApi";
import { lanMention } from "../composer/mentionJobs";
import { MarkdownMessage } from "../MarkdownMessage";
import { lanCopy } from "../i18n/lan";
import { botCopy } from "../i18n/bot";

export type RemoteProposal = MentionAddress & {
  computer: string; project: string; environment: string; provider: string; prompt: string;
};
type Report = { running: boolean; waiting: boolean; failed: boolean; answer: string };

// Only a receipt is local. Reopening a chat polls for the result, never sends
// the assignment again. The daemon validates the pairing and project revisions.
export function RemoteTask({ task, language, current }: {
  task: RemoteProposal; language: string; current: boolean;
}) {
  const lan = useLan();
  const c = botCopy(language);
  const copy = lanCopy(language);
  const receipt = "dogcodes.remote-task." + task.operation;
  const [started, setStarted] = useState(() => localStorage.getItem(receipt) === "1");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [report, setReport] = useState<Report>();
  const link = lan?.status?.enabled && lan.status.links.find(l => l.key === task.key && l.revision === task.revision);
  const finished = report && !report.running && !report.waiting;
  useEffect(() => {
    if (!started || finished || !link) return;
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const { Mention } = await lanMention<{ Mention: Report }>(task, { kind: "result" });
        if (closed) return;
        setReport(Mention);
        setError("");
        if (!Mention.running && !Mention.waiting) return;
      } catch (e) {
        if (closed) return;
        setError(String(e));
        if (String(e) !== "Network") return;
      }
      timer = setTimeout(read, 3500);
    }
    void read();
    return () => { closed = true; clearTimeout(timer); };
  }, [started, finished, !!link, task.operation]);
  async function act() {
    setPending(true);
    try {
      if (started) {
        await lanMention(task, { kind: "cancel" });
      } else {
        const reply = await lanMention<{ Sent: { task: string } }>(task, { kind: "start", provider: task.provider, prompt: task.prompt });
        if (!reply.Sent?.task) throw "Network";
        setStarted(true);
        localStorage.setItem(receipt, "1");
        lan?.refreshHistory();
      }
      setError("");
    } catch (e) { setError(String(e)); }
    finally { setPending(false); }
  }
  return <section className="page-section">
    <div className="page-row">
      <div className="page-row-main">
        <strong><bdi>{task.computer}</bdi> · <bdi>{task.project}</bdi></strong>
        <span className="page-row-meta">{task.provider} · {task.environment}{link && link.path && " · " + copy[link.path]}</span>
      </div>
      {!finished && (started || current) && <PageButton icon={started ? "stop" : "play"} disabled={!link || pending}
        onClick={() => void act()}>{started ? c.remoteStop : c.remoteStart}</PageButton>}
    </div>
    <p>{task.prompt}</p>
    {error ? <small role="alert">{lanError(copy, error)}</small>
      : !link && !finished ? <small>{c.remoteUnavailable}</small>
      : report?.waiting ? <small>{copy.waiting}</small>
      : report?.failed ? <small>{copy.failedTurn}</small>
      : started && !finished && <small>{copy.loading}</small>}
    {report?.answer && <MarkdownMessage text={report.answer} />}
  </section>;
}
