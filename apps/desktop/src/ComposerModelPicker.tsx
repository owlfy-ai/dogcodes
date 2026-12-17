import { useEffect, useMemo, useRef, useState } from "react";
import type { ExecutorRef, ModelCatalog, ModelOption, QuotaSnapshot } from "@dogcodes/protocol";
import { AgentIcon, providerLabel } from "./agentPresentation";
import { agentLabel, ComposerPickerMenu, PickerCheck, PickerColumns, PickerListHeader } from "./ComposerPickerMenu";
import { enabledAgents, useAgentPreferences } from "./agentPreferences";
import { executorKey } from "./agentOptions";
import { focusComposerInput } from "./composerFocus";
import { DropdownRefreshIcon } from "./DropdownRefreshIcon";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import type { ModelCatalogCache } from "./modelCatalogCache";
import { PickerQuotaValue, useModelPickerQuota } from "./ModelPickerQuota";

export interface ComposerModelOption {
  key: string;
  executor: ExecutorRef;
  /** Which managed account this is; absent for the agent's own login. */
  detail?: string | null;
  quota?: QuotaSnapshot | null;
}

// Known effort ids get translated labels; unknown ones keep the agent's label.
const knownEfforts = new Set(["off", "auto", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"]);
export function useEffortLabel() {
  const { t } = useI18n();
  return (id: string | null, fallback?: string) => (id && knownEfforts.has(id) ? t(`modelPicker.effort.${id}`) : undefined) ?? fallback;
}

const knownRefusals = new Set(["insufficient_balance", "access_denied", "subscription_required"]);
const EMPTY: ModelCatalog = { models: [], defaultModel: null };

/**
 * One control for who answers next: the agent, its model and the model's reasoning
 * effort. Agents sit on the left, the agent's models in the middle and the reasoning
 * of the model under the pointer on the right; the search looks through every agent.
 */
export function ComposerModelPicker({
  options, current, currentDetail, catalog, model, thinking, loading, refreshing = false, error, disabled,
  triggerLabel, defaultLabel, resetOption, allowEffort = true, refreshDisabled = false, modelCache, versionOf, onRetry, onOpen, onSelectAgent, onChoose, onChooseDefault, onDismiss, disableUnavailable = false,
  label, placeholder, triggerTooltip: tooltip, placement, open: controlledOpen, onOpenChange, returnToComposer = true, closeOnAgentSelect = false,
  showQuotaFallback = false, loadingOptions = false,
}: {
  options: ComposerModelOption[];
  triggerLabel?: string;
  defaultLabel?: string;
  resetOption?: { label: string; active: boolean; select: () => void };
  /** Some services accept a model but no reasoning effort. */
  allowEffort?: boolean;
  current: ExecutorRef | undefined;
  currentDetail?: string | null;
  /** The current agent's catalog, as the composer already reads it. */
  catalog: ModelCatalog;
  model: string | null;
  thinking: string | null;
  loading: boolean;
  refreshing?: boolean;
  error: string | null;
  disabled: boolean;
  refreshDisabled?: boolean;
  /** Other agents' catalogs, for search; reading them never blocks the menu. */
  modelCache?: ModelCatalogCache;
  versionOf?: (executor: ExecutorRef) => string | null;
  onRetry: () => void;
  onOpen?: () => void;
  onDismiss?: () => void;
  disableUnavailable?: boolean;
  /** Explicit native default, for callers that store a nullable selection. */
  onChooseDefault?: (executor: ExecutorRef) => void;
  onSelectAgent: (executor: ExecutorRef) => void;
  onChoose: (executor: ExecutorRef, model: string, thinking: string | null) => void;
  label?: string;
  placeholder?: string;
  triggerTooltip?: string;
  placement?: "bottom";
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  returnToComposer?: boolean;
  closeOnAgentSelect?: boolean;
  showQuotaFallback?: boolean;
  loadingOptions?: boolean;
}) {
  const { t } = useI18n();
  const effortLabel = useEffortLabel();
  const [localOpen, setLocalOpen] = useState(false);
  const open = controlledOpen ?? localOpen;
  const setOpen = onOpenChange ?? setLocalOpen;
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<{ key: string; model: string } | null>(null);
  const [others, setOthers] = useState<Record<string, ModelCatalog>>({});
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const preferences = useAgentPreferences();
  // Keyed by sign-in, so the current agent is found however a caller names its options.
  const agents = enabledAgents(options, option => option.executor.providerId, preferences).map(option => ({ ...option, key: executorKey(option.executor) }));
  const currentKey = executorKey(current);
  const quotaFor = useModelPickerQuota(agents, open);
  const currentQuota = quotaFor(currentKey, model);
  const alert = currentQuota?.warning && !triggerLabel ? currentQuota : undefined;
  const hasModels = !!current && current.providerId !== "fake";
  const selected = catalog.models.find(option => option.id === model);
  const effectiveThinking = thinking ?? selected?.defaultThinking ?? null;
  const agentName = current ? providerLabel(current.providerId) : t("agentPicker.empty");
  const modelLabel = !hasModels ? agentName : onChooseDefault && !model ? agentName + " · " + t("modelPicker.default") : selected?.label ?? t(model ? "modelPicker.savedModel" : loading ? "modelPicker.model" : "modelPicker.chooseModel");
  const efforts = selected?.thinkingOptions ?? [];
  const thinkingLabel = allowEffort && (efforts.length || thinking)
    ? effortLabel(effectiveThinking, efforts.find(option => option.id === effectiveThinking)?.label) ?? t(thinking ? "modelPicker.savedEffort" : "modelPicker.default")
    : null;

  const close = (refocus = true) => {
    setOthers({});
    onDismiss?.();
    setOpen(false);
    setQuery("");
    setFocus(null);
    if (refocus && (!returnToComposer || !focusComposerInput(root.current))) trigger.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => { if (!root.current?.contains(event.target as Node)) close(false); };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape" && !event.isComposing) { event.preventDefault(); event.stopPropagation(); close(false); trigger.current?.focus(); } };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => { document.removeEventListener("pointerdown", outside); document.removeEventListener("keydown", escape); };
  });
  useEffect(() => { if (disabled && open) close(false); }, [disabled, open]);

  // Search reaches every agent; their catalogs are usually warm already.
  const searching = query.trim().length > 0;
  useEffect(() => {
    if (!open || !searching || !modelCache || !versionOf) return;
    let active = true;
    for (const option of agents) {
      if (option.key === currentKey || option.executor.providerId === "fake" || others[option.key]) continue;
      const version = versionOf(option.executor);
      const cached = modelCache.peek(option.executor, version);
      if (cached) { setOthers(previous => ({ ...previous, [option.key]: cached })); continue; }
      void modelCache.get(option.executor, version).then(found => {
        if (active) setOthers(previous => ({ ...previous, [option.key]: found }));
      }).catch(() => {});
    }
    return () => { active = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- read once per opened search.
  }, [open, searching, currentKey, modelCache, agents.map(option => option.key).join("|")]);

  const catalogOf = (option: ComposerModelOption) => option.key === currentKey ? catalog : others[option.key] ?? EMPTY;
  const rows = useMemo(() => {
    if (!searching) return current ? catalog.models.map(entry => ({ option: agents.find(option => option.key === currentKey) ?? { key: currentKey, executor: current }, model: entry })) : [];
    const needle = query.trim().toLowerCase();
    return agents.flatMap(option => {
      const agentMatches = agentLabel(option).toLowerCase().includes(needle);
      return catalogOf(option).models
        .filter(entry => agentMatches || entry.label.toLowerCase().includes(needle) || entry.id.toLowerCase().includes(needle))
        .map(entry => ({ option, model: entry }));
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searching, query, catalog, others, agents.map(option => agentLabel(option) + option.key).join("|"), currentKey]);

  const isChosen = (key: string, id: string) => key === currentKey && selected?.id === id;
  const focused = (() => {
    const wanted = focus ?? (selected ? { key: currentKey, model: selected.id } : null);
    return rows.find(row => row.option.key === wanted?.key && row.model.id === wanted?.model)
      ?? rows[0];
  })();
  const headerQuota = !searching && focus?.key === currentKey
    ? quotaFor(currentKey, focus.model, true) ?? currentQuota : currentQuota;
  const focusedEfforts = focused?.model.thinkingOptions ?? [];
  const focusedThinking = focused && isChosen(focused.option.key, focused.model.id) ? effectiveThinking : null;

  const chooseModel = (option: ComposerModelOption, entry: ModelOption) => {
    onChoose(option.executor, entry.id, !allowEffort ? null : isChosen(option.key, entry.id) ? thinking : entry.defaultThinking ?? null);
    close();
  };
  // Clicking a model only shows its reasoning efforts; picking an effort is what changes the
  // selection, so nobody wonders whether a click already switched models. A model with no
  // efforts to pick has nothing more to decide, so its click is the choice.
  const pickModel = (option: ComposerModelOption, entry: ModelOption) => {
    if (disableUnavailable && entry.unavailableReason) return;
    if (!allowEffort || !entry.thinkingOptions?.length) { chooseModel(option, entry); return; }
    setFocus({ key: option.key, model: entry.id });
  };
  const chooseEffort = (effort: string) => {
    if (!focused) return;
    onChoose(focused.option.executor, focused.model.id, effort);
    close();
  };
  const toggle = () => {
    if (open) { close(false); return; }
    onOpen?.();
    if (error && !loading && !refreshDisabled) onRetry();
    setOpen(true);
  };

  const missingModel = !!model && !selected && !loading;
  const triggerTooltip = [agentName, currentDetail, hasModels && (!onChooseDefault || model) ? modelLabel : null, thinkingLabel].filter(Boolean).join(" · ");
  const pickerLabel = label ?? t("modelPicker.selectAgentModel");
  return <div className="composer-model-picker" ref={root}>
    <button type="button" ref={trigger} className="composer-model-trigger" aria-haspopup="dialog" aria-expanded={open}
      aria-label={pickerLabel} aria-description={alert?.description}
      data-tooltip={tooltip ?? triggerLabel ?? triggerTooltip} data-tooltip-rows={alert?.tooltip} disabled={disabled} onClick={toggle}>
      {current && <span className="model-trigger-icon" data-low={alert ? true : undefined}><AgentIcon providerId={current.providerId} size="small" /></span>}
      <span className="composer-model-name composer-control-label">{triggerLabel ?? modelLabel}</span>
      {!triggerLabel && thinkingLabel && <span className="composer-model-effort">{thinkingLabel}</span>}
    </button>
    {open && <ComposerPickerMenu label={pickerLabel} placeholder={placeholder ?? t("modelPicker.searchAll")} placement={placement}
      query={query} onQuery={value => { setQuery(value); setFocus(null); }}
      onEnter={() => { if (rows[0] && !(loading && rows[0].option.key === currentKey)) pickModel(rows[0].option, rows[0].model); }}>
      <PickerColumns agents={agents} selectedKey={currentKey} allowEffort={allowEffort}
        readingFor={option => option.key === currentKey ? headerQuota : quotaFor(option.key, null)}
        onSelect={option => {
          if (closeOnAgentSelect) { onSelectAgent(option.executor); close(); return; }
          setQuery(""); setFocus(null);
          if (option.key !== currentKey) onSelectAgent(option.executor);
        }}>
        <div className="composer-model-list" data-popover-scroll="" onKeyDown={event => {
          if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
          const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("button.composer-model-option:not(:disabled)")];
          const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
          const next = buttons[index + (event.key === "ArrowDown" ? 1 : -1)];
          if (next) { event.preventDefault(); next.focus(); }
        }}>
          {!searching && current && <PickerListHeader name={currentDetail ? agentName + " · " + currentDetail : agentName} reading={headerQuota}
            quotaFallback={showQuotaFallback ? t("quota.noReading") : undefined}
            actions={hasModels && <button type="button" className="model-refresh" aria-busy={loading || refreshing}
              aria-label={t(loading || refreshing ? "modelPicker.loading" : "modelPicker.refreshModels")}
              data-tooltip={t(loading || refreshing ? "modelPicker.loading" : refreshDisabled ? "modelPicker.refreshDisabled" : "modelPicker.refreshTooltip")}
              disabled={loading || refreshing || refreshDisabled} onClick={onRetry}>
              <DropdownRefreshIcon refreshing={loading || refreshing} />
            </button>} />}
          {!searching && resetOption && <button type="button" className="composer-model-option" aria-pressed={resetOption.active}
            onClick={() => { resetOption.select(); close(); }}>{resetOption.label}
            {resetOption.active && <PickerCheck />}
          </button>}
          {!searching && current && onChooseDefault && <button type="button" className="composer-model-option" aria-pressed={!model && !resetOption?.active}
            onClick={() => { onChooseDefault(current); close(); }}>{defaultLabel ?? t("modelPicker.default")}</button>}
          {!searching && error && <p className="model-message" role="status">{t(catalog.models.length ? "modelPicker.refreshFailed" : "modelPicker.loadFailed")}</p>}
          {!searching && missingModel && !error && <p className="model-message" role="status">{t("modelPicker.modelMissing")}</p>}
          {rows.map(({ option, model: entry }) => {
            const chosen = isChosen(option.key, entry.id);
            const reading = quotaFor(option.key, entry.id, true);
            const reason = entry.unavailableReason && knownRefusals.has(entry.unavailableReason) ? entry.unavailableReason : null;
            const isFocused = focused?.option.key === option.key && focused.model.id === entry.id;
            return <button type="button" key={`${option.key}:${entry.id}`} disabled={(loading && option.key === currentKey) || (disableUnavailable && !!entry.unavailableReason)}
              className={["composer-model-option", chosen ? "selected" : "", isFocused ? "focused" : "", reason ? "unavailable" : ""].filter(Boolean).join(" ")}
              aria-pressed={chosen} aria-description={reading?.description} data-tooltip-rows={reading?.tooltip}
              data-tooltip={reason ? t(`modelPicker.unavailable.${reason}Hint`) : reading?.tooltip ? entry.label : undefined}
              aria-expanded={allowEffort && entry.thinkingOptions?.length ? isFocused : undefined}
              onClick={() => pickModel(option, entry)}>
              {searching && <AgentIcon providerId={option.executor.providerId} size="small" />}
              <span className="model-option-label">{entry.label}
                {searching && <small>{agentLabel(option)}</small>}
                {reason && <small>{t(`modelPicker.unavailable.${reason}`)}</small>}
              </span>
              {reading?.remaining != null && <span aria-hidden="true"><PickerQuotaValue reading={reading} /></span>}
              {chosen && <PickerCheck />}
            </button>;
          })}
          {searching && !rows.length && <p className="model-message">{t("modelPicker.noMatches")}</p>}
          {!searching && hasModels && !loading && !error && !catalog.models.length && <p className="model-message">{t("modelPicker.noModels")}</p>}
          {!searching && !current && (loadingOptions ? <LoadingStatus>{t("agentPicker.loading")}</LoadingStatus>
            : <p className="model-message">{t("agentPicker.empty")}</p>)}
        </div>
        {allowEffort && <div className="composer-model-efforts" aria-label={t("modelPicker.effort.title")}>
          <header><span>{t("modelPicker.effort.title")}</span>{focused && <small data-tooltip-overflow="">{focused.model.label}</small>}</header>
          {focusedEfforts.map(option => {
            const chosen = focusedThinking === option.id;
            return <button type="button" key={option.id} className={chosen ? "selected" : ""} aria-pressed={chosen} disabled={disableUnavailable && !!focused?.model.unavailableReason} onClick={() => chooseEffort(option.id)}>
              <span>{effortLabel(option.id, option.label)}</span>
              {chosen ? <PickerCheck />
                : option.id === focused?.model.defaultThinking ? <small>{t("modelPicker.default")}</small> : null}
            </button>;
          })}
          {/* An agent may only list a model's efforts once it is the chosen one. */}
          {focused && !focusedEfforts.length && isChosen(focused.option.key, focused.model.id) && !loading && <p className="model-message">{t("modelPicker.noEfforts")}</p>}
        </div>}
      </PickerColumns>
    </ComposerPickerMenu>}
  </div>;
}
