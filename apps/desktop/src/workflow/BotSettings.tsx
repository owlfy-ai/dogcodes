import { useEffect, useId, useRef, useState, type ReactNode, type RefObject } from "react";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { BotModelPicker, useBotRuntimes } from "./BotModelPicker";
import { executorKey } from "../agentOptions";
import { LoadingStatus } from "../LoadingStatus";
import { useModelCatalog } from "../useModelCatalog";
import { AgentIcon, providerLabel } from "../agentPresentation";
import type { WorkflowRequest } from "./types";

import { AppDialog, ConfirmDialog, DialogButton } from "../AppDialog";
import { DropdownChevron } from "../DropdownChevron";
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
    autonomy?: "suggest" | "collaborate" | "develop" | "deliver";
    shareProjectMemory?: boolean;
    learn: boolean;
    recall: boolean;
  };
}

type Profile = Settings["profile"];
type Panel = "agent" | "permission" | "memory";
const blank: Settings = {
  version: 0,
  profile: { name: "", avatar: 1, persona: "", systemPrompt: "", executor: null, model: null, learn: true, recall: true },
};
const icons = {
  agent: "M12 3v4m-2-4h4M6 7h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2ZM9 12v2m6-2v2M2 12v3m20-3v3",
  permission: "M12 2 4 5v6q0 7 8 11 8-4 8-11V5ZM8.5 12l2.3 2.3 4.8-5",
  memory: "M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1Zm0 0v14",
};
const bytes = (text: string) => new TextEncoder().encode(text).length;

function SettingRow({ panel, title, summary, open, toggle, children, alert }: {
  panel: Panel; title: string; summary: ReactNode; open: boolean; toggle: () => void;
  children: ReactNode; alert?: boolean;
}) {
  const row = useRef<HTMLDivElement>(null);
  const description = useId();
  useEffect(() => {
    if (open) row.current?.scrollIntoView?.({ block: "nearest" });
  }, [open]);
  return <div className="be-row" ref={row}>
    <button className="be-summary" type="button" onClick={toggle} aria-expanded={open} aria-label={title} aria-describedby={description}>
      <svg className="be-symbol" aria-hidden="true" viewBox="0 0 24 24" fill="none"
        stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round"><path d={icons[panel]} /></svg>
      {title}
      <span id={description} className={alert ? "be-value be-warn" : "be-value"}>{summary}</span>
      <DropdownChevron />
    </button>
    {open && <div className="be-detail">{children}</div>}
  </div>;
}

export function BotSettings({ initial, client, request, onClose, section = "main", returnFocus }: {
  initial?: Settings;
  client: CoreClient;
  request: WorkflowRequest;
  section?: Panel | "main";
  returnFocus?: RefObject<HTMLElement | null>;
  onClose: (saved?: Settings) => void;
}) {
  const { resolvedLanguage, t } = useI18n();
  const c = botCopy(resolvedLanguage), a = assistantCopy(resolvedLanguage);
  const [base] = useState(initial ?? blank);
  const [profile, set] = useState(base.profile);
  const [panel, show] = useState<Panel | null>(section === "main" ? null : section);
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
  const { enabled, options, loading, automatic } = runtimes;
  const key = profile.executor ? executorKey(profile.executor) : "";
  const executor = enabled.find(e => executorKey(e) === key);
  const primary = key ? executor : automatic;
  const needsChoice = !loading && !key && enabled.length > 0 && !automatic;
  const noAgents = !loading && !enabled.length;
  const detail = options.find(o => o.key === executorKey(primary))?.detail;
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
    persona: bytes(profile.persona) > 2048,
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
  const row = (id: Panel) => ({
    panel: id, open: panel === id, toggle: () => show(panel === id ? null : id),
  });
  const avatar = profile.avatar ?? 0;
  const memory = profile.learn ? profile.recall ? c.memoryOn : c.onlyLearn : profile.recall ? c.onlyRecall : c.memoryOff;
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
            <input data-dialog-default="" name="bot-name" value={profile.name} autoComplete="off"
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
        <div className="be-sections">
          <SettingRow {...row("agent")} title={c.coordinatorLabel} alert={invalidAgent || needsChoice || noAgents}
            summary={invalidAgent ? c.selectAgain : needsChoice ? c.chooseAccount : noAgents ? c.noAgentShort : <>
              {primary && <AgentIcon providerId={primary.providerId} size="small" />}
              <span data-tooltip-overflow="">{!key && c.auto}{primary && (key ? "" : " · ") + [providerLabel(primary.providerId), detail].filter(Boolean).join(" · ")}
                {selected && " · " + selected.label}</span>
            </>}>
            <small data-tooltip={c.scope}>{needsChoice ? c.chooseHint : c.coordinator}</small>
            {loading ? <LoadingStatus>{a.loading}</LoadingStatus> : <>
              {!enabled.length && <small>{c.noAgent}</small>}
              <div className="be-field">
                <span>{c.mainAgent}</span>
                <BotModelPicker runtimes={runtimes} profile={profile} disabled={busy} choose={update} />
              </div>
              <label className="be-switch">
                <span>{c.takeover}<small>{c.takeoverHint}</small></span>
                <input role="switch" type="checkbox" name="bot-takeover" checked={profile.takeover !== "off"}
                  onChange={e => update({ takeover: e.target.checked ? "same_provider" : "off" })} />
              </label>
              {profile.takeover !== "off" && <label className="be-switch">
                <span>{c.crossProvider}<small>{c.crossProviderHint}</small></span>
                <input role="switch" type="checkbox" name="bot-cross-provider" checked={profile.takeover === "enabled"}
                  onChange={e => update({ takeover: e.target.checked ? "enabled" : "same_provider" })} />
              </label>}
            </>}
          </SettingRow>
          <SettingRow {...row("permission")} title={c.executionPermission} alert={!legacy && profile.fullAccess}
            summary={legacy ? c.previous : profile.fullAccess ? c.fullAccess : c.autonomous}>
            {legacy && <small>{c.legacyAccess}</small>}
            <div role="radiogroup" aria-label={c.executionPermission}>
              {[false,true].map(full => <label className="be-access" key={String(full)}>
                <input type="radio" name="bot-execution-permission" checked={!legacy && !!profile.fullAccess === full}
                  onChange={() => update({ fullAccess: full, autonomy: profile.autonomy === "deliver" ? "deliver" : "develop" })} />
                <span>{full ? c.fullAccess : c.autonomous}<small>{full ? c.fullWarning : c.autoHint}</small></span>
              </label>)}
            </div>
            {!legacy && <label className="be-switch">
              <span>{c.publishLabel}<small>{c.publishHint}</small></span>
              <input role="switch" type="checkbox" name="bot-publish" checked={profile.autonomy === "deliver"}
                onChange={e => update({ autonomy: e.target.checked ? "deliver" : "develop" })} />
            </label>}
          </SettingRow>
          <SettingRow {...row("memory")} title={c.preferences} summary={memory} alert={tooLong.persona}>
            <label>{c.persona}
              <textarea rows={2} name="bot-persona" value={profile.persona} placeholder={c.styleExample}
                maxLength={2048} aria-invalid={tooLong.persona} onChange={e => update({ persona: e.target.value })} />
            </label>
            <label className="be-switch">{c.learnLabel}
              <input role="switch" type="checkbox" name="bot-learn" checked={profile.learn} onChange={e => update({ learn: e.target.checked })} />
            </label>
            <label className="be-switch">{c.recallLabel}
              <input role="switch" type="checkbox" name="bot-recall" checked={profile.recall} onChange={e => update({ recall: e.target.checked })} />
            </label>
            <label className="be-switch">
              <span>{c.shareProjectMemory}<small>{c.shareHint}</small></span>
              <input role="switch" type="checkbox" name="bot-share-memory" checked={!!profile.shareProjectMemory && profile.recall}
                disabled={!profile.recall} onChange={e => update({ shareProjectMemory: e.target.checked })} />
            </label>
            <small>{c.privacy}</small>
          </SettingRow>
        </div>
      </fieldset>
    </AppDialog>
    {discard && <ConfirmDialog title={c.discardTitle} tone="danger" confirmLabel={c.discard} cancelLabel={c.keepEditing}
      onConfirm={() => onClose()} onCancel={() => askDiscard(false)} />}
  </>;
}
