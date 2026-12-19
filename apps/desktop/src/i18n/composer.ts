import { getGlobalResolvedLanguage } from "./index";

function tr(zh: string, tw: string, en: string) {
  const lang = getGlobalResolvedLanguage();
  return lang === "zh-CN" ? zh : lang === "zh-TW" ? tw : en;
}
export const commands = () => ({
  new: tr("新建会话", "新增對話", "New chat"),
  agent: tr("切换 Agent", "切換 Agent", "Switch Agent"),
  model: tr("选择模型与思考等级", "選擇模型與思考等級", "Choose model and effort"),
  usage: tr("查看 Agent 额度", "檢視 Agent 額度", "View Agent usage"),
  diff: tr("查看项目变更", "檢視專案變更", "View project changes"),
  run: tr("选择项目运行命令", "選擇專案執行指令", "Choose a project command"),
  review: tr("邀请 Agent 独立审查当前变更", "邀請 Agent 獨立審查目前變更", "Review changes independently"),
  fork: tr("从指定轮次创建会话分支", "從指定回合建立對話分支", "Fork from a turn"),
  side: tr("在旁支提问", "在分支提問", "Ask in a side conversation"),
  btw: tr("在旁支提问", "在分支提問", "Ask in a side conversation"),
  commit: tr("预览 Git 提交", "預覽 Git 提交", "Preview Git commit"),
  terminal: tr("打开终端", "開啟終端機", "Open terminal"),
  browser: tr("打开浏览器", "開啟瀏覽器", "Open browser"),
  phone: tr("打开手机或模拟器", "開啟手機或模擬器", "Open phone or simulator"),
  handoff: tr("交接当前任务并切换执行者", "交接目前任務並切換執行者", "Hand off this task to another Agent"),
  compare: tr("多个 Agent 独立分析同一版本", "多個 Agent 獨立分析同一版本", "Compare independent analyses"),
  test: tr("选择测试命令", "選擇測試指令", "Choose a test"),
  verify: tr("逐项验收并记录证据", "逐項驗收並記錄證據", "Verify requirements and record evidence"),
  fix: tr("从审查或运行错误生成修复请求", "從審查或執行錯誤產生修復請求", "Prepare a fix from a review or error"),
  compact: tr("压缩当前会话上下文", "壓縮目前對話內容", "Compact conversation context"),
  skills: tr("搜索和管理技能", "搜尋及管理技能", "Browse and manage skills"),
  memory: tr("管理项目记忆", "管理專案記憶", "Manage project memory"),
});
export type Command = keyof ReturnType<typeof commands>;
export type Panel = "changes" | "run" | "terminal" | "phone" | "browser" | "files" | "commit";
export const group = () => ({
  command: tr("命令", "指令", "Commands"),
  file: tr("文件与目录", "檔案與目錄", "Files and folders"),
  context: tr("当前项目", "目前專案", "Current project"),
  project: tr("项目", "專案", "Projects"),
  agent: "Agents",
  bot: "Bots",
  history: tr("历史会话", "歷史對話", "Chat history"),
  message: tr("消息", "訊息", "Messages"),
  machine: tr("局域网电脑", "區域網路電腦", "LAN computers"),
  skill: tr("技能", "技能", "Skills"),
});
export const unavailable = () =>
  tr(
    "资源不可用或权限已变化，请重新选择。",
    "資源無法使用或權限已變更，請重新選擇。",
    "Resource unavailable or access changed. Select it again."
  );
export const changes = () => tr("当前变更", "目前變更", "Current changes");
export const issue = () => tr("最近运行错误", "最近執行錯誤", "Latest run error");
export const findings = () => tr("审查结果", "審查結果", "Review results");
export const cancel = () => tr("取消", "取消", "Cancel");
export const choose = () => tr("重新选择", "重新選擇", "Choose again");
export const phrase = {
  oneTarget: () =>
    tr(
      "一次只能指定一个执行者。多 Agent 分析请使用 /compare。",
      "一次只能指定一個執行者。多 Agent 分析請使用 /compare。",
      "Choose one recipient. Use /compare for multiple analysts."
    ),
  directQuestion: () => tr("请在引用后输入要发送的内容。", "請在引用後輸入要傳送的內容。", "Add a message after the mention."),
  remoteChat: () => tr("在此项目执行，回复到当前会话", "在此專案執行，回覆到目前對話", "Run in this project and reply here"),
  updatePeer: () => tr("请更新对方电脑上的 DogCodes 并重启，再使用跨机提问。", "請更新對方電腦上的 DogCodes 並重新啟動，再使用跨機提問。", "Update and restart DogCodes on the other computer to ask questions here."),
  machineChat: () => tr("询问这台电脑，无需项目，回复到当前会话", "詢問這台電腦，無需專案，回覆到目前對話", "Ask this computer without a project and reply here"),
  remoteBot: () => tr("询问远端 Bot，单独回答，不派发任务", "詢問遠端 Bot，單獨回答，不派發任務", "Ask this remote bot a standalone question without starting tasks"),
  contacting: () => tr("正在联系对方电脑", "正在聯絡對方電腦", "Contacting the remote computer"),
  remoteRunning: () => tr("正在对方电脑执行", "正在對方電腦執行", "Running on the remote computer"),
  remoteStop: () => tr("停止远端任务", "停止遠端任務", "Stop remote task"),
  machineOnly: () => tr("请直接向电脑提问。使用项目命令时请选择具体项目。", "請直接向電腦提問。使用專案命令時請選擇具體專案。", "Ask the computer directly. Select a project for project commands."),
  remoteOnly: () =>
    tr(
      "跨机提问只发送正文。请移除其他引用和附件，或在目标项目中发起会话。",
      "跨機提問只傳送正文。請移除其他引用和附件，或在目標專案中發起對話。",
      "Remote questions send only your message. Remove other references and attachments or open the target project."
    ),
  unsupportedAttachments: () =>
    tr("此操作不支持附件，请先移除附件。", "此操作不支援附件，請先移除附件。", "Remove attachments before using this action."),
  unsupportedFile: () =>
    tr("无法引用二进制文件，请改用附件。", "無法引用二進位檔案，請改用附件。", "Use an attachment for binary files."),
  emptyHistory: () => tr("这段会话暂无可引用的消息。", "這段對話暫無可引用的訊息。", "This chat has no messages to reference."),
  references: () => tr("引用资料", "引用資料", "Referenced context"),
  selectFromMenu: () =>
    tr(
      "请从 @ 菜单选择目标，避免发错电脑或执行者。",
      "請從 @ 選單選擇目標，避免傳錯電腦或執行者。",
      "Choose the destination from the @ menu to verify the computer and agent."
    ),
  noAnalyst: () =>
    tr(
      "目标电脑没有可用的只读分析执行者。",
      "目標電腦沒有可用的唯讀分析執行者。",
      "No read-only analyst is available on this computer."
    ),
  askQuestion: () => tr("请在命令后输入问题。", "請在指令後輸入問題。", "Enter a question after the command."),
  previousEvidence: () => tr("历史验收记录", "歷史驗收紀錄", "Previous checks"),
  changed: () => tr("项目变更已更新，请重新验证。", "專案變更已更新，請重新驗證。", "The project has changed. Verify again."),
  followUp: () => tr("追问", "追問", "Follow up"),
  compareResults: () => tr("对比结果", "比較結果", "Compare results"),
  approachingLimit: () => tr("内容过长，请缩短后发送。", "內容過長，請縮短後傳送。", "Shorten the message before sending."),
  viewReply: () => tr("查看回复", "檢視回覆", "View reply"),
  dismissCard: () => tr("移除卡片", "移除卡片", "Dismiss card"),
  insertInDraft: () => tr("插入草稿", "插入草稿", "Insert in draft"),
  insertReference: () => tr("插入引用", "插入引用", "Insert reference"),
  refresh: () => tr("刷新", "重新整理", "Refresh"),
  confirmDeletion: () => tr("确认删除", "確認刪除", "Confirm deletion"),
  delete: () => tr("删除", "刪除", "Delete"),
  save: () => tr("保存", "儲存", "Save"),
  noMatchingSkillMd: () => tr("未发现匹配的 SKILL.md", "找不到符合的 SKILL.md", "No matching SKILL.md"),
  enable: () => tr("启用", "啟用", "Enable"),
  localNotes: () =>
    tr("仅保存在本机，按远程项目区分。", "只儲存在本機，依遠端專案區分。", "Stored locally for this remote project."),
  new: () => tr("新增", "新增", "New"),
  loading: () => tr("正在读取…", "正在讀取…", "Loading…"),
  unverified: () => tr("待验证", "待驗證", "Unverified"),
  manuallyVerified: () => tr("人工确认通过", "人工確認通過", "Manually verified"),
  failed: () => tr("未通过", "未通過", "Failed"),
  saveAndInsertInDraft: () => tr("保存并插入草稿", "儲存並插入草稿", "Save and insert in draft"),
  requirement: () => tr("需求", "需求", "Requirement"),
  method: () => tr("验证方式", "驗證方式", "Method"),
  evidence: () => tr("验证证据", "驗證證據", "Evidence"),
  importFailure: () => tr("导入运行错误", "匯入執行錯誤", "Import failure"),
  truncated: () => tr("已截断", "已截斷", "truncated"),
  noFailedRunAvailable: () => tr("没有可用的失败记录", "沒有可用的失敗記錄", "No failed run available"),
  noChanges: () => tr("没有变更", "沒有變更", "No changes"),
  noReviewResults: () => tr("暂无审查结果", "暫無審查結果", "No review results"),
  suggestions: () => tr("输入建议", "輸入建議", "Suggestions"),
  searching: () => tr("正在搜索…", "正在搜尋…", "Searching…"),
  noMatches: () => tr("无匹配项", "無符合項目", "No matches"),
  startTargetChat: () => tr("请先在目标项目创建会话", "請先在目標專案建立對話", "Start a chat in the target project first"),
  noChangesToReview: () => tr("没有待审查的变更", "沒有待審查的變更", "No changes to review"),
  dispatchUnconfirmed: () => tr("尚未确认派发", "派發尚未確認", "Dispatch unconfirmed"),
  close: () => tr("关闭", "關閉", "Close"),
  stop: () => tr("停止", "停止", "Stop"),
  checkAndRetry: () => tr("核实并重试", "核對並重試", "Check and retry"),
  newChatWithSummary: () => tr("以摘要新建会话", "以摘要新增對話", "New chat with summary"),
  remoteScope: () =>
    tr(
      "跨机复核只接收目标电脑的项目和 Agent。请移除其他引用。",
      "跨機複核只接受目標電腦的專案與 Agent。請移除其他引用。",
      "Only select the target computer's project and agents for remote review."
    ),
  chatExcerpts: () => tr("会话摘录", "對話摘錄", "Chat excerpts"),
  noFixEvidence: () => tr("没有可用的审查或失败记录", "沒有可用的審查或失敗記錄", "No review or failed run available"),
  fixPrompt: () =>
    tr(
      "请核实并修复以下问题，再执行相关验证。",
      "請核實並修復下列問題，再執行相關驗證。",
      "Verify and fix these issues, then run relevant checks."
    ),
  handoffPrompt: () =>
    tr(
      "请接手以下任务，先核实当前进度和待办。",
      "請接手下列工作，先核實進度及待辦。",
      "Continue this task after verifying progress and outstanding work."
    ),
  isolatedAnalysis: () =>
    tr(
      "独立只读分析，不改变主会话的执行者。",
      "獨立唯讀分析，不變更主對話的執行者。",
      "Isolated read-only analysis. The main agent stays unchanged."
    ),
  compareChoice: () => tr("请选择至少两个不同的 Agent", "請選擇至少兩個不同的 Agent", "Select at least two distinct agents"),
  remove: () => tr("移除", "移除", "Remove"),
  openChat: () => tr("打开会话", "開啟對話", "Open chat"),
  openSource: () => tr("查看来源", "檢視來源", "Open source"),
  testsOnly: () => tr("仅显示测试", "只顯示測試", "Tests only"),
  noTestsFoundReanalyzeProjectCommands: () =>
    tr(
      "没有匹配的测试，可重新分析项目命令。",
      "沒有符合的測試，可重新分析專案指令。",
      "No tests found. Reanalyze project commands."
    ),
  showAll: () => tr("显示全部", "顯示全部", "Show all"),
};
