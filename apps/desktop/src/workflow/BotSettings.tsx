import { SegmentedControl, SelectField } from "../ChoiceControls";
import { createContext, useContext, useEffect, useRef, useState, type RefObject } from "react";
import type { CoreClient, ExecutorRef } from "@dogcodes/protocol";
import { useI18n } from "../i18n";
import { botCopy, botFailure } from "../i18n/bot";
import { assistantCopy } from "../i18n/workflowAssistant";
import { BotModelPicker, useBotRuntimes } from "./BotModelPicker";
import { executorKey } from "../agentOptions";
import { LoadingStatus } from "../LoadingStatus";
import { useModelCatalog } from "../useModelCatalog";
import type { NodeKind, Specialty, WorkflowRequest } from "./types";

import { AppDialog, ConfirmDialog, DialogButton } from "../AppDialog";
import { BotAvatar, portraitOptions } from "./BotAvatar";
import { BotIcon } from "./BotNavigation";
import "./BotSettings.css";

export const ManageAgentsContext = createContext<(() => void) | null>(null);

type AssignmentRole = NodeKind | Specialty;
const specialties: Partial<Record<NodeKind, Specialty[]>> = {
  propose: ["product_design", "ui_design", "technical_design"],
  implement: ["frontend", "backend", "desktop", "mobile"],
};

export interface Settings {
  version: number;
  profile: {
    name: string;
    avatar?: number;
    persona: string;
    systemPrompt: string;
    executor: ExecutorRef | null;
    assignments?: Partial<Record<AssignmentRole, { executor: ExecutorRef; model: string | null; thinking?: string | null }>>;
    takeover?: "same_provider" | "enabled" | "off";
    model: string | null;
    thinking?: string | null;
    fullAccess?: boolean;
    autonomy?: "suggest" | "collaborate" | "develop";
    shareProjectMemory?: boolean;
    disabledSkills?: string[];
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

interface TemplateFiles {
  soul: string;
  skills: Record<string, string>;
}

async function readTemplate(file: File) {
  if (file.size > 8 * 1024 * 1024) throw new Error();
  const data = JSON.parse(await file.text());
  if (data?.format !== "dogcodes.bot.v1" || typeof data.name !== "string" || !data.name.trim() ||
      typeof data.instructions !== "string" || typeof data.soul !== "string" || bytes(data.soul) > 65536 ||
      !data.skills || typeof data.skills !== "object" || Array.isArray(data.skills) ||
      Object.keys(data.skills).length > 256 || Object.values(data.skills).some(s => typeof s !== "string" || bytes(s) > 65536)) {
    throw new Error();
  }
  // Copy only visible identity fields. Access and accounts always stay local.
  const avatar = portraitOptions.find(o => o.id === data.avatar)?.id ?? 0;
  return { fields: { name: String(data.name), avatar, systemPrompt: String(data.instructions) },
    files: { soul: data.soul, skills: data.skills } as TemplateFiles };
}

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
  const [custom, setCustom] = useState(() => !!Object.keys(base.profile.assignments ?? {}).length);
  const [expanded, setExpanded] = useState<Partial<Record<NodeKind, boolean>>>(() =>
    Object.fromEntries(Object.entries(specialties).map(([kind, items]) =>
      [kind, items.some(role => !!base.profile.assignments?.[role])])));
  const avatarTrigger = useRef<HTMLButtonElement>(null);
  const [portraits, showPortraits] = useState(false);
  const dismissPortraits = () => {
    showPortraits(false);
    avatarTrigger.current?.focus();
  };
  const manageAgents = useContext(ManageAgentsContext);
  const [discard, askDiscard] = useState<"close" | "manage" | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [opening, setOpening] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const [template, setTemplate] = useState<TemplateFiles>();
  const [library, setLibrary] = useState<{skills: string[]; limited: boolean}>();
  const [libraryFailed, setLibraryFailed] = useState(false);
  useEffect(() => {
    if (!initial) return;
    let revision = 0;
    const refresh = () => {
      const current = ++revision;
      void request<{skills: string[]; limited: boolean}>({type: "bot", request: {action: "library"}})
        .then(info => {
          if (current !== revision) return;
          setLibraryFailed(false);
          if (Array.isArray(info?.skills)) setLibrary(info);
        })
        .catch(() => {
          if (current === revision) setLibraryFailed(true);
        });
    };
    // A focus event or StrictMode remount can supersede the initial read.
    queueMicrotask(() => { if (revision === 0) refresh(); });
    window.addEventListener("focus", refresh);
    return () => { revision++; window.removeEventListener("focus", refresh); };
  }, [initial, request]);

  async function importBot(file: File) {
    setBusy(true);
    try {
      const { fields, files } = await readTemplate(file);
      update(fields);
      setTemplate(files);
    } catch { setError(c.templateError); }
    finally { setBusy(false); }
  }
  async function exportBot() {
    setOpening(true);
    setError("");
    try { await request({ type: "bot", request: { action: "export_template" } }); }
    catch (e) { setError(botFailure(resolvedLanguage, e, c.exportError)); }
    finally { setOpening(false); }
  }
  async function openHome() {
    setOpening(true);
    setError("");
    try { await request({ type: "bot", request: { action: "home" } }); }
    catch (e) { setError(botFailure(resolvedLanguage, e, c.homeError)); }
    finally { setOpening(false); }
  }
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
  const invalidAgent = !loading && ((!!key && !executor) ||
    (!!models && ((!!profile.model && !selected) || (!!profile.thinking && !efforts.some(e => e.id === profile.thinking)))));
  const tooLong = {
    name: bytes(profile.name.trim()) > 120,
    systemPrompt: bytes(profile.systemPrompt) > 8192,
  };
  const overflow = Object.values(tooLong).some(Boolean);
  const assignments = custom && Object.keys(profile.assignments ?? {}).length ? profile.assignments : undefined;
  const invalidWorker = !loading && Object.values(assignments ?? {}).some(choice =>
    choice && !runtimes.workers.some(e => executorKey(e) === executorKey(choice.executor)));
  const draft = { ...profile, assignments };
  const dirty = !!template || (Object.keys(draft) as (keyof Profile)[]).some(field =>
    JSON.stringify(draft[field] ?? null) !== JSON.stringify(base.profile[field] ?? null));
  const canSave = !busy && !!profile.name.trim() && !overflow && !invalidAgent && !invalidWorker && !(needsChoice && !initial) &&
    !(loading && (!initial || key)) && !(profile.model && !models);

  const labels = { ...c.roles, ...c.specialties };
  const renderRole = (kind: AssignmentRole, toggle?: React.ReactNode, parent?: NodeKind) => {
    const choice = assignments?.[kind];
    const label = labels[kind];
    const fallback = kind === "evaluate" ? c.mainAgent
      : parent && assignments?.[parent] ? c.inheritRole.replace("{role}", c.roles[parent]) : c.dispatchAuto;
    return <div className="be-role" key={kind} data-auto={!choice}>
      {toggle ?? <span data-tooltip={kind === "evaluate" ? c.evaluationHint : undefined}>{label}</span>}
      <div className="be-field">
        <BotModelPicker runtimes={runtimes} disabled={busy} roleLabel={label} fallbackLabel={fallback}
          profile={{ ...profile, executor: choice?.executor ?? null, model: choice?.model ?? null, thinking: choice?.thinking }}
          choose={({ executor, model, thinking }) => {
            if (executor) update({ assignments: { ...assignments, [kind]: { executor, model, thinking } } });
          }} />
      </div>
      {choice && <button type="button" className="be-reset" disabled={busy} aria-label={[label, c.resetRole].join(" · ")}
        data-tooltip={c.resetRole} onClick={() => {
          const next = { ...assignments };
          delete next[kind];
          update({ assignments: Object.keys(next).length ? next : undefined });
        }}><BotIcon name="close" /></button>}
    </div>;
  };
  const update = (patch: Partial<Profile>) => {
    setError("");
    set(previous => ({ ...previous, ...patch }));
  };
  const close = () => {
    if (busy) return;
    if (dirty) askDiscard("close");
    else onClose();
  };
  function openManagement() {
    onClose();
    manageAgents?.();
  }
  async function save() {
    if (!canSave || discard) return;
    setBusy(true);
    setError("");
    try {
      const saved = await request<Settings>({ type: "bot", request: {
        ...(template ? {action: "import_template", ...template} : {action: "save", version: base.version}),
        profile: { ...draft, name: profile.name.trim(), executor: profile.executor ?? automatic },
      } });
      window.dispatchEvent(new Event("dogcodes:bot-profile"));
      onClose(saved);
    } catch (e) {
      const reason = String(e);
      setError(/worker model or effort unavailable/i.test(reason) ? c.workerInvalid : /sensitive/i.test(reason) ? c.noSecrets : /version|conflict/i.test(reason) ? c.saveConflict : botFailure(resolvedLanguage, e, c.saveFailed));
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
            : noAgents ? <div className="be-unavailable">
              <span>{c.noAgent}</span>
              {manageAgents && <DialogButton disabled={busy} onClick={() => dirty ? askDiscard("manage") : openManagement()}>
                {t("nav.agentManagement")}
              </DialogButton>}
            </div>
            : <BotModelPicker runtimes={runtimes} profile={profile} disabled={busy} choose={update} />}
          {needsChoice && <small className="be-warn">{c.chooseHint}</small>}
        </div>
        <div className="be-dispatch">
          <div className="be-row">
            <span>{c.dispatchMode}</span>
            <SegmentedControl label={c.dispatchMode} disabled={busy} value={custom ? "custom" : "auto"}
              options={[{ value: "auto", label: c.dispatchAuto }, { value: "custom", label: c.dispatchCustom }]}
              onChange={mode => { setCustom(mode === "custom"); setError(""); }} />
          </div>
          <small>{custom ? c.rolesHint : c.dispatchHint}</small>
          {custom && (Object.keys(c.roles) as NodeKind[]).map(kind => {
            const areas = specialties[kind];
            return <div key={kind}>
              {renderRole(kind, areas && <button type="button" className="be-expand"
                aria-expanded={!!expanded[kind]} disabled={busy}
                data-tooltip={kind === "propose" ? c.designHint : c.developmentHint}
                onClick={() => setExpanded(prev => ({ ...prev, [kind]: !prev[kind] }))}>
                {c.roles[kind]}<BotIcon name="next" />
              </button>)}
              {areas && expanded[kind] && <div className="be-specialties">
                {areas.map(area => renderRole(area, undefined, kind))}
              </div>}
            </div>;
          })}
          {invalidWorker && <small className="be-warn">{c.workerInvalid}</small>}
        </div>
        {/* A new bot only needs what has no safe default. The rest is in its settings. */}
        {!initial ? <>
          <input hidden type="file" accept="application/json,.json" ref={fileInput} onChange={event => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void importBot(file);
          }} />
          {template ? <>
            <details className="be-template" open>
              <summary>{c.preview} · {c.skills} {Object.keys(template.skills).length}</summary>
              {template.soul && <pre>{template.soul}</pre>}
              {Object.entries(template.skills).map(([name, text]) => <details key={name}>
                <summary>{name}</summary><pre>{text}</pre>
              </details>)}
            </details>
            <DialogButton onClick={() => { setTemplate(undefined); set(base.profile); setCustom(false); setError(""); }}>{c.clearTemplate}</DialogButton>
          </> : <DialogButton disabled={!!profile.name || !!profile.systemPrompt} onClick={() => fileInput.current?.click()}>{c.importBot}</DialogButton>}
        </> : <div className="be-sections">
          <label className="be-row">
            <span>{c.quotaOut}{takeover === "enabled" && <small>{c.anyAgentHint}</small>}</span>
            <SelectField compact disabled={noAgents || loading} name="bot-takeover" value={takeover}
              onChange={value => update({ takeover: value as Profile["takeover"] })}>
              <option value="same_provider">{c.sameProvider}</option>
              <option value="enabled">{c.anyAgent}</option>
              <option value="off">{c.noTakeover}</option>
            </SelectField>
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
          <div className="be-row">
            <span>{c.homeFolder}<small>{c.homeHint}</small></span>
            <DialogButton disabled={opening} onClick={() => void openHome()}>{c.homeOpen}</DialogButton>
          </div>
          {libraryFailed && <small className="be-warn" role="status">{c.libraryFailed}</small>}
          {library?.limited && <small className="be-warn">{c.capacity}</small>}
          {!!library?.skills.length && <details className="be-template">
            <summary>{c.skills} · {library.skills.length}</summary>
            {library.skills.map(name => {
              const off = profile.disabledSkills ?? [];
              return <label className="be-row" key={name}><span>{name}</span>
                <input type="checkbox" role="switch" checked={!off.includes(name)}
                  onChange={e => update({disabledSkills: e.target.checked ? off.filter(n => n !== name) : [...off, name]})} />
              </label>;
            })}
          </details>}
          <div className="be-row">
            <span>{c.templateTitle}<small>{c.exportHint}</small></span>
            <DialogButton disabled={opening || dirty || library?.limited} onClick={() => void exportBot()}>{c.exportBot}</DialogButton>
          </div>
        </div>}
      </fieldset>
    </AppDialog>
    {discard && <ConfirmDialog title={c.discardTitle} tone="danger" confirmLabel={c.discard} cancelLabel={c.keepEditing}
      onConfirm={() => discard === "manage" ? openManagement() : onClose()} onCancel={() => askDiscard(null)} />}
  </>;
}
