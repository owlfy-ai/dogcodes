import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type FormEvent, type MouseEvent, type WheelEvent, type PointerEvent } from "react";
import { terminalActive, terminalClient, type OutputBatch } from "./terminalClient";
import { TabBar } from "./TabBar";
import { usePreviewDock, localServers } from "./PreviewDock";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import { useLoadingVisibility } from "./useLoadingVisibility";
import { annotationFiles, annotationText, type BrowserAnnotation, type BrowserPoint } from "./browserAnnotation";
import { startPreviewRecording } from "./previewRecording";
import { WorkspaceTabs, type WorkspaceTab } from "./WorkspaceTabs";
import { copyPendingText, copyText } from "./clipboard";
import { exportAttachment } from "./attachmentExport";
import { AppDialog, DialogButton } from "./AppDialog";
import { BrowserButton, BrowserIcon } from "./BrowserButton";
import { claimContextMenu, showContextMenu } from "./ContextMenu";
import { InlineError } from "./InlineError";
import { BrowserComponentDialog, browserDependencies, engineChanged } from "./BrowserComponentDialog";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { userFacingError } from "./userFacingError";
import { addressUrl } from "./browserAddress";
import "./browserPanel.css";

type Access = {global:boolean;project:boolean;profile:boolean};
type Page = {
  tab?: string;
  tabs?: {id:string;title:string;profile?:string}[];
  open: boolean;
  manual: boolean;
  url?: string;
  title?: string;
  image?: string;
  sequence?: number;
  dialog?: { type: string; message: string };
  pointer?: BrowserPoint & { click: boolean };
  recordRequest?: boolean | null;
  profile?: string | null;
  canGoBack?: boolean;
  canGoForward?: boolean;
};

const unsavedRecordings = new Map<string, Blob>();
const emptyPage: Page = { open: false, manual: false };
const editingKeys = new Set([
  "Backspace", "Tab", "Enter", "PageUp", "PageDown", "End", "Home",
  "ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown", "Delete", "Escape",
]);

function coordinates(event: MouseEvent<HTMLImageElement> | WheelEvent<HTMLImageElement> | PointerEvent<HTMLImageElement>) {
  const bounds = event.currentTarget.getBoundingClientRect();
  return {
    x: Math.max(0, Math.min(1, (event.clientX - bounds.left) / bounds.width)),
    y: Math.max(0, Math.min(1, (event.clientY - bounds.top) / bounds.height)),
  };
}

function modifiers(event: { altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) {
  return +event.altKey | (+event.ctrlKey << 1) | (+event.metaKey << 2) | (+event.shiftKey << 3);
}

function decodeFrame(data: ArrayBuffer): Page {
  const bytes = new Uint8Array(data);
  const end = bytes.indexOf(10);
  if (end < 0) throw new Error("Invalid browser frame");
  const page: Page = JSON.parse(new TextDecoder().decode(bytes.subarray(0, end)));
  if (end + 1 < bytes.length) {
    page.image = URL.createObjectURL(new Blob([bytes.subarray(end + 1)], { type: "image/jpeg" }));
  }
  return page;
}

type InputArgs = Record<string, string | number>;

export function BrowserPanel({ projectId, timeline = [], taskId, open, running, onAgentOpen, onHide, onWorkspaceTab, onPhone, onAttach, remote = false, compactTabs = false }: {
  projectId?: string;
  timeline?: readonly {text:string;taskId:string}[];
  taskId: string;
  open: boolean;
  running: boolean;
  onAgentOpen: (taskId: string) => void;
  onHide: () => void;
  onWorkspaceTab?: (tab: WorkspaceTab) => void;
  onPhone?: () => void;
  onAttach?: (files: File[]) => void;
  remote?: boolean;
  compactTabs?: boolean;
}) {
  const { t } = useI18n();
  const showError = (reason: unknown) => userFacingError(reason, t("browserUse.failed"));
  const dock = usePreviewDock();
  const [terminalServers, setTerminalServers] = useState<string[]>([]);
  const [page, setPage] = useState<Page>(emptyPage);
  const [engineOpen, setEngineOpen] = useState(false);
  const [engineMissing, setEngineMissing] = useState(false);
  useEffect(() => {
    setEngineMissing(false);
    if (!open || page.open) return;
    let sequence = 0;
    const check = () => {
      const id = ++sequence;
      void browserDependencies(taskId).then(result => {
        if (id === sequence) setEngineMissing(result?.available === false);
      }).catch(() => {});
    };
    check();
    window.addEventListener(engineChanged, check);
    return () => { ++sequence; window.removeEventListener(engineChanged, check); };
  }, [open, page.open, taskId, remote]);
  const [access,setAccess] = useState<Access>();
  const [preset,setPreset] = useState("");
  const [rotated,setRotated] = useState(false);
  const [zoom,setZoom] = useState(100);
  const [appearance,setAppearance] = useState("");
  const pointer = useRef<{ button: number; count: number; id: number } | null>(null);
  const settings = useRef<HTMLButtonElement>(null);
  async function permissions(scope?:keyof Access, enabled?:boolean) {
    try {
      setAccess(await invoke<Access>("core_browser_use",{taskId,call:{type:"access",scope,enabled,expectedTab:page.tab}}));
    } catch(reason) { setError(showError(reason)); }
  }
  const previousTab = useRef<string>(undefined);
  useEffect(() => {
    const last = previousTab.current;
    previousTab.current = page.tab;
    pointer.current = null;
    if (!last) return;
    setAccess(undefined);
    setSearch(null);
    setPromptText("");
    setImportSite(null);
    setProfileName(null);
    setMode(null);
    setDrag(null);
    setAddress(null);
    stopRecording.current?.();
  },[page.tab]);
  useEffect(() => {
    if (!open || !projectId || page.open) return;
    const project = projectId;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const cache = new Map<string, { end: number; urls: string[] }>();
    async function discover() {
      try {
        if (document.hidden) return;
        const terminals = (await terminalClient.list(project))
          .filter(info => info.taskId === taskId && terminalActive(info) && info.outputEnd > 0).slice(-6);
        const urls = await Promise.all(terminals.map(async info => {
          const old = cache.get(info.epoch);
          if (old?.end === info.outputEnd) return old.urls;
          const batch = await invoke<OutputBatch>("core_terminal_read", { id: info.id, after: Math.max(0, info.outputEnd - 8192) });
          if (batch.info.epoch !== info.epoch || batch.info.taskId !== taskId) return [];
          const text = new TextDecoder().decode(Uint8Array.from(batch.bytes)).replace(/\u001b\[[0-9;]*m/g, "");
          const found = [...new Set([...localServers([{taskId,text}], taskId), ...old?.urls ?? []])].slice(0,6);
          cache.set(info.epoch, {end:batch.next, urls:found});
          return found;
        }));
        if (!disposed) setTerminalServers(urls.flat());
      } catch { /* A terminal may have exited since list(). */ }
      finally { if (!disposed) timer = setTimeout(discover, 2500); }
    }
    void discover();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, projectId, page.open, open]);
  const [address, setAddress] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const loading = useLoadingVisibility((pending || page.open) && !page.image);
  const [error, setError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [profiles, setProfiles] = useState<string[]>([]);
  const [profileName, setProfileName] = useState<string | null>(null);
  const [importSource, setImportSource] = useState<"Chrome"|"Safari"|"JSON">("Chrome");
  const [importReview, setImportReview] = useState(false);
  const [importSite, setImportSite] = useState<string | null>(null);
  const [mode, setMode] = useState<"element" | "region" | null>(null);
  const [drag, setDrag] = useState<{ start: BrowserPoint; end: BrowserPoint } | null>(null);
  const [annotation, setAnnotation] = useState<BrowserAnnotation | null>(null);
  const [note, setNote] = useState("");
  const [notice, setNotice] = useState("");
  const cursor = useRef<Page["pointer"]>(undefined);
  const searchInput = useRef<HTMLInputElement>(null);
  const [search, setSearch] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const [promptText, setPromptText] = useState("");
  const [recording, setRecording] = useState(false);
  const [clip, setClip] = useState(() => unsavedRecordings.get(taskId));
  const stopRecording = useRef<(() => void) | null>(null);
  const image = useRef<HTMLImageElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const profileButton = useRef<HTMLButtonElement>(null);
  const seenOpen = useRef(false);
  const generation = useRef(0);
  const keyboard = useRef<HTMLTextAreaElement>(null);
  const composing = useRef(false);
  const input = useRef<Promise<void>>(Promise.resolve());
  const tail = useRef<{ type: string; args: InputArgs; tab?: string } | null>(null);
  const previousPress = useRef({ time: -Infinity, x: 0, y: 0, button: -1, count: 0 });
  const frameUrl = useRef<string | undefined>(undefined);
  useEffect(() => () => {
    if (frameUrl.current) URL.revokeObjectURL(frameUrl.current);
  }, []);
  // The click that ends a region drag belongs to the selection, not the page.
  const endedDrag = useRef(false);
  const active = useRef(false);

  useEffect(() => {
    active.current = true;
    return () => { active.current = false; stopRecording.current?.(); };
  }, []);

  useEffect(() => {
    if (!open) stopRecording.current?.();
    if (!open) return;
    let disposed = false;
    invoke<{ profiles: string[] }>("core_browser_use", { taskId, call: { type: "profiles" } })
      .then(result => { if (!disposed && Array.isArray(result.profiles)) setProfiles(result.profiles); })
      .catch(() => {});
    return () => { disposed = true; };
  }, [taskId, open]);

  useEffect(() => {
    if (pending) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let since: number | undefined;
    let quiet = 0;
    const refresh = async () => {
      let delay = 300;
      const revision = generation.current;
      if (!document.hidden) {
        try {
          const data = open
            ? await invoke<ArrayBuffer>("core_browser_frame", { taskId, since })
            : await invoke<Page>("core_browser_use", { taskId, call: { type: "status" } });
          if (disposed || revision !== generation.current) return;
          const next = data instanceof ArrayBuffer ? decodeFrame(data) : data;
          since = next.sequence;
          cursor.current = next.pointer;
          quiet = next.image ? 0 : quiet + 1;
          delay = !next.open ? 300 : quiet < 5 ? 12 : quiet < 15 ? 30 : 65;
          if (next.image || !next.open) {
            if (frameUrl.current) URL.revokeObjectURL(frameUrl.current);
            frameUrl.current = next.image?.startsWith("blob:") ? next.image : undefined;
          }
          if (next.open && !seenOpen.current && !open) onAgentOpen(taskId);
          seenOpen.current = next.open;
          setPage(previous => {
            const current = !next.image && next.open && next.tab === previous.tab ? { ...next, image: previous.image } : next;
            if (previous.image === current.image && previous.open === next.open && previous.manual === next.manual &&
              previous.url === next.url && previous.title === next.title && previous.tab === next.tab &&
              previous.canGoForward === next.canGoForward && previous.canGoBack === next.canGoBack &&
              previous.recordRequest === next.recordRequest && previous.dialog?.type === next.dialog?.type &&
              previous.dialog?.message === next.dialog?.message && previous.pointer?.x === next.pointer?.x &&
              previous.pointer?.y === next.pointer?.y && previous.pointer?.click === next.pointer?.click &&
              previous.profile === next.profile && JSON.stringify(previous.tabs) === JSON.stringify(next.tabs)) return previous;
            return current;
          });
          setFrameError("");
        } catch (reason) {
          if (open && !disposed && revision === generation.current) {
            setFrameError(String(reason));
          }
        }
      }
      if (!disposed && (open || running)) timer = setTimeout(refresh, open ? (document.hidden ? 1000 : delay) : 900);
    };
    void refresh();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, open, running, pending, recording, onAgentOpen]);

  useEffect(() => {
    if (!open || !page.open || recording || annotation || mode || !viewport.current || typeof ResizeObserver === "undefined") return;
    let timer: ReturnType<typeof setTimeout>;
    const resize = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const sizes = preset ? preset.split("×").map(Number) : [entry.contentRect.width, entry.contentRect.height];
      if (rotated && preset) sizes.reverse();
      const width = Math.round(sizes[0]! * 100 / zoom);
      const height = Math.round(sizes[1]! * 100 / zoom);
      if (width < 1 || height < 1) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        void invoke("core_browser_use", { taskId, call: { type: "resize", width, height, appearance, mobile: !!preset && preset !== "1440×900", expectedTab: page.tab } }).catch(() => {});
      }, 160);
    });
    resize.observe(viewport.current);
    return () => { resize.disconnect(); clearTimeout(timer); };
  }, [taskId, open, page.open, page.tab, recording, annotation, mode, preset, rotated, zoom, appearance]);

  async function command(type: string, args: Record<string, string | null> = {}) {
    ++generation.current;
    setPending(true);
    setError("");
    setNotice("");
    try {
      // Finish the user's queued keystrokes before changing control or navigating.
      await input.current;
      const next = await invoke<Page>("core_browser_use", { taskId, call: { type, ...args, ...(page.tab ? {expectedTab:page.tab} : {}) } });
      seenOpen.current = next.open;
      if (type === "close" || type.endsWith("_tab")) {
        stopRecording.current?.();
        setMode(null);
        setDrag(null);
      }
      if (type === "profile" && next.profile) setProfiles(items => [...new Set([...items, next.profile!])].sort());
      setPage(previous => next.open && previous.open && previous.tab===next.tab ? { ...next, image: previous.image } : next);
      setAddress(null);
      return true;
    } catch (reason) {
      if (type === "navigate" && !page.open && (engineMissing ||
        /Browser component missing|Could not start Chromium|Chromium stopped responding to Target.getTargets|Remote Chromium unavailable/.test(String(reason)))) {
        setEngineOpen(true);
      } else setError(showError(reason));
      return false;
    } finally {
      setPending(false);
    }
  }

  function send(type: string, args: InputArgs) {
    if (pending || !page.manual) return;
    // Only coalesce adjacent, unsent motion. Never drop releases or reorder text.
    const last = tail.current;
    if (last && last.type === type && last.tab === page.tab) {
      if (type === "scroll" && Math.abs(Number(last.args.delta) + Number(args.delta)) <= 3000 &&
          Math.abs(Number(last.args.deltaX) + Number(args.deltaX)) <= 3000) {
        last.args.delta = Number(last.args.delta) + Number(args.delta);
        last.args.deltaX = Number(last.args.deltaX) + Number(args.deltaX);
        last.args.x = args.x!;
        last.args.y = args.y!;
        return;
      }
      if (args.phase === "move" && last.args.phase === "move") {
        Object.assign(last.args, args);
        return;
      }
    }
    const item = { type, args, tab: page.tab };
    tail.current = item;
    input.current = input.current.then(async () => {
      if (tail.current === item) tail.current = null;
      try {
        if (active.current) await invoke("core_browser_use", { taskId, call: { type, ...args, ...(page.tab ? {expectedTab:page.tab} : {}) } });
      } catch (reason) {
        if (active.current) setError(showError(reason));
      }
    });
  }

  function dispatchPointer(event: PointerEvent<HTMLImageElement>, phase: "down" | "move" | "up") {
    const pressed = pointer.current;
    if (pressed && pressed.id !== event.pointerId) return;
    send("pointer", { ...coordinates(event), phase, button: pressed?.button ?? 3,
      buttons: phase === "up" ? 0 : event.buttons, count: phase === "move" ? 0 : pressed?.count ?? 1,
      modifiers: modifiers(event) });
    if (phase === "up") pointer.current = null;
  }

  async function capture(start: BrowserPoint, end?: BrowserPoint) {
    setMode(null);
    setDrag(null);
    setError("");
    setNote("");
    try {
      setAnnotation(await invoke<BrowserAnnotation>("core_browser_use", { taskId, call: { type: "annotate", start, end, expectedTab: page.tab } }));
    } catch (reason) { setError(showError(reason)); }
  }

  function reportRecording(enabled: boolean) {
    void invoke("core_browser_use", { taskId, call: { type: "recording", enabled, expectedTab: page.tab } }).catch(() => {});
  }

  useEffect(() => {
    if (!open || !page.open) { stopRecording.current?.(); return; }
    if (page.recordRequest === false && stopRecording.current) stopRecording.current();
    if (page.recordRequest !== true || stopRecording.current || !page.image) return;
    const img = image.current;
    if (!img) return;
    const start = () => { if (!stopRecording.current) toggleRecording(); };
    if (img.complete && img.naturalWidth) start();
    else img.addEventListener("load", start, { once: true });
    return () => img.removeEventListener("load", start);
  }, [open, page.open, page.tab, page.recordRequest, !!page.image, loading.pending]);

  async function respondToDialog(accept: boolean) {
    try {
      await invoke("core_browser_use", { taskId, call: { type: "dialog", accept,
        text: page.dialog?.type === "prompt" ? promptText : undefined, expectedTab: page.tab } });
      setPromptText("");
      setPage(value => ({ ...value, dialog: undefined }));
      setError("");
    } catch (reason) { setError(showError(reason)); }
  }

  function toggleRecording() {
    if (stopRecording.current) {
      stopRecording.current();
      return;
    }
    setError("");
    try {
      stopRecording.current = startPreviewRecording(() => image.current, result => {
        stopRecording.current = null;
        reportRecording(false);
        if (result) {
          unsavedRecordings.delete(taskId);
          unsavedRecordings.set(taskId, result);
          if (unsavedRecordings.size > 4) unsavedRecordings.delete(unsavedRecordings.keys().next().value!);
        }
        if (active.current) {
          setRecording(false);
          if (result) setClip(result);
          else setError(t("browserUse.recordFailed"));
        }
      }, Infinity, () => cursor.current);
      reportRecording(true);
      setRecording(true);
    } catch { reportRecording(false); setError(t("browserUse.recordFailed")); }
  }

  async function saveRecording() {
    if (!clip) return;
    setError("");
    const extension = clip.type.includes("mp4") ? "mp4" : "webm";
    try {
      if (await exportAttachment(`browser-recording.${extension}`, new Uint8Array(await clip.arrayBuffer()))) {
        unsavedRecordings.delete(taskId);
        setClip(undefined);
      }
    } catch (reason) { setError(showError(reason)); }
  }

  async function importSession() {
    const site = importSite?.trim();
    if (pending || !site || !page.profile || (page.open && !page.manual)) return;
    if (!importReview) { setImportReview(true); return; }
    ++generation.current;
    setPending(true);
    setError("");
    setNotice("");
    try {
      const result = await invoke<(Page & { imported: number }) | null>("core_browser_import", { taskId, site, tab:page.tab, profile:page.profile, source:importSource });
      if (result) {
        setPage(result);
        setNotice(t("browserUse.imported", { count: result.imported }));
        setImportSite(null);
      }
    } catch (reason) { setError(showError(reason)); }
    finally { setPending(false); }
  }

  async function screenshot(attach: boolean) {
    try {
      const data = await invoke<string>("core_browser_use", { taskId, call: { type: "screenshot", expectedTab: page.tab } });
      const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
      if (attach && onAttach) onAttach([new File([bytes], "browser.jpg", { type: "image/jpeg" })]);
      else await exportAttachment("browser.jpg", bytes);
    } catch (reason) { setError(showError(reason)); }
  }

  function showSearch() {
    setSearch(value => value ?? "");
    requestAnimationFrame(() => { searchInput.current?.focus(); searchInput.current?.select(); });
  }

  async function find(backwards: boolean) {
    if (!search || !page.manual) return;
    try {
      const result = await invoke<{ found: boolean }>("core_browser_use", {
        taskId, call: { type: "find", text: search, backwards, expectedTab: page.tab },
      });
      setMissing(!result.found);
    } catch (reason) { setError(showError(reason)); }
  }

  function navigate(event: FormEvent) {
    event.preventDefault();
    const url = addressUrl(address ?? page.url ?? "");
    if (url && !pending && (!page.open || page.manual)) void command("navigate", { url });
  }

  if (!open) return null;
  const servers = page.open ? [] : [...new Set([...terminalServers,...localServers(timeline,taskId)])].slice(0,6);
  const profileLabel = page.profile ?? t("browserUse.temporary");
  const controlLabel = t(page.manual ? "browserUse.release" : "browserUse.takeover");
  const destination = (address ?? page.url ?? "").trim();
  const dialogSite = (() => {
    try { return new URL(page.url ?? "").host || t("browserUse.title"); } catch { return t("browserUse.title"); }
  })();
  const canNavigate = !pending && (!page.open || page.manual);
  const canImport = Boolean(page.profile) && (!page.open || page.manual);
  const modal = profileName !== null ? "profile" : importSite !== null ? "import" : null;
  const dialogValue = modal === "profile" ? profileName : importSite;
  const frameFeedback = frameError && showError(frameError);
  const tabsFull = (page.tabs?.length ?? 0) >= 3;
  const closeDialog = () => {
    if (pending) return;
    setProfileName(null);
    setImportSite(null);
    setError("");
  };
  const submitProfile = () => {
    if (pending || page.open || !profileName?.trim()) return;
    void command("profile", { name: profileName.trim() }).then(saved => { if (saved) setProfileName(null); });
  };
  const toggleMode = (next: NonNullable<typeof mode>) => {
    setDrag(null);
    setMode(current => current === next ? null : next);
  };
  return <aside style={dock.style} className="browser-panel" data-compact={compactTabs || undefined} aria-label={t("browserUse.title")} onKeyDown={event => {
    if (page.manual && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      event.stopPropagation();
      showSearch();
    }
    if (event.key === "Escape" && mode && !modal && !event.defaultPrevented) {
      event.stopPropagation();
      setMode(null);
      setDrag(null);
    }
  }}>
    <header className="browser-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="browser" onChange={onWorkspaceTab} onBrowser={() => {}} onPhone={onPhone} /> : <strong>{t("browserUse.title")}</strong>}
      <div className="browser-buttons">
        {page.open && <BrowserButton icon={page.manual ? "release" : "control"} label={controlLabel}
          className="browser-control" aria-pressed={page.manual} disabled={pending}
          onClick={() => void command(page.manual ? "release" : "takeover")}>
          <span>{controlLabel}</span>
        </BrowserButton>}
        <BrowserButton ref={settings} icon="agent" label={t("browserUse.access")} onClick={()=>void permissions()}/>
        {dock.controls}
        <BrowserButton icon="close" label={t("browserUse.hide")} onClick={onHide} />
      </div>
    </header>
    {page.dialog && page.manual && open && !modal && !access && !engineOpen && <AppDialog
      title={page.dialog.type === "beforeunload" ? t("browserUse.leaveTitle") : t("browserUse.dialogFrom", { site: dialogSite })}
      onCancel={() => void respondToDialog(page.dialog?.type === "alert")} onSubmit={() => void respondToDialog(true)}
      actions={page.dialog.type === "alert"
        ? <DialogButton type="submit" tone="primary">{t("common.confirm")}</DialogButton>
        : <>
          <DialogButton onClick={() => void respondToDialog(false)}>{t(page.dialog.type === "beforeunload" ? "browserUse.stay" : "common.cancel")}</DialogButton>
          <DialogButton type="submit" tone={page.dialog.type === "beforeunload" ? "danger" : "primary"}>
            {t(page.dialog.type === "beforeunload" ? "browserUse.leave" : "common.confirm")}
          </DialogButton>
        </>}>
      {(page.dialog.message || page.dialog.type === "beforeunload") && <p>{page.dialog.message || t("browserUse.unsaved")}</p>}
      {page.dialog.type === "prompt" && <label className="browser-dialog-field">
        <input data-dialog-default aria-label={page.dialog.message} value={promptText} onChange={e => setPromptText(e.currentTarget.value)} />
      </label>}
    </AppDialog>}
    {engineOpen && <BrowserComponentDialog key={taskId} remoteTask={remote ? taskId : undefined} onClose={() => setEngineOpen(false)} />}
    {access && <AppDialog title={t("browserUse.access")} returnFocus={settings} onCancel={()=>setAccess(undefined)}
      actions={<><DialogButton onClick={() => { setAccess(undefined); setEngineOpen(true); }}>{t("browserUse.engine")}</DialogButton>
        <DialogButton onClick={()=>setAccess(undefined)}>{t("common.close")}</DialogButton></>}>
      <div className="preview-settings">{(["global","project","profile"] as const).map(scope=>scope==="profile"&&!page.profile?null:
        <label key={scope}><input type="checkbox" checked={access[scope]} onChange={e=>void permissions(scope,e.target.checked)}/>
          {t(`browserUse.${scope}`)} {scope==="profile"&&page.profile}</label>)}</div>
    </AppDialog>}
    {(page.tab || page.open) && <div className="preview-tabs">
      <TabBar label={t("browserUse.title")} selected={page.tab} onSelect={id=>{if(!pending&&id!==page.tab)void command("switch_tab",{id});}}
        items={[...(page.tabs??[]),{id:page.tab??"",title:page.title||page.url}].sort((a,b)=>a.id.localeCompare(b.id)).map(tab=>({
          id:tab.id,label:tab.title||t("browserUse.newTab"),close:{label:t("browserUse.closePage"),disabled:pending,onClose:()=>void command("close_tab",{id:tab.id})}
        }))}/>
      <BrowserButton icon="plus" label={t("browserUse.newTab")} tooltip={tabsFull ? t("browserUse.tabLimit") : undefined}
        disabled={pending || tabsFull} onClick={()=>void command("new_tab")} />
    </div>}
    <div className="browser-toolbar">
      <form className="browser-address" onSubmit={navigate}>
        <div className="browser-buttons">
          <BrowserButton icon="back" label={t("browserUse.back")} disabled={pending || !page.manual || !page.canGoBack}
            onClick={() => void command("history", { direction: "back" })} />
          <BrowserButton icon="forward" label={t("browserUse.forward")} disabled={pending || !page.manual || !page.canGoForward}
            onClick={() => void command("history", { direction: "forward" })} />
          <BrowserButton icon="reload" label={t("browserUse.reload")} disabled={pending || !page.manual}
            onClick={() => void command("history", { direction: "reload" })} />
        </div>
        <div className="browser-omnibox">
          <BrowserIcon icon="globe" />
          <input aria-label={t("browserUse.address")} placeholder={t("browserUse.address")} value={address ?? page.url ?? ""}
            autoCapitalize="none" autoComplete="off" spellCheck={false}
            onChange={event => setAddress(event.currentTarget.value)} />
          <BrowserButton icon="enter" label={t("browserUse.go")} type="submit" disabled={!canNavigate || !destination} />
        </div>
      </form>
      {(!remote || canImport || page.open || clip) && <div className="browser-tools">
        {(!remote || canImport) && <BrowserButton ref={profileButton} icon="profile" label={`${t("browserUse.profile")} · ${profileLabel}`}
          className="browser-profile" aria-haspopup="menu" disabled={pending || (page.open && !canImport)} onClick={event => {
            showContextMenu(event, [
              !remote && {
                label: t("browserUse.temporary"), hint: !page.profile ? "✓" : undefined,
                disabled: page.open || !page.profile, onSelect: () => { void command("profile", { name: null }); },
              },
              ...(!remote ? profiles.map(name => ({
                label: name, hint: name === page.profile ? "✓" : undefined,
                disabled: page.open || name === page.profile, onSelect: () => { void command("profile", { name }); },
              })) : []),
              !remote && "separator",
              !remote && {
                label: t("browserUse.newProfile"), disabled: page.open,
                onSelect: () => { setError(""); setProfileName(""); },
              },
              canImport && {
                label: t("browserUse.import"), onSelect: () => { setError(""); setImportReview(false); setImportSite(page.url?.match(/^https?:\/\/([^/:?#]+)/i)?.[1] ?? ""); },
              },
            ], event.currentTarget);
          }}>
          <span>{profileLabel}</span><BrowserIcon icon="chevron" />
        </BrowserButton>}
        <div className="browser-buttons browser-page-tools">
          {page.image && <>
            <BrowserButton icon="inspect" label={t("browserUse.inspect")} aria-pressed={mode === "element"} disabled={pending}
              onClick={() => toggleMode("element")} />
            <BrowserButton icon="region" label={t("browserUse.region")} aria-pressed={mode === "region"} disabled={pending}
              onClick={() => toggleMode("region")} />
          </>}
          {(page.image || recording) && <BrowserButton icon={recording ? "stop" : "record"} className="browser-record"
            label={t(recording ? "browserUse.stopRecording" : "browserUse.record")} aria-pressed={recording}
            disabled={pending && !recording} onClick={toggleRecording} />}
          {clip && <BrowserButton icon="download" label={t("browserUse.saveRecording")} onClick={() => void saveRecording()} />}
          {/* As in the device panel: the button attaches when there is a composer, the menu also saves. */}
          {page.image && <BrowserButton icon="screenshot" label={t(onAttach ? "browserUse.attachScreenshot" : "browserUse.screenshot")}
            disabled={pending} onClick={() => void screenshot(Boolean(onAttach))} />}
          {page.open && <BrowserButton icon="more" label={t("browserUse.more")} aria-haspopup="menu" disabled={pending}
            onClick={event => showContextMenu(event, [
              { label: t("historyBrowser.search"), disabled: !page.manual, onSelect: showSearch },
              !!onAttach && { label: t("browserUse.screenshot"), onSelect: () => screenshot(false) },
              "separator",
              { label: t("browserUse.closePage"), onSelect: () => { void command("close"); } },
            ], event.currentTarget)} />}
        </div>
      </div>}
    </div>
    {page.open ? <div className="preview-options">
      <select aria-label={t("browserUse.viewport")} value={preset} onChange={e=>{ setPreset(e.target.value); if (!e.target.value) setRotated(false); }}>
        <option value="">{t("browserUse.fit")}</option>{["390×844","412×915","768×1024","1440×900"].map(size=><option key={size}>{size}</option>)}
      </select>
      {/* A fitted viewport follows the panel, so only a device size can turn sideways. */}
      <BrowserButton icon="rotate" label={t("browserUse.rotate")} tooltip={preset ? undefined : t("browserUse.rotateNeedsSize")}
        aria-pressed={rotated} disabled={!preset} onClick={()=>setRotated(!rotated)} />
      <select aria-label={t("browserUse.zoom")} data-tooltip={t("browserUse.zoom")} value={zoom} onChange={e=>setZoom(Number(e.target.value))}>{[75,90,100,110,125,150,200].map(z=><option key={z} value={z}>{z}%</option>)}</select>
      <BrowserButton icon={appearance==="dark" ? "sun" : "moon"} label={t(appearance==="dark" ? "browserUse.lightPage" : "browserUse.darkPage")}
        onClick={()=>setAppearance(appearance==="dark"?"light":"dark")} />
    </div> : servers.length>0 && <div className="preview-options">{servers.map(url=><button key={url} type="button" disabled={pending} onClick={()=>void command("navigate",{url})}>{url}</button>)}</div>}
    {page.manual && search !== null && <div className="browser-find">
      <input ref={searchInput} type="search" value={search} maxLength={256}
        aria-label={t("historyBrowser.search")} placeholder={t("historyBrowser.search")}
        onChange={event => { setSearch(event.currentTarget.value); setMissing(false); }}
        onKeyDown={event => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") { event.preventDefault(); void find(event.shiftKey); }
          if (event.key === "Escape") { event.preventDefault(); setSearch(null); keyboard.current?.focus(); }
          event.stopPropagation();
        }} />
      {missing && <span role="status">{t("historyBrowser.noResults")}</span>}
      <BrowserButton icon="back" label={t("question.previous")} disabled={!search} onClick={() => void find(true)} />
      <BrowserButton icon="forward" label={t("question.next")} disabled={!search} onClick={() => void find(false)} />
      <BrowserButton icon="close" label={t("common.close")} onClick={() => setSearch(null)} />
    </div>}
    {notice && <p className="browser-feedback" role="status">{notice}</p>}
    {!modal && error && <InlineError className="browser-feedback" onDismiss={() => setError("")}>{error}</InlineError>}
    {frameFeedback && frameFeedback !== error && <InlineError className="browser-feedback">{frameFeedback}</InlineError>}
    {modal && <AppDialog title={t(modal === "profile" ? "browserUse.newProfile" : "browserUse.import")} returnFocus={profileButton}
      onCancel={closeDialog} onSubmit={modal === "profile" ? submitProfile : () => void importSession()} actions={<>
        <DialogButton disabled={pending} onClick={closeDialog}>{t("common.cancel")}</DialogButton>
        <DialogButton type="submit" tone="primary" disabled={pending || !dialogValue?.trim() || (modal === "profile" ? page.open : !canImport)}>
          {t(modal === "profile" ? "browserUse.create" : importReview ? "browserUse.chooseCookies" : "browserUse.import")}
        </DialogButton>
      </>}>
      {modal==="import" && <div className="preview-settings">
        <strong>{t("browserUse.profile")} · {profileLabel}</strong>
        {importReview ? <>
          <p>{importSource} → {importSite}</p>
          <DialogButton disabled={pending} onClick={()=>setImportReview(false)}>{t("browserUse.back")}</DialogButton>
        </> : <>
          <div className="preview-options">{(["Chrome","Safari","JSON"] as const).map(source=>
            <label key={source}><input type="radio" name="source" checked={importSource===source} onChange={()=>setImportSource(source)}/>{source}</label>)}</div>
          <p>{t("browserUse.importGuide")}</p>
        </>}
      </div>}
      {(modal!=="import"||!importReview) && <label className="browser-dialog-field">
        <span>{t(modal === "profile" ? "browserUse.profile" : "browserUse.site")}</span>
        <input data-dialog-default readOnly={pending} placeholder={modal === "import" ? "example.com" : undefined}
          value={dialogValue ?? ""} onChange={event => {
            if (modal === "profile") setProfileName(event.currentTarget.value);
            else setImportSite(event.currentTarget.value);
          }} />
      </label>}
      {error && <InlineError>{error}</InlineError>}
    </AppDialog>}
    <div className="browser-stage">
      <div ref={viewport} className={`browser-viewport${page.manual ? " manual" : ""}`}>
        {page.image && !loading.pending && <div className={`browser-canvas${mode ? " selecting" : ""}`}><img ref={image} draggable={false} src={page.image}
          alt={page.title || t("browserUse.viewport")}
          onClick={event => {
            if (endedDrag.current) { endedDrag.current = false; return; }
            if (mode === "element") void capture(coordinates(event));
          }}
          onPointerDown={event => {
            endedDrag.current = false;
            if (!mode && page.manual && !pending && !pointer.current && event.button <= 2) {
              event.preventDefault();
              keyboard.current?.focus({ preventScroll: true });
              event.currentTarget.setPointerCapture(event.pointerId);
              const last = previousPress.current;
              const count = event.timeStamp - last.time < 450 && last.button === event.button &&
                Math.hypot(event.clientX - last.x, event.clientY - last.y) < 5 ? last.count % 3 + 1 : 1;
              previousPress.current = { time: event.timeStamp, x: event.clientX, y: event.clientY, button: event.button, count };
              pointer.current = { button: event.button, count, id: event.pointerId };
              dispatchPointer(event, "down");
              return;
            }
            if (mode !== "region" || event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            const start = coordinates(event);
            setDrag({ start, end: start });
          }}
          onPointerMove={event => {
            if (!mode) dispatchPointer(event, "move");
            if (drag) setDrag({ start: drag.start, end: coordinates(event) });
          }}
          onPointerUp={event => {
            if (pointer.current) dispatchPointer(event, "up");
            if (!drag) return;
            endedDrag.current = true;
            void capture(drag.start, coordinates(event));
          }}
          onPointerCancel={event => {
            if (pointer.current) dispatchPointer(event, "up");
            setDrag(null);
          }}
          onLostPointerCapture={event => { if (pointer.current) dispatchPointer(event, "up"); }}
          onContextMenu={claimContextMenu}
          onWheel={event => {
            if (mode) return;
            const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? event.currentTarget.clientHeight : 1;
            send("scroll", { ...coordinates(event), delta: event.deltaY * unit, deltaX: event.deltaX * unit });
          }}
        />{!page.manual && page.pointer && <span aria-hidden="true"
          className={`browser-agent-cursor${page.pointer.click ? " click" : ""}`}
          style={{ left: `${page.pointer.x * 100}%`, top: `${page.pointer.y * 100}%` }} />}
        {drag && <span className="browser-selection" style={{
          left: `${Math.min(drag.start.x, drag.end.x) * 100}%`,
          top: `${Math.min(drag.start.y, drag.end.y) * 100}%`,
          width: `${Math.abs(drag.start.x - drag.end.x) * 100}%`,
          height: `${Math.abs(drag.start.y - drag.end.y) * 100}%`,
        }} />}</div>}
        {loading.visible && <LoadingStatus layout="panel">{t("browserUse.opening")}</LoadingStatus>}
        {!loading.pending && !page.open && <ReviewEmptyState kind="browser"
          title={engineMissing ? t("browserUse.missingEngine") : t("browserUse.emptyTitle")}
          description={engineMissing ? t(remote ? "browserUse.remoteMissing" : "browserUse.installHint") : t("browserUse.empty")}
          action={engineMissing && <DialogButton tone="primary" onClick={() => setEngineOpen(true)}>{t("browserUse.engine")}</DialogButton>} />}
        {page.manual && <textarea ref={keyboard} className="browser-keyboard" aria-label={t("browserUse.keyboard")}
          autoComplete="off" spellCheck={false}
          onCompositionStart={() => { composing.current = true; }}
          onCompositionEnd={event => {
            composing.current = false;
            if (event.currentTarget.value) send("type", { text: event.currentTarget.value });
            event.currentTarget.value = "";
          }}
          onChange={event => {
            if (!composing.current && event.currentTarget.value) {
              send("type", { text: event.currentTarget.value });
              event.currentTarget.value = "";
            }
          }}
          onKeyDown={event => {
            if (composing.current || event.nativeEvent.isComposing) return;
            // Escape belongs to the page, as in any browser. It cancels a selection mode first;
            // the header's button returns control to the Agent.
            if (event.key === "Escape" && mode) return;
            if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "c") {
              event.preventDefault();
              event.stopPropagation();
              const selection = input.current.then(() => invoke<{text: string}>("core_browser_use",
                { taskId, call: { type: "selection", expectedTab: page.tab } }));
              void copyPendingText(selection.then(value => value.text)).catch(reason => setError(showError(reason)));
              return;
            }
            // Shift+Tab leaves the viewport for the panel controls.
            if ((!(event.shiftKey && event.key === "Tab") && editingKeys.has(event.key)) ||
              ((event.ctrlKey || event.metaKey) && /^[azy]$/i.test(event.key))) {
              event.preventDefault();
              event.stopPropagation();
              send("key", { key: event.key, modifiers: modifiers(event) });
            }
          }}
          onPaste={event => event.stopPropagation()}
        />}
      </div>
      {mode && page.image && <div className="browser-selection-hint" role="status">
        <BrowserIcon icon={mode === "element" ? "inspect" : "region"} />
        {t(mode === "element" ? "browserUse.inspectHint" : "browserUse.regionHint")}
      </div>}
    </div>
    {annotation && <section className="browser-annotation" aria-label={t(annotation.selector ? "browserUse.inspect" : "browserUse.region")}>
      <header>
        {annotation.image
          ? <img src={`data:image/jpeg;base64,${annotation.image}`} alt="" />
          : <span className="browser-annotation-icon"><BrowserIcon icon={annotation.selector ? "inspect" : "region"} /></span>}
        <div className="browser-annotation-target">
          <strong>{annotation.title || annotation.url}</strong>
          {annotation.selector && <code>{annotation.selector}</code>}
        </div>
        <BrowserButton icon="close" label={t("browserUse.dismiss")} onClick={() => setAnnotation(null)} />
      </header>
      <input aria-label={t("browserUse.note")} placeholder={t("browserUse.note")} value={note} onChange={event => setNote(event.currentTarget.value)} />
      <footer>
        <BrowserButton icon="copy" label={t("browserUse.copy")}
          onClick={() => void copyText(annotationText(annotation, note)).catch(reason => setError(showError(reason)))} />
        {onAttach && <BrowserButton icon="attach" label={t("browserUse.attach")} className="browser-attach"
          onClick={() => { onAttach(annotationFiles(annotation, note)); setAnnotation(null); }}>
          <span>{t("browserUse.attach")}</span>
        </BrowserButton>}
      </footer>
    </section>}
  </aside>;
}
