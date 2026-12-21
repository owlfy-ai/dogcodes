import { useRef, useState, type RefObject } from "react";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { BotModelPicker, useBotRuntimes } from "./BotModelPicker";
import { executorKey } from "../agentOptions";
import { LoadingStatus } from "../LoadingStatus";
import { useModelCatalog } from "../useModelCatalog";
import type { WorkflowRequest } from "./types";

import { AppDialog, ConfirmDialog, DialogButton } from "../AppDialog";
import { BotAvatar, portraitOptions } from "./BotAvatar";
import { BotIcon } from "./BotNavigation";
import "./BotSettings.css";

export interface Settings {
  version: number;
  profile: {
    name: string;
    avatar?: number;
    persona: string;
    systemPrompt: string;
    executor: ExecutorRef | null;
    takeover?: "same_provider" | "enabled" | "off";
    model: string | null;
    thinking?: string | null;
    fullAccess?: boolean;
    autonomy?: "suggest" | "collaborate" | "develop";
    shareProjectMemory?: boolean;
    learn: boolean;
    recall: boolean;
  };
}

type Profile = Settings["profile"];
const blank: Settings = {
  version: 0,
  profile: { name: "", avatar: 1, persona: "", systemPrompt: "", executor: null, model: null, learn: true, recall: true },
};
const bytes = (text: string) => new TextEncoder().encode(text).length;

/** Older profiles kept tone apart from the role. Both reach the model as one
 *  prompt, persona first, so they are edited as one text. */
const onePrompt = (settings: Settings): Settings => {
  const { persona, systemPrompt } = settings.profile;
  return persona ? { ...settings, profile: {
    ...settings.profile, persona: "", systemPrompt: [persona, systemPrompt].filter(Boolean).join("\n"),
  } } : settings;
};

export function BotSettings({ initial, client, request, onClose, section = "main", returnFocus }: {
  initial?: Settings;
  client: CoreClient;
  request: WorkflowRequest;
  /** The field that takes focus. */
  section?: "main" | "memory";
  returnFocus?: RefObject<HTMLElement | null>;
  onClose: (saved?: Settings) => void;
}) {
  const { resolvedLanguage, t } = useI18n();
  const c = botCopy(resolvedLanguage), a = assistantCopy(resolvedLanguage);
  const [base] = useState(() => onePrompt(initial ?? blank));
  const [profile, set] = useState(base.profile);
  const avatarTrigger = useRef<HTMLButtonElement>(null);
  const [portraits, showPortraits] = useState(false);
  const dismissPortraits = () => {
    showPortraits(false);
    avatarTrigger.current?.focus();
  };
  const [discard, askDiscard] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const runtimes = useBotRuntimes(request, client);
  const { enabled, loading, automatic } = runtimes;
  const key = profile.executor ? executorKey(profile.executor) : "";
  const executor = enabled.find(e => executorKey(e) === key);
  const needsChoice = !loading && !key && enabled.length > 0 && !automatic;
  const noAgents = !loading && !enabled.length;
  const catalog = useModelCatalog(runtimes.cache, executor, null, undefined, profile.model, !!profile.model, busy);
  const models = catalog.loading || !executor ? undefined : catalog.catalog.models.filter(m => !m.unavailableReason);
  const selected = models?.find(m => m.id === profile.model);
  const efforts = selected?.thinkingOptions ?? [];
  const legacy = profile.autonomy === "suggest" || profile.autonomy === "collaborate";
  const invalidAgent = !loading && ((!!key && !executor) ||
    (!!models && ((!!profile.model && !selected) || (!!profile.thinking && !efforts.some(e => e.id === profile.thinking)))));
  const tooLong = {
    name: bytes(profile.name.trim()) > 120,
    systemPrompt: bytes(profile.systemPrompt) > 8192,
  };
  const overflow = Object.values(tooLong).some(Boolean);
  const dirty = (Object.keys(profile) as (keyof Profile)[]).some(field =>
    JSON.stringify(profile[field] ?? null) !== JSON.stringify(base.profile[field] ?? null));
  const canSave = !busy && !!profile.name.trim() && !overflow && !invalidAgent && !(needsChoice && !initial) &&
    !(loading && (!initial || key)) && !(profile.model && !models);

  const update = (patch: Partial<Profile>) => {
    setError("");
    set(previous => ({ ...previous, ...patch }));
  };
  const close = () => {
    if (busy) return;
    if (dirty) askDiscard(true);
    else onClose();
  };
  async function save() {
    if (!canSave || discard) return;
    setBusy(true);
    setError("");
    try {
      const saved = await request<Settings>({ type: "bot", request: {
        action: "save", version: base.version, profile: { ...profile, name: profile.name.trim() },
      } });
      window.dispatchEvent(new Event("dogcodes:bot-profile"));
      onClose(saved);
    } catch (e) {
      const reason = String(e);
      setError(/sensitive/i.test(reason) ? c.noSecrets : /version|conflict/i.test(reason) ? c.saveConflict : c.saveFailed);
      setBusy(false);
    }
  }
  const avatar = profile.avatar ?? 0;
  const takeover = profile.takeover ?? "same_provider";
  // Older profiles could record without recalling, or the reverse. Those keep working until this is switched.
  const memory = profile.learn || profile.recall;
  const diagnostic = error || (overflow ? c.tooLong : invalidAgent ? c.runtimeUnavailable : "");
  return <>
    <AppDialog wide title={initial ? c.editBot : c.addBot} onCancel={close} returnFocus={returnFocus}
      onSubmit={() => void save()} actions={<>
        {diagnostic && <span role="alert" className="be-error">{diagnostic}</span>}
        <DialogButton disabled={busy} onClick={close}>{t("common.cancel")}</DialogButton>
        <DialogButton type="submit" disabled={!canSave} tone="primary">
          {busy ? <LoadingStatus>{a.loading}</LoadingStatus> : initial ? a.save : c.createBot}
        </DialogButton>
      </>}>
      <fieldset className="bot-settings" disabled={busy} onKeyDown={event => {
        if ((event.target as HTMLElement).closest(".composer-model-menu")) return;
        if (event.nativeEvent.isComposing || event.keyCode === 229) return;
        if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          void save();
        }
        if (event.key === "Escape" && portraits) {
          event.preventDefault();
          dismissPortraits();
        }
      }}>
        <div className="be-identity">
          <button ref={avatarTrigger} className="be-avatar" type="button" aria-label={c.portrait} aria-expanded={portraits}
            onClick={() => showPortraits(!portraits)} data-tooltip={c.portrait}>
            <BotAvatar avatar={avatar} /><i><BotIcon name="edit" /></i>
          </button>
          <label>{c.name}
            <input data-dialog-default={section === "main" ? "" : undefined} name="bot-name" value={profile.name} autoComplete="off"
              placeholder={c.nameExample} aria-invalid={tooLong.name} maxLength={120}
              onChange={e => update({ name: e.target.value })} />
          </label>
        </div>
        {portraits && <div className="be-portraits" role="group" aria-label={c.portrait}>
          {portraitOptions.map(({ breed, id }) =>
            <button key={breed} type="button" aria-pressed={avatar === id}
              aria-label={c.portraits[breed]} data-tooltip={c.portraits[breed]}
              onClick={() => { update({ avatar: id }); dismissPortraits(); }}>
              <BotAvatar avatar={id} />
            </button>)}
        </div>}
        <label>
          <span>{c.purpose} <small>{c.optional}</small></span>
          <textarea name="bot-instructions" value={profile.systemPrompt} rows={3} maxLength={8192}
            aria-invalid={tooLong.systemPrompt} placeholder={c.purposeExample}
            onChange={e => update({ systemPrompt: e.target.value })} />
        </label>
        <div className="be-field">
          <span data-tooltip={c.scope}>{c.mainAgent}</span>
          {loading ? <LoadingStatus>{a.loading}</LoadingStatus>
            : <BotModelPicker runtimes={runtimes} profile={profile} disabled={busy} choose={update} />}
          {(needsChoice || noAgents) && <small className="be-warn">{needsChoice ? c.chooseHint : c.noAgent}</small>}
        </div>
        {/* A new bot only needs what has no safe default. The rest is in its settings. */}
        {!initial ? <small>{c.createHint}</small> : <div className="be-sections">
          <label className="be-row">
            <span>{c.quotaOut}{takeover === "enabled" && <small>{c.anyAgentHint}</small>}</span>
            <select name="bot-takeover" value={takeover}
              onChange={e => update({ takeover: e.target.value as Profile["takeover"] })}>
              <option value="same_provider">{c.sameProvider}</option>
              <option value="enabled">{c.anyAgent}</option>
              <option value="off">{c.noTakeover}</option>
            </select>
          </label>
          <label className="be-row">
            <span>{c.executionPermission}
              <small className={!legacy && profile.fullAccess ? "be-warn" : undefined}>
                {legacy ? c.legacyAccess : profile.fullAccess ? c.fullWarning : c.autoHint}</small></span>
            <select name="bot-execution-permission" value={legacy ? "" : profile.fullAccess ? "full" : "auto"}
              onChange={e => update({ fullAccess: e.target.value === "full", autonomy: "develop" })}>
              {legacy && <option value="" disabled>{c.previous}</option>}
              <option value="auto">{c.autonomous}</option>
              <option value="full">{c.fullAccess}</option>
            </select>
          </label>
          <label className="be-row">
            <span>{c.memory}<small>{c.memoryHint}</small></span>
            <input data-dialog-default={section === "memory" ? "" : undefined} role="switch" type="checkbox" name="bot-memory"
              checked={memory} onChange={e => update({ learn: e.target.checked, recall: e.target.checked })} />
          </label>
          {profile.recall && <label className="be-row">
            <span>{c.shareProjectMemory}<small>{c.shareHint}</small></span>
            <input role="switch" type="checkbox" name="bot-share-memory" checked={!!profile.shareProjectMemory}
              onChange={e => update({ shareProjectMemory: e.target.checked })} />
          </label>}
        </div>}
      </fieldset>
    </AppDialog>
    {discard && <ConfirmDialog title={c.discardTitle} tone="danger" confirmLabel={c.discard} cancelLabel={c.keepEditing}
      onConfirm={() => onClose()} onCancel={() => askDiscard(false)} />}
  </>;
}
