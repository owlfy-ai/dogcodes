// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import type { CoreClient, TaskSummary } from "@dogcodes/protocol";
import { ComposerFooter } from "./App";
import { PermissionPicker } from "./PermissionPicker";
import { ComposerModelPicker } from "./ComposerModelPicker";

it("replaces both agent controls without leaving duplicate permission menus", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const container = document.createElement("div");
  document.body.append(container);
  const root = createRoot(container);
  const errors = vi.spyOn(console, "error");
  const client = {
    permissionCatalog: async () => ({ defaultModeId: "default", modes: [
      { id: "default", label: "默认", description: "请求审批", dangerous: false },
    ] }),
  } as unknown as CoreClient;
  try {
    for (const providerId of ["claude-code", "codex", "kimi", "codex", "claude-code"]) {
      const executor = { providerId, installationId: `ins_${providerId}` };
      const key = `tsk_test:${providerId}:${executor.installationId}`;
      await act(async () => root.render(<ComposerFooter
        selectedTask={{ taskId: "tsk_test", projectId: "prj_test", title: "Test", preferredExecutor: executor, activePrimaryRun: null, streamVersion: 1 } as TaskSummary}
        selectedQuota={null} turnQuotaExhausted={false} executorOptions={[]}
        sending={false} cancelling={false} draft="" onSelect={() => {}} onCancel={() => {}}
        permissionPicker={<PermissionPicker key={key} client={client} executor={executor} taskId="tsk_test" disabled={false} onChange={() => {}} />}
        modelPicker={<ComposerModelPicker key={key} options={[{ key, executor }]} current={executor} catalog={{ models: [], defaultModel: null }} model={null} thinking={null} loading={false} error={null} disabled={false} onRetry={() => {}} onSelectAgent={() => {}} onChoose={() => {}} />}
      />));
      expect(container.querySelectorAll('[aria-label^="权限策略"]')).toHaveLength(1);
      // One control picks the agent, model and reasoning; no separate agent menu remains.
      const trigger = container.querySelectorAll<HTMLButtonElement>('[aria-label="选择 Agent、模型和思考强度"]');
      expect(trigger).toHaveLength(1);
      expect(container.querySelector(".agent-picker")).toBeNull();
      const menu = () => document.querySelector(".composer-model-menu");
      await act(async () => trigger[0].click());
      expect(menu()).not.toBeNull();
      await act(async () => { trigger[0].dispatchEvent(new Event("pointerdown", { bubbles: true })); });
      expect(menu()).not.toBeNull();
      await act(async () => { document.body.dispatchEvent(new Event("pointerdown", { bubbles: true })); });
      expect(menu()).toBeNull();
      await act(async () => trigger[0].click());
      await act(async () => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
      expect(menu()).toBeNull();
      expect(document.activeElement).toBe(trigger[0]);
    }
    expect(errors.mock.calls.some(args => args.some(value => typeof value === "string" && value.includes("same key")))).toBe(false);
  } finally {
    await act(async () => root.unmount());
    container.remove(); errors.mockRestore(); vi.unstubAllGlobals();
  }
});
