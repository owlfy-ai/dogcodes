// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CoreClient, InstallationSummary, QuotaSnapshot, BootstrapSnapshot } from "@dogcodes/protocol";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { setAgentEnabled } from "./agentPreferences";
import { AgentWelcome, supportedAgents, welcomeStatus } from "./AgentWelcome";
import { AgentIcon } from "./agentPresentation";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: vi.fn(() => false) }));
const installation: InstallationSummary = { installationId: "ins_one", providerId: "codex", executable: "/bin/codex", fingerprint: "f", status: "ready", version: "1.0", versionText: null, diagnostic: null, probeElapsedMillis: 1, probedAt: "2026-09-13" };
const quota = (): QuotaSnapshot => ({ windows: [{ id: "5h", windowMinutes: 300, usedPercent: 25, resetsAtUnix: Math.floor(Date.now() / 1000) + 3600 }], source: "native_pull", confidence: "provider_reported", parserVersion: "test", collectedAtUnixMs: Date.now(), staleAfterUnixMs: Date.now() + 60_000 });
const view = (q = quota()) => ({ providerId: "codex", installationId: "ins_one", quota: q });
let root: Root | undefined;
let container: HTMLDivElement;
afterEach(async () => { if (root) await act(async () => root?.unmount()); root = undefined; container?.remove(); vi.useRealTimers(); vi.mocked(isTauri).mockReturnValue(false); vi.mocked(invoke).mockReset(); vi.unstubAllGlobals(); });

describe("welcome account states", () => {
  it("lists Muse Code once with its official installation guide", () => {
    expect(supportedAgents).toHaveLength(16);
    expect(supportedAgents.filter(agent => agent.id === "muse")).toEqual([
      { id: "muse", name: "Muse Code", installUrl: "https://dev.meta.ai/docs/muse-code" },
    ]);
  });
  it("does not mistake network failure, stale quota or a ready handshake for valid credentials", () => {
    expect(welcomeStatus({ installation, failed: true }).label).toBe("检测失败");
    expect(welcomeStatus({ installation }).label).toBe("授权待确认");
    expect(welcomeStatus({ installation, view: view({ ...quota(), staleAfterUnixMs: 1 }) }).label).toBe("授权待确认");
  });
  it("distinguishes a quota timeout from a missing login", () => {
    expect(welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic: "quota_timeout" } }).label).toBe("额度查询超时");
    expect(welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic: "quota_network_error" } }).label).toBe("额度查询网络异常");
  });
  it.each([
    ["quota_exhausted", "额度已用尽"],
    ["quota_rate_limited", "额度查询受限"],
    ["claude_quota_rate_limited", "额度查询受限"],
  ])("explains %s without suggesting an authorization failure", (diagnostic, label) => {
    const status = welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic } });
    expect(status.label).toBe(label);
    expect(status.detail).not.toContain("登录");
    expect(status.detail).not.toContain("授权");
  });
  it("separates missing installation, incomplete configuration and explicit missing login", () => {
    expect(welcomeStatus().label).toBe("未安装");
    expect(welcomeStatus({ installation: { ...installation, status: "not_configured" } }).label).toBe("未配置");
    expect(welcomeStatus({ installation: { ...installation, status: "not_configured", diagnostic: "authentication_failed" } }).label).toBe("未登录");
    expect(welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic: "quota_login_required" } }).label).toBe("未登录");
  });
  it("keeps configuration, subscription and access failures separate from login", () => {
    for (const [diagnostic, label] of [["quota_not_configured", "未配置"], ["quota_subscription_required", "未订阅或已到期"], ["quota_access_denied", "无访问权限"]]) {
      const status = welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic } });
      expect(status.label).toBe(label);
      expect(status.detail).not.toContain("登录");
    }
  });
  it("requires fresh provider readings, while zero quota still proves login", () => {
    expect(welcomeStatus({ installation, view: view() }).label).toBe("已登录");
    const q = quota(); q.windows[0].usedPercent = 100;
    expect(welcomeStatus({ installation, view: view(q) }).label).toBe("已登录");
    expect(welcomeStatus({ installation, view: view({ ...q, confidence: "demo" }) }).label).toBe("演示数据");
  });
  it("does not claim CodeBuddy has quota or custom Claude has a subscription login", () => {
    expect(welcomeStatus({ installation: { ...installation, providerId: "codebuddy" } }).detail).toContain("暂不支持额度查询");
    expect(welcomeStatus({ installation, view: { ...view(), quota: null, diagnostic: "claude_quota_custom_provider" } }).label).toBe("第三方模型");
  });
});

async function mount(client: CoreClient, onContinue = vi.fn()) {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div"); document.body.append(container); root = createRoot(container);
  await act(async () => root!.render(<AgentWelcome client={client} onContinue={onContinue} renderIcon={() => null} />));
}
describe("welcome scan workflow", () => {
  it("shows one named sheep with the matching logo per supported agent even on an empty machine", async () => {
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    const client = { scanAgent: async () => ({ installations: [] }) } as unknown as CoreClient;
    await act(async () => root!.render(<AgentWelcome client={client} onContinue={vi.fn()}
      renderIcon={id => <AgentIcon providerId={id} />} />));
    expect(container.querySelectorAll(".welcome-sheep")).toHaveLength(supportedAgents.length);
    for (const { id, name } of supportedAgents) {
      const sheep = container.querySelector<HTMLElement>(`.welcome-sheep[data-agent="${id}"]`)!;
      expect(sheep.dataset.tooltip).toBe(name);
      expect(sheep.querySelector(`img.agent-${id}`)?.getAttribute("src")).toBeTruthy();
    }
    expect(container.querySelector("input[type=radio]")).toBeNull();
  });

  it("explains CLI-only support before the agent is installed", async () => {
    await mount({ scanAgent: async () => ({ installations: [] }), quotaSnapshots: async () => [] } as unknown as CoreClient);
    for (const name of ["Antigravity", "CodeBuddy", "Kimi Code", "Grok Build", "Pi", "Kiro"]) {
      const card = container.querySelector(`article[aria-label="${name}"]`)!;
      expect(card.querySelector('[data-runtime-support="cli"]')?.textContent).toBe("支持 CLI");
      expect(card.querySelector('[data-runtime-support="cli"]')?.getAttribute("data-tooltip")).toContain("仅安装桌面客户端无法使用");
      expect(card.textContent).toContain("未检测到 CLI");
      expect(card.querySelector("a")?.textContent).toContain("安装 CLI");
    }
    const minimax = container.querySelector('article[aria-label="MiniMax Code"]')!;
    expect(minimax.querySelector('[data-runtime-support="cli"]')?.textContent).toBe("支持 CLI");
    expect(minimax.querySelector('[data-runtime-support="cli"]')?.getAttribute("data-tooltip")).toContain("桌面端无法直接接入");
    expect(minimax.textContent).toContain("未检测到 CLI");
    for (const name of ["Claude Code", "Codex", "OpenCode", "DeepSeek Harness", "Qoder", "Qoder CN"]) {
      expect(container.querySelector(`article[aria-label="${name}"] [data-runtime-support="desktop-cli"]`)?.textContent).toBe("支持桌面端和 CLI");
    }
    expect(container.querySelector('article[aria-label="ZCode"] [data-runtime-support="desktop"]')?.textContent).toBe("支持桌面端");
    expect(container.querySelector('article[aria-label="Antigravity"] a')?.getAttribute("href")).toBe("https://antigravity.google/docs/cli");
  });

  it("labels the selected runtime beside installed agent names", async () => {
    await mount({
      scanAgent: async (id: string) => ({ installations: id === "codex" || id === "claude-code"
        ? [{ ...installation, providerId: id, installationId: `ins_${id}`, executable: id === "codex"
          ? "/Applications/Codex.app/Contents/Resources/codex" : "/Users/me/.local/bin/claude" }] : [] }),
      quotaSnapshots: async () => [],
    } as unknown as CoreClient);
    const desktop = container.querySelector('h2 [data-runtime-source="desktop"]');
    expect(desktop?.parentElement?.textContent).toBe("Codex桌面应用");
    expect(desktop?.getAttribute("data-tooltip")).toContain("/Applications/Codex.app");
    expect(container.querySelector('h2 [data-runtime-source="cli"]')?.parentElement?.textContent).toBe("Claude CodeCLI");
    expect(container.querySelectorAll("[data-runtime-source]")).toHaveLength(2);
  });

  it("reads installed account quotas even when a new connection probe fails", async () => {
    const providers = ["codex", "kiro", "zcode"];
    const quotaSnapshots = vi.fn(async (_: unknown, id: string) => [{
      providerId: id.slice(4), installationId: id, quota: quota(), diagnostic: null,
    }]);
    await mount({
      scanAgent: async (id: string) => ({ installations: providers.includes(id)
        ? [{ ...installation, providerId: id, installationId: `ins_${id}`, status: id === "zcode" ? "not_configured" : "broken" }] : [] }),
      quotaSnapshots,
    } as unknown as CoreClient);
    for (const provider of providers) {
      expect(quotaSnapshots).toHaveBeenCalledWith(null, `ins_${provider}`);
      const card = container.querySelector(`[aria-label="${supportedAgents.find(agent => agent.id === provider)!.name}"]`)!;
      expect(card.textContent).toContain("75%");
      expect(card.querySelector(".welcome-status")?.textContent).toBe(provider === "zcode" ? "未配置" : "连接失败");
    }
  });
  it("reads DeepSeek balances before a slow connection scan and retains them when it finishes", async () => {
    const native = { ...installation, providerId: "deepseek-harness", installationId: "ins_dsh" };
    const q = { ...quota(), windows: [], balances: [{ label: "DeepSeek API", amount: 12.34, currency: "CNY" }] };
    let release!: (snapshot: BootstrapSnapshot) => void;
    const scan = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    const quotaSnapshots = vi.fn(async () => [{ providerId: native.providerId, installationId: native.installationId, quota: q }]);
    await mount({ bootstrap: async () => ({ installations: [native] }), scanAgent: async (id: string) => id === native.providerId ? scan : { installations: [] }, quotaSnapshots } as unknown as CoreClient);
    const card = () => container.querySelector('[aria-label="DeepSeek Harness"]')!;
    expect(card().textContent).toContain("12.34");
    expect(card().textContent).toContain("余额已验证");
    expect(card().querySelector("input[type=radio]")).toBeNull();
    expect(card().textContent).not.toContain("正在等待检测结果");
    await act(async () => release({ installations: [native] } as BootstrapSnapshot));
    expect(card().textContent).toContain("12.34");
    expect(card().querySelector("input[type=radio]")).not.toBeNull();
  });

  it("shows an independent account balance even when a live conversation blocks rescanning", async () => {
    const native = { ...installation, providerId: "deepseek-harness", installationId: "ins_dsh" };
    await mount({ bootstrap: async () => ({ installations: [native] }),
      scanAgent: async () => { throw new Error("请等待当前对话完成后重新检测 Agent"); },
      quotaSnapshots: async () => [{ providerId: native.providerId, installationId: native.installationId,
        quota: { ...quota(), windows: [], balances: [{ label: "DeepSeek API", amount: 0, currency: "USD" }] } }],
    } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="DeepSeek Harness"]')!;
    expect(card.textContent?.replace(/\s/g, " ")).toContain("USD 0.00");
    expect(card.querySelector('[aria-label="供应商余额"]')).not.toBeNull();
  });

  it("retries an absent account monitor after the connection scan registers it", async () => {
    const native = { ...installation, providerId: "deepseek-harness", installationId: "ins_dsh" };
    let release!: (snapshot: BootstrapSnapshot) => void;
    const scan = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    const quotaSnapshots = vi.fn().mockResolvedValueOnce([]).mockResolvedValue([{ providerId: native.providerId, installationId: native.installationId,
      quota: { ...quota(), windows: [], balances: [{ label: "DeepSeek API", amount: 12, currency: "CNY" }] } }]);
    await mount({ bootstrap: async () => ({ installations: [native] }), scanAgent: async (id: string) => id === native.providerId ? scan : { installations: [] }, quotaSnapshots } as unknown as CoreClient);
    expect(container.querySelector('[aria-label="DeepSeek Harness"]')?.textContent).toContain("额度检测失败");
    await act(async () => release({ installations: [native] } as BootstrapSnapshot));
    expect(container.querySelector('[aria-label="DeepSeek Harness"]')?.textContent).toContain("12.00");
    expect(quotaSnapshots).toHaveBeenCalledTimes(2);
  });

  it("does not restore a removed installation from a late bootstrap", async () => {
    let release!: (snapshot: BootstrapSnapshot) => void;
    const bootstrap = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    const quotaSnapshots = vi.fn();
    await mount({ bootstrap: () => bootstrap, scanAgent: async () => ({ installations: [] }), quotaSnapshots } as unknown as CoreClient);
    await act(async () => release({ installations: [{ ...installation, providerId: "deepseek-harness" }] } as BootstrapSnapshot));
    expect(container.querySelector('[aria-label="DeepSeek Harness"]')?.textContent).toContain("未安装");
    expect(quotaSnapshots).not.toHaveBeenCalled();
  });

  it.each(["pi", "deepseek-harness"])("queries %s supplier balances and preserves zero and distinct currencies", async providerId => {
    const native = { ...installation, providerId, installationId: `ins_${providerId}` };
    const q: QuotaSnapshot = { ...quota(), windows: [], balances: [
      { label: "DeepSeek API", amount: 0, currency: "USD" },
      { label: "DeepSeek API", amount: 321.5, currency: "CNY" },
    ] };
    const quotaSnapshots = vi.fn(async () => [{ providerId, installationId: native.installationId, quota: q }]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === providerId ? [native] : [] }), quotaSnapshots } as unknown as CoreClient);
    expect(quotaSnapshots).toHaveBeenCalledWith(null, native.installationId);
    const card = container.querySelector(`[aria-label="${providerId === "pi" ? "Pi" : "DeepSeek Harness"}"]`)!;
    for (const value of ["余额已验证", "DeepSeek API", "USD", "0.00", "CNY", "321.50", "更新于"]) expect(card.textContent).toContain(value);
    expect(card.querySelector('[aria-label="供应商余额"]')).not.toBeNull();
    expect(card.querySelectorAll(".welcome-ring")).toHaveLength(0);
    expect(card.textContent).not.toContain("暂未接入");
  });

  it("queries OpenCode Go and displays all three quota windows", async () => {
    const native = { ...installation, providerId: "opencode", installationId: "ins_opencode" };
    const q = { ...quota(), windows: [
      { id: "opencode-go-rolling", scope: "OpenCode Go", windowMinutes: 300, usedPercent: 12.5 },
      { id: "opencode-go-weekly", scope: "OpenCode Go", windowMinutes: 10080, usedPercent: 46 },
      { id: "opencode-go-monthly", scope: "OpenCode Go", windowMinutes: 0, usedPercent: 47 },
    ] };
    const quotaSnapshots = vi.fn(async () => [{ providerId: "opencode", installationId: native.installationId, quota: q }]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === "opencode" ? [native] : [] }), quotaSnapshots } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="OpenCode"]')!;
    expect(quotaSnapshots).toHaveBeenCalledWith(null, "ins_opencode");
    for (const value of ["已登录", "5小时剩余", "每周剩余", "每月剩余", "54%", "53%"]) expect(card.textContent).toContain(value);
    expect(card.querySelectorAll(".welcome-ring")).toHaveLength(3);
    expect(card.textContent).not.toContain("暂未接入");
  });

  it.each(["pi", "deepseek-harness", "opencode"])("queries independent %s accounts even before model readiness", async providerId => {
    const native = { ...installation, providerId, installationId: `ins_${providerId}`, status: "not_configured" as const };
    const q = { ...quota(), windows: [], balances: [{ label: "provider", amount: 12.5, currency: "USD" }] };
    const quotaSnapshots = vi.fn(async () => [{ providerId, installationId: native.installationId, quota: q }]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === providerId ? [native] : [] }), quotaSnapshots } as unknown as CoreClient);
    expect(quotaSnapshots).toHaveBeenCalledWith(null, native.installationId);
    const card = container.querySelector(`[aria-label="${supportedAgents.find(agent => agent.id === providerId)!.name}"]`)!;
    expect(card.textContent).toContain("12.50");
    expect(card.querySelector(".welcome-status")?.textContent).toBe("未配置");
  });

  it("shows the two MiniMax plan windows including an exhausted five-hour window", async () => {
    const native = { ...installation, providerId: "minimax-code", installationId: "ins_minimax" };
    const q = { ...quota(), windows: [
      { ...quota().windows[0], id: "minimax-5h", scope: "included", usedPercent: 100 },
      { id: "minimax-weekly", scope: "included", windowMinutes: 10_080, usedPercent: 25, resetsAtUnix: null },
    ] };
    const quotaSnapshots = vi.fn(async () => [{ providerId: native.providerId, installationId: native.installationId, quota: q }]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === native.providerId ? [native] : [] }), quotaSnapshots } as unknown as CoreClient);
    expect(quotaSnapshots).toHaveBeenCalledWith(null, native.installationId);
    const rings = container.querySelectorAll('[aria-label="MiniMax Code"] .welcome-ring');
    expect(rings).toHaveLength(2);
    expect(rings[0].getAttribute("aria-label")).toContain("0%");
    expect(rings[1].getAttribute("aria-label")).toContain("75%");
  });

  it("shows missing Go credentials and unavailable Pi balances instead of an obsolete unsupported message", async () => {
    const quotaSnapshots = vi.fn(async (_: unknown, id: string) => [{ providerId: id, installationId: id, quota: null,
      diagnostic: id === "opencode" ? "opencode_go_not_configured" : "quota_unavailable" }]);
    await mount({ scanAgent: async (id: string) => ({ installations: ["opencode", "pi", "codebuddy"].includes(id) ? [{ ...installation, providerId: id, installationId: id }] : [] }), quotaSnapshots } as unknown as CoreClient);
    const go = container.querySelector('[aria-label="OpenCode"]')!;
    expect(go.textContent).toContain("未配置 OpenCode Go API Key");
    expect(go.textContent).not.toContain("暂未接入");
    expect(container.querySelector('[aria-label="Pi"]')?.textContent).toContain("当前未取得可查询的供应商余额");
    expect(container.querySelector('[aria-label="CodeBuddy"]')?.textContent).toContain("暂未接入账户额度查询");
    expect(quotaSnapshots).not.toHaveBeenCalledWith(null, "codebuddy");
  });

  it("does not verify stale supplier balances or invent subscription windows", () => {
    const native = { ...installation, providerId: "pi" };
    const q = { ...quota(), windows: [], balances: [{ label: "DeepSeek API", amount: 0, currency: "CNY" }] };
    expect(welcomeStatus({ installation: native, view: { ...view(q), providerId: "pi" } }).label).toBe("余额已验证");
    expect(welcomeStatus({ installation: native, view: { ...view(q), providerId: "pi" }, observedAt: q.staleAfterUnixMs + 1 }).label).toBe("连接就绪");
  });

  it("waits for Antigravity cold quota startup and then confirms login", async () => {
    vi.useFakeTimers();
    const anti = { ...installation, providerId: "antigravity" };
    await mount({
      scanAgent: async (id: string) => ({ installations: id === "antigravity" ? [anti] : [] }),
      quotaSnapshots: () => new Promise(resolve => setTimeout(() => resolve([{ ...view(), providerId: "antigravity" }]), 40_000)),
    } as unknown as CoreClient);
    await act(async () => { await vi.advanceTimersByTimeAsync(36_000); });
    expect(container.querySelector('[aria-label="Antigravity"]')?.textContent).toContain("验证授权中");
    await act(async () => { await vi.advanceTimersByTimeAsync(4_000); });
    expect(container.querySelector('[aria-label="Antigravity"]')?.textContent).toContain("已登录");
  });

  it("puts installed agents first even before login and disables only confirmed missing agents", async () => {
    await mount({ scanAgent: async (id: string) => {
      if (id === "grok") throw new Error("probe failed");
      return { installations: ["kiro", "pi"].includes(id) ? [{ ...installation, providerId: id, installationId: id, status: "not_configured" }] : [] };
    }, quotaSnapshots: vi.fn() } as unknown as CoreClient);
    const cards = [...container.querySelectorAll(".welcome-agent-card")];
    expect(cards.slice(0, 3).map(card => card.getAttribute("aria-label"))).toEqual(["Pi", "Kiro", "Grok Build"]);
    for (const name of ["Pi", "Kiro", "Grok Build"]) expect(container.querySelector(`[aria-label="${name}"]`)?.hasAttribute("aria-disabled")).toBe(false);
    const missing = container.querySelector('[aria-label="Codex"]')!;
    expect(missing.hasAttribute("aria-disabled")).toBe(false);
    expect(missing.querySelector("header small")?.textContent).toBe("未安装");
    expect(missing.querySelector("button, summary, input, [tabindex] ")).toBeNull();
  });
  it("does not disable pending probes and updates ordering after an agent is installed and rescanned", async () => {
    let release!: (value: { installations: InstallationSummary[] }) => void;
    let installed = false;
    const pending = new Promise<{ installations: InstallationSummary[] }>(resolve => { release = resolve; });
    await mount({ scanAgent: async (id: string) => id === "kiro" ? installed
      ? { installations: [{ ...installation, providerId: id, status: "not_configured" }] } : pending
      : { installations: [] }, quotaSnapshots: vi.fn() } as unknown as CoreClient);
    const card = () => container.querySelector('[aria-label="Kiro"]')!;
    expect(card().hasAttribute("aria-disabled")).toBe(false);
    expect(card().querySelector(".welcome-status")?.textContent).toBe("等待检测");
    await act(async () => release({ installations: [] }));
    expect(card().hasAttribute("aria-disabled")).toBe(false);
    installed = true;
    await act(async () => container.querySelector<HTMLButtonElement>(".welcome-rescan")!.click());
    expect(container.querySelector(".welcome-agent-card")?.getAttribute("aria-label")).toBe("Kiro");
    expect(card().hasAttribute("aria-disabled")).toBe(false);
    expect(card().textContent).toContain("未配置");
  });
  it("does not wait for unsupported CodeBuddy account quota queries", async () => {
    const ids = ["codebuddy"];
    const quotaSnapshots = vi.fn();
    await mount({ scanAgent: async (id: string) => ({ installations: ids.includes(id) ? [{ ...installation, providerId: id, installationId: id }] : [] }), quotaSnapshots } as unknown as CoreClient);
    expect(quotaSnapshots).not.toHaveBeenCalled();
    expect(container.querySelector('[aria-label="CodeBuddy"]')?.textContent).toContain("连接就绪");
    expect(container.querySelector('[aria-label="CodeBuddy"]')?.textContent).toContain("暂未接入账户额度查询");
  });
  it("queries Kiro account allowance and displays its native billing date", async () => {
    const kiro = { ...installation, providerId: "kiro", installationId: "ins_kiro" };
    const resetDate = `${new Date().getFullYear()}-10-01`;
    const q = { ...quota(), planType: "KIRO FREE", nativeResetOn: resetDate, windows: [{ id: "kiro-included", scope: "included", windowMinutes: 0, usedPercent: 0.16, resetsAtUnix: null }] };
    const quotaSnapshots = vi.fn(async () => [{ providerId: "kiro", installationId: "ins_kiro", quota: q }]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === "kiro" ? [kiro] : [] }), quotaSnapshots } as unknown as CoreClient);
    expect(quotaSnapshots).toHaveBeenCalledWith(null, "ins_kiro");
    const card = container.querySelector('[aria-label="Kiro"]')!;
    for (const label of ["已登录", "100%", "重置时间：10/1"]) expect(card.textContent).toContain(label);
    expect(card.querySelector('[role="img"]')?.getAttribute("aria-label")).toContain("99.8%");
    expect(card.textContent).not.toContain("暂未接入");
    expect(card.textContent).not.toContain("KIRO FREE");
    expect(card.querySelector("details")?.textContent).toBe("安装位置/bin/codex");
  });
  it("rescans before querying installations and displays circular windows and reset dates", async () => {
    const scanned: string[] = [];
    const client = { scanAgent: vi.fn(async (id: string) => { scanned.push(id); return { installations: id === "codex" ? [installation] : [] } as BootstrapSnapshot; }), quotaSnapshots: vi.fn(async () => [view()]) } as unknown as CoreClient;
    await mount(client);
    expect(scanned).toEqual(supportedAgents.map(agent => agent.id));
    expect(container.querySelectorAll(".welcome-agent-card")).toHaveLength(supportedAgents.length);
    expect(container.querySelectorAll(".welcome-ring-value")).toHaveLength(1);
    expect(container.textContent).toContain("75%"); expect(container.textContent).toContain("重置");
    expect(client.quotaSnapshots).toHaveBeenCalledWith(null, "ins_one");
    const retry = [...container.querySelectorAll("button")].find(b => b.textContent?.includes("重新检测"))!;
    await act(async () => retry.click());
    expect(client.scanAgent).toHaveBeenCalledTimes(supportedAgents.length * 2);
  });
  it("a failed discovery must not display uninstalled as a verified result", async () => {
    await mount({ scanAgent: async () => { throw new Error("service unavailable"); }, bootstrap: vi.fn(), quotaSnapshots: vi.fn() } as unknown as CoreClient);
    expect(container.querySelector("[role=alert]")).not.toBeNull();
    expect(container.textContent).not.toContain("未安装");
    expect(container.textContent).toContain("安装状态待确认");
  });
  it("does not let a slow account block the other account cards", async () => {
    let resolve!: (value: ReturnType<typeof view>[]) => void;
    const slow = new Promise<ReturnType<typeof view>[]>(r => { resolve = r; });
    const second = { ...installation, providerId: "kimi", installationId: "ins_two" };
    await mount({ scanAgent: async (id: string) => ({ installations: [installation, second].filter(i => i.providerId === id) }), quotaSnapshots: async (_: unknown, id: string) => id === "ins_two" ? slow : [view()] } as unknown as CoreClient);
    expect(container.textContent).toContain("已登录"); expect(container.textContent).toContain("验证授权中");
    await act(async () => resolve([]));
    expect(container.textContent).not.toContain("验证授权中");
  });
});


describe("independent native agent detection", () => {
  it("shows a fast card before another provider finishes discovery and starts all probes together", async () => {
    let release!: (s: BootstrapSnapshot) => void;
    const slow = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    const scanAgent = vi.fn(async (id: string) => id === "kimi" ? slow : ({ installations: id === "codex" ? [installation] : [] } as unknown as BootstrapSnapshot));
    const quotaSnapshots = vi.fn(async () => [view()]);
    await mount({ scanAgent, quotaSnapshots } as unknown as CoreClient);
    expect(scanAgent).toHaveBeenCalledTimes(supportedAgents.length);
    expect(scanAgent.mock.calls).toEqual(supportedAgents.map(agent => [agent.id, false]));
    expect(container.querySelector('[aria-label="Codex"]')?.textContent).toContain("已登录");
    expect(container.querySelector('[aria-label="Codex"]')?.textContent).toContain("75%");
    expect(container.querySelector('[aria-label="Kimi Code"] .welcome-status')?.textContent).toBe("等待检测");
    expect(container.querySelector('[aria-label="Grok Build"]')?.textContent).toContain("未检测到 CLI");
    await act(async () => release({ installations: [] } as unknown as BootstrapSnapshot));
    expect(container.querySelector('[aria-label="Kimi Code"]')?.textContent).toContain("未检测到 CLI");
  });
  it("clears all previous readings and performs one fresh probe per agent on each retry", async () => {
    let blocked = false;
    let release!: (s: BootstrapSnapshot) => void;
    const slow = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    const scanAgent = vi.fn(async (id: string) => blocked ? slow : ({ installations: id === "codex" ? [installation] : [] } as unknown as BootstrapSnapshot));
    await mount({ scanAgent, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    expect(container.textContent).toContain("75%");
    blocked = true;
    await act(async () => [...container.querySelectorAll("button")].find(b => b.textContent?.includes("重新检测"))!.click());
    expect(scanAgent).toHaveBeenCalledTimes(supportedAgents.length * 2);
    expect(scanAgent.mock.calls.slice(supportedAgents.length)).toEqual(supportedAgents.map(agent => [agent.id, true]));
    expect(container.textContent).not.toContain("75%");
    expect(container.querySelectorAll(".welcome-status").length).toBe(supportedAgents.length);
    expect([...container.querySelectorAll(".welcome-status")].map(status => status.textContent))
      .toEqual(Array(supportedAgents.length).fill("等待检测"));
    expect(container.querySelectorAll(".welcome-status.warning")).toHaveLength(0);
    await act(async () => release({ installations: [] } as unknown as BootstrapSnapshot));
  });
  it("isolates a provider failure from successful cards", async () => {
    await mount({ scanAgent: async (id: string) => { if (id === "kimi") throw new Error("timeout"); return { installations: id === "codex" ? [installation] : [] }; }, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    expect(container.querySelector('[aria-label="Codex"]')?.textContent).toContain("已登录");
    expect(container.querySelector('[aria-label="Kimi Code"]')?.textContent).toContain("检测失败");
    expect(container.querySelector('[aria-label="Kimi Code"]')?.textContent).not.toContain("未检测到 CLI");
  });
});


describe("login observation and quota expiry", () => {
  it("keeps verified login after the clock expires quota without making another request", async () => {
    vi.useFakeTimers();
    const quotaSnapshots = vi.fn<CoreClient["quotaSnapshots"]>(async () => [view()]);
    await mount({ scanAgent: async (id: string) => ({ installations: id === "codex" ? [installation] : [] }), quotaSnapshots } as unknown as CoreClient);
    const card = () => container.querySelector('[aria-label="Codex"]')!.textContent!;
    expect(card()).toContain("已登录");
    await act(async () => { vi.advanceTimersByTime(90_000); });
    expect(card()).toContain("已登录");
    expect(card()).not.toContain("读数已过期，请重新检测");
    expect(card()).not.toContain("更新于");
    expect(card()).not.toContain("未取得有效账户读数");
    expect(quotaSnapshots).toHaveBeenCalledTimes(1);
    // A later explicit authentication failure must override the previous success.
    quotaSnapshots.mockReset();
    quotaSnapshots.mockImplementation(async () => [{ ...view(), quota: null, diagnostic: "quota_login_required" }]);
    await act(async () => [...container.querySelectorAll("button")].find(b => b.textContent?.includes("重新检测"))!.click());
    expect(card()).toContain("未登录");
    expect(card()).not.toContain("已登录");
  });
  it("does not verify a response that was already stale when received", () => {
    const q = quota();
    expect(welcomeStatus({ installation, view: view(q), observedAt: q.staleAfterUnixMs + 1 }).label).toBe("授权待确认");
  });
});

describe("detection lifecycle recovery", () => {
  it("restarts after effect cleanup and ignores responses from the previous client", async () => {
    let release!: (s: BootstrapSnapshot) => void;
    const old = new Promise<BootstrapSnapshot>(resolve => { release = resolve; });
    await mount({ scanAgent: async () => old, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    const fresh = { scanAgent: vi.fn(async () => ({ installations: [] })), quotaSnapshots: vi.fn() } as unknown as CoreClient;
    await act(async () => root!.render(<AgentWelcome client={fresh} onContinue={() => {}} renderIcon={() => null} />));
    expect(fresh.scanAgent).toHaveBeenCalledTimes(supportedAgents.length);
    expect(container.textContent).not.toContain("正在检测…");
    await act(async () => release({ installations: [installation] } as unknown as BootstrapSnapshot));
    expect(container.querySelector('[aria-label="Codex"]')?.textContent).toContain("未安装");
    expect(fresh.quotaSnapshots).not.toHaveBeenCalled();
  });
  it("bounds an orphaned discovery reply and allows retry", async () => {
    vi.useFakeTimers();
    const scanAgent = vi.fn(async () => new Promise<BootstrapSnapshot>(() => {}));
    await mount({ scanAgent, quotaSnapshots: vi.fn() } as unknown as CoreClient);
    await act(async () => { vi.advanceTimersByTime(100_001); });
    expect(container.querySelectorAll(".welcome-status.warning")).toHaveLength(supportedAgents.length);
    const button = [...container.querySelectorAll("button")].find(b => b.textContent?.includes("重新检测"))!;
    expect(button.disabled).toBe(false);
    scanAgent.mockImplementation(async () => ({ installations: [] } as unknown as BootstrapSnapshot));
    await act(async () => button.click());
    expect(container.querySelector('[aria-label="Grok Build"]')?.textContent).toContain("未检测到 CLI");
    expect(scanAgent).toHaveBeenCalledTimes(supportedAgents.length * 2);
  });
  it("bounds an orphaned quota reply without blocking other cards", async () => {
    vi.useFakeTimers();
    await mount({ scanAgent: async (id: string) => ({ installations: id === "codex" ? [installation] : [] }), quotaSnapshots: async () => new Promise(() => {}) } as unknown as CoreClient);
    expect(container.textContent).toContain("验证授权中");
    await act(async () => { vi.advanceTimersByTime(35_001); });
    expect(container.querySelector('[aria-label="Codex"]')?.textContent).toContain("检测失败");
    expect(container.textContent).not.toContain("验证授权中");
    expect([...container.querySelectorAll("button")].find(b => b.textContent?.includes("重新检测"))!.disabled).toBe(false);
  });
});


describe("welcome installation and upgrades", () => {
  it.each(["quota_exhausted", "quota_rate_limited"])("shows actionable %s status without a login entry", async diagnostic => {
    await mount({
      scanAgent: async (id: string) => ({ installations: id === "codex" ? [installation] : [] }),
      quotaSnapshots: async () => [{ ...view(), quota: null, diagnostic }],
    } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="Codex"]')!;
    expect(card.querySelector('.welcome-status')?.textContent).toBe(diagnostic === "quota_exhausted" ? "额度已用尽" : "额度查询受限");
    expect(card.querySelector('.agent-login')).toBeNull();
    expect(card.textContent).not.toContain("授权待确认");
  });
  it("folds a rate-limited last reading into the header status line, not above the rings", async () => {
    const q = quota();
    await mount({
      scanAgent: async (id: string) => ({ installations: id === "codex" ? [installation] : [] }),
      quotaSnapshots: async () => [{ ...view(q), diagnostic: "quota_rate_limited" }],
    } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="Codex"]')!;
    expect(card.querySelector(".welcome-outdated-note")).toBeNull();
    expect(card.querySelector("header small")?.textContent).toContain("已安装 · 上次读数 ");
    expect(card.querySelector(".welcome-card-quotas")?.classList.contains("outdated")).toBe(true);
    expect(card.querySelector(".welcome-status")?.textContent).toBe("额度查询受限");
  });
  it("opens the detected installation once, keeps login unverified, and removes the entry after a successful rescan", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    let release!: () => void;
    vi.mocked(invoke).mockImplementation(() => new Promise<void>(resolve => { release = resolve; }));
    let authenticated = false;
    await mount({ scanAgent: async (id: string) => ({ installations: id === "codex" ? [{ ...installation, status: authenticated ? "ready" : "not_configured", diagnostic: authenticated ? null : "authentication_failed" }] : [] }), quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    const card = () => container.querySelector('[aria-label="Codex"]')!;
    const button = card().querySelector<HTMLButtonElement>('[aria-label="Codex：去登录"]')!;
    expect(button.closest(".welcome-status")?.textContent).toBe("未登录去登录");
    expect(card().textContent).not.toContain("codex login");
    await act(async () => { button.click(); button.click(); });
    expect(invoke).toHaveBeenCalledExactlyOnceWith("open_agent_login", { installationId: "ins_one" });
    expect(button.disabled).toBe(true);
    expect(card().textContent).toContain("打开中");
    await act(async () => release());
    expect(button.disabled).toBe(false);
    expect(button.textContent).toBe("去登录");
    expect(card().textContent).not.toContain("已打开登录入口");
    expect(card().textContent).toContain("未登录");
    authenticated = true;
    await act(async () => container.querySelector<HTMLButtonElement>(".welcome-rescan")!.click());
    expect(card().textContent).toContain("已登录");
    expect(card().querySelector(".agent-login")).toBeNull();
  });
  it("checks only that agent again when the user returns from its login", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockResolvedValue(undefined);
    let authenticated = false;
    const scanAgent = vi.fn(async (id: string) => ({ installations: id === "codex" ? [{ ...installation, status: authenticated ? "ready" : "not_configured", diagnostic: authenticated ? null : "authentication_failed" }] : [] }));
    const quotaSnapshots = vi.fn(async () => [view()]);
    await mount({ scanAgent, quotaSnapshots } as unknown as CoreClient);
    const card = () => container.querySelector('[aria-label="Codex"]')!;
    await act(async () => card().querySelector<HTMLButtonElement>('[aria-label="Codex：去登录"]')!.click());
    expect(card().textContent).toContain("未登录");
    scanAgent.mockClear(); quotaSnapshots.mockClear();
    authenticated = true;
    await act(async () => { window.dispatchEvent(new Event("focus")); });
    expect(scanAgent).toHaveBeenCalledExactlyOnceWith("codex");
    expect(quotaSnapshots).toHaveBeenCalledExactlyOnceWith(null, "ins_one", true);
    expect(card().textContent).toContain("已登录");
    expect(card().querySelector(".agent-login")).toBeNull();
    // The other cards were not scanned again or cleared.
    expect(container.querySelector(".welcome-rescan")?.hasAttribute("disabled")).toBe(false);
  });
  it("offers login for explicit auth failures but not custom providers, network failures, or demo data", async () => {
    await mount({
      scanAgent: async (id: string) => ({ installations: ["codex", "claude-code", "grok", "kimi", "kiro", "pi"].includes(id)
        ? [{ ...installation, providerId: id, installationId: `ins_${id}`, ...(id === "pi" ? { status: "not_configured", version: "demo" } : {}) }] : [] }),
      quotaSnapshots: async (_: unknown, id: string) => [{ installationId: id, providerId: id.slice(4), quota: null,
        diagnostic: id === "ins_codex" ? "quota_login_required" : id === "ins_claude-code" ? "claude_quota_login_required"
          : id === "ins_grok" ? "quota_network_error" : id === "ins_kimi" ? "claude_quota_custom_provider" : "quota_timeout" }],
    } as unknown as CoreClient);
    expect([...container.querySelectorAll(".agent-login-button")].map(button => button.getAttribute("aria-label")))
      .toEqual(["Codex：去登录", "Claude Code：去登录"]);
  });
  it("shows launch errors and lets the user retry", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockRejectedValueOnce(new Error("launch failed")).mockResolvedValueOnce(undefined);
    await mount({ scanAgent: async (id: string) => ({ installations: id === "grok" ? [{ ...installation, providerId: id, status: "not_configured", diagnostic: "authentication_failed" }] : [] }) } as unknown as CoreClient);
    const button = container.querySelector<HTMLButtonElement>('[aria-label="Grok Build：去登录"]')!;
    await act(async () => button.click());
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("无法打开登录入口");
    expect(button.disabled).toBe(false);
    await act(async () => button.click());
    expect(container.querySelector('[role="alert"]')).toBeNull();
    expect(button.textContent).toBe("去登录");
  });
  it("explains that browser previews cannot launch local clients", async () => {
    await mount({ scanAgent: async (id: string) => ({ installations: id === "grok" ? [{ ...installation, providerId: id, status: "not_configured", diagnostic: "authentication_failed" }] : [] }) } as unknown as CoreClient);
    await act(async () => container.querySelector<HTMLButtonElement>('[aria-label="Grok Build：去登录"]')!.click());
    expect(invoke).not.toHaveBeenCalled();
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("桌面端");
  });
  it("offers working official install links for all missing agents and opens the system browser", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockResolvedValue(undefined);
    await mount({ scanAgent: async () => ({ installations: [] }) } as unknown as CoreClient);
    const links = [...container.querySelectorAll<HTMLAnchorElement>("a.welcome-install-link")];
    // WorkBuddy installs its CLI from here instead; see below.
    expect(links).toHaveLength(supportedAgents.length - 1);
    for (const link of links) {
      expect(link.href).toMatch(/^https:\/\//);
      expect(link.closest('[aria-disabled="true"]')).toBeNull();
      await act(async () => link.click());
      expect(invoke).toHaveBeenLastCalledWith("open_website", { url: link.href });
    }
    vi.mocked(invoke).mockRejectedValueOnce(new Error("cannot open"));
    await act(async () => links[0].click());
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("无法打开浏览器");
  });
  it("installs WorkBuddy's CLI in a terminal and falls back to the official guide", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockResolvedValue(undefined);
    await mount({ scanAgent: async () => ({ installations: [] }) } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="WorkBuddy"]')!;
    const install = card.querySelector<HTMLButtonElement>("button.welcome-install-link")!;
    expect(install.textContent).toBe("安装 CLI");
    expect(install.getAttribute("aria-label")).toBe("WorkBuddy：在这台电脑上安装 CLI");
    await act(async () => install.click());
    expect(invoke).toHaveBeenLastCalledWith("open_agent_install", { providerId: "workbuddy" });
    expect(card.querySelector('[role="status"]')?.textContent).toContain("已在终端运行官方安装命令");
    vi.mocked(invoke).mockRejectedValueOnce(new Error("no terminal"));
    await act(async () => install.click());
    expect(invoke).toHaveBeenLastCalledWith("open_website", { url: "https://www.codebuddy.cn/docs/cli/installation" });
  });
  it("keeps version and update controls out of the welcome page", async () => {
    const checkAgentUpdate = vi.fn();
    await mount({ scanAgent: async (id: string) => ({ installations: id === "codex" ? [installation] : [] }), quotaSnapshots: async () => [view()], checkAgentUpdate } as unknown as CoreClient);
    const card = container.querySelector('[aria-label="Codex"]')!;
    expect(card.querySelector("header small")?.textContent).toBe("已安装");
    expect(card.textContent).not.toMatch(/v1\.0|升级|检查更新/);
    expect(card.querySelector(".welcome-install-link")).toBeNull();
    expect(checkAgentUpdate).not.toHaveBeenCalled();
  });
});

describe("first conversation setup", () => {
  const click = async (selector: string) => act(async () => container.querySelector<HTMLElement>(selector)!.click());

  it("passes the chosen ready installation to the workspace and keeps details independent", async () => {
    const next = vi.fn();
    const other = { ...installation, providerId: "codebuddy", installationId: "ins_buddy" };
    await mount({ scanAgent: async () => ({ installations: [installation, other] }), quotaSnapshots: async () => [view()] } as unknown as CoreClient, next);
    await click('[aria-label="CodeBuddy"] h2');
    const details = container.querySelector<HTMLElement>('[aria-label="Codex"] .welcome-details')!;
    expect(details.hidden).toBe(true);
    await click('[aria-label="Codex"] button[aria-expanded="false"]');
    expect(details.hidden).toBe(false);
    expect(details.textContent).toContain("75%");
    expect(container.querySelector("input:checked")?.closest("article")?.getAttribute("aria-label")).toBe("CodeBuddy");
    await click(".welcome-primary");
    expect(next).toHaveBeenCalledExactlyOnceWith({ providerId: "codebuddy", installationId: "ins_buddy" });
  });

  it("excludes disabled, remote, demo and unverified accounts from the first conversation", async () => {
    setAgentEnabled("codebuddy", false);
    try {
      const installations = [
        { ...installation, providerId: "codebuddy", installationId: "ins_disabled" },
        { ...installation, targetId: "remote" },
        { ...installation, providerId: "workbuddy", installationId: "ins_demo", version: "demo" },
        { ...installation, providerId: "kimi", installationId: "ins_unverified" },
      ];
      const next = vi.fn();
      await mount({ scanAgent: async () => ({ installations }), quotaSnapshots: async () => [] } as unknown as CoreClient, next);
      expect(container.querySelector("input[type=radio]")).toBeNull();
      expect(container.querySelector('[aria-label="CodeBuddy"] .welcome-status')?.textContent).toBe("已禁用");
      await click(".welcome-skip");
      expect(next).toHaveBeenCalledExactlyOnceWith(undefined);
    } finally { await act(async () => setAgentEnabled("codebuddy", true)); }
  });

  it("supports searching and returning to the same choice without scanning again", async () => {
    const scanAgent = vi.fn(async () => ({ installations: [installation] }));
    await mount({ scanAgent, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    await click(".welcome-secondary");
    const search = container.querySelector<HTMLInputElement>('[type="search"]')!;
    expect(document.activeElement).toBe(search);
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(search, " KIro ");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(container.querySelectorAll(".uninstalled")).toHaveLength(1);
    expect(container.querySelector(".uninstalled")?.getAttribute("aria-label")).toBe("Kiro");
    await click(".welcome-secondary");
    expect(document.activeElement).toBe(container.querySelector(".welcome-secondary"));
    expect(container.querySelector(".welcome-primary")?.textContent).toContain("Codex");
    expect(scanAgent).toHaveBeenCalledTimes(supportedAgents.length);
  });

  it("rechecks an external installation on focus even when another agent is still scanning", async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockResolvedValue(undefined);
    let installed = false;
    const scanAgent = vi.fn(async (id: string) => id === "kimi" ? new Promise(() => {}) : { installations: installed ? [installation] : [] });
    await mount({ scanAgent, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    await click(".welcome-secondary");
    await click('[aria-label="Codex"] a');
    installed = true;
    scanAgent.mockClear();
    await act(async () => { window.dispatchEvent(new Event("focus")); });
    expect(scanAgent).toHaveBeenCalledExactlyOnceWith("codex");
    expect(container.querySelector(".welcome-primary")?.textContent).toContain("Codex");
    expect(container.querySelector(".welcome-pending")?.closest("[hidden]")).toBeNull();
  });

  it("retries a failed probe in place without changing an existing selection", async () => {
    const scanAgent = vi.fn(async (id: string) => {
      if (id === "codex") throw new Error("unavailable");
      return { installations: [{ ...installation, providerId: "codebuddy", installationId: "ins_other" }] };
    });
    await mount({ scanAgent, quotaSnapshots: async () => [view()] } as unknown as CoreClient);
    scanAgent.mockClear().mockResolvedValueOnce({ installations: [installation] });
    await click('[aria-label="Codex"] .welcome-retry');
    expect(scanAgent).toHaveBeenCalledExactlyOnceWith("codex");
    expect(container.querySelector("[role=alert]")).toBeNull();
    expect(container.querySelector(".welcome-primary")?.textContent).toContain("CodeBuddy");
  });
});
