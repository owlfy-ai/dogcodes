import type { Plan } from "../workflow/types";
export function deliveryLabel(lang: string, plan: Plan, adopted?: string) {
  if (adopted) return deliveryCopy(lang).adopted;
  return lang.startsWith("zh")
    ? plan.delivery?.candidates
      ? "待选方案"
      : "待验收"
    : plan.delivery?.candidates
      ? "Compare candidates"
      : "Ready for acceptance";
}

export function deliveryIssue(lang: string, reason?: string) {
  const labels: Record<string, [string, string]> = {
    browser_disabled:["浏览器访问已关闭，请核对全局和项目权限后重新验证","Browser access disabled. Check global and project permissions before retrying."],
    browser_unavailable:["无法启动浏览器或本地预览，请检查后重新验证","Browser or local preview unavailable. Check installation and retry."],
    dependency_setup_failed: [
      "依赖安装失败，请检查测试输出",
      "Dependencies could not be installed. Check the test output.",
    ],
    test_scope_changed: [
      "测试任务修改了测试范围之外的文件",
      "The test author modified files outside the test scope",
    ],
    single_local_repository_required: ["并行开发需要单一本地 Git 仓库", "Select a single local Git repository"],
    repository_root_required: ["请打开 Git 仓库根目录", "Open the Git repository root"],
    dirty_project: ["项目有未提交改动，请先处理后重新发起", "Resolve local changes before starting"],
    repository_busy: ["仓库正在执行其他操作或包含子模块", "Repository busy or includes submodules"],
    git_failed: ["无法核实 Git 版本或工作区", "Git revision or workspace unavailable"],
    merge_conflict: ["合并有冲突，已保留各自的改动", "Merge conflict. Contributions were preserved."],
    sensitive_changes: ["涉及受保护的文件，需要人工核对", "Protected files need manual review"],
    missing_changes: ["未检测到实现改动", "No implementation changes found"],
    missing_test_command: ["未找到可独立执行的测试命令", "No supported test command found"],
    missing_test_evidence: ["未检测到有效的测试结果", "No test results detected"],
    test_runner_unavailable: ["无法启动测试工具", "Test runner unavailable"],
    test_interrupted: ["测试中断，结果未核实", "Tests interrupted. Result unknown."],
    test_timeout: ["测试超时，结果未核实", "Test timed out. Result unknown."],
    rework_limit: ["已达到返工上限，仍有问题待处理", "Rework limit reached with unresolved issues"],
    review_unverified: ["审查结论缺失或对应的代码版本不一致", "Review missing or for a different revision"],
    project_changed: ["原项目已变化，需重新验证", "Project changed. Revalidation required."],
    workspace_changed: ["工作区已变化，需重新验证", "Workspace changed. Revalidation required."],
  };
  return (
    (reason && labels[reason]?.[lang.startsWith("zh") ? 0 : 1]) ||
    reason ||
    (lang.startsWith("zh") ? "无法创建工作区" : "Workspace unavailable")
  );
}

const zh = {
  adopt: "采纳到原项目",
  adopted: "已采纳",
  confirm: "将变更应用到原项目？",
  adoption: "只应用所选版本的改动，保留为未暂存文件。不会提交或推送。若原项目或集成工作区已变化，操作将停止。",
  adoptionFailed: "无法采纳。请检查项目版本、未提交改动和工作区状态。",
  round: (n: number) => `第 ${n} 轮`,
  diffFailed: "无法读取差异，请核对工作区",
  diffLabel: "查看变更",
  reading: "读取变更",
  compare: "独立候选版本",
  integrate: "隔离开发与集成",
  rework: "返工",
  isolated: "将在独立 Git 工作区保存改动，不改动原目录。",
  approval: "授权后系统将在本机执行项目测试。",
  contributions: "变更记录",
  noChanges: "无文件改动",
  passed: "通过",
  failed: "失败",
  feedback: "返工原因",
  checking: "正在验证集成版本",
  blocked: "协作开发遇到问题，需要你处理",
  candidates: "候选版本已就绪，请比较变更",
  ready: "集成版本已通过检查，请验收",
  setup: "安装依赖失败，已保留输出",
};
const en: typeof zh = {
  adopt: "Apply to project",
  adopted: "Applied",
  confirm: "Apply these changes to the original project?",
  adoption:
    "Only the selected revision will be applied. Changes stay unstaged. No commit or push. If the project or integration workspace has changed, the operation will stop.",
  adoptionFailed: "Cannot apply. Check the project revision, local edits and workspace.",
  round: (n: number) => `Round ${n}`,
  diffFailed: "Diff unavailable. Check the workspace.",
  diffLabel: "View diff",
  reading: "Loading diff",
  compare: "Independent candidates",
  integrate: "Isolated development and integration",
  rework: "Rework",
  isolated: "Changes stay in separate Git worktrees. The original folder stays untouched.",
  approval: "Approval allows running project tests locally.",
  contributions: "Contributions",
  noChanges: "No changes",
  passed: "Passed",
  failed: "Failed",
  feedback: "Rework request",
  checking: "Checking integrated changes",
  blocked: "Development needs your attention",
  candidates: "Candidates are ready to compare",
  ready: "Integrated changes passed checks and are ready for acceptance",
  setup: "Dependency installation failed. See the output below.",
};
export const deliveryCopy = (lang: string) => (lang.startsWith("zh") ? zh : en);
