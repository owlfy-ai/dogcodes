import { AgentPickerMenu } from "../AgentPickerMenu";
// Isolated UI fixture. Actions only change local fixture state; no native commands.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import type { AgentUpdate, CoreClient, InstallationSummary, QuotaSnapshotView, QuotaWindow } from "@dogcodes/protocol";
import { QuotaCenter } from "../App";
import { AgentWelcome } from "../AgentWelcome";
import { AgentIcon } from "../agentPresentation";
import type { UiTheme } from "../ThemeOptionIcon";
import { I18nProvider, type UiLanguage, SUPPORTED_LANGUAGES } from "../i18n";
import { Tooltips } from "../Tooltips";
import type { AgentRefreshProgress } from "../quotaRefresh";
import "../styles.css";

const now = Date.now();
const windowFor = (id: string, usedPercent: number | null, windowMinutes: number, scope?: string): QuotaWindow => ({ id, usedPercent, windowMinutes, scope, resetsAtUnix: Math.floor(now / 1000) + 18000 });
const allData = [
  { providerId: "opencode", version: "2.1.2", plan: null, windows: [windowFor("opencode-go-rolling", 12.5, 300, "OpenCode Go"), windowFor("opencode-go-weekly", 46, 10080, "OpenCode Go"), windowFor("opencode-go-monthly", 47, 0, "OpenCode Go")] },
  { providerId: "pi", version: "0.87.0", plan: null, windows: [] },
  { providerId: "deepseek-harness", version: "1.0.0", plan: null, windows: [] },
  { providerId: "antigravity", version: "1.2.14", plan: null, windows: [windowFor("gemini5", .1, 300, "Gemini Models"), windowFor("claude5", 0, 300, "Claude and GPT models"), windowFor("gemini7", 1.2, 10080, "Gemini Models"), windowFor("claude7", 0, 10080, "Claude and GPT models")] },
  { providerId: "codex", version: "0.158.0-alpha.2.1", plan: "Pro", windows: [windowFor("weekly", 7, 10080)] },
  { providerId: "grok", version: "1.0.46", plan: "SuperGrok", windows: [windowFor("weekly", 2, 10080)] },
  { providerId: "kimi", version: "2.1.1", plan: null, windows: [windowFor("5h", 0, 300), windowFor("weekly", 4.1, 10080)] },
  { providerId: "claude-code", version: "2.1.266", plan: null, windows: null },
];
const data = new URLSearchParams(location.search).has("providerAccounts") ? allData.filter(agent => ["opencode", "pi", "deepseek-harness"].includes(agent.providerId)) : allData;
const balances: Record<string, Array<{ label: string; amount: number; currency: string }>> = {
  pi: [{ label: "DeepSeek API", amount: 25.5, currency: "CNY" }, { label: "Custom API", amount: 3.125, currency: "USD" }],
  "deepseek-harness": [{ label: "DeepSeek API", amount: 0, currency: "USD" }, { label: "DeepSeek API", amount: 25.5, currency: "CNY" }],
};
const desktopExecutables: Record<string, string> = {
  codex: "/Applications/Codex.app/Contents/Resources/codex",
  "claude-code": "/Users/fixture/Library/Application Support/Claude/claude-code/2.1.325/hash/claude.app/Contents/MacOS/claude",
  "deepseek-harness": "/Applications/DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh",
  opencode: "/Applications/OpenCode.app/Contents/Resources/opencode-cli",
};
const installations: InstallationSummary[] = data.map(agent => ({ installationId: `ins_${agent.providerId}`, providerId: agent.providerId, executable: desktopExecutables[agent.providerId] ?? `/fixture/bin/${agent.providerId}`, fingerprint: "fixture", status: "ready", version: agent.version, versionText: agent.version, diagnostic: null, probeElapsedMillis: 0, probedAt: new Date(now).toISOString() }));
const views: QuotaSnapshotView[] = data.map(agent => ({ installationId: `ins_${agent.providerId}`, providerId: agent.providerId, quota: agent.windows ? { windows: agent.windows, balances: balances[agent.providerId], context: null, planType: agent.plan, source: "native_pull", confidence: "provider_reported", collectedAtUnixMs: now, staleAfterUnixMs: now + 3600000, parserVersion: "fixture" } : null, diagnostic: agent.windows ? null : "claude_quota_login_required" }));

const update = (id: string, status: AgentUpdate["status"], latestVersion: string, desktopVersion?: string): AgentUpdate => ({ installationId: `ins_${id}`, status, currentVersion: allData.find(agent => agent.providerId === id)!.version, latestVersion, desktopVersion, message: null, source: "fixture", canUpgrade: status === "available", checkedAt: now });
document.documentElement.dataset.theme = "light";
function Fixture() {
  const [progress, setProgress] = useState<AgentRefreshProgress | null>(null);
  const [notice, setNotice] = useState("");
  const [menu, setMenu] = useState(false);
  const [empty, setEmpty] = useState(false);
  const [narrow, setNarrow] = useState(false);
  const [updates, setUpdates] = useState({ ins_codex: update("codex", "managed", "26.928.31416", "26.924.22138"), ins_grok: update("grok", "available", "1.0.92") });
  return <><div style={{ display: "flex", gap: 10, padding: 10, fontSize: 12, flexWrap: "wrap" }}>
    <button onClick={() => { document.documentElement.dataset.theme = document.documentElement.dataset.theme === "light" ? "dark" : "light"; }}>切换主题</button>
    <button onClick={() => setEmpty(value => !value)}>切换空状态</button>
    <button onClick={() => setNarrow(value => !value)}>切换窄屏</button>
    <div style={{position:"relative"}}><button onClick={() => setMenu(value => !value)}>预览 Agent 下拉列表</button>
      {menu && <AgentPickerMenu options={(empty ? [] : installations).filter(item => item.status === "ready").map(executor => ({ key: executor.providerId, executor, quota: views.find(view => view.installationId === executor.installationId)?.quota ?? null }))} antigravityModels={{ ins_antigravity: "claude-sonnet-4-6" }} selectedKey="" title="选择 Agent" label="管理页菜单预览" placement="bottom" onSelect={option => { setNotice(`已选择 ${option.executor.providerId}（模拟）`); setMenu(false); }} />}</div>
    {notice && <span role="status">{notice}</span>}
  </div><main style={{ height: "calc(100vh - 48px)", width: narrow ? "min(520px, 100%)" : "100%", margin: "auto", display: "grid" }}>
    <QuotaCenter views={empty ? [] : views} installations={empty ? [] : installations} agentUpdates={{ updates, check: () => setNotice("已检查版本（模拟）"), upgrade: () => { setUpdates(old => ({ ...old, ins_grok: { ...old.ins_grok, status: "updated" } })); setNotice("升级完成（模拟）"); }, openUpdater: () => setNotice("已打开宿主应用（模拟）") }} refreshProgress={progress} onRefresh={() => { setProgress({ running: true, completed: 0, total: data.length, unavailable: 0, failed: false }); setTimeout(() => setProgress({ running: false, completed: data.length, total: data.length, unavailable: data.filter(agent => !agent.windows).length, failed: false }), 800); }} />
  </main><Tooltips /></>;
}
const query = new URLSearchParams(location.search);
const language = SUPPORTED_LANGUAGES.find(item => item.id === query.get("lang"))?.id ?? "zh-CN";
const detected = query.has("empty") ? [] : query.has("few") ? installations.slice(-4) : installations;
const welcomeClient = {
  bootstrap: async () => ({ installations: detected }),
  scanAgent: async () => ({ installations: detected }),
  quotaSnapshots: async () => views,
} as unknown as CoreClient;

function Preview() {
  const [lang, setLang] = useState<UiLanguage>(language);
  const [theme, setTheme] = useState<UiTheme>("light");
  const [welcome, setWelcome] = useState(query.has("welcome"));
  return <I18nProvider language={lang}>
    {welcome ? <><AgentWelcome client={welcomeClient} onContinue={() => setWelcome(false)}
      theme={theme} onTheme={value => { setTheme(value); document.documentElement.dataset.theme = value === "system" ? "" : value; }}
      onLanguage={setLang} renderIcon={id => <AgentIcon providerId={id} />} /><Tooltips /></> : <Fixture />}
  </I18nProvider>;
}
createRoot(document.getElementById("root")!).render(<Preview />);
