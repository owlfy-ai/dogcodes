import { useEffect, useState } from "react";
import type { CoreClient, ExecutorRef, ModelOption } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { useBotRuntimes } from "./BotModelPicker";
import { executorKey } from "../agentOptions";
import { LoadingStatus } from "../LoadingStatus";
import { useEffortLabel } from "../ComposerModelPicker";
import { providerLabel } from "../agentPresentation";
import { AgentField } from "./AgentField";
import type { WorkflowRequest } from "./types";

export interface Settings {
  version: number;
  profile: {
    name: string;
    persona: string;
    systemPrompt: string;
    executor: ExecutorRef | null;
    backupExecutor?: ExecutorRef | null;
    model: string | null;
    thinking?: string | null;
    fullAccess?: boolean;
    autonomy?: "suggest" | "collaborate" | "develop" | "deliver";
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
  const { resolvedLanguage, t } = useI18n();
  const c = botCopy(resolvedLanguage),
    a = assistantCopy(resolvedLanguage);
  const [profile, set] = useState(initial.profile);
  const effortLabel = useEffortLabel();
  const { enabled, loading, automatic } = useBotRuntimes(request);
  const [models, setModels] = useState<ModelOption[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const key = profile.executor ? executorKey(profile.executor) : "";
  const executor = enabled.find((e) => executorKey(e) === key);
  useEffect(() => {
    setModels(null);
    if (!executor) return;
    let alive = true;
    void Promise.resolve(client.availableModels?.(executor, profile.model))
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
  }, [executor, client, profile.model]);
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
  const efforts = models?.find((m) => m.id === profile.model)?.thinkingOptions ?? [];
  const primary = executor ?? automatic;
  const backups = enabled.filter((e) => !primary || executorKey(e) !== executorKey(primary));
  const backupKey = profile.backupExecutor ? executorKey(profile.backupExecutor) : "";
  const backup = backups.find((e) => executorKey(e) === backupKey);
  const legacy = profile.autonomy === "suggest" || profile.autonomy === "collaborate";
  const invalid =
    (!!backupKey && !backup) ||
    (!!profile.thinking && !efforts.some((e) => e.id === profile.thinking)) ||
    (!!profile.executor &&
      (!executor || !models || (!!profile.model && !models.some((m) => m.id === profile.model))));
  return (
    <fieldset className="bot-settings" disabled={busy}>
      <legend>{c.settings}</legend>
      <label>
        {c.name}
        <input value={profile.name} maxLength={40} onChange={(e) => set({ ...profile, name: e.target.value })} />
      </label>
      <small>{c.coordinator}</small>
      <div className="wf-pickers">
        <AgentField
          label={c.coordinatorLabel}
          enabled={enabled}
          selectedKey={key}
          executor={executor}
          setKey={(id) => {
            setError("");
            set({
              ...profile,
              executor: enabled.find((e) => executorKey(e) === id) ?? null,
              model: null,
              thinking: null,
            });
          }}
        />
        <label>
          {a.model}
          <select
            disabled={!executor || !models}
            value={profile.model ?? ""}
            onChange={(e) => set({ ...profile, model: e.target.value || null, thinking: null })}
          >
            <option value="">{a.defaultModel}</option>
            {models?.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </label>
        {(efforts.length > 0 || profile.thinking) && (
          <label>
            {t("modelPicker.effort.title")}
            <select
              disabled={!models}
              value={profile.thinking ?? ""}
              onChange={(e) => set({ ...profile, thinking: e.target.value || null })}
            >
              <option value="">{t("modelPicker.default")}</option>
              {efforts.map((e) => (
                <option value={e.id} key={e.id}>
                  {effortLabel(e.id, e.label)}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {loading ? <LoadingStatus>{a.loading}</LoadingStatus> : !enabled.length ? <p>{c.noAgent}</p> : null}
      <label>
        <input
          type="checkbox"
          checked={!key}
          onChange={(e) =>
            set({
              ...profile,
              executor: e.target.checked ? null : automatic ?? enabled[0] ?? null,
              model: null,
              thinking: null,
            })
          }
        />
        {c.automatic}
        {!key && automatic && " · " + providerLabel(automatic.providerId)}
      </label>
      {(backups.length > 0 || backupKey) && (
        <>
          <div className="wf-pickers">
            <AgentField
              label={c.backup}
              enabled={backups}
              executor={backup}
              selectedKey={backupKey}
              setKey={(id) => set({ ...profile, backupExecutor: backups.find((e) => executorKey(e) === id) })}
            />
            {backupKey && (
              <button type="button" className="wf-button" onClick={() => set({ ...profile, backupExecutor: null })}>
                {c.removeBackup}
              </button>
            )}
          </div>
          <small>{c.backupHint}</small>
        </>
      )}
      {invalid && !loading && (!executor || !!models) && <p role="alert">{c.runtimeUnavailable}</p>}
      <div className="bot-autonomy" role="radiogroup" aria-label={c.executionPermission}>
        <strong>{c.executionPermission}</strong>
        {[false, true].map((full) => (
          <label key={String(full)}>
            <input type="radio" name="bot-execution-permission" checked={!legacy && !!profile.fullAccess === full}
              onChange={() => set({ ...profile, fullAccess: full, autonomy: profile.autonomy === "deliver" ? "deliver" : "develop" })} />
            <span>{full ? c.fullAccess : c.autonomous}
              <small>{full ? c.fullWarning : c.autoHint}</small>
            </span>
          </label>
        ))}
      </div>
      {legacy ? <small>{c.legacyAccess}</small> : (
        <label>
          <input type="checkbox" name="bot-publish" checked={profile.autonomy === "deliver"}
            onChange={(e) => set({ ...profile, autonomy: e.target.checked ? "deliver" : "develop" })} />
          {c.publishOption}
        </label>
      )}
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
