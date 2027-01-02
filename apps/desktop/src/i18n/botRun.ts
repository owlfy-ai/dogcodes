const zh = {
  mailUser:"你",
  mail:{queued:"等待发送", native:"等待回执",accepted:"已接收",mailbox:"已投递信箱，未确认读取",handoff:"已随任务交接",expired:"步骤已结束，未送达",rejected:"投递失败",unconfirmed:"送达状态未知"},
  approvalState: {pending:"等待授权",resolved:"已处理授权",expired:"授权请求已失效"},
  historyError: "暂时无法读取授权记录",
  devices: { browser: "浏览器", computer: "本机桌面", phone: "移动模拟器" },
  deviceGrant: (agent: string, devices: string) => `${agent} 可以查看并操作${devices}。`,
  supervised: "部分步骤只要求查看，但仍有权限修改文件。",
  fileReadOnly: "文件只读",
  stopped: "已手动停止",
  stopNote: "已停止，点击重试后才会继续。",
  resumed: "已恢复上次改动",
  retryFailed: "重试未启动，已保留原进度。",
  rerun: "继续执行",
  rerunHint: "保留已完成的步骤和工作区，从中断处继续",
  continueFailed: "暂时无法继续，原进度已保留。请检查项目、工作区、权限和执行者是否可用。",
  diskWait: "等待磁盘空间释放",
  networkWait: "等待网络恢复",
  setupWait: "正在重试环境准备",
  retrying: "中断后重试",
  rework: (n: number) => `第 ${n} 次返工`,
  acceptance: "自动验收",
  locate: "定位流程",
  stop: "停止",
  confirmStop: "确认停止",
  confirmPause: "确认暂停",
  confirmResume: "确认恢复",
  planning: "正在拆解任务…",
  addedStep: "新增",
  changedStep: "已调整",
  thinking: "正在理解需求…",
  proposed: "等待确认",
  starting: "正在启动",
  startFailed: "未能启动",
  startHint: "计划已保留，可以重新启动。",
  start: "启动",
  planned: "已规划",
  research: "项目调研",
  researching: "正在调研项目",
  synthesizing: "正在汇总调研结果",
  researched: "已完成项目调研",
  preparing: "准备中",
  queued: "待执行",
  parallel: (n: number) => `${n} 路并行`,
  split: (n: number) => `${n} 项任务`,
  stages: (n: number) => `${n} 个阶段`,
  carry: "沿用",
  steps: (n: number) => `${n} 个步骤`,
  progress: (n: number, total: number) => `已完成 ${n} / ${total}`,
  received: (n: number, total: number) => `已接收 ${n} / ${total} 份报告`,
  collect: "最终交付",
  merge: "汇总评估",
  separate: "分别交付",
  from: "接收",
  after: "依赖",
  status: "执行进度",
  details: "任务详情",
  expand: "展开全文",
  collapse: "收起全文",
  log: "执行记录",
  summary: "请助手汇总",
  summarize: "请综合这项任务的所有最终报告，归纳共识、分歧和建议的下一步，并注明各自的依据。",
};
const en: typeof zh = {
  mailUser:"You",
  mail:{queued:"Pending",native:"Awaiting receipt",accepted:"Accepted",mailbox:"In inbox, read status unknown",handoff:"Included in handoff",expired:"Step ended before delivery",rejected:"Delivery failed",unconfirmed:"Delivery uncertain"},
  approvalState: {pending:"Approval pending",resolved:"Approval answered",expired:"Approval expired"},
  historyError: "Approval history unavailable",
  devices: { browser: "Browser", computer: "Local desktop", phone: "Mobile simulator" },
  deviceGrant: (agent: string, devices: string) => `${agent} can view and control ${devices}.`,
  supervised: "Some steps can edit files even when asked only to inspect them.",
  fileReadOnly: "Read-only files",
  stopped: "Stopped manually",
  stopNote: "Stopped. Choose Retry to continue.",
  resumed: "Edits restored",
  retryFailed: "Retry didn’t start. Progress is saved.",
  rerun: "Continue task",
  rerunHint: "Keep completed steps and the workspace, and continue where the task stopped",
  continueFailed: "Couldn’t continue. Progress is saved. Check the project, workspace, permissions and agents.",
  diskWait: "Waiting for disk space",
  networkWait: "Waiting for network",
  setupWait: "Retrying setup",
  retrying: "Retry after interruption",
  rework: (n: number) => `Rework ${n}`,
  acceptance: "Automatic checks",
  locate: "Show in chat",
  stop: "Stop",
  confirmStop: "Confirm stop",
  confirmPause: "Confirm pause",
  confirmResume: "Confirm resume",
  planning: "Planning steps…",
  addedStep: "Added",
  changedStep: "Updated",
  thinking: "Understanding your request…",
  proposed: "Awaiting approval",
  starting: "Starting",
  startFailed: "Didn’t start",
  startHint: "The plan is saved. You can start it again.",
  start: "Start",
  planned: "Plan",
  research: "Project research",
  researching: "Researching project",
  synthesizing: "Summarizing findings",
  researched: "Project research complete",
  preparing: "Preparing",
  queued: "Queued",
  parallel: (n) => `${n} in parallel`,
  split: (n) => `${n} tasks`,
  stages: (n) => `${n} stages`,
  carry: "Also uses",
  steps: (n) => `${n} steps`,
  progress: (n, total) => `${n} of ${total} done`,
  received: (n, total) => `Received ${n} / ${total} reports`,
  collect: "Final report",
  merge: "Synthesize",
  separate: "Separate reports",
  from: "Reports from",
  after: "Depends on",
  status: "Progress",
  details: "Task details",
  expand: "Read full report",
  collapse: "Collapse report",
  log: "Activity",
  summary: "Ask for a summary",
  summarize:
    "Compare all final reports for this task. Summarize agreements, differences and next steps, citing the evidence for each.",
};
export const runCopy = (language: string) => (language.startsWith("zh") ? zh : en);

export function recoveryLabel(language: string, flow?: import("../workflow/types").Workflow) {
  if (flow?.status !== "active" || flow.recovery?.retryAt == null) return null;
  const c = runCopy(language);
  const reason = flow.recovery.reason;
  if (reason === "low_disk" || reason === "disk_full") return c.diskWait;
  return reason === "dependency_network" ? c.networkWait : c.setupWait;
}

export function continuationFailure(language: string, cause: unknown) {
  const zh = language.startsWith("zh");
  const error = String(cause);
  if (/workspace_missing|workspace_changed/.test(error)) {
    return zh ? "原工作区已移动或发生变化。请恢复原工作区后再继续。" : "Restore the original workspace before continuing.";
  }
  if (/unresolved worker outcome/.test(error)) {
    return zh ? "有步骤的执行结果尚未确认。为避免重复操作，任务仍保持取消状态。" : "A step has an unknown outcome. The task remains cancelled to prevent duplicate work.";
  }
  if (/continue the parent first/.test(error)) {
    return zh ? "请先继续执行主任务。" : "Continue the parent task first.";
  }
  if (/workflow not ready to continue/.test(error)) {
    return zh ? "上次执行仍在收尾，请稍后再试。" : "The last run is still winding down. Try again shortly.";
  }
  return runCopy(language).continueFailed;
}
