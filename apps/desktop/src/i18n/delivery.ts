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
    computer_unavailable: ["无法操作验收窗口，请检查 Electron、辅助功能和录屏权限后重试", "Check Electron, Accessibility and screen recording permissions, then retry."],
    phone_unavailable: ["无法启动移动端验收，请检查 SDK、模拟器和设备权限后重试", "Check the SDK, simulator and device access, then retry."],
    explorer_needs_user: ["探索遇到登录、权限或其他人工操作，请检查验收记录和测试环境后重试", "Exploration needs human input. Check the test environment and evidence before retrying."],
    baseline_failure: ["开发前同名测试也失败了，请核对两轮差异后再验收", "The same test failed before development. Compare both results before acceptance."],
    browser_disabled:["浏览器访问已关闭，请核对全局和项目权限后重新验证","Browser access disabled. Check global and project permissions before retrying."],
    browser_unavailable:["无法启动浏览器或本地预览，请检查后重新验证","Browser or local preview unavailable. Check installation and retry."],
    dependency_setup_failed: [
      "依赖安装失败，请检查测试输出",
      "Dependencies could not be installed. Check the test output.",
    ],
    test_scope_changed: [
      "实现和验收用例必须由各自的负责人修改",
      "Implementation and acceptance files must be edited by their respective owners",
    ],
    single_local_repository_required: ["并行开发需要单一本地 Git 仓库", "Select a single local Git repository"],
    repository_root_required: ["请打开 Git 仓库根目录", "Open the Git repository root"],
    dirty_project: ["请重新生成计划，使用当前工作区快照", "Regenerate the plan using a snapshot of the current workspace"],
    snapshot_sensitive: ["本地改动含敏感文件或链接，无法安全创建快照", "Local changes include sensitive files or links that cannot be safely included"],
    snapshot_too_large: ["本地改动超过 4096 个文件或 128 MB，无法创建快照", "Local changes exceed 4,096 files or 128 MB"],
    snapshot_unavailable: ["无法读取本地改动，请检查文件权限和磁盘空间", "Cannot capture local changes. Check file permissions and free space."],
    repository_busy: ["仓库正在执行其他操作或包含子模块", "Repository busy or includes submodules"],
    folder_too_large: ["文件夹超过 5 万个文件、512 MB 或单个文件超过 64 MB，请排除大型文件", "Exclude large files. Limit 50,000 files, 512 MB total and 64 MB per file."],
    git_unavailable: ["无法启动内置 Git，请检查安装文件", "Unable to launch Git. Check your installation."],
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
    review_unverified: ["未核实审查结论、截图证据或代码版本", "Review, screenshot evidence or revision could not be verified"],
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
  interaction: "自动验收",
  evidence: "验收截图",
  imageFailed: "截图已丢失或未通过完整性校验",
  files: "文件改动",
  details: "执行详情",
  criteria: (n: number) => `验收标准 · ${n} 项`,
  targets: { desktop: "桌面应用", browser: "网页", android: " Android 模拟器", ios: " iOS 模拟器" },
  disclosure: (target: string, reviewers: string, explore: boolean) =>
    `自动打开${target}${explore ? "，读取界面文字并尝试操作" : "并操作界面"}。截图保存在本机，验收通过后发给${reviewers ? " " + reviewers + " " : "审查助手"}复核。`,
  runtimes: {static:"静态预览", node_start:"Node.js", next:"Next.js", vite:"Vite", electron:"Electron 独立窗口", android:"Android 模拟器", ios:"iOS 模拟器"},
  rollbackConflict: "部分文件在采纳期间发生变化，未能全部回滚。请先核对各项目的改动。",
  adoptGroup: "同时采纳关联项目的改动，失败时回滚本次写入",
  adopt: "采纳到原项目",
  adopted: "已采纳",
  confirm: "将变更应用到原项目？",
  adoption: "只应用所选版本的改动，保留为未暂存文件。不会提交或推送。若原项目或集成工作区已变化，操作将停止。",
  adoptionFailed: "无法采纳。请检查项目版本、未提交改动和工作区状态。",
  round: (n: number) => n === 0 ? "开发前基线" : `第 ${n} 轮`,
  diffFailed: "无法读取差异，请核对工作区",
  diffLabel: "查看变更",
  reading: "读取变更",
  compare: "独立候选版本",
  integrate: "隔离开发与集成",
  rework: "返工",
  isolated: "在独立副本中修改文件，原目录保持不变。",
  folderScope: "在独立副本中开发。采纳后才会更新原目录，现有版本管理设置保持不变。",
  snapshot: "工作区快照",
  snapshotScope: "在项目副本中修改文件，原项目不会自动更新。副本包含未提交的改动，包括未忽略的新文件。",
  snapshotAdoption: "只应用 Agent 相对快照的改动，保留暂存区。若同一文件已被修改，将停止应用。不会提交或推送。",
  snapshotFailed: "未能应用。请核对原项目版本和涉及的文件，候选结果仍保留在隔离工作区。",
  approval: "将在本机运行项目测试。",
  contributions: "变更记录",
  noChanges: "无文件改动",
  unverified: "未验证",
  publish: "推送已验收版本",
  sending: "正在核对交付目标",
  draft: "同时在 GitHub 创建草稿 PR",
  sendWarning: "将向这个远端发送已验收的 Git 提交和所需历史。不会覆盖已有分支、合并或发布版本。",
  sendFailed: "无法确认交付状态，请检查远端、权限和分支后重试。推送可能已成功。",
  ci: "查看 CI 和评审状态",
  ciFailed: "无法读取 PR 状态",
  sent: "已推送",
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
  interaction: "Automatic acceptance",
  evidence: "Screenshot",
  imageFailed: "Screenshot missing or integrity check failed",
  files: "Files",
  details: "Execution details",
  criteria: (n: number) => `Acceptance criteria · ${n}`,
  targets: { desktop: "the desktop app", browser: "the website", android: "the Android emulator", ios: "the iOS simulator" },
  disclosure: (target: string, reviewers: string, explore: boolean) =>
    `Opens ${target}${explore ? " and uses visible labels to choose actions" : " and interacts with it"}. Screenshots are saved locally and sent to ${reviewers || "the reviewers"} after checks pass.`,
  runtimes: {static:"Static preview", node_start:"Node.js", next:"Next.js", vite:"Vite", electron:"Isolated Electron window", android:"Android emulator", ios:"iOS simulator"},
  rollbackConflict: "Some files changed during apply. Rollback was incomplete. Check each project before retrying.",
  adoptGroup: "Apply linked changes together and roll back on failure",
  adopt: "Apply to project",
  adopted: "Applied",
  confirm: "Apply these changes to the original project?",
  adoption:
    "Only the selected revision will be applied. Changes stay unstaged. No commit or push. If the project or integration workspace has changed, the operation will stop.",
  adoptionFailed: "Cannot apply. Check the project revision, local edits and workspace.",
  round: (n: number) => n === 0 ? "Baseline" : `Round ${n}`,
  diffFailed: "Diff unavailable. Check the workspace.",
  diffLabel: "View diff",
  reading: "Loading diff",
  compare: "Independent candidates",
  integrate: "Isolated development and integration",
  rework: "Rework",
  isolated: "Agents edit a separate copy. The original folder stays untouched.",
  folderScope: "Agents work in a separate copy. Only adoption updates the original folder. Version control settings stay unchanged.",
  snapshot: "Workspace snapshot",
  snapshotScope: "Agents edit a separate copy that includes uncommitted changes and new files Git does not ignore. The original folder stays untouched.",
  snapshotAdoption: "Apply only agent changes relative to the snapshot. Your index stays intact. Changes to the same files will stop the operation. No commit or push.",
  snapshotFailed: "Check the original revision and affected files. The candidate remains in the isolated workspace.",
  approval: " Project tests run locally.",
  contributions: "Contributions",
  noChanges: "No changes",
  unverified: "Unverified",
  publish: "Push verified revision",
  sending: "Checking delivery target",
  draft: "Also open a draft PR on GitHub",
  sendWarning: "Send the verified Git commit and required history to this remote. Existing branches stay intact. No merge or release.",
  sendFailed: "Cannot confirm delivery. Check the remote, permissions and branch before retrying. The push may have succeeded.",
  ci: "Check CI and review status",
  ciFailed: "Unable to read PR status",
  sent: "Pushed",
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
