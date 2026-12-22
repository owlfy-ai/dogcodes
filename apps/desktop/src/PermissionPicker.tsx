import { InlineError } from "./InlineError";
import { FloatingPopover } from "./FloatingPopover";
import { DropdownChevron } from "./DropdownChevron";
import { DropdownRefreshIcon } from "./DropdownRefreshIcon";
import { focusComposerInput } from "./composerFocus";
import { useEffect, useRef, useState } from "react";
import type { ActiveRunSummary, CoreClient, ExecutorRef, PermissionCatalog, TaskId } from "@dogcodes/protocol";
import "./permissions.css";
import { permissionPresentation, selectedModeId } from "./permissionPresentation";
import { permissionCatalogEntry, subscribePermissionCatalog } from "./permissionCatalogCache";
import { PermissionIcon } from "./PermissionIcon";
import { useI18n } from "./i18n";

export function PermissionPicker({client,executor,taskId,version,run,disabled,onChange}:{client:CoreClient;executor:ExecutorRef;taskId?:TaskId;version?:string|null;run?:ActiveRunSummary|null;disabled:boolean;onChange:(mode:string|null)=>void}) {
  const { t } = useI18n();
  const [catalog,setCatalog]=useState<PermissionCatalog|null>(null);
  const [selected,setSelected]=useState<string|null>(null);
  const [error,setError]=useState<"busy"|"unavailable"|null>(null);
  const [retry,setRetry]=useState(0);
  const force=useRef(false);
  const ownerRef=useRef("");
  const ownerClient=useRef<CoreClient|null>(null);
  const [catalogLoading,setCatalogLoading]=useState(false);
  const [open,setOpen]=useState(false);
  const host=useRef<HTMLDivElement>(null);
  const change=useRef(onChange); change.current=onChange;
  const key=`dogcodes.permissions:${taskId}:${executor.providerId}:${executor.installationId}`;
  const blocked=disabled || Boolean(run);
  useEffect(()=> {
    const entry=permissionCatalogEntry(client,executor,taskId,version);
    return subscribePermissionCatalog(client, changed=>{ if(!changed||changed===entry.key)setRetry(n=>n+1); });
  },[client,key,version]);
  useEffect(()=>{
    if(disabled) return;
    let live=true;
    const owner=JSON.stringify([key,version,run?.runId]);
    if(ownerRef.current!==owner||ownerClient.current!==client){
      ownerRef.current=owner;ownerClient.current=client;setCatalog(null);setSelected(null);setOpen(false);change.current(null);
    }
    setError(null);
    if (!client.permissionCatalog) { setCatalog({ modes: [], defaultModeId: null }); return; }
    const entry=permissionCatalogEntry(client,executor,taskId,version);
    const apply=(value:PermissionCatalog)=>{
      if (!live) return;
      let stored:string|null=null;try{stored=localStorage.getItem(key);}catch{/* storage may be unavailable */}
      const mode=selectedModeId(executor.providerId,value,stored);
      setCatalog(value);setSelected(mode);change.current(mode);
    };
    const cached=entry.peek();
    if(cached){
      if(entry.isDirty()){setCatalog(cached);setSelected(null);change.current(null);}
      else apply(cached);
    }
    const refresh=force.current;force.current=false;
    if(!refresh && cached && !entry.needsRead()){setCatalogLoading(false);return;}
    setCatalogLoading(true);
    entry.get(refresh).then(value=>{
      if(live){apply(value);setCatalogLoading(false);}
    }).catch(cause=>{if(live){setCatalogLoading(false);setError(String(cause).includes("空闲") ? "busy" : "unavailable");}});
    return ()=>{live=false;};
  },[client,key,version,retry,disabled,run?.runId]);
  useEffect(()=>{
    if(!open)return;
    host.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
    const click=(event:PointerEvent)=>{if(!host.current?.contains(event.target as Node))setOpen(false);};
    const escape=(event:KeyboardEvent)=>{if(event.key==="Escape"){setOpen(false);host.current?.querySelector<HTMLButtonElement>("button")?.focus();}};
    document.addEventListener("pointerdown",click);document.addEventListener("keydown",escape);
    return()=>{document.removeEventListener("pointerdown",click);document.removeEventListener("keydown",escape);};
  },[open]);
  useEffect(()=>{if(disabled||catalog&&!catalog.modes.length&&!error)setOpen(false);},[disabled,catalog,error]);
  const select=(mode:string)=>{
    if(blocked)return;
    try{localStorage.setItem(key,mode);}catch{/* Selection remains valid without storage. */}
    setSelected(mode);change.current(mode);setOpen(false);
    if (!focusComposerInput(host.current)) host.current?.querySelector<HTMLButtonElement>("button")?.focus();
  };
  // Present at render time so labels follow the current UI language.
  const modes=catalog?catalog.modes.map(item => permissionPresentation(executor.providerId, item)):[];
  const current=modes.find(m=>m.id===(run ? run.permissionMode : selected));
  const currentLabel = current?.label??t(error?error==="busy"?"permissionPicker.agentBusy":"permissionPicker.unavailable":catalog?"permissionPicker.defaultPermission":"permissionPicker.settings");
  // With nothing to choose, the trigger only reports the default policy instead of opening an empty menu.
  const fixed=Boolean(catalog && !catalog.modes.length && !error);
  const currentSummary=t("permissionPicker.currentTooltip", { label: currentLabel });
  return <div className="permission-picker" data-provider={executor.providerId} ref={host}>
    <button type="button" className="permission-trigger" disabled={blocked} aria-disabled={fixed||undefined} data-fixed={fixed||undefined}
      data-tooltip={run?t("permissionPicker.runningUnsupported"):fixed?t("permissionPicker.fixedTooltip"):current?.description?`${currentSummary}\n${current.description}`:currentSummary}
      aria-label={currentSummary} aria-expanded={fixed?undefined:open} aria-haspopup={fixed?undefined:"menu"} onClick={()=>{if(!fixed)setOpen(!open);}}>
      <PermissionIcon providerId={executor.providerId} mode={current} /> <span className="composer-control-label">{currentLabel}</span> {!fixed&&<DropdownChevron />}
    </button>
    {open&&<FloatingPopover className="permission-menu" role="menu" aria-label={t("permissionPicker.title")} onKeyDown={event=>{
      if(!["ArrowDown","ArrowUp","Home","End"].includes(event.key))return;
      event.preventDefault();
      const items=Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]:not(:disabled)'));
      const index=items.indexOf(document.activeElement as HTMLButtonElement);
      const next=event.key==="Home"?0:event.key==="End"?items.length-1:(index+(event.key==="ArrowUp"?-1:1)+items.length)%items.length;
      items[next]?.focus();
    }}>
      <div className="permission-menu-header"><span>{t("permissionPicker.title")}</span><button type="button" disabled={catalogLoading||blocked} aria-busy={catalogLoading} aria-label={t(catalogLoading?"permissionPicker.loading":"activity.refresh")} data-tooltip={t(catalogLoading?"permissionPicker.loading":"activity.refresh")} onClick={()=>{force.current=true;setRetry(n=>n+1);}}><DropdownRefreshIcon refreshing={catalogLoading} /></button></div>
      {error&&<InlineError className="permission-error" onRetry={()=>{force.current=true;setRetry(n=>n+1);}}>{t(error==="busy"?"permissionPicker.busyError":"permissionPicker.loadError")}</InlineError>}
      {catalog&&(!modes.length?<div className="permission-empty">{t("permissionPicker.noModes")}</div>:modes.map(mode=><button type="button" role="menuitemradio" disabled={blocked||mode.unverified} aria-checked={selected===mode.id} key={mode.id} onClick={()=>select(mode.id)}><PermissionIcon providerId={executor.providerId} mode={mode} /><span><strong>{mode.label}</strong>{mode.description&&<small>{mode.description}</small>}</span><span aria-hidden="true">{selected===mode.id?"✓":""}</span></button>))}
      <div className="permission-hint">{t("permissionPicker.appliesNextTurn")}</div>
    </FloatingPopover>}
  </div>;
}
