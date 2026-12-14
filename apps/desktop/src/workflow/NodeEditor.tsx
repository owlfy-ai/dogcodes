import { useEffect, useRef, useState } from "react";
import type { CoreClient, ExecutorRef, ModelOption, PermissionMode } from "@dogcodes/protocol";
import { AgentPickerMenu } from "../AgentPickerMenu";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { executorKey } from "../agentOptions";
import { useEnabledAgents } from "../agentPreferences";
import { LoadingStatus } from "../LoadingStatus";
import { permissionPresentation } from "../permissionPresentation";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";
import type { IntentNode, WorkflowNode } from "./types";

const providers: Record<string, string> = { claude: "claude-code", codex: "codex", gemini: "antigravity" };

export function NodeEditor({
  client,
  spec,
  options,
  onChange,
  disabled,
}: {
  client: CoreClient;
  spec: IntentNode;
  options: ExecutorRef[];
  onChange: (id: string, node: WorkflowNode | null) => void;
  disabled: boolean;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const enabled = useEnabledAgents(options);
  const requested = providers[spec.agent] ?? spec.agent;
  const matches = enabled.filter((e) => e.providerId === requested);
  const [key, setKey] = useState(() => (matches.length === 1 ? executorKey(matches[0]) : ""));
  const [instruction, setInstruction] = useState(spec.instruction);
  const [models, setModels] = useState<ModelOption[]>([]);
  const [model, setModel] = useState("");
  const [modes, setModes] = useState<PermissionMode[]>([]);
  const [mode, setMode] = useState("");
  const [loaded, setLoaded] = useState("");
  const [error, setError] = useState("");
  const [revision, reload] = useState(0);
  const executor = options.find((e) => executorKey(e) === key && enabled.includes(e));
  const gemini = spec.agent === "gemini" && executor?.providerId === "antigravity";
  const write = spec.kind === "implement";
  useEffect(() => {
    let stale = false;
    setLoaded("");
    setError("");
    setMode("");
    setModel("");
    setModes([]);
    setModels([]);
    if (!executor) return;
    void Promise.all([client.permissionCatalog?.(executor), client.availableModels?.(executor)])
      .then(([permissions, catalog]) => {
        if (stale) return;
        const safeModes = (permissions?.modes ?? []).filter((m) =>
          write ? !["read-only", "plan"].includes(m.id) : !m.dangerous
        );
        const available = (catalog?.models ?? []).filter(
          (m) => !m.unavailableReason && (!gemini || /gemini/i.test(m.id + " " + m.label))
        );
        setModes(safeModes);
        setModels(available);
        const order = write
          ? ["default", "ask", "desktop-approvals", "configured"]
          : ["read-only", "plan", "ask", "desktop-approvals", "default"];
        setMode(order.find((id) => safeModes.some((m) => m.id === id)) ?? "");
        if (spec.model) {
          const exact = available.filter((m) =>
            [m.label, m.id].some((id) => id.toLowerCase() === spec.model!.toLowerCase())
          );
          if (exact.length === 1) setModel(exact[0]!.id);
        } else if (gemini && available.length === 1) setModel(available[0]!.id);
        if (!safeModes.length) setError(c.unavailable);
        else if (gemini && !available.length) setError(c.noModels);
        setLoaded(key);
      })
      .catch((e) => {
        if (!stale) {
          setError(String(e));
          setLoaded(key);
        }
      });
    return () => {
      stale = true;
    };
  }, [executor, client, key, gemini, write, revision, c, spec.model]);
  useEffect(() => {
    const ready =
      executor && loaded === key && mode && instruction.trim() && (!(gemini || spec.model) || model) && !error;
    onChange(
      spec.id,
      ready
        ? {
            id: spec.id,
            kind: spec.kind,
            instruction: instruction.trim(),
            executor,
            model: model || null,
            permissionMode: mode,
            access: write ? "write" : mode === "read-only" ? "read_only" : "supervised",
            inputs: spec.inputs,
            after: [],
          }
        : null
    );
  }, [executor, loaded, key, mode, instruction, gemini, model, error, onChange, spec, write]);
  return (
    <fieldset aria-label={spec.id} className="wf-node-edit" disabled={disabled}>
      <div className="wf-node-inputs">{spec.inputs.length ? c.after + " " + spec.inputs.join(" + ") : c.first}</div>
      <div className="wf-pickers">
        <AgentField
          enabled={enabled}
          selectedKey={key}
          executor={executor}
          setKey={setKey}
          name={spec.agent === "choose" ? c.chooseExecutor : spec.agent}
        />
        <label>
          {c.model}
          {spec.model && " · " + spec.model}
          <select value={model} onChange={(e) => setModel(e.target.value)} disabled={!executor || loaded !== key}>
            <option value="">{gemini || spec.model ? c.selectModel : c.defaultModel}</option>
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          {c.access}
          <select value={mode} onChange={(e) => setMode(e.target.value)} disabled={!executor || loaded !== key}>
            <option value="">{c.selectMode}</option>
            {modes.map((m) => (
              <option key={m.id} value={m.id}>
                {permissionPresentation(executor?.providerId ?? "", m).label} · {m.id}
              </option>
            ))}
          </select>
        </label>
      </div>
      {executor && key !== loaded && <LoadingStatus>{c.loadingModel}</LoadingStatus>}
      {error && (
        <p role="alert">
          {error}{" "}
          <button type="button" onClick={() => reload((r) => r + 1)}>
            {c.retry}
          </button>
        </p>
      )}
      {executor && spec.agent !== "choose" && requested !== executor.providerId && (
        <p className="wf-notice">{c.adjusted}</p>
      )}
      {write && <p className="wf-notice">{c.write}</p>}
      <input aria-label={c.instruction} value={instruction} onChange={(e) => setInstruction(e.target.value)} />
    </fieldset>
  );
}

export function AgentField({
  enabled,
  selectedKey,
  executor,
  setKey,
  name,
}: {
  enabled: ExecutorRef[];
  selectedKey: string;
  executor?: ExecutorRef;
  setKey: (key: string) => void;
  name: string;
}) {
  const { resolvedLanguage } = useI18n();
  const c = assistantCopy(resolvedLanguage);
  const [open, setOpen] = useState(false);
  const picker = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent) => {
      if (!picker.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  return (
    <div
      ref={picker}
      onKeyDown={(e) => {
        if (e.key === "Escape") setOpen(false);
      }}
    >
      <span>
        {c.agent} · {name}
      </span>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}>
        {executor && <AgentIcon providerId={executor.providerId} size="small" />}
        {executor ? providerLabel(executor.providerId) : c.chooseAgent}
      </button>
      {open && (
        <AgentPickerMenu
          options={enabled.map((e) => ({
            key: executorKey(e),
            executor: e,
            detail: e.accountId ?? e.installationId,
          }))}
          selectedKey={selectedKey}
          onSelect={(o) => {
            setOpen(false);
            setKey(o.key);
          }}
          title={c.chooseAgent}
          label={c.agent}
          placement="bottom"
        />
      )}
    </div>
  );
}
