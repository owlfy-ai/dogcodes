import { isLanTask, runtimeFor } from "./projectRuntime";
import { invoke } from "@tauri-apps/api/core";
import type { BootstrapSnapshot, ExecutorRef } from "@dogcodes/protocol";
import { installationsForTask, readyAgentExecutors } from "./agentOptions";

/** Use installation readiness for native logins and live drivers for separate sign-ins. */
export async function availableAgentExecutors(taskId?: string): Promise<ExecutorRef[]> {
  if (taskId && isLanTask(taskId)) return runtimeFor(taskId)?.client.reviewExecutors?.() ?? [];
  const [snapshot, connected] = await Promise.all([
    invoke<BootstrapSnapshot>("core_bootstrap"),
    invoke<ExecutorRef[]>("core_model_ready_executors"),
  ]);
  return readyAgentExecutors(taskId ? installationsForTask(snapshot, taskId) : snapshot.installations, connected);
}
