import { t, useI18n, type ResolvedLanguage } from "./i18n";
import type { CSSProperties } from "react";
import chatgptSvg from "./assets/chatgpt.svg?raw";
import grokSvg from "./assets/grok.svg?raw";
import zcodeSvg from "./assets/zcode.svg?raw";

const antigravityLogo = new URL("./assets/antigravity.svg", import.meta.url).href;
const claudeCodeLogo = new URL("./assets/claude-code.svg", import.meta.url).href;
const codebuddyLogo = new URL("./assets/codebuddy.svg", import.meta.url).href;
const kimiLogo = new URL("./assets/kimi.svg", import.meta.url).href;

// Keep artwork and frame in one replaced element. Theme-specific SVG sources
// avoid nested artwork layers and filter-related raster offsets in popovers.
const monochromeLogos: Record<string, { dark: string; light: string }> = Object.fromEntries(
  Object.entries({ codex: chatgptSvg, grok: grokSvg, zcode: zcodeSvg })
    .map(([providerId, svg]) => [providerId, {
      dark: `data:image/svg+xml,${encodeURIComponent(svg)}`,
      light: `data:image/svg+xml,${encodeURIComponent(svg.replace(/fill="#[^"]+"/g, 'fill="#000"'))}`,
    }]),
);
const logos: Record<string, string> = {
  antigravity: antigravityLogo,
  "claude-code": claudeCodeLogo,
  codebuddy: codebuddyLogo,
  workbuddy: new URL("./assets/workbuddy.png", import.meta.url).href,
  kimi: kimiLogo,
  pi: new URL("./assets/pi.svg", import.meta.url).href,
  muse: new URL("./assets/muse.svg", import.meta.url).href,
  opencode: new URL("./assets/opencode.png", import.meta.url).href,
  "deepseek-harness": new URL("./assets/deepseek-harness.png", import.meta.url).href,
  kiro: new URL("./assets/kiro.svg", import.meta.url).href,
  qoder: new URL("./assets/qoder.png", import.meta.url).href,
  "qoder-cn": new URL("./assets/qoder-cn.png", import.meta.url).href,
  "minimax-code": new URL("./assets/minimax-code.png", import.meta.url).href,
};

export function providerLabel(providerId: string, lang: ResolvedLanguage = "zh-CN"): string {
  const labels: Record<string, string> = {
    codex: "Codex",
    "claude-code": "Claude Code",
    kimi: "Kimi",
    codebuddy: "CodeBuddy",
    workbuddy: "WorkBuddy",
    antigravity: "Antigravity",
    grok: "Grok Build",
    zcode: "ZCode",
    pi: "Pi",
    muse: "Muse Code",
    opencode: "OpenCode",
    "deepseek-harness": "DeepSeek Harness",
    kiro: "Kiro",
    qoder: "Qoder",
    "qoder-cn": "Qoder CN",
    "minimax-code": "MiniMax Code",
    // Internal provider id for app-authored messages; only the label is user-visible.
    dogcodes: "dog.codes",
    fake: t("agentUi.offline", undefined, lang),
    "fake-peer": t("agentUi.offlinePeer", undefined, lang),
  };
  return labels[providerId] ?? providerId;
}

export function AgentIcon({ providerId, size = "medium" }: { providerId: string; size?: "small" | "medium" }) {
  const { resolvedLanguage: lang } = useI18n();
  const normalized = providerId.toLowerCase();
  const monochrome = monochromeLogos[normalized];
  const src = monochrome?.dark ?? logos[normalized];
  if (src) {
    return <img className={`agent-icon ${size} agent-${normalized}${monochrome ? " agent-icon-monochrome" : ""}`} src={src}
      style={monochrome ? { "--agent-logo-light": `url("${monochrome.light}")` } as CSSProperties : undefined}
      data-tooltip={providerLabel(normalized, lang)} alt="" />;
  }
  const glyph = normalized.startsWith("fake") ? "F" : providerId.slice(0, 1).toUpperCase();
  return <span className={`agent-icon ${size} agent-${normalized}`} data-tooltip={providerLabel(providerId, lang)} aria-hidden="true">{glyph}</span>;
}
