// @vitest-environment jsdom
import {act} from "react";
import {createRoot, type Root} from "react-dom/client";
import {afterEach,beforeEach,expect,it,vi} from "vitest";
import {PermissionPicker} from "./PermissionPicker";
import {invalidatePermissionCatalogs} from "./permissionCatalogCache";
import type {ActiveRunSummary,CoreClient,PermissionCatalog} from "@dogcodes/protocol";
let host:HTMLDivElement,root:Root;
beforeEach(()=>{vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT",true);localStorage.clear();host=document.createElement("div");document.body.append(host);root=createRoot(host);});
afterEach(async()=>{await act(async()=>root.unmount());host.remove();vi.unstubAllGlobals();});
const executor={providerId:"claude",installationId:"ins_a"} as const;
const catalog:PermissionCatalog={defaultModeId:"default",modes:[{id:"default",label:"默认",description:"询问",dangerous:false},{id:"bypass",label:"跳过权限检查",description:"允许所有工具",dangerous:true}]};
it("selects the actual provider policy and scopes persistence to this task",async()=>{
 const change=vi.fn();const client={permissionCatalog:vi.fn(async()=>catalog)} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
 await act(async()=>host.querySelector<HTMLButtonElement>("button")!.click());
 const options=host.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]');
 expect(options[0].getAttribute("aria-checked")).toBe("true");
 await act(async()=>options[1].click());
 expect(change).toHaveBeenLastCalledWith("bypass");expect(host.querySelector('[role="menu"]')).toBeNull();
 expect(localStorage.getItem("dogcodes.permissions:tsk_a:claude:ins_a")).toBe("bypass");
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_b" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
});
it("discards stale stored policies and never guesses a policy after a read error",async()=>{
 localStorage.setItem("dogcodes.permissions:tsk_a:claude:ins_a","removed-mode");
 const change=vi.fn();const client={permissionCatalog:vi.fn(async()=>catalog)} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
 const failed={permissionCatalog:vi.fn(async()=>{throw Error("offline");})} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={failed} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith(null);expect(host.textContent).toContain("权限策略不可用");
});
it("moves ZCode's saved auto choice to guarded instead of the bypass default",async()=>{
 localStorage.setItem("dogcodes.permissions:tsk_a:zcode:ins_a","auto");
 const mode=(id:string,dangerous=false)=>({id,label:id,description:"",dangerous});
 const change=vi.fn();const client={permissionCatalog:vi.fn(async()=>({defaultModeId:"yolo",modes:[mode("build"),mode("guarded"),mode("yolo",true)]}))} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={{providerId:"zcode",installationId:"ins_a"}} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("guarded");expect(host.textContent).toContain("自动判断");
});
it("asks again when a saved mode disappeared, instead of taking a default that skips approvals",async()=>{
 localStorage.setItem("dogcodes.permissions:tsk_a:claude:ins_a","auto");
 const mode=(id:string,dangerous=false)=>({id,label:id,description:"",dangerous});
 const change=vi.fn();const client={permissionCatalog:vi.fn(async()=>({defaultModeId:"bypassPermissions",modes:[mode("plan"),mode("default"),mode("bypassPermissions",true)]}))} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
});
it("shows a mode the agent added but does not let it be selected",async()=>{
 localStorage.setItem("dogcodes.permissions:tsk_a:claude:ins_a","turbo");
 const change=vi.fn();const client={permissionCatalog:vi.fn(async()=>({...catalog,modes:[...catalog.modes,{id:"turbo",label:"turbo",description:"",dangerous:false,unverified:true}]}))} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
 await act(async()=>host.querySelector<HTMLButtonElement>("button")!.click());
 const added=[...host.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]')].at(-1)!;
 expect(added.disabled).toBe(true);expect(added.textContent).toContain("turbo");expect(added.textContent).toContain("未确认");
});
it("shows a fixed default policy without an empty menu when nothing can be chosen",async()=>{
 const client={permissionCatalog:vi.fn(async()=>({defaultModeId:null,modes:[]}))} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={()=>{}}/>));
 const trigger=host.querySelector<HTMLButtonElement>("button")!;
 expect(trigger.getAttribute("aria-disabled")).toBe("true");expect(trigger.hasAttribute("aria-haspopup")).toBe(false);
 expect(trigger.dataset.tooltip).toContain("未提供可切换的权限策略");
 await act(async()=>trigger.click());
 expect(host.querySelector('[role="menu"]')).toBeNull();
});
it("prevents changing policy while a turn is running",async()=>{
 const client={permissionCatalog:vi.fn(async()=>catalog)} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled onChange={()=>{}}/>));
 expect(host.querySelector<HTMLButtonElement>("button")!.disabled).toBe(true);
 const run:ActiveRunSummary={runId:"run_current",turnId:"trn_current",executor,state:"waiting_for_approval",startedAt:""};
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" run={run} disabled={false} onChange={()=>{}}/>));
 expect(host.querySelector<HTMLButtonElement>("button")!.disabled).toBe(true);
});

it("keeps usable options visible when a manual refresh fails",async()=>{
 let fail!:(error:Error)=>void;
 const read=vi.fn().mockResolvedValueOnce(catalog).mockImplementation(()=>new Promise((_,reject)=>{fail=reject;}));
 const client={permissionCatalog:read} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={()=>{}}/>));
 await act(async()=>host.querySelector<HTMLButtonElement>("button")!.click());
 await act(async()=>host.querySelector<HTMLButtonElement>('[aria-label="刷新"]')!.click());
 expect(host.querySelector('.permission-menu-header button')?.getAttribute("aria-busy")).toBe("true");
 expect(host.querySelector('.loading-status')).toBeNull();
 expect(host.querySelectorAll('[role="menuitemradio"]').length).toBe(2);
 expect(read).toHaveBeenLastCalledWith(executor,undefined,true);
 await act(async()=>fail(Error("offline")));
 expect(host.querySelector('.permission-menu-header button')?.getAttribute("aria-busy")).toBe("false");
 expect(host.querySelector('[role="alert"]')).not.toBeNull();
 expect(host.querySelectorAll('[role="menuitemradio"]').length).toBe(2);
});

it("does not carry an invalidated cached default policy into the next turn",async()=>{
 let finish!:(value:PermissionCatalog)=>void;
 const read=vi.fn().mockResolvedValueOnce({...catalog,defaultModeId:"bypass"}).mockImplementation(()=>new Promise(resolve=>{finish=resolve;}));
 const client={permissionCatalog:read} as unknown as CoreClient;const change=vi.fn();
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("bypass");
 await act(async()=>invalidatePermissionCatalogs(client));expect(change).toHaveBeenLastCalledWith(null);
 await act(async()=>finish(catalog));expect(change).toHaveBeenLastCalledWith("default");
 expect(read).toHaveBeenCalledTimes(2);
});
it.each([
 ["codex","full-access",true],["codebuddy","fullAccess",true],["claude","bypassPermissions",true],
 ["grok","always-approve",true],["kimi","auto",true],["new-agent","default",true],["claude","default",false],["codex","default",false],
])("shows %s %s like any other mode",async(providerId,id,dangerous)=>{
 const modes=[{id,label:id,description:"",dangerous}];
 const client={permissionCatalog:vi.fn(async()=>({defaultModeId:id,modes}))} as unknown as CoreClient;
 await act(async()=>root.render(<PermissionPicker client={client} executor={{providerId,installationId:"ins_a"}} taskId="tsk_a" disabled={false} onChange={()=>{}}/>));
 const trigger=host.querySelector<HTMLButtonElement>("button")!;
 expect(trigger.className).toBe("permission-trigger");
 await act(async()=>trigger.click());
 expect(host.querySelector('[role="menuitemradio"]')!.className).toBe("");
});
it("selects the catalog default, which the core sets to the most permissive mode, unless this task chose another",async()=>{
 const client={permissionCatalog:vi.fn(async()=>({...catalog,defaultModeId:"bypass"}))} as unknown as CoreClient;const change=vi.fn();
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("bypass");
 await act(async()=>root.render(<></>));
 localStorage.setItem("dogcodes.permissions:tsk_b:claude:ins_a","default");
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_b" disabled={false} onChange={change}/>));
 expect(change).toHaveBeenLastCalledWith("default");
});
it("says which policy is in force to assistive technology and in its tooltip",async()=>{
 const client={permissionCatalog:vi.fn(async()=>catalog)} as unknown as CoreClient;
 localStorage.setItem("dogcodes.permissions:tsk_a:claude:ins_a","bypass");
 await act(async()=>root.render(<PermissionPicker client={client} executor={{providerId:"claude",installationId:"ins_a"}} taskId="tsk_a" disabled={false} onChange={()=>{}}/>));
 const trigger=host.querySelector<HTMLButtonElement>("button")!;
 expect(trigger.getAttribute("aria-label")).toContain("权限策略");
 expect(trigger.getAttribute("aria-label")).toContain(trigger.querySelector(".composer-control-label")!.textContent!);
 expect(trigger.dataset.tooltip!.split("\n")).toHaveLength(2);
});

it("shows the active turn's actual permission without overwriting the next-turn preference", async () => {
 const client={permissionCatalog:vi.fn(async()=>catalog)} as unknown as CoreClient;
 const key="dogcodes.permissions:tsk_a:claude:ins_a";
 localStorage.setItem(key,"bypass");
 const run:ActiveRunSummary={executor,runId:"run_1",turnId:"trn_1",state:"running",startedAt:"2026-12-15T00:00:00Z",permissionMode:"default"};
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" run={run} disabled={false} onChange={vi.fn()}/>));
 expect(host.querySelector(".permission-trigger")?.textContent).toContain("操作前确认");
 expect(localStorage.getItem(key)).toBe("bypass");
 await act(async()=>root.render(<PermissionPicker client={client} executor={executor} taskId="tsk_a" run={{...run,permissionMode:undefined}} disabled={false} onChange={vi.fn()}/>));
 expect(host.querySelector(".permission-trigger")?.textContent).not.toContain("完全访问");
});
