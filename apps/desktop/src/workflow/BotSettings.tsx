import { useEffect, useState } from "react";
import type { CoreClient, ExecutorRef, ModelOption } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { useEnabledAgents } from "../agentPreferences";
import { executorKey } from "../agentOptions";
import { LoadingStatus } from "../LoadingStatus";
import { AgentField } from "./AgentField";
import type { WorkflowRequest } from "./types";

export interface Settings {
  version: number;
  profile: {
    name: string;
    persona: string;
    systemPrompt: string;
    executor: ExecutorRef | null;
    model: string | null;
    learn: boolean;
    recall: boolean;
  };
}

export function BotSettings({
  initial,
  client,
  request,
  onClose,
}: {
  initial: Settings;
  client: CoreClient;
  request: WorkflowRequest;
  onClose: (saved?: Settings) => void;
}) {
  const { resolvedLanguage } = useI18n();
  const c = botCopy(resolvedLanguage),
    a = assistantCopy(resolvedLanguage);
  const [profile, set] = useState(initial.profile);
  const [choices, setChoices] = useState<ExecutorRef[] | null>(null);
  const [models, setModels] = useState<ModelOption[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const enabled = useEnabledAgents(choices ?? []);
  const key = profile.executor ? executorKey(profile.executor) : "";
  const executor = enabled.find((e) => executorKey(e) === key);
  useEffect(() => {
    let alive = true;
    void request<ExecutorRef[]>({ type: "planners" })
      .then((rows) => {
        if (alive) setChoices(rows);
      })
      .catch((e) => {
        if (alive) {
          setError(String(e));
          setChoices([]);
        }
      });
    return () => {
      alive = false;
    };
  }, [request]);
  useEffect(() => {
    setModels(null);
    if (!executor) return;
    let alive = true;
    void Promise.resolve(client.availableModels?.(executor))
      .then((catalog) => {
        if (alive) setModels(catalog?.models.filter((m) => !m.unavailableReason) ?? []);
      })
      .catch((e) => {
        if (alive) {
          setError(String(e));
          setModels([]);
        }
      });
    return () => {
      alive = false;
    };
  }, [executor, client]);
  async function save() {
    setBusy(true);
    setError("");
    try {
      onClose(
        await request<Settings>({ type: "bot", request: { action: "save", version: initial.version, profile } })
      );
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }
  const invalid =
    !!profile.executor && (!executor || !models || (!!profile.model && !models.some((m) => m.id === profile.model)));
  return (
    <fieldset className="bot-settings" disabled={busy}>
      <legend>{c.settings}</legend>
      <label>
        {c.name}
        <input value={profile.name} maxLength={40} onChange={(e) => set({ ...profile, name: e.target.value })} />
      </label>
      <div className="wf-pickers">
        <AgentField
          name={profile.name}
          enabled={enabled}
          selectedKey={key}
          executor={executor}
          setKey={(id) => {
            setError("");
            set({ ...profile, executor: enabled.find((e) => executorKey(e) === id) ?? null, model: null });
          }}
        />
        <label>
          {a.model}
          <select
            disabled={!executor || !models}
            value={profile.model ?? ""}
            onChange={(e) => set({ ...profile, model: e.target.value || null })}
          >
            <option value="">{a.defaultModel}</option>
            {models?.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </label>
      </div>
      {choices === null ? <LoadingStatus>{a.loading}</LoadingStatus> : !enabled.length ? <p>{c.noAgent}</p> : null}
      <label>
        <input
          type="checkbox"
          checked={!key}
          onChange={(e) => set({ ...profile, executor: e.target.checked ? null : enabled[0] ?? null, model: null })}
        />
        {c.automatic}
      </label>
      {invalid && <p role="alert">{a.unavailable}</p>}
      <label>
        {c.persona}
        <textarea rows={2} value={profile.persona} onChange={(e) => set({ ...profile, persona: e.target.value })} />
      </label>
      <label>
        {c.instructions}
        <textarea
          rows={4}
          value={profile.systemPrompt}
          onChange={(e) => set({ ...profile, systemPrompt: e.target.value })}
        />
      </label>
      <label>
        <input
          type="checkbox"
          checked={profile.learn}
          onChange={(e) => set({ ...profile, learn: e.target.checked })}
        />
        {c.learn}
      </label>
      <label>
        <input
          type="checkbox"
          checked={profile.recall}
          onChange={(e) => set({ ...profile, recall: e.target.checked })}
        />
        {c.recall}
      </label>
      <small>{c.privacy}</small>
      {error && <p role="alert">{error}</p>}
      <div className="wf-actions">
        <button onClick={() => onClose()}>{a.dismiss}</button>
        <button className="wf-primary" disabled={!profile.name.trim() || invalid} onClick={() => void save()}>
          {busy ? <LoadingStatus>{a.loading}</LoadingStatus> : a.save}
        </button>
      </div>
    </fieldset>
  );
}
