const ZH = {
  title: "局域网电脑", local: "本机", alias: "本机别名", enable: "开启局域网", disable: "停止局域网",
  intro: "在两台电脑上开启后，选择对方发起配对。附近设备能看到你的别名，只有你明确授权的电脑才能读取项目。",
  notice: "停止后将关闭发现与访问，保留配对和授权。再次开启时原授权恢复。",
  nearby: "附近电脑", empty: "暂未发现其他电脑。请检查对方是否开启，或输入对方页面上的地址。",
  noDiscovery: "自动发现不可用，请手动输入对方地址。", noAddress: "未找到可用的局域网 IPv4 地址。",
  manual: "对方地址（IPv4:端口）", pair: "请求访问", incoming: "申请读取本机项目", outgoing: "正在申请访问",
  verify: "请在两台电脑上核对完整配对码。仅在两边一致时确认。", seconds: "秒",
  choose: "选择一个本机项目", noProjects: "没有可共享的本机项目。请先添加项目。",
  scope: "共享此项目现有和后续会话的标题与运行状态。重新授权会替换原有范围。",
  messages: "允许读取每个会话最近 8 条用户和助手消息的正文节选，可能包含敏感信息",
  allow: "配对码一致，授权只读", trust: "配对码一致，保存电脑", reject: "拒绝", cancel: "取消",
  links: "我可连接的电脑", wait: "对方也需核对配对码并授权。", grants: "可以访问本机的电脑",
  revoke: "撤销授权", forget: "移除连接", open: "查看共享项目", refresh: "刷新项目", close: "关闭预览",
  visible: "附近可见", summary: "仅标题和状态", body: "含正文节选", read: "查看节选",
  preview: "只读快照，最多显示 50 个会话。刷新可查看最新状态。", noTasks: "暂无会话",
  user: "用户", assistant: "助手", running: "运行中", idle: "未运行", noMessages: "没有可显示的正文",
  loading: "正在处理", failed: "局域网操作失败，请确认后台服务已更新并重试。",
  errors: {
    Identity: "无法访问系统凭据库。请检查钥匙串或凭据服务是否可用。",
    Storage: "无法读取或保存本机数据。", Network: "无法连接。请确认两台电脑在同一网络，检查地址、防火墙和对方状态。",
    Invalid: "请检查别名或局域网地址和端口。", Denied: "身份或授权校验失败。请确认对方已授权，项目变更后需要重新配对。",
    Expired: "请求已过期，请重新配对。", Disabled: "请先开启局域网。", Busy: "请求过多，请稍后重试。",
  },
};
const EN: typeof ZH = {
  title: "LAN computers", local: "This computer", alias: "Computer alias", enable: "Enable LAN", disable: "Stop LAN",
  intro: "Enable LAN on both computers and request access. Nearby devices can see your alias. Only computers you approve can read a project.",
  notice: "Stopping disables discovery and access. Saved connections and grants resume when you enable LAN again.",
  nearby: "Nearby computers", empty: "No computers found. Check that LAN is enabled there or enter the address shown on the other computer.",
  noDiscovery: "Discovery unavailable. Enter the other computer’s address.", noAddress: "No local IPv4 address found.",
  manual: "Remote address (IPv4:port)", pair: "Request access", incoming: "wants to read a local project", outgoing: "Requesting access to",
  verify: "Compare the full code on both screens. Confirm only if they match.", seconds: "s",
  choose: "Choose a local project", noProjects: "Add a local project before sharing.",
  scope: "Share titles and activity of current and future conversations in this project. Approval replaces the previous grant.",
  messages: "Include excerpts from the last 8 user and assistant messages per conversation. These may contain sensitive information.",
  allow: "Codes match, grant read access", trust: "Codes match, save computer", reject: "Reject", cancel: "Cancel",
  links: "Saved connections", wait: "The other computer must also verify the code and grant access.", grants: "Access to this computer",
  revoke: "Revoke", forget: "Forget", open: "View shared project", refresh: "Refresh project", close: "Close preview",
  visible: "Nearby", summary: "Titles and activity only", body: "Includes excerpts", read: "Read excerpts",
  preview: "Read-only snapshot of up to 50 conversations. Refresh for changes.", noTasks: "No conversations",
  user: "User", assistant: "Assistant", running: "Running", idle: "Idle", noMessages: "No messages to display",
  loading: "Working", failed: "LAN action failed. Check that the background service is up to date and try again.",
  errors: {
    Identity: "Check that the system credential store is available.", Storage: "Could not read or save local data.",
    Network: "Connection failed. Check the local network, address, firewall and remote computer.",
    Invalid: "Check your alias or LAN address and port.", Denied: "Check the identity and grant on the other computer. Pair again if the project changed.",
    Expired: "Request expired. Pair again.", Disabled: "Enable LAN first.", Busy: "Too many requests. Try again later.",
  },
};
export type LanCopy = typeof ZH;
export function lanCopy(lang: string) {
  return lang === "zh-CN" || lang === "zh-TW" ? ZH : EN;
}
