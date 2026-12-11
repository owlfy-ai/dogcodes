import { beforeAll, describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { AgentQuotaRing } from "./AgentQuotaRing";
import type { QuotaSnapshotView } from "@dogcodes/protocol";

let components: typeof import("./App");
beforeAll(async () => {
  vi.stubGlobal("window", {});
  components = await import("./App");
  vi.unstubAllGlobals();
});

const quota: NonNullable<QuotaSnapshotView["quota"]> = {
  windows: [{ id: "weekly", windowMinutes: 10080, usedPercent: null, resetsAtUnix: 1800000000 }],
  context: { usedTokens: 1200, windowTokens: 200000, cacheHitRatePercent: 80 },
  collectedAtUnixMs: 1000, staleAfterUnixMs: 2000,
  planType: null, source: "native_pull", confidence: "provider_reported", parserVersion: "test",
};

describe("quota components", () => {
  it("identifies CLI-only agents in the uninstalled management list", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, { management: true, views: [], installations: [] }));
    expect(html.match(/data-runtime-support="cli"/g)).toHaveLength(8);
    expect(html).toContain("仅安装桌面客户端无法使用");
    for (const name of ["Cursor", "Antigravity", "CodeBuddy", "Kimi Code", "Grok Build", "Pi", "Kiro", "MiniMax Code"]) {
      const row = html.slice(html.indexOf(`<li aria-label="${name}"`)).split("</li>")[0];
      expect(row).toContain('data-runtime-support="cli"');
      expect(row).toContain("安装 CLI");
    }
    // MiniMax Code's desktop app can't be connected, but its sign-in carries over to the CLI.
    const minimaxRow = html.slice(html.indexOf('<li aria-label="MiniMax Code"')).split("</li>")[0];
    expect(minimaxRow).toContain("桌面端无法直接接入");
    expect(minimaxRow).toContain("无需再次登录");
    const desktopRow = html.slice(html.indexOf('<li aria-label="DeepSeek Harness"')).split("</li>")[0];
    expect(desktopRow).not.toContain('data-runtime-support="cli"');
    for (const name of ["Claude Code", "Codex", "OpenCode", "DeepSeek Harness", "Qoder", "Qoder CN"]) {
      const row = html.slice(html.indexOf(`<li aria-label="${name}"`)).split("</li>")[0];
      expect(row).toContain('data-runtime-support="desktop-cli"');
      expect(row).toContain("支持桌面端和 CLI");
    }
    const zcodeRow = html.slice(html.indexOf('<li aria-label="ZCode"')).split("</li>")[0];
    expect(zcodeRow).toContain('data-runtime-support="desktop"');
    expect(zcodeRow).toContain("支持桌面端");
  });

  it("labels desktop and CLI executables in local and host management cards", () => {
    for (const [executable, source, label] of [
      ["/Applications/Codex.app/Contents/Resources/codex", "desktop", "桌面应用"],
      ["/usr/local/bin/codex", "cli", "CLI"],
    ]) {
      const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
        management: true, views: [], installations: [{ providerId: "codex", installationId: "ins_runtime", executable, status: "ready", version: "1.0.0" }],
      }));
      expect(html).toContain(`data-runtime-source="${source}"`);
      expect(html).toContain(`class="agent-runtime-name">Codex</span>`);
      expect(html).toContain(`>${label}</span>`);
      expect(html).toContain(executable);
    }
  });

  it("keeps the inline ring visible when quota has not arrived or has no percentage", () => {
    for (const reading of [null, quota]) {
      const html = renderToStaticMarkup(createElement(components.QuotaRing, { inline: true, providerId: "codex", quota: reading }));
      expect(html).toContain("picker-quota");
      expect(html).not.toContain("<svg");
      expect(html).toContain(">?</span>");
    }
  });
  it("shows OpenCode Go's three windows while keeping other model providers usable", () => {
    const go = { ...quota, context: null, staleAfterUnixMs: Date.now() + 60_000, windows: [
      { id: "opencode-go-rolling", scope: "OpenCode Go", windowMinutes: 300, usedPercent: 12.5 },
      { id: "opencode-go-weekly", scope: "OpenCode Go", windowMinutes: 10080, usedPercent: 100 },
      { id: "opencode-go-monthly", scope: "OpenCode Go", windowMinutes: 0, usedPercent: 47 },
    ] };
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      management: true, views: [{ providerId: "opencode", installationId: "ins_go", quota: go }],
      installations: [{ providerId: "opencode", installationId: "ins_go", version: "2.1.2" }],
    }));
    for (const value of ["OpenCode Go · 5 小时", "OpenCode Go · 每周", "OpenCode Go · 每月", "87.5%", "53%", "已用尽"]) expect(html).toContain(value);
    const picker = renderToStaticMarkup(createElement(AgentQuotaRing, { providerId: "opencode", quota: go }));
    for (const value of ["5 小时", "87.5%", "每周", "用尽", "每月", "53%"]) expect(picker).toContain(value);
    expect(picker).not.toContain("额度已用尽");
    // Under the composer only the 5-hour and weekly windows remain.
    const composer = renderToStaticMarkup(createElement(components.QuotaRing, { inline: true, providerId: "opencode", quota: go }));
    for (const value of ["5 小时", "87.5%", "每周", "用尽"]) expect(composer).toContain(value);
    expect(composer).not.toContain("每月");
    expect(composer).not.toContain("53%");
  });

  it("shows separate supplier currencies, including zero balances, without synthetic percentages", () => {
    const money = { ...quota, windows: [], context: null, balances: [
      { label: "DeepSeek API", amount: 0, currency: "CNY" },
      { label: "relay", amount: 12.3456, currency: "USD" },
    ] };
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      management: true, views: [{ providerId: "pi", installationId: "ins_pi", quota: money }],
      installations: [{ providerId: "pi", installationId: "ins_pi", status: "not_configured", version: "0.87.0" }],
    }));
    for (const value of ["供应商余额", "DeepSeek API", "CNY", "0.00", "USD", "12.3456"]) expect(html).toContain(value);
    expect(html).not.toContain('role="progressbar"');
    expect(html).not.toContain("暂无额度读数");
    const ring = renderToStaticMarkup(createElement(components.QuotaRing, { providerId: "pi", quota: money }));
    expect(ring).toContain("2 个供应商余额"); expect(ring).not.toContain("额度暂无读数");
    const picker = renderToStaticMarkup(createElement(AgentQuotaRing, { providerId: "pi", quota: money }));
    for (const value of ["CNY", "USD", "12.3456"]) expect(picker).toContain(value);
    expect(picker).not.toContain("DeepSeek API");
    expect(picker).not.toContain(">余额<");
  });

  it("shows ZCode account balances even when model execution is not configured", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      management: true,
      views: [{ providerId: "zcode", installationId: "ins_zcode", quota: {
        ...quota, context: null, planType: "BigModel", staleAfterUnixMs: Date.now() + 60_000,
        windows: [
          { id: "5h", windowMinutes: 300, usedPercent: 1 },
          { id: "weekly", windowMinutes: 10080, usedPercent: 10 },
        ],
      } }],
      installations: [{ providerId: "zcode", installationId: "ins_zcode", status: "not_configured", version: "0.16.9" }],
    }));
    expect(html).toContain("99%");
    expect(html).toContain("90%");
    expect(html).toContain('aria-label="5 小时剩余额度"');
    expect(html).toContain('aria-label="每周剩余额度"');
    expect(html).not.toContain("暂无额度读数");
  });

  it("separates configuration from authentication and keeps diagnostics alongside session-only data", () => {
    const configuration = renderToStaticMarkup(createElement(components.QuotaPanel, {
      management: true,
      views: [{ providerId: "zcode", installationId: "ins_zcode", quota: null }],
      installations: [{ providerId: "zcode", installationId: "ins_zcode", status: "not_configured", version: "1.0" }],
    }));
    expect(configuration).toContain("未配置");
    expect(configuration).not.toContain("去登录");
    const authentication = renderToStaticMarkup(createElement(components.QuotaPanel, {
      management: true,
      views: [{ providerId: "kimi", installationId: "ins_kimi", quota: { ...quota, windows: [] }, diagnostic: "quota_login_required" }],
      installations: [{ providerId: "kimi", installationId: "ins_kimi", status: "ready", version: "1.0" }],
    }));
    expect(authentication).toContain("未登录");
    expect(authentication).toContain("去登录");
    expect(authentication).toContain("授权缺失、失效或被拒绝");
    expect(authentication).toContain("当前会话上下文");
  });
  it("labels the Cursor overview pool and displays both separate allowances", () => {
    const split = { ...quota, context: null, planType: "Pro", nativeResetOn: "Oct 4", staleAfterUnixMs: Date.now() + 60_000,
      windows: [
        { id: "cursor-models", scope: "Cursor Models", windowMinutes: 0, usedPercent: 20 },
        { id: "cursor-other-models", scope: "Other Models", windowMinutes: 0, usedPercent: 100 },
      ] };
    const ring = renderToStaticMarkup(createElement(components.QuotaRing, { quota: split, providerId: "cursor" }));
    expect(ring).toContain('aria-label="Cursor Models · 每月剩余额度 80%"');
    expect(ring).toContain("Other Models · 每月");
    expect(ring).toContain("圆环：Cursor Models · 每月");
    expect(ring).not.toContain("Coding Agent 额度已用尽");
    const picker = renderToStaticMarkup(createElement(AgentQuotaRing, { quota: split, providerId: "cursor" }));
    for (const value of ["Cursor", "80%", "其他", "用尽"]) expect(picker).toContain(value);
    const grouped = { ...split, windows: [
      ...split.windows,
      { id: "gemini-5h", scope: "Gemini Models", windowMinutes: 300, usedPercent: 0 },
      { id: "gemini-week", scope: "Gemini Models", windowMinutes: 10080, usedPercent: 40 },
      { id: "claude-5h", scope: "Claude and GPT models", windowMinutes: 300, usedPercent: 10 },
      { id: "claude-week", scope: "Claude and GPT models", windowMinutes: 10080, usedPercent: 80 },
    ] };
    const gemini = renderToStaticMarkup(createElement(AgentQuotaRing, { providerId: "antigravity", quota: grouped, model: "claude-sonnet-4-6" }));
    for (const value of ["5 小时", "100%", "每周", "60%"]) expect(gemini).toContain(value);
    expect(gemini).not.toContain("Gemini");
    expect(gemini).not.toContain("Claude/GPT");
    const unspecified = renderToStaticMarkup(createElement(AgentQuotaRing, { providerId: "antigravity", quota: grouped }));
    expect(unspecified).toContain("5 小时");
    expect(unspecified).not.toContain("Gemini");
    expect(unspecified).not.toContain("模型组未确定");
    const panel = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [{ providerId: "cursor", installationId: "ins_cursor", quota: split }],
      installations: [{ installationId: "ins_cursor", version: "2026.09.23" }],
    }));
    for (const label of ["Cursor Models", "Other Models", "80%", "已用尽", "10/4"]) expect(panel).toContain(label);
  });
  it("does not show an expired balance as a current progress value", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [{ providerId: "codex", installationId: "ins_test", quota: { ...quota,
        windows: [{ id: "5h", windowMinutes: 300, usedPercent: 0, resetsAtUnix: Date.now() / 1000 - 60 }] } }],
      installations: [{ installationId: "ins_test", version: "1.0" }],
    }));
    expect(html).toContain("已到重置时间，待刷新");
    expect(html).not.toContain('aria-valuenow="100"');
    expect(html).not.toContain('role="progressbar"');
  });

  it("separates the desktop version from its bundled engine even if update checks fail", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [{ providerId: "codex", installationId: "ins_new", quota }],
      installations: [{ installationId: "ins_new", version: "0.155.0-alpha.16.4" }],
      agentUpdates: { updates: { ins_new: {
        installationId: "ins_new", status: "error", currentVersion: "0.155.0-alpha.16.4",
        desktopVersion: "26.917.71314", latestVersion: null, source: "", message: "网络不可用",
        canUpgrade: false, checkedAt: 0,
      } }, check: vi.fn(), upgrade: vi.fn() },
    }));
    expect(html).toContain("客户端 26.917.71314 · 引擎 0.155.0-alpha.16.4");
  });
  it("renders only the selected Codex installation even when obsolete readings arrive", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [
        { providerId: "codex", installationId: "ins_old", quota },
        { providerId: "codex", installationId: "ins_new", quota },
      ],
      installations: [
        { installationId: "ins_new", version: "0.153.4" },
      ],
    }));
    expect(html.match(/<section/g)).toHaveLength(1);
    expect(html).toContain("0.153.4");
    expect(html).not.toContain("0.128.0");
  });

  it("renders the percentage after the ring instead of tiny SVG text", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: { ...quota, staleAfterUnixMs: Date.now() + 60_000,
        windows: [{ id: "5h", windowMinutes: 300, usedPercent: 2 }] },
    }));
    expect(html).toContain('</svg><span class="quota-ring-value" aria-hidden="true">98%</span>');
    expect(html).not.toContain("<text");
  });
  it("shows a reset bucket as pending refresh, not a current zero balance", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: { ...quota, staleAfterUnixMs: Date.now() + 60_000,
        windows: [{ id: "5h", windowMinutes: 300, usedPercent: 100, resetsAtUnix: Date.now() / 1000 - 1 }] },
    }));
    expect(html).toContain("已到重置时间，等待读取新额度");
    expect(html).toContain("额度暂无读数");
    expect(html).not.toContain("Coding Agent 额度已用尽");
  });

  it("does not display a tiny positive balance as zero or exhausted", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: { ...quota, staleAfterUnixMs: Date.now() + 60_000,
        windows: [{ id: "5h", windowMinutes: 300, usedPercent: 99.96 }] },
    }));
    expect(html).toContain("剩余额度 0.1%");
    expect(html).not.toContain("Coding Agent 额度已用尽");
  });
  it("keeps unknown quota details and reset time accessible", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, { quota }));
    expect(html).toContain("用量未知");
    expect(html).toContain("重置");
    expect(html).not.toContain("数据待刷新");
    expect(html).toContain("缓存命中");
    expect(html).toContain('tabindex="0"');
  });

  it("shows context-only and no-observation states without inventing a percent", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, { quota: { ...quota, windows: [] } }));
    expect(html).toContain("暂无订阅额度读数");
    expect(html).toContain("上下文");
    const empty = renderToStaticMarkup(createElement(components.QuotaRing, { quota: null }));
    expect(empty).toContain("额度暂无读数");
  });

  it("shows context-only installations without a periodically changing stale banner", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [{ providerId: "claude-code", installationId: "ins_test", quota: { ...quota, windows: [] } }],
      installations: [{ installationId: "ins_test", version: "2.1.266" }],
    }));
    expect(html).toContain("当前会话上下文");
    expect(html).not.toContain("数据待刷新");
    expect(html).toContain("2.1.266");
    expect(html).not.toContain("ins_test");
    expect(html).toContain("更新于");
    expect(html).not.toContain("暂无官方额度数据源");
  });

  it("does not let unrelated model pools clear a real turn exhaustion", () => {
    const html = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: { ...quota, staleAfterUnixMs: Date.now() + 60_000,
        windows: [{ id: "gemini", scope: "Gemini Models", windowMinutes: 300, usedPercent: 0 }] },
      turnQuotaExhausted: true,
    }));
    expect(html).toContain("额度已用尽");
    expect(html).toContain("Gemini");
    expect(html).toContain("当前模型组未确定");
  });

  it("keeps showing exhausted after the cache TTL when another window is still empty", () => {
    const stale = {
      ...quota,
      collectedAtUnixMs: Date.now() - 20_000,
      staleAfterUnixMs: Date.now() - 1_000,
      windows: [
        { id: "five-hour", windowMinutes: 300, usedPercent: 0, resetsAtUnix: Math.floor(Date.now() / 1000) + 300 },
        { id: "weekly", windowMinutes: 10080, usedPercent: 100, resetsAtUnix: Math.floor(Date.now() / 1000) + 23 * 3600 },
      ],
    };
    const ring = renderToStaticMarkup(createElement(components.QuotaRing, { providerId: "codex", quota: stale }));
    expect(ring).toContain("额度已用尽");
    expect(ring).toContain('quota-ring-value" aria-hidden="true">!</span>');
    const picker = renderToStaticMarkup(createElement(AgentQuotaRing, { providerId: "codex", quota: stale }));
    expect(picker).toContain("5 小时");
    expect(picker).toContain(">100%</span>");
    expect(picker).toContain("每周");
    expect(picker).toContain("用尽");
    expect(picker).not.toContain(">!</span>");
  });

  it("renders an explicit exhausted state from a fresh window or a turn failure", () => {
    const freshExhausted = {
      ...quota,
      windows: [{ id: "primary", windowMinutes: 300, usedPercent: 100, resetsAtUnix: 1_800_000_000 }],
      staleAfterUnixMs: Date.now() + 60_000,
    };
    const ring = renderToStaticMarkup(createElement(components.QuotaRing, { quota: freshExhausted }));
    expect(ring).toContain("额度已用尽");
    expect(ring).toContain(">!<");

    const turnFailure = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: null,
      turnQuotaExhausted: true,
    }));
    expect(turnFailure).toContain("额度已用尽");

    const recovered = renderToStaticMarkup(createElement(components.QuotaRing, {
      quota: {
        ...freshExhausted,
        windows: [{ ...freshExhausted.windows[0], usedPercent: 20 }],
      },
      turnQuotaExhausted: true,
    }));
    expect(recovered).not.toContain("额度已用尽。请等待");

    const panel = renderToStaticMarkup(createElement(components.QuotaPanel, {
      views: [{ providerId: "codex", installationId: "ins_test", quota: freshExhausted }],
      installations: [{ installationId: "ins_test", version: "1.0" }],
    }));
    expect(panel).toContain("已用尽");

    const footer = renderToStaticMarkup(createElement(components.ComposerFooter, {
      selectedTask: {
        taskId: "tsk_test",
        projectId: "prj_test",
        title: "test",
        preferredExecutor: { providerId: "codex", installationId: "ins_test" },
        activePrimaryRun: null,
        streamVersion: 1,
      },
      selectedQuota: freshExhausted,
      turnQuotaExhausted: false,
      executorOptions: [{
        key: "codex:ins_test",
        executor: { providerId: "codex", installationId: "ins_test" },
        quota: freshExhausted,
      }],
      selectedInstallationStatus: "ready",
      sending: false,
      cancelling: false,
      draft: "hello",
      onSelect: vi.fn(),
      onCancel: vi.fn(),
    }));
    expect(footer).toContain("额度已用尽，暂时无法发送");
    expect(footer).toContain("额度已用尽");
    // Check visible labels, not coincidental numbers inside the Agent SVG path.
    expect(footer.replace(/<[^>]*>/g, "")).not.toContain("1.0");
    expect(footer).toContain("disabled");
  });
});
