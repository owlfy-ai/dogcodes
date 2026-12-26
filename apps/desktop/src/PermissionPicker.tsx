import { InlineError } from "./InlineError";
import { DropdownRefreshIcon } from "./DropdownRefreshIcon";
import { useEffect, useRef, useState } from "react";
import type { ActiveRunSummary, CoreClient, ExecutorRef, PermissionCatalog, TaskId } from "@dogcodes/protocol";
import { permissionPresentation, selectedModeId } from "./permissionPresentation";
import { permissionCatalogEntry, subscribePermissionCatalog } from "./permissionCatalogCache";
import { PermissionMenu } from "./PermissionMenu";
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
  useEffect(()=>{if(disabled||catalog&&!catalog.modes.length&&!error)setOpen(false);},[disabled,catalog,error]);
  const select=(mode:string)=>{
    if(blocked)return;
    try{localStorage.setItem(key,mode);}catch{/* Selection remains valid without storage. */}
    setSelected(mode);change.current(mode);
  };
  // Present at render time so labels follow the current UI language.
  const modes=catalog?catalog.modes.map(item => permissionPresentation(executor.providerId, item)):[];
  const current=modes.find(m=>m.id===(run ? run.permissionMode : selected));
  const currentLabel = current?.label??t(error?error==="busy"?"permissionPicker.agentBusy":"permissionPicker.unavailable":catalog?"permissionPicker.defaultPermission":"permissionPicker.settings");
  // With nothing to choose, the trigger only reports the default policy instead of opening an empty menu.
  const fixed=Boolean(catalog && !catalog.modes.length && !error);
  const currentSummary=t("permissionPicker.currentTooltip", { label: currentLabel });
  return <PermissionMenu providerId={executor.providerId} title={t("permissionPicker.title")} label={currentLabel} summary={currentSummary}
    tooltip={run?t("permissionPicker.runningUnsupported"):fixed?t("permissionPicker.fixedTooltip"):current?.description?`${currentSummary}\n${current.description}`:currentSummary}
    mode={current} modes={modes} selected={selected} open={open} setOpen={setOpen} disabled={blocked} fixed={fixed}
    hint={t("permissionPicker.appliesNextTurn")} onSelect={select}
    header={<button type="button" disabled={catalogLoading||blocked} aria-busy={catalogLoading} aria-label={t(catalogLoading?"permissionPicker.loading":"activity.refresh")} data-tooltip={t(catalogLoading?"permissionPicker.loading":"activity.refresh")} onClick={()=>{force.current=true;setRetry(n=>n+1);}}><DropdownRefreshIcon refreshing={catalogLoading} /></button>}>
    {error&&<InlineError className="permission-error" onRetry={()=>{force.current=true;setRetry(n=>n+1);}}>{t(error==="busy"?"permissionPicker.busyError":"permissionPicker.loadError")}</InlineError>}
    {catalog&&!modes.length&&<div className="permission-empty">{t("permissionPicker.noModes")}</div>}
  </PermissionMenu>;
}
