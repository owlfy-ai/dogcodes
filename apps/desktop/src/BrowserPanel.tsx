import { SelectField, SegmentedControl } from "./ChoiceControls";
import { useWorkspaceStatus } from "./WorkspaceShell";
import { invoke, projectHost } from "./projectRuntime";
import { useEffect, useRef, useState, type FormEvent, type MouseEvent, type WheelEvent, type PointerEvent } from "react";
import { terminalActive, type OutputBatch } from "./terminalClient";
import { TabBar } from "./TabBar";
import { usePreviewDock, localServers } from "./PreviewDock";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import { useLoadingVisibility } from "./useLoadingVisibility";
import { NativeBrowserPicker } from "./NativeBrowserPicker";
import { BrowserPicker, type PickerTool } from "./BrowserPicker";
import type { BrowserPoint } from "./browserAnnotation";
import { startPreviewRecording } from "./previewRecording";
import { WorkspaceTabs, type WorkspaceTab } from "./WorkspaceTabs";
import { copyPendingText } from "./clipboard";
import { exportAttachment } from "./attachmentExport";
import { lanCopy } from "./i18n/lan";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { BrowserButton, BrowserIcon } from "./BrowserButton";
import { claimContextMenu, showContextMenu, type ContextMenuEntry, type ContextMenuItem } from "./ContextMenu";
import { InlineError } from "./InlineError";
import { BrowserEngineProgress, useBrowserEngine, useNativeBounds } from "./BrowserEngine";
import { BrowserComponentDialog, browserDependencies, engineChanged } from "./BrowserComponentDialog";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { userFacingError } from "./userFacingError";
import { addressUrl } from "./browserAddress";
import "./browserPanel.css";

type Page = {
  loading?: boolean;
  disconnected?: boolean;
  embedded?: boolean;
  tab?: string;
  icon?: string;
  tabs?: {id:string;title:string;profile?:string;icon?:string}[];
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
  const { t, resolvedLanguage } = useI18n();
  const copy = lanCopy(resolvedLanguage);
  const { browserSource, pairedDevices } = projectHost(taskId, undefined, remote).capabilities;
  const ssh = browserSource === "ssh";
  const [localSource, setLocalSource] = useState(false);
  const [switchSource, setSwitchSource] = useState(false);
  useEffect(() => {
    if (!ssh || !open) return;
    let current = true;
    void invoke<boolean>("core_browser_use", { taskId, call: { type: "device_source" } })
      .then(value => { if (current) setLocalSource(value === true); }).catch(() => {});
    return () => { current = false; };
  }, [taskId, ssh, open]);
  const showError = (reason: unknown) => userFacingError(reason, t("browserUse.failed"));
  const dock = usePreviewDock(onHide);
  const [terminalServers, setTerminalServers] = useState<string[]>([]);
  const [page, setPage] = useState<Page>(emptyPage);
  const desktop = !remote && "__TAURI_INTERNALS__" in window;
  const engine = useBrowserEngine(desktop && open);
  const local = desktop && engine.status.phase !== "legacy";
  const preparing = local && engine.status.phase !== "ready";
  const legacy = local && page.open && !page.embedded;

  const [engineOpen, setEngineOpen] = useState(false);
  const [engineMissing, setEngineMissing] = useState(false);
  useEffect(() => {
    setEngineMissing(false);
    if (!open || page.open || local || pairedDevices) return;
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
  }, [open, page.open, taskId, remote, local]);
  const [preset,setPreset] = useState("");
  const [fit, setFit] = useState<{width:number;height:number}>();
  const [rotated,setRotated] = useState(false);
  const [zoom,setZoom] = useState(100);
  const [appearance,setAppearance] = useState("");
  const pointer = useRef<{ button: number; count: number; id: number } | null>(null);
  const previousTab = useRef<string>(undefined);
  useEffect(() => {
    const last = previousTab.current;
    previousTab.current = page.tab;
    pointer.current = null;
    if (!last) return;
    setSearch(null);
    setPromptText("");
    setImportSite(null);
    setProfileName(null);
    setMode(null);
    setAddress(null);
    stopRecording.current?.();
  },[page.tab]);
  useEffect(() => {
    if (!open || preparing || !projectId || page.open) return;
    const project = projectId;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const cache = new Map<string, { end: number; urls: string[] }>();
    async function discover() {
      try {
        if (document.hidden) return;
        const host = projectHost(taskId);
        if (!host.connected) return;
        const terminals = (await host.terminal().list(project))
          .filter(info => info.taskId === taskId && terminalActive(info) && info.outputEnd > 0).slice(-6);
        const urls = await Promise.all(terminals.map(async info => {
          const old = cache.get(info.epoch);
          if (old?.end === info.outputEnd) return old.urls;
          const batch = await host.output<OutputBatch>(info.id, Math.max(0, info.outputEnd - 8192));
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
  }, [taskId, projectId, page.open, open, preparing]);
  const [address, setAddress] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const loading = useLoadingVisibility((pending || page.open) && !page.image && !page.embedded, 300, 0);
  const [error, setError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [profiles, setProfiles] = useState<string[]>([]);
  const [profileName, setProfileName] = useState<string | null>(null);
  const [importSource, setImportSource] = useState<"Chrome"|"Safari"|"JSON">("Chrome");
  const [importReview, setImportReview] = useState(false);
  const [importSite, setImportSite] = useState<string | null>(null);
  const [mode, setMode] = useState<PickerTool | null>(null);
  const [options, setOptions] = useState(false);
  const addressInput = useRef<HTMLInputElement>(null);
  useEffect(() => { setMode(null); }, [page.url, page.manual, open]);
  const [notice, setNotice] = useState("");
  const cursor = useRef<Page["pointer"]>(undefined);
  const searchInput = useRef<HTMLInputElement>(null);
  const [search, setSearch] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const [promptText, setPromptText] = useState("");
  const [recording, setRecording] = useState(false);
  const [recordTab, setRecordTab] = useState<string>();
  const [clip, setClip] = useState(() => unsavedRecordings.get(taskId));
  const stopRecording = useRef<(() => void) | null>(null);
  const image = useRef<HTMLImageElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const profileButton = useRef<HTMLButtonElement>(null);
  const shell = useWorkspaceStatus("browser", true, recording ? "recording" : page.disconnected ? "error" : page.open ? "active" : undefined, open && recording ? "recording" : undefined);
  const seenOpen = useRef<boolean | undefined>(undefined);
  const generation = useRef(0);
  const keyboard = useRef<HTMLTextAreaElement>(null);
  const composing = useRef(false);
  const input = useRef<Promise<void>>(Promise.resolve());
  const tail = useRef<{ type: string; args: InputArgs; tab?: string } | null>(null);
  const shared = Boolean(local && page.embedded);
  const canInput = shared || page.manual;
  // Win32/X11 children belong to the main native handle for their lifetime.
  const ownsSurface = !shell?.standalone || navigator.userAgent.includes("Macintosh");
  const native = Boolean(ownsSurface && shared && page.open && open && !preparing);
  useNativeBounds(native, viewport, taskId, page.tab);
  const startRequested = page.recordRequest === true || (!!recordTab && recordTab === page.tab);
  // Only the recorder consumes frames on a native tab. Visibility and focus
  // changes never switch the display from Chromium to a JPEG.
  const stream = open && !preparing && (!local || (shared && (!native || recording || startRequested)));
  const [editing, setEditing] = useState(false);
  const hold = shared && open && (editing || (!!mode && !native) || !!page.dialog ||
    profileName !== null || importSite !== null || engineOpen);
  useEffect(() => {
    if (!hold || !page.tab) return;
    const update = (active: boolean) => void invoke("core_browser_use", {
      taskId, call: { type: "sidebar_editing", active, expectedTab: page.tab },
    }).catch(() => {});
    update(true);
    const timer = setInterval(() => {
      // A focused search field can be unmounted without a blur event.
      if (editing && !(document.activeElement instanceof HTMLInputElement)) setEditing(false);
      else update(true);
    }, 1000);
    return () => { clearInterval(timer); update(false); };
  }, [hold, editing, taskId, page.tab]);
  useEffect(() => { if (!open) setEditing(false); }, [open]);
  const previousPress = useRef({ time: -Infinity, x: 0, y: 0, button: -1, count: 0 });
  const frameUrl = useRef<string | undefined>(undefined);
  useEffect(() => () => {
    if (frameUrl.current) URL.revokeObjectURL(frameUrl.current);
  }, []);
  const active = useRef(false);

  useEffect(() => {
    active.current = true;
    return () => { active.current = false; stopRecording.current?.(); };
  }, []);

  useEffect(() => {
    if (!open) {
      stopRecording.current?.();
      setEngineOpen(false);
      setProfileName(null);
      setImportSite(null);
      setMode(null);
      return;
    }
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
    let failures = 0;
    const refresh = async () => {
      let delay = 300;
      const revision = generation.current;
      if (!document.hidden) {
        try {
          const data = stream
            ? await invoke<ArrayBuffer>("core_browser_frame", { taskId, since })
            : await invoke<Page>("core_browser_use", { taskId, call: { type: "status" } });
          if (disposed || revision !== generation.current) return;
          const next = data instanceof ArrayBuffer ? decodeFrame(data) : data;
          since = next.sequence;
          cursor.current = next.pointer;
          quiet = next.image ? 0 : quiet + 1;
          if (next.loading) delay = 80;
          else if (stream && next.open) delay = pairedDevices ? 80 : quiet < 5 ? 12 : quiet < 15 ? 30 : 65;
          if (!stream || next.image || !next.open) {
            if (frameUrl.current) URL.revokeObjectURL(frameUrl.current);
            frameUrl.current = next.image?.startsWith("blob:") ? next.image : undefined;
          }
          if (next.open && (seenOpen.current === false || (!shell && !seenOpen.current)) && !open) onAgentOpen(taskId);
          seenOpen.current = next.open;
          setPage(previous => {
            const current = stream && !next.image && next.open && next.tab === previous.tab ? { ...next, image: previous.image } : next;
            if (previous.disconnected === next.disconnected && previous.loading === next.loading && previous.embedded === next.embedded && previous.image === current.image && previous.open === next.open && previous.manual === next.manual &&
              previous.url === next.url && previous.title === next.title && previous.icon === next.icon && previous.tab === next.tab &&
              previous.canGoForward === next.canGoForward && previous.canGoBack === next.canGoBack &&
              previous.recordRequest === next.recordRequest && previous.dialog?.type === next.dialog?.type &&
              previous.dialog?.message === next.dialog?.message && previous.pointer?.x === next.pointer?.x &&
              previous.pointer?.y === next.pointer?.y && previous.pointer?.click === next.pointer?.click &&
              previous.profile === next.profile && JSON.stringify(previous.tabs) === JSON.stringify(next.tabs)) return previous;
            return current;
          });
          failures = 0;
          setFrameError("");
        } catch (reason) {
          if (open && !disposed && revision === generation.current) {
            // A document swap can invalidate a single Runtime.evaluate.
            // Do not move the viewport for a transient renderer context.
            const message = String(reason);
            if (/^Navigation (failed|timed out)/.test(message)) {
              setError(showError(reason));
            } else if (++failures > 1 || !/Chromium (disconnected|stopped responding)|context.*(destroyed|not found)|cannot find context|inspected target navigated/i.test(message)) {
              setFrameError(message);
            }
          }
        }
      }
      if (!disposed && (open || running)) timer = setTimeout(refresh, open ? (document.hidden ? 1000 : delay) : 900);
    };
    void refresh();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, open, running, pending, onAgentOpen, stream, preparing]);

  useEffect(() => {
    if (preparing || !open || !page.open || recording || (mode && !native) || !viewport.current || typeof ResizeObserver === "undefined") return;
    let timer: ReturnType<typeof setTimeout>;
    const resize = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const sizes = preset ? preset.split("×").map(Number) : [entry.contentRect.width, entry.contentRect.height];
      if (rotated && preset) sizes.reverse();
      const ratio = preset && native ? Math.min(entry.contentRect.width / sizes[0]!, entry.contentRect.height / sizes[1]!, 1) : 1;
      if (ratio <= 0) return;
      if (preset && native) setFit({ width: Math.round(sizes[0]! * ratio), height: Math.round(sizes[1]! * ratio) });
      const width = Math.round(sizes[0]! * 100 / zoom);
      const height = Math.round(sizes[1]! * 100 / zoom);
      if (width < 1 || height < 1) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        void invoke("core_browser_use", { taskId, call: { type: "resize", width, height, appearance, ...(native ? { scale: ratio * zoom / 100 } : {}), mobile: !!preset && preset !== "1440×900", expectedTab: page.tab } }).catch(() => {});
      }, 160);
    });
    resize.observe(viewport.current.parentElement!);
    return () => { resize.disconnect(); clearTimeout(timer); };
  }, [taskId, open, page.open, page.tab, recording, !!mode && !native, native, preset, rotated, zoom, appearance]);

  async function command(type: string, args: Record<string, string | null> = {}, confirmed = false): Promise<boolean> {
    // Stop polling the old picker before the active tab can change.
    const changesTab = type === "close" || type.endsWith("_tab");
    if (changesTab && recording && shell && !confirmed) {
      shell.leave(() => { void command(type, args, true); });
      return false;
    }
    if (changesTab || type === "navigate" || type === "history") setMode(null);
    ++generation.current;
    setPending(true);
    setError("");
    setNotice("");
    try {
      // Finish the user's queued keystrokes before changing control or navigating.
      await input.current;
      const next = await invoke<Page>("core_browser_use", { taskId, call: { type, ...args, ...(type === "navigate" && local ? { embedded: true } : {}), ...(page.tab ? {expectedTab:page.tab} : {}) } });
      seenOpen.current = next.open;
      if (changesTab) stopRecording.current?.();
      if (type === "profile" && next.profile) setProfiles(items => [...new Set([...items, next.profile!])].sort());
      setPage(previous => next.open && previous.open && previous.tab===next.tab ? { ...next, image: previous.image } : next);
      setAddress(null);
      if (type === "new_tab") requestAnimationFrame(() => addressInput.current?.focus());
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
    if (pending || !canInput || preparing || legacy) return;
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

  function scrollPage(event: WheelEvent<HTMLImageElement>) {
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? event.currentTarget.clientHeight : 1;
    send("scroll", { ...coordinates(event), delta: event.deltaY * unit, deltaX: event.deltaX * unit });
  }

  function dispatchPointer(event: PointerEvent<HTMLImageElement>, phase: "down" | "move" | "up") {
    const pressed = pointer.current;
    if (pressed && pressed.id !== event.pointerId) return;
    send("pointer", { ...coordinates(event), phase, button: pressed?.button ?? 3,
      buttons: phase === "up" ? 0 : event.buttons, count: phase === "move" ? 0 : pressed?.count ?? 1,
      modifiers: modifiers(event) });
    if (phase === "up") pointer.current = null;
  }

  function reportRecording(enabled: boolean) {
    void invoke("core_browser_use", { taskId, call: { type: "recording", enabled, expectedTab: page.tab } }).catch(() => {});
  }

  useEffect(() => {
    if (!open || !page.open || preparing || legacy || (recordTab && recordTab !== page.tab)) {
      setRecordTab(undefined);
      stopRecording.current?.();
      return;
    }
    if (page.recordRequest === false && stopRecording.current) stopRecording.current();
    if (!startRequested || stopRecording.current || !page.image) return;
    const img = image.current;
    if (!img) return;
    const start = () => {
      setRecordTab(undefined);
      if (!stopRecording.current) toggleRecording();
    };
    if (img.complete && img.naturalWidth) start();
    else img.addEventListener("load", start, { once: true });
    return () => img.removeEventListener("load", start);
  }, [open, page.open, page.tab, page.recordRequest, startRequested, recordTab, !!page.image, loading.pending, preparing, legacy]);

  useEffect(() => {
    if (!open || !startRequested || recording) return;
    const timer = setTimeout(() => {
      if (stopRecording.current) return;
      setRecordTab(undefined);
      if (page.recordRequest) reportRecording(false);
      setError(t("browserUse.recordFailed"));
    }, 8000);
    return () => clearTimeout(timer);
  }, [open, startRequested, recording, taskId, page.tab, page.recordRequest, t]);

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
    if (native && !image.current) {
      setRecordTab(page.tab);
      return;
    }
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
    if (pending || !site || !page.profile || (page.open && !canInput)) return;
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
    if (!search || !canInput) return;
    try {
      const result = await invoke<{ found: boolean }>("core_browser_use", {
        taskId, call: { type: "find", text: search, backwards, expectedTab: page.tab },
      });
      setMissing(!result.found);
    } catch (reason) { setError(showError(reason)); }
  }

  useEffect(() => {
    if (!open || !shell?.server.current || preparing || pending || legacy || (page.open && !canInput)) return;
    const url = shell.server.current;
    shell.server.current = undefined;
    void command("navigate", { url });
  }, [open, shell?.server, preparing, pending, legacy, page.open, canInput]);

  function navigate(event: FormEvent) {
    event.preventDefault();
    const url = addressUrl(address ?? page.url ?? "");
    if (url && !pending && (!page.open || canInput)) {
      addressInput.current?.blur();
      void command("navigate", { url });
    }
  }

  async function browserMenu(event: MouseEvent<HTMLButtonElement>, entries: ContextMenuEntry[]) {
    const anchor = event.currentTarget;
    if (!native) return showContextMenu(event, entries, anchor);
    claimContextMenu(event);
    const { left, bottom } = anchor.getBoundingClientRect();
    const tab = page.tab;
    const valid = () => anchor.isConnected && previousTab.current === tab;
    try {
      // OS menus can overlap the separate CEF surface without hiding it.
      const [{ Menu }, { LogicalPosition }] = await Promise.all([
        import("@tauri-apps/api/menu"), import("@tauri-apps/api/dpi"),
      ]);
      if (!valid()) return;
      const menu = await Menu.new({
        items: entries.filter((entry, index) => entry !== "separator" || entries.slice(0, index).some(Boolean)).filter((entry): entry is ContextMenuItem | "separator" => !!entry).map(entry => entry === "separator"
          ? { item: "Separator" as const }
          : { text: entry.label, enabled: !entry.disabled, action: () => {
              if (valid()) void entry.onSelect();
            } }),
      });
      try {
        if (valid()) await menu.popup(new LogicalPosition(left, bottom + 4));
      } finally {
        await menu.close();
      }
    } catch (reason) {
      if (valid()) setError(showError(reason));
    }
  }

  if (!open) return null;
  if (preparing || legacy) return <aside style={dock.style} className="browser-panel" aria-label={t("browserUse.title")}>
    {!shell && <header className="browser-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="browser" onChange={onWorkspaceTab} onBrowser={() => {}} onPhone={onPhone} /> : <strong>{t("browserUse.title")}</strong>}
      {dock.controls}
    </header>}
    {preparing ? <BrowserEngineProgress {...engine} /> : <div className="browser-engine-wait">
      <strong>{t("browserUse.agentPage")}</strong>
      {page.tabs?.map(tab => <DialogButton key={tab.id} disabled={pending} onClick={() => void command("switch_tab", { id: tab.id })}>{tab.title || t("browserUse.newTab")}</DialogButton>)}
      <DialogButton disabled={pending || (page.tabs?.length ?? 0) >= 3} onClick={() => void command("new_tab")}>{t("browserUse.newTab")}</DialogButton>
      {error && <InlineError>{error}</InlineError>}
    </div>}
  </aside>;
  const servers = page.open ? [] : [...new Set([...terminalServers,...localServers(timeline,taskId)])].slice(0,6);
  const profileLabel = page.profile ?? t("browserUse.temporary");
  const controlLabel = t(page.manual ? "browserUse.release" : "browserUse.takeover");
  const destination = (address ?? page.url ?? "").trim();
  const dialogSite = (() => {
    try { return new URL(page.url ?? "").host || t("browserUse.title"); } catch { return t("browserUse.title"); }
  })();
  const canNavigate = !pending && (!page.open || canInput);
  const canImport = Boolean(page.profile) && (!page.open || canInput);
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
  return <aside style={dock.style} className="browser-panel" data-compact={compactTabs || undefined} aria-label={t("browserUse.title")}
    onFocusCapture={event => setEditing(event.target instanceof HTMLInputElement)}
    onBlurCapture={() => setEditing(false)}
    onKeyDown={event => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "l") {
      event.preventDefault();
      event.stopPropagation();
      addressInput.current?.select();
    }
    if (canInput && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      event.stopPropagation();
      showSearch();
    }
    if (event.key === "Escape" && mode && !modal && !event.defaultPrevented) {
      event.stopPropagation();
      setMode(null);
    }
  }}>
    {!shell && <header className="browser-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="browser" onChange={onWorkspaceTab} onBrowser={() => {}} onPhone={onPhone} /> : <strong>{t("browserUse.title")}</strong>}
      {dock.controls}
    </header>}
    {ssh && switchSource && <ConfirmDialog title={copy.source} onCancel={() => setSwitchSource(false)}
        confirmLabel={t("common.confirm")} disabled={running || pending} onConfirm={() => {
          setSwitchSource(false);
          void invoke<boolean>("core_browser_use", { taskId, call: { type: "device_source", local: !localSource } })
            .then(value => { setLocalSource(value); setPage(emptyPage); setEngineMissing(false); setAddress(null); })
            .catch(reason => setError(showError(reason)));
        }}><p>{localSource ? copy.returnBrowser : copy.localBrowser}</p></ConfirmDialog>}
    {(ssh || page.tab || page.open) && <div className="preview-tabs workspace-toolbar">
      {(page.tab || page.open) && <>
      <TabBar label={t("browserUse.title")} selected={page.tab} onSelect={id=>{if(!pending&&id!==page.tab)void command("switch_tab",{id});}}
        items={[...(page.tabs??[]),{id:page.tab??"",title:page.title||page.url,icon:page.icon}].sort((a,b)=>a.id.localeCompare(b.id)).map(tab=>({
          id:tab.id,label:tab.title||t("browserUse.newTab"), tooltip:tab.title || t("browserUse.newTab"),
          icon: tab.id === page.tab && page.loading ? <span className="browser-tab-loading" aria-hidden="true"/> :
            tab.icon?.startsWith("data:image/") ? <img className="browser-site-icon" alt="" src={tab.icon}/> : <BrowserIcon icon="globe"/>,
          close:{label:t("browserUse.closePage"),disabled:pending,onClose:()=>void command("close_tab",{id:tab.id})}
        }))}/>
      <BrowserButton icon="plus" label={t("browserUse.newTab")} tooltip={tabsFull ? t("browserUse.tabLimit") : undefined}
        disabled={pending || tabsFull} onClick={()=>void command("new_tab")} />
      </>}
      {ssh && !page.tab && !page.open && <span>{copy.source}</span>}
      {ssh && <SelectField compact className="browser-source" aria-label={copy.source} data-tooltip={copy.source}
        value={localSource ? "local" : "host"} disabled={running || recording || pending} onChange={() => setSwitchSource(true)}>
        <option value="host">{copy.projectHost}</option><option value="local">{copy.local}</option>
      </SelectField>}
    </div>}
    {page.dialog && canInput && open && !modal && !engineOpen && <AppDialog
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
    <div className="browser-toolbar workspace-toolbar">
      <form className="browser-address" aria-busy={!!page.loading} onSubmit={navigate}>
        <div className="browser-buttons">
          <BrowserButton icon="back" label={t("browserUse.back")} disabled={pending || !canInput || !page.canGoBack}
            onClick={() => void command("history", { direction: "back" })} />
          <BrowserButton icon="forward" label={t("browserUse.forward")} disabled={pending || !canInput || !page.canGoForward}
            onClick={() => void command("history", { direction: "forward" })} />
          <BrowserButton icon="reload" label={t("browserUse.reload")} disabled={pending || !canInput}
            onClick={() => void command("history", { direction: "reload" })} />
        </div>
        <div className="browser-omnibox">

          <input ref={addressInput} onFocus={event => event.currentTarget.select()}
            onKeyDown={event => { if (event.key === "Escape") { setAddress(null); event.currentTarget.blur(); } }}
            aria-label={t("browserUse.address")} placeholder={t("browserUse.address")} value={address ?? page.url ?? ""}
            autoCapitalize="none" autoComplete="off" spellCheck={false}
            onChange={event => setAddress(event.currentTarget.value)} />
          {address !== null && <BrowserButton icon="enter" label={t("browserUse.go")} type="submit" disabled={!canNavigate || !destination} />}
        </div>
      </form>
      <div className="browser-tools">
        {page.open && !shared && <BrowserButton icon={page.manual ? "release" : "control"} label={controlLabel}
          className="browser-control" aria-pressed={page.manual} disabled={pending}
          onClick={() => void command(page.manual ? "release" : "takeover")}>
          <span>{controlLabel}</span>
        </BrowserButton>}

        {(!remote || canImport) && <BrowserButton ref={profileButton} icon="profile" label={`${t("browserUse.profile")} · ${profileLabel}`}
          className="browser-profile" aria-haspopup="menu" disabled={pending || (page.open && !canImport)} onClick={event => {
            void browserMenu(event, [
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
            ]);
          }}>
          <span>{profileLabel}</span><BrowserIcon icon="chevron" />
        </BrowserButton>}
        <div className="browser-buttons browser-page-tools">
          {(native || page.image) && (["element", "region"] as const).map(tool =>
            <BrowserButton key={tool} icon={tool === "element" ? "inspect" : "region"}
              label={t(tool === "element" ? "browserUse.inspect" : "browserUse.region")}
              aria-pressed={mode === tool} disabled={pending} onClick={event => {
                // WebKit does not focus clicked buttons. Keep Escape in the sidebar.
                event.currentTarget.focus({ preventScroll: true });
                setMode(mode === tool ? null : tool);
              }} />)}
          {recording && <BrowserButton icon="stop" className="browser-record"
            label={t("browserUse.stopRecording")} aria-pressed={recording}
            onClick={toggleRecording} />}
          {clip && <BrowserButton icon="download" label={t("browserUse.saveRecording")} onClick={() => void saveRecording()} />}
          {/* As in the device panel: the button attaches when there is a composer, the menu also saves. */}
          {(native || page.image) && <BrowserButton icon="screenshot" label={t(onAttach ? "browserUse.attachScreenshot" : "browserUse.screenshot")}
            disabled={pending} onClick={() => void screenshot(Boolean(onAttach))} />}
          {page.open && <BrowserButton icon="display" label={t("browserUse.viewport")} aria-expanded={options}
            aria-pressed={options || !!preset || zoom !== 100} onClick={() => { setMode(null); setOptions(!options); }} />}
          <BrowserButton icon="more" label={t("browserUse.more")} aria-haspopup="menu" disabled={pending}
            onClick={event => void browserMenu(event, [
              page.open && (native || !!page.image) && !recording && !startRequested && { label: t("browserUse.record"), onSelect: toggleRecording },
              page.open && { label: t("historyBrowser.search"), disabled: !canInput, onSelect: showSearch },
              page.open && !!onAttach && { label: t("browserUse.screenshot"), onSelect: () => screenshot(false) },
              "separator",
              { label: t("browserUse.engine"), onSelect: () => setEngineOpen(true) },
              page.open && { label: t("browserUse.closePage"), onSelect: () => { void command("close"); } },
            ])} />
        </div>
      </div>
    </div>
    {page.open ? options && <div className="preview-options">
      <SelectField compact aria-label={t("browserUse.viewport")} value={preset} onChange={e=>{ setPreset(e.target.value); if (!e.target.value) setRotated(false); }}>
        <option value="">{t("browserUse.fit")}</option>{["390×844","412×915","768×1024","1440×900"].map(size=><option key={size}>{size}</option>)}
      </SelectField>
      {/* A fitted viewport follows the panel, so only a device size can turn sideways. */}
      <BrowserButton icon="rotate" label={t("browserUse.rotate")} tooltip={preset ? undefined : t("browserUse.rotateNeedsSize")}
        aria-pressed={rotated} disabled={!preset} onClick={()=>setRotated(!rotated)} />
      <SelectField compact aria-label={t("browserUse.zoom")} data-tooltip={t("browserUse.zoom")} value={zoom} onChange={e=>setZoom(Number(e.target.value))}>{[75,90,100,110,125,150,200].map(z=><option key={z} value={z}>{z}%</option>)}</SelectField>
      <BrowserButton icon={appearance==="dark" ? "sun" : "moon"} label={t(appearance==="dark" ? "browserUse.lightPage" : "browserUse.darkPage")}
        onClick={()=>setAppearance(appearance==="dark"?"light":"dark")} />
    </div> : servers.length>0 && <div className="preview-options">{servers.map(url=><button key={url} type="button" disabled={pending} onClick={()=>void command("navigate",{url})}>{url}</button>)}</div>}
    {canInput && search !== null && <div className="browser-find">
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
          <SegmentedControl label={t("browserUse.import")} value={importSource} onChange={setImportSource}
            options={(["Chrome", "Safari", "JSON"] as const).map(value => ({ value, label: value }))} />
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
      <div ref={viewport} style={native && preset && fit ? { ...fit, margin: "auto", flex: "none" } : undefined} className={`browser-viewport${canInput ? " manual" : ""}`}>
        {native && stream && page.image && <img hidden ref={image} alt="" src={page.image} />}
        {mode && native && page.tab && <NativeBrowserPicker tool={mode} key={page.tab} taskId={taskId} tab={page.tab}
          close={() => setMode(null)} onAttach={onAttach} onError={reason => setError(showError(reason))} />}
        {mode && !native && page.image && <BrowserPicker key={JSON.stringify([page.tab, mode])} taskId={taskId} tab={page.tab} embedded={page.embedded}
          frame={page.image} tool={mode} close={() => setMode(null)} onAttach={onAttach}
          onScroll={canInput ? scrollPage : undefined} onError={reason => setError(showError(reason))} />}
        {!native && page.image && !loading.pending && <div hidden={!!mode} className="browser-canvas"><img ref={image} draggable={false} src={page.image}
          alt={page.title || t("browserUse.viewport")}
          onPointerDown={event => {
            if (!mode && canInput && !pending && !pointer.current && event.button <= 2) {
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
          }}
          onPointerMove={event => { if (!mode) dispatchPointer(event, "move"); }}
          onPointerUp={event => { if (pointer.current) dispatchPointer(event, "up"); }}
          onPointerCancel={event => { if (pointer.current) dispatchPointer(event, "up"); }}
          onLostPointerCapture={event => { if (pointer.current) dispatchPointer(event, "up"); }}
          onContextMenu={claimContextMenu}
          onWheel={mode ? undefined : scrollPage}
        />{!canInput && page.pointer && <span aria-hidden="true"
          className={`browser-agent-cursor${page.pointer.click ? " click" : ""}`}
          style={{ left: `${page.pointer.x * 100}%`, top: `${page.pointer.y * 100}%` }} />}
        </div>}
        {loading.visible && <LoadingStatus layout="panel">{t("browserUse.opening")}</LoadingStatus>}
        {!loading.pending && page.disconnected && <ReviewEmptyState kind="browser"
          title={t("history.disconnected")} description={page.url}
          action={<DialogButton tone="primary" disabled={pending} onClick={() => void command("navigate", { url: page.url! })}>
            {t("common.retry")}
          </DialogButton>} />}
        {!loading.pending && !page.open && !page.disconnected && <ReviewEmptyState kind="browser"
          title={engineMissing ? t("browserUse.missingEngine") : t("browserUse.emptyTitle")}
          description={engineMissing ? t(remote ? "browserUse.remoteMissing" : "browserUse.installHint") : t("browserUse.empty")}
          action={engineMissing && <DialogButton tone="primary" onClick={() => setEngineOpen(true)}>{t("browserUse.engine")}</DialogButton>} />}
        {canInput && !native && !mode && <textarea ref={keyboard} className="browser-keyboard" aria-label={t("browserUse.keyboard")}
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
            // remote previews keep an explicit release button.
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
    </div>
  </aside>;
}
