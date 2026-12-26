import { getGlobalResolvedLanguage, translate as t } from "./i18n";
import { displayBackendText } from "./backendText";
/** Carries text already written for the user, in their language. */
export class UserFacingError extends Error {}

/** Keep actionable product messages, without exposing transport errors or stack traces. */
export function userFacingError(cause: unknown, fallback: string): string {
  if (cause instanceof UserFacingError) return cause.message;
  const message = cause instanceof Error ? cause.message : typeof cause === "string" ? cause : "";
  const known = displayBackendText(message);
  if (known !== message) return known;
  if (/permission denied|EACCES|EPERM/i.test(message)) return t("agentUi.permissionDenied");
  if (/ENOSPC|disk full/i.test(message)) return t("agentUi.diskFull");
  if (/timed? ?out|timeout|ECONN|network|fetch failed/i.test(message)) return t("userError.network");
  if (message.length <= 200 && /[\u3400-\u9fff]/u.test(message) && !/[\n{}]|\b(?:panic|stack|IPC|RPC|SQL|Error:)\b/i.test(message)) {
    // Unmapped Chinese backend text must not leak into other UI languages.
    return getGlobalResolvedLanguage() === "zh-CN" ? message : fallback;
  }
  return fallback;
}
