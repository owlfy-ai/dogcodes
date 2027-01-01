import { useEffect, useState } from "react";
import type { QuestionAnswer, QuestionForm } from "@dogcodes/protocol";
import { providerLabel } from "../agentPresentation";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { QuestionCard } from "../QuestionCard";
import type { WorkflowRequest } from "./types";

interface Question {
  node: string; attempt: number; taskId: string; turnId: string;
  approvalId: string; requestedAtSequence: number; provider: string;
  title: string; form: QuestionForm | null;
  state: "pending" | "queued" | "unknown" | "sent" | "failed" | "expired";
}

interface Props {
  id: string; request: WorkflowRequest; active: boolean;
}

function Reply({ id, request, row, refresh, active, offline }: Props & { row: Question; refresh: () => void; offline: boolean }) {
  const lang = useI18n().resolvedLanguage;
  const c = botCopy(lang).workerQuestion;
  const [sending, setSending] = useState(false);
  const [error, setError] = useState(false);
  const { node, attempt, taskId, turnId, approvalId, requestedAtSequence } = row;
  async function submit(answer: QuestionAnswer) {
    setSending(true);
    setError(false);
    try {
      await request({ type: "answer_worker", id, node, attempt,
        response: { taskId, turnId, approvalId, requestedAtSequence, optionId: "", answer } });
    } catch {
      setError(true);
      setSending(false);
    } finally {
      refresh();
    }
  }
  const pending = row.state === "pending" && active;
  return <div className="bot-worker-question">
    <div><strong>{providerLabel(row.provider, lang)}</strong>
      <span role="status">{c[row.state]}</span>
    </div>
    {pending && row.form ? <>
      {row.title && !Object.values(row.form.schema.properties ?? {}).some(field =>
        field.title === row.title || field.description === row.title
      ) && <small>{row.title}</small>}
      <QuestionCard form={row.form} busy={sending} disabled={offline} onAnswer={submit} />
      {error && <small role="alert">{c.error}</small>}
    </> : <small>{row.title}</small>}
  </div>;
}

// The native question may arrive or close without advancing workflow.version.
export function WorkerQuestions({ id, request, active }: Props) {
  const c = botCopy(useI18n().resolvedLanguage).workerQuestion;
  const [rows, setRows] = useState<Question[]>([]);
  const [generation, refresh] = useState(0);
  const [failed, fail] = useState(false);
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    async function read() {
      try {
        const value = await request<Question[]>({ type: "worker_questions", id });
        if (!disposed && Array.isArray(value)) {
          setRows(value);
          fail(false);
        }
      } catch {
        if (!disposed) fail(true);
      } finally {
        if (!disposed && active) timer = window.setTimeout(read, 2500);
      }
    }
    void read();
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [id, request, active, generation]);
  return <>
    {failed && <small role="alert">{c.loadError}</small>}
    {rows.map(row => <Reply
      key={JSON.stringify([id, row.node, row.attempt, row.taskId, row.turnId, row.approvalId, row.requestedAtSequence])}
      row={row} id={id} request={request} active={active} offline={failed}
      refresh={() => refresh(n => n + 1)}
    />)}
  </>;
}
