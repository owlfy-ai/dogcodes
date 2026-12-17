// @vitest-environment jsdom
import {act} from 'react';
import {createRoot} from 'react-dom/client';
import {afterEach,beforeEach,expect,it,vi} from 'vitest';
import type {CoreClient,TimelineItem} from '@dogcodes/protocol';
import {ConversationContent} from './ConversationActivity';
import {AgentPending} from './AgentPending';
import {I18nProvider} from './i18n';
let host:HTMLDivElement,root:ReturnType<typeof createRoot>;
beforeEach(()=>{vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT',true);host=document.createElement('div');root=createRoot(host);});
afterEach(async()=>{await act(async()=>root.unmount());vi.unstubAllGlobals();});
const item=(id:string,kind:string,text:string,turnId='trn_new'):TimelineItem=>({attachments: [], itemId:id,taskId:'tsk_test',turnId:turnId as `trn_${string}`,kind,text,providerId:'kimi',sequence:1,occurredAt:'2026-09-15T00:00:00Z'});
const render=async(items:TimelineItem[],pending=true)=>act(async()=>root.render(<ConversationContent items={items} client={{} as CoreClient} activeTurnId="trn_new" pendingAgent={pending?{providerId:'kimi',turnId:'trn_new'}:undefined} renderAgent={id=><span data-agent={id}/>} onSubagent={()=>{}} renderEntry={i=><p key={i.itemId}>{i.text}</p>}/>));
it.each([['grok','Grok Build'],['codex','Codex'],['deepseek-harness','DeepSeek Harness']])('names the actual %s agent while connecting, then switches to responding',async(providerId,name)=>{
 await act(async()=>root.render(<ConversationContent items={[item('prompt','user_message','你好')]} client={{} as CoreClient} activeTurnId="trn_new" pendingAgent={{providerId,turnId:'trn_new',connecting:true}} renderEntry={i=><p key={i.itemId}>{i.text}</p>} onSubagent={()=>{}}/>));
 expect(host.querySelector('.agent-pending-label')?.textContent).toBe(`正在连接${name}`);
 expect(host.querySelector('[role="status"]')?.getAttribute('aria-label')).toBe(`正在连接${name}`);
 await act(async()=>root.render(<AgentPending providerId={providerId} connecting={false}/>));
 expect(host.querySelector('.agent-pending-label')?.textContent).toBe('正在响应');
});
it('updates the connection label when the language or executing agent changes',async()=>{
 await act(async()=>root.render(<I18nProvider language="en"><AgentPending providerId="grok" connecting/></I18nProvider>));
 expect(host.textContent).toBe('Connecting to Grok Build');
 await act(async()=>root.render(<I18nProvider language="zh-CN"><AgentPending providerId="deepseek-harness" connecting/></I18nProvider>));
 expect(host.textContent).toBe('正在连接DeepSeek Harness');
});
it('shows the executing agent while the new turn has no output, ignoring prior responses and empty/status events',async()=>{
 await render([item('old','assistant_message','上轮回答','trn_old'),item('prompt','user_message','你好'),item('empty','assistant_message',''),item('status','activity',JSON.stringify({type:'status',status:'running'}))]);
 expect(host.querySelector('.agent-pending [data-agent="kimi"]')).not.toBeNull();
 expect(host.querySelector('.agent-pending')?.getAttribute('role')).toBe('status');
 expect(host.querySelector('.agent-pending .activity-running .activity-text')?.textContent).toBe('正在响应');
});
it.each([
 ['assistant_message','你好'],
 ['activity',JSON.stringify({type:'message',text:'你好'})],

 ['activity',JSON.stringify({type:'tool',name:'Read',status:'running',input:{path:'a.ts'}})],
])('replaces loading with the first visible %s event',async(kind,text)=>{
 await render([item('prompt','user_message','你好')]);
 expect(host.querySelector('.agent-pending')).not.toBeNull();
 await render([item('prompt','user_message','你好'),{...item('reply',kind,text),providerId:null}]);
 expect(host.querySelector('.agent-pending')).toBeNull();
 expect(host.querySelectorAll('[data-agent]')).toHaveLength(1);
});
it('keeps a quiet running indicator when only thought events arrive', async () => {
 await render([item("prompt","user_message","你好"),item("reply","activity",JSON.stringify({type:"thought",status:"running",liveText:"private"}))]);
 expect(host.querySelector(".agent-pending")).not.toBeNull();
 expect(host.querySelector(".agent-pending .activity-text")?.textContent).toBe("正在思考");
 expect(host.textContent).not.toContain("private");
});
it("keeps one summary shimmering between calls without inserting a working row", async () => {
  const command = (id: string, status: string) => item(id, "activity", JSON.stringify({
    type: "tool", name: "Bash", status, input: { command: "pwd" },
  }));
  const thinking = item("thought", "activity", JSON.stringify({ type: "thought", status: "running" }));
  const commands = [command("a", "completed"), command("b", "completed")];
  await render([commands[0], command("b", "running")]);
  const heading = host.querySelector<HTMLButtonElement>(".tool-run-toggle.activity-running")!;
  expect(heading.textContent).toBe("正在运行 pwd");
  for (const items of [commands, [...commands, thinking], [...commands, thinking, command("c", "running")]]) {
    await render(items);
    expect(host.children).toHaveLength(1);
    expect(host.querySelector(".tool-run-toggle.activity-running")).toBe(heading);
    expect(host.querySelector(".loading-status")).toBeNull();
  }
  await render([...commands, thinking]);
  expect(heading.textContent).toBe("正在思考");
  expect(heading.getAttribute("aria-description")).toBe("正在工作");
  await act(async () => heading.click());
  expect(host.querySelector(".tool-run-list .activity-running")).toBeNull();
  await render([...commands, item("answer", "assistant_message", "正在检查结果")]);
  expect(heading.textContent).toBe("执行了 2 条命令");
  expect(heading.classList.contains("activity-running")).toBe(false);
  expect(heading.hasAttribute("aria-description")).toBe(false);
  expect(heading.getAttribute("aria-expanded")).toBe("true");
  await render([...commands, command("approval", "awaiting_approval")]);
  expect(host.querySelector(".tool-run-toggle.activity-running")).toBeNull();
  for (const status of ["failed", "cancelled", "interrupted"]) {
    await render([...commands, command("c", status)]);
    expect(host.querySelector(".activity-running")).toBeNull();
  }
  await render([...commands, thinking], false);
  expect(host.querySelector(".activity-running, .loading-status")).toBeNull();
});
it("uses the bottom inset only when a hidden thought has no summary to animate", async () => {
  const message = item("m", "assistant_message", "接下来检查测试。");
  const thinking = item("thought", "activity", JSON.stringify({ type: "thought", status: "running" }));
  await render([message, thinking]);
  expect(host.querySelector(".conversation-working.activity-running .activity-text")?.textContent).toBe("正在思考");
  await render([message, thinking], false);
  expect(host.querySelector(".conversation-working")).toBeNull();
});
it("keeps the badge above an initial plan and leaves scripts in the expanded details", async () => {
  const plan = item("plan", "activity", JSON.stringify({
    type: "plan", entries: [{ title: "写入配置", status: "in_progress" }],
  }));
  const call = item("cmd", "activity", JSON.stringify({
    type: "tool", name: "Bash", status: "running", input: { command: "cat <<EOF\nscript body\nEOF" },
  }));
  await render([plan]);
  const badge = host.querySelector(".response-agent-badge");
  expect(badge?.nextElementSibling?.className).toBe("agent-plan");
  await render([plan, call]);
  expect(host.querySelectorAll(".response-agent-badge")).toHaveLength(1);
  expect(host.querySelector(".response-agent-badge")).toBe(badge);
  const heading = host.querySelector<HTMLButtonElement>(".tool-run-toggle")!;
  expect(heading.textContent).toBe("正在运行 cat <<EOF…");
  expect(heading.querySelector("[data-tooltip]")?.getAttribute("data-tooltip")).not.toContain("script body");
  await act(async () => heading.click());
  expect(host.querySelector(".tool-run-list")?.textContent).toContain("script body");
  await render([plan, item("cmd", "activity", JSON.stringify({
    type: "tool", name: "Bash", status: "awaiting_approval", input: { command: "pwd" },
  }))]);
  expect(host.querySelector(".activity-running")).toBeNull();
});
it("shows the current plan step, tool description, command and thought in one live slot", async () => {
  const activity = (id: string, data: object) => item(id, "activity", JSON.stringify(data));
  const plan = activity("plan", { type: "plan", entries: [
    { title: "构建", status: "completed" }, { title: "验证布局", status: "in_progress" },
  ] });
  const base = [item("text", "assistant_message", "开始验证"), plan];
  const tool = (id: string, status: string, description?: string) =>
    activity(id, { type: "tool", name: "Bash", status, input: { command: "npm test", description } });
  const live = () => host.querySelector(".activity-running .activity-title");
  await render(base);
  expect(live()?.textContent).toBe("进行中：验证布局");
  await render([...base, tool("a", "running", "运行测试")]);
  const heading = host.querySelector<HTMLButtonElement>("[data-live-tools] .tool-run-toggle")!;
  expect(heading.textContent).toBe("进行中：运行测试");
  await render([...base, tool("a", "running"), tool("b", "completed")]);
  expect(heading.textContent).toBe("正在运行 npm test");
  const completed = [...base, tool("a", "completed"), tool("b", "completed")];
  await render(completed);
  expect(heading.textContent).toBe("进行中：验证布局");
  await render([...completed, activity("t", { type:"thought", status:"running", liveText:"private" })]);
  expect(heading.textContent).toBe("正在思考");
  expect(host.querySelectorAll(".activity-running")).toHaveLength(1);
  expect(host.querySelector(".conversation-working")).toBeNull();
  expect(host.textContent).not.toContain("private");
  await render(completed, false);
  expect(heading.textContent).toBe("执行了 2 条命令");
  expect(host.querySelector(".activity-running")).toBeNull();
});
it('removes loading when the run ends or waits for user interaction',async()=>{
 await render([item('prompt','user_message','你好')]);
 await render([item('prompt','user_message','你好')],false);
 expect(host.querySelector('.agent-pending')).toBeNull();
});
