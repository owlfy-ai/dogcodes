const ZH = {
  title: "局域网电脑", local: "本机", alias: "本机显示名称", enable: "开启局域网", disable: "停止局域网",
  intro: "在两台电脑上开启后，向对方请求连接。对方同意后，共享项目会自动出现在你的项目列表中。附近设备可以看到你的电脑名称。",
  notice: "停止后将关闭发现与访问，保留配对和授权。再次开启时原授权恢复。",
  nearby: "附近电脑", empty: "暂未发现其他电脑。请检查对方是否开启，或输入对方页面上的地址。",
  noDiscovery: "自动发现不可用，请手动输入对方地址。", noAddress: "未找到可用的局域网 IPv4 地址。",
  manual: "对方地址（IPv4:端口）", pair: "请求连接", incoming: "请求连接这台电脑", outgoing: "等待对方同意 ·",
  verify: "核对码", seconds: "秒",
  all: "全部本机项目", shareAll: "改为共享全部项目（不含正文）", noProjects: "这台电脑还没有本机项目。", readOnly: "只读",
  scope: "请核对两台电脑上的号码。同意后，对方可查看本机当前和新增项目的名称、会话标题与运行状态，不含正文。",
  messages: "允许读取每个会话最近 8 条用户和助手消息的正文节选，可能包含敏感信息",
  allow: "同意连接", reject: "拒绝", cancel: "取消",
  links: "我可连接的电脑", wait: "共享项目也会显示在侧边栏，可按项目名或电脑名搜索。", grants: "可以访问本机的电脑",
  revoke: "撤销授权", forget: "移除连接", refresh: "刷新项目", close: "收起节选",
  visible: "附近可见", read: "查看节选",
  preview: "只读快照，最多显示 50 个会话。刷新可查看最新状态。", noTasks: "暂无会话",
  user: "用户", assistant: "助手", running: "运行中", idle: "未运行", noMessages: "没有可显示的正文",
  loading: "正在处理", failed: "局域网操作失败，请确认后台服务已更新并重试。",
  errors: {
    Identity: "无法访问系统凭据库。请检查钥匙串或凭据服务是否可用。",
    Storage: "无法读取或保存本机数据。", Network: "无法连接。请确认两台电脑在同一网络，检查地址、防火墙和对方状态。",
    Invalid: "请检查别名或局域网地址和端口。", Denied: "无法读取项目，请检查对方是否已授权、项目是否存在，以及两台电脑是否运行相同版本。",
    Rejected: "对方已拒绝连接或请求已失效。", Expired: "请求已过期，请重新连接。", Disabled: "请先开启局域网。", Busy: "请求过多，请稍后重试。",
  },
};
const EN: typeof ZH = {
  title: "LAN computers", local: "This computer", alias: "Computer display name", enable: "Enable LAN", disable: "Stop LAN",
  intro: "Enable LAN on both computers and request a connection. Shared projects appear in your project list after approval. Nearby devices can see your computer name.",
  notice: "Stopping disables discovery and access. Saved connections and grants resume when you enable LAN again.",
  nearby: "Nearby computers", empty: "No computers found. Check that LAN is enabled there or enter the address shown on the other computer.",
  noDiscovery: "Discovery unavailable. Enter the other computer’s address.", noAddress: "No local IPv4 address found.",
  manual: "Remote address (IPv4:port)", pair: "Connect", incoming: "wants to connect", outgoing: "Waiting for approval from",
  verify: "Verification code", seconds: "s",
  all: "All local projects", shareAll: "Share all projects without messages", noProjects: "No local projects on this computer.", readOnly: "Read only",
  scope: "Compare the codes on both screens. Approval shares names, conversation titles and activity for all current and future local projects. Message content stays private.",
  messages: "Include excerpts from the last 8 user and assistant messages per conversation. These may contain sensitive information.",
  allow: "Allow connection", reject: "Reject", cancel: "Cancel",
  links: "Saved connections", wait: "Shared projects also appear in the sidebar. Search by project or computer name.", grants: "Access to this computer",
  revoke: "Revoke", forget: "Forget", refresh: "Refresh project", close: "Hide excerpts",
  visible: "Nearby", read: "Read excerpts",
  preview: "Read-only snapshot of up to 50 conversations. Refresh for changes.", noTasks: "No conversations",
  user: "User", assistant: "Assistant", running: "Running", idle: "Idle", noMessages: "No messages to display",
  loading: "Working", failed: "LAN action failed. Check that the background service is up to date and try again.",
  errors: {
    Identity: "Check that the system credential store is available.", Storage: "Could not read or save local data.",
    Network: "Connection failed. Check the local network, address, firewall and remote computer.",
    Invalid: "Check your alias or LAN address and port.", Denied: "Check the grant, the shared project and the app version on both computers.",
    Rejected: "Connection declined or request expired.", Expired: "Request expired. Try connecting again.", Disabled: "Enable LAN first.", Busy: "Too many requests. Try again later.",
  },
};
export type LanCopy = typeof ZH;
export function lanCopy(lang: string) {
  return lang === "zh-CN" || lang === "zh-TW" ? ZH : EN;
}
