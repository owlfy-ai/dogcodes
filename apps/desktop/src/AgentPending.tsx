import type { ReactNode } from "react";
import { useI18n } from "./i18n";
import { providerLabel } from "./agentPresentation";

export interface PendingAgent { providerId: string; turnId?: string; connecting?: boolean }

export function AgentPending({ providerId, connecting = false, thinking = false, renderAgent }: {
  providerId: string;
  connecting?: boolean;
  thinking?: boolean;
  renderAgent?: (providerId: string) => ReactNode;
}) {
  const { t, resolvedLanguage } = useI18n();
  const label = connecting ? t("agentPending.connecting", { agent: providerLabel(providerId, resolvedLanguage) })
    : t(thinking ? "transcript.thinking" : "agentPending.responding");
  return <div className="response-agent-anchor agent-pending" role="status" aria-label={connecting ? label : t("agentPending.label")}>
    {renderAgent && <span className="response-agent-badge">{renderAgent(providerId)}</span>}
    <span className="agent-pending-label activity-running"><span className="activity-text">{label}</span></span>
  </div>;
}
