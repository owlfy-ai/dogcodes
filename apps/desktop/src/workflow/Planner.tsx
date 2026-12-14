import { useEffect, useState } from "react";
import type { CoreClient, ExecutorRef, ModelOption } from "@dogcodes/protocol";
import { useEnabledAgents } from "../agentPreferences";
import { executorKey } from "../agentOptions";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import { LoadingStatus } from "../LoadingStatus";
import { AgentField } from "./NodeEditor";
import type { WorkflowRequest } from "./types";

export function Planner({
  client,
  request,
  propose,
  busy,
  empty,
}: {
  client: CoreClient;
  request: WorkflowRequest;
  propose: (executor: ExecutorRef, model: string | null, allowWrite: boolean) => void;
  busy: boolean;
  empty: boolean;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const [options, setOptions] = useState<ExecutorRef[] | null>(null);
  const [key, setKey] = useState("");
  const enabled = useEnabledAgents(options ?? []);
  const executor = enabled.find((e) => executorKey(e) === key);
  const [models, setModels] = useState<ModelOption[]>([]);
  const [loaded, setLoaded] = useState("");
  const [model, setModel] = useState("");
  const [allow, setAllow] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let alive = true;
    void request<ExecutorRef[]>({ type: "planners" })
      .then((rows) => {
        if (!alive) return;
        setOptions(rows);
        if (rows.length === 1) setKey(executorKey(rows[0]!));
      })
      .catch((e) => {
        if (alive) {
          setError(String(e));
          setOptions([]);
        }
      });
    return () => {
      alive = false;
    };
  }, [request]);
  useEffect(() => {
    if (!executor) return;
    let alive = true;
    setLoaded("");
    setModels([]);
    setModel("");
    setError("");
    void Promise.resolve(client.availableModels?.(executor))
      .then((catalog) => {
        if (!alive) return;
        setModels(catalog?.models.filter((m) => !m.unavailableReason) ?? []);
        setLoaded(key);
      })
      .catch((e) => {
        if (alive) setError(String(e));
      });
    return () => {
      alive = false;
    };
  }, [client, executor, key]);
  return (
    <fieldset className="wf-node-edit" disabled={busy}>
      {error && <p role="alert">{error}</p>}
      {options === null ? (
        <LoadingStatus>{c.loading}</LoadingStatus>
      ) : !enabled.length ? (
        <p>{c.noPlanner}</p>
      ) : (
        <>
          <p>{c.planHint}</p>
          <div className="wf-pickers">
            <AgentField enabled={enabled} selectedKey={key} setKey={setKey} executor={executor} name={c.planner} />
            <label>
              {c.model}
              <select value={model} disabled={!executor || loaded !== key} onChange={(e) => setModel(e.target.value)}>
                <option value="">{c.defaultModel}</option>
                {models.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.label}
                  </option>
                ))}
              </select>
            </label>
            <button
              type="button"
              className="wf-primary"
              disabled={!executor || empty || loaded !== key || !!error}
              onClick={() => executor && propose(executor, model || null, allow)}
            >
              {c.propose}
            </button>
          </div>
          <label>
            <input type="checkbox" checked={allow} onChange={(e) => setAllow(e.target.checked)} />
            {c.plannerEdit}
          </label>
        </>
      )}
    </fieldset>
  );
}
