import { useEffect, useRef, useState } from "react";
import type { ExecutorRef } from "@dogcodes/protocol";
import { AgentPickerMenu } from "../AgentPickerMenu";
import { AgentIcon, providerLabel } from "../agentPresentation";
import { executorKey } from "../agentOptions";
import { useI18n } from "../i18n";
import { assistantCopy } from "../i18n/workflowAssistant";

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
