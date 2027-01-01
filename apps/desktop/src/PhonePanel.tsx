import { SegmentedControl, SelectField } from "./ChoiceControls";
import { projectHost } from "./projectRuntime";
import { useWorkspaceStatus } from "./WorkspaceShell";
import { useEffect, useRef, useState, type ComponentProps, type PointerEvent } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { ulid } from "ulid";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { InlineError } from "./InlineError";
import { LoadingStatus } from "./LoadingStatus";
import { replaceContextMenu, showContextMenu } from "./ContextMenu";
import { usePreviewDock } from "./PreviewDock";
import { hostKey, usePhoneSources } from "./phoneSources";
import { PhoneSourceSettings } from "./PhoneSourceSettings";
import { useSimulatorTools } from "./PhoneTools";
import { TabBar } from "./TabBar";
import { WorkspaceTabs, type WorkspaceTab } from "./WorkspaceTabs";
import { copyText } from "./clipboard";
import { exportAttachment } from "./attachmentExport";
import { startPreviewRecording } from "./previewRecording";
import { useI18n } from "./i18n";
import { userFacingError } from "./userFacingError";
import { phoneVideoSupported, startPhoneVideo } from "./phoneVideo";
import { deviceKey, devicePermissions, editingKeys, iosOnlyPermissions, noDevice, phoneCall as requestPhone, phoneScreenshot, type Device, type DeviceAction, type DeviceFrame, type DeviceInventory, type DeviceRef, type DeviceSetting, type DeviceSettings, type DeviceState, type Point } from "./phoneUse";
import "./agentManagement.css";
import "./phonePanel.css";

const glyphs = {
  sources: "M3 4h18v6H3zM3 14h18v6H3zM6.5 7h.5m-.5 10h.5",
  refresh: "M20 7v5h-5M4 17v-5h5M6.1 6.1A8 8 0 0 1 20 12M4 12a8 8 0 0 0 13.9 5.9",
  phone: "M8 2.5h8a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2ZM11 18.5h2",
  home: "M3 11l9-7 9 7m-2-2v11H5V9",
  back: "m10 6-6 6 6 6m-6-6h16",
  recents: "M4 7h12v12H4zM8 3h12v12",
  rotate: "M21 8v5h-5m5 0a8 8 0 1 0-2 5",
  screenshot: "M4 7h4l2-3h4l2 3h4v13H4zM15.5 13a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
  tools: "M4 6h16M4 12h16M4 18h16M8 4v4m8 2v4m-7 2v4",
  more: "M5 12h.1m6.9 0h.1m6.9 0h.1",
  chevron: "m15 5-7 7 7 7",
  open: "M7 17 17 7M9 7h8v8",
  play: "M8 5.5v13l10.5-6.5Z",
  record: "M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Z",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm0-5v2m0 14v2M5.6 5.6 7 7m10 10 1.4 1.4M3 12h2m14 0h2M5.6 18.4 7 17M17 7l1.4-1.4",
  moon: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z",
  plus: "M12 5v14M5 12h14",
  download: "M12 3v12m-4-4 4 4 4-4M4 16v4h16v-4",
} as const;

function Glyph({ icon }: { icon: keyof typeof glyphs }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={icon === "more" ? 3 : 1.6}
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={glyphs[icon]} /></svg>;
}

export function PhoneIcon() { return <Glyph icon="phone" />; }

function point(event: PointerEvent<HTMLElement>): Point {
  const rect = event.currentTarget.getBoundingClientRect();
  const clamp = (value: number) => Math.max(0, Math.min(1, value));
  return { x: clamp((event.clientX - rect.left) / rect.width), y: clamp((event.clientY - rect.top) / rect.height) };
}

const unsavedClips = new Map<string, Blob>();

type Tool = "inspect" | "prepareInspector" | "apps" | "install" | "launch" | "openUrl" | "text" | "location" | "push" | "permission";
type Permission = typeof devicePermissions[number];
const permissionLabels: Record<Permission, string> = {
  camera: "permCamera", microphone: "permMicrophone", photos: "permPhotos", contacts: "permContacts", calendar: "permCalendar",
  reminders: "permReminders", location: "permLocation", notifications: "permNotifications", motion: "permMotion",
  "media-library": "permMediaLibrary", faceid: "permFaceId",
};
const settingOrder: DeviceSetting[] = ["reduceMotion", "increaseContrast", "reduceTransparency", "showBorders", "voiceOver", "network"];
const sameDevice = (state: DeviceState, device: Device) => state.selected && deviceKey(state.selected) === deviceKey(device);
/** What the cheap status read can show changed since the last full inventory. */
const sessionKey = (state: DeviceState) => JSON.stringify([state.revision, state.selected && deviceKey(state.selected),
  state.previewReady, state.agentEnabled, state.agentActive, state.manual, state.controlBlocked, state.testIme, state.agentOpen]);

/**
 * Each conversation's Device panel stays mounted after its first opening and is hidden when
 * another tab is shown, as the review docks are. Removing its scrolling list from the page
 * could leave the list painted over the next tab in the macOS web view.
 */
export function PhoneDocks({ tasks, selectedTaskId, open, onBrowser, onWorkspaceTab, ...props }: Omit<ComponentProps<typeof PhonePanel>, "taskId" | "visible" | "onBrowser" | "onWorkspaceTab"> & {
  tasks: string[]; selectedTaskId: string | null; open: boolean;
  onBrowser: (taskId: string) => void; onWorkspaceTab: (taskId: string, tab: WorkspaceTab) => void;
}) {
  const [opened, setOpened] = useState<string[]>([]);
  const current = open && selectedTaskId && !opened.includes(selectedTaskId) ? selectedTaskId : null;
  useEffect(() => { if (current) setOpened(list => list.includes(current) ? list : [...list, current]); }, [current]);
  return <>{(current ? [...opened, current] : opened).filter(id => tasks.includes(id)).map(id => <PhonePanel {...props} key={id} taskId={id}
    visible={open && id === selectedTaskId} onBrowser={() => onBrowser(id)} onWorkspaceTab={tab => onWorkspaceTab(id, tab)} />)}</>;
}

export function PhonePanel({ taskId, visible = true, onClose, onAttach, onBrowser, onManageTargets, onWorkspaceTab }: {
  taskId: string; onClose: () => void; onAttach?: (files: File[]) => void;
  /** A hidden panel stays mounted, like the other workspace tabs, but reads nothing. */
  visible?: boolean;
  onManageTargets?: () => void;
  onBrowser?: () => void; onWorkspaceTab?: (tab: WorkspaceTab) => void;
}) {
  const { t } = useI18n();
  const { deviceSetup, streamVideo } = projectHost(taskId).capabilities;
  const dock = usePreviewDock(onClose);
  const sourcesButton = useRef<HTMLButtonElement>(null);
  const [sourcesOpen, setSourcesOpen] = useState(false);
  const [tabs,setTabs] = useState<Device[]>([]);
  const [inventory, setInventory] = useState<DeviceInventory>();
  // Reject queued input from a previous host even when the ADB serial matches.
  function phoneCall<T>(task: string, call: Parameters<typeof requestPhone>[1]) {
    const scoped = call.type !== "list" && call.type !== "status" && call.type !== "openDevice";
    return requestPhone<T>(task, call, scoped ? inventory?.target : undefined);
  }
  const [session, setSession] = useState<DeviceState>(noDevice);
  const [frame, setFrame] = useState<DeviceFrame & { target: string | null }>();
  const [error, setError] = useState("");
  const [listError, setListError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirmStop, setConfirmStop] = useState(false);
  const [clip, setClip] = useState(() => unsavedClips.get(taskId));
  const [recording, setRecording] = useState(false);
  const stopRecording = useRef<(() => void) | null>(null);
  const imageNode = useRef<HTMLImageElement>(null);
  const canvasNode = useRef<HTMLCanvasElement>(null);
  // The decoded H.264 preview's size; devices whose video failed use still frames instead.
  const [video, setVideo] = useState<{ key: string; width: number; height: number }>();
  const [videoOff, setVideoOff] = useState("");
  // A temporary screenshot covers the cold iOS helper startup.
  const [poster, setPoster] = useState<DeviceFrame & { target: string | null }>();
  const [tool, setTool] = useState<Tool>();
  const [toolValue, setToolValue] = useState("");
  const [toolApp, setToolApp] = useState("");
  const [permission, setPermission] = useState<Permission>("camera");
  const [decision, setDecision] = useState<"grant" | "revoke" | "reset">("grant");
  const [toolOutput, setToolOutput] = useState("");
  const [toolError, setToolError] = useState("");
  const [toolLoading, setToolLoading] = useState(false);
  const [appearance, setAppearance] = useState<string | null>(null);
  // The device being started or opened from the list; listings wait until that finishes.
  const [opening, setOpening] = useState<string>();
  // `live` touches follow the pointer as it moves; others are sent as one gesture on release.
  const pointer = useRef<{ id: number; start: Point; last: Point; live: boolean; device?: DeviceRef } | undefined>(undefined);
  const nextMove = useRef<Point | undefined>(undefined);
  const field = useRef<HTMLTextAreaElement>(null);
  const buttons = useRef<HTMLButtonElement>(null);
  const stopButton = useRef<HTMLButtonElement>(null);
  const mounted = useRef(false);
  const revision = useRef(0);
  const refreshDevices = useRef(() => {});
  const queue = useRef(Promise.resolve());
  const pending = useRef(0);
  const inputEpoch = useRef(0);
  const typed = useRef("");
  const typingTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const composition = useRef(false);
  const manual = useRef(false);
  const [controlOwner] = useState(ulid);
  const controlRequest = useRef<Promise<void> | null>(null);
  const catalog = usePhoneSources(taskId, visible, !session.selected, inventory);
  const target = catalog.active;
  const hostName = (id: string | null = null) => id ? catalog.names[id] ?? id : t("phoneUse.local");
  const multiple = catalog.hosts.length > 1 || !catalog.hosts.includes(target) || tabs.some(tab => (tab.target ?? null) !== target);
  const selected = inventory?.devices.find(device => sameDevice(session, device));
  useEffect(() => {
    if (!selected) return;
    const device = { ...selected, target };
    setTabs(previous => {
      const remaining = previous.filter(item => !selected.avd || item.target !== target || item.id !== "avd:" + selected.avd);
      const index = remaining.findIndex(item => hostKey(item) === hostKey(device));
      if (index < 0) return [...remaining, device];
      remaining[index] = device;
      return remaining;
    });
  }, [selected, target]);
  const activeKey = (ref: DeviceRef) => hostKey({ ...ref, target });
  const selectedKey = session.selected ? activeKey(session.selected) : "";
  const setup = useSimulatorTools(taskId, target, Boolean(deviceSetup && visible && selected?.ready &&
    selected.platform === "ios" && !selected.physical && (inventory?.iosAvailable || inventory?.target !== undefined)));
  const ready = !setup.blocked && (selected?.ready === true || (!inventory && session.previewReady === true));
  const currentFrame = frame && frame.target === target && activeKey(frame.device) === selectedKey ? frame : undefined;
  const videoMode = streamVideo && ready && visible && Boolean(selectedKey) && videoOff !== selectedKey && phoneVideoSupported();
  const currentVideo = videoMode && video?.key === selectedKey ? video : undefined;
  const showPoster = videoMode && !currentVideo && poster?.image && poster.target === target && activeKey(poster.device) === selectedKey;
  const hasScreen = Boolean(currentVideo || (!videoMode && currentFrame?.image));
  const agentActive = session.agentActive ?? session.agentEnabled;
  const canInput = !session.controlBlocked && (!agentActive || session.manual);
  // Touches follow the pointer. A host without live input replays each one as a gesture
  // when it ends; a connected iPhone takes only whole gestures.
  const liveTouch = Boolean(session.selected && !(session.selected.platform === "ios" && selected?.physical));
  const failed = t("phoneUse.failed");
  useEffect(() => () => {
    ++inputEpoch.current;
    clearTimeout(typingTimer.current);
    typed.current = "";
    releaseTouch();
  }, [taskId, selectedKey, canInput, visible, ready]);

  useEffect(() => {
    setVideoOff("");
    setVideo(undefined);
    setPoster(undefined);
  }, [taskId, selectedKey, visible, ready]);

  // Hiding the panel, like closing it, stops a recording and returns control to the Agent.
  const release = useRef(() => {});
  release.current = () => {
    stopRecording.current?.();
    const request = controlRequest.current;
    if (manual.current || request) {
      manual.current = false;
      void (request ?? Promise.resolve())
        .then(() => phoneCall(taskId, { type: "manual", enabled: false, owner: controlOwner }))
        .catch(() => {});
    }
  };
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      clearTimeout(typingTimer.current);
      release.current();
    };
  }, [taskId, controlOwner]);
  useEffect(() => { if (!visible) {
      release.current();
      setTool(undefined);
      setSourcesOpen(false);
      setConfirmStop(false);
    } }, [visible]);

  useEffect(() => {
    if (!visible) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    // A running helper can resume before the full ADB and simctl inventory arrives.
    let listed = false;
    const initial = revision.current;
    if (phoneVideoSupported()) {
      void phoneCall<DeviceState>(taskId, { type: "status" }).then(state => {
        if (!disposed && !listed && initial === revision.current && state.previewReady && state.selected?.platform === "ios") {
          setSession(state);
        }
      }).catch(() => { /* The full inventory below reports failures. */ });
    }
    // A full inventory runs simctl and adb, so it is read when something may have changed:
    // on showing the panel, after an operation, when the session changes, and on a slow
    // timer for devices started elsewhere. The session itself is cheap to read often.
    let listing = false;
    let again = false;
    let settling = false;
    let seen = "";
    let chosen = false;
    let statusTimer: ReturnType<typeof setTimeout>;
    async function list() {
      if (listing) { again = true; return; }
      listing = true;
      clearTimeout(timer);
      const tick = revision.current;
      try {
        const next = await phoneCall<DeviceInventory>(taskId, { type: "list" });
        if (!disposed && tick === revision.current) {
          listed = true;
          seen = sessionKey(next.session);
          chosen = Boolean(next.session.selected);
          const current = next.devices.find(device => sameDevice(next.session, device));
          settling = next.devices.some(device => device.starting) || Boolean(next.session.selected && !current?.ready);
          setInventory(next);
          setSession(next.session);
          setListError("");
        }
      } catch (reason) {
        if (!disposed) setListError(userFacingError(reason, failed));
      }
      listing = false;
      if (disposed) return;
      if (again) { again = false; void list(); return; }
      timer = setTimeout(resume, settling ? 2000 : chosen ? 30000 : 6000);
    }
    async function watch() {
      if (!document.hidden && listed && !listing) {
        try {
          const state = await phoneCall<DeviceState>(taskId, { type: "status" });
          if (!disposed && !listing && sessionKey(state) !== seen) void list();
        } catch { /* The inventory reports failures. */ }
      }
      if (!disposed) statusTimer = setTimeout(watch, 2000);
    }
    const resume = () => { if (!document.hidden) void list(); };
    refreshDevices.current = () => { if (!disposed) void list(); };
    void list();
    statusTimer = setTimeout(watch, 2000);
    document.addEventListener("visibilitychange", resume);
    window.addEventListener("focus", resume);
    return () => {
      disposed = true;
      clearTimeout(timer);
      clearTimeout(statusTimer);
      refreshDevices.current = () => {};
      document.removeEventListener("visibilitychange", resume);
      window.removeEventListener("focus", resume);
    };
  }, [taskId, failed, visible]);

  useEffect(() => {
    // Showing the panel again keeps this running device's last screen until a new frame replaces it.
    setFrame(previous => ready && previous && previous.target === target && activeKey(previous.device) === selectedKey ? previous : undefined);
    setFrameError("");
    releaseTouch();
    stopRecording.current?.();
    if (!ready || !visible) return;
    if (videoMode && session.selected) {
      // Keep the canvas while the document is hidden. Resume with a new key frame.
      const device = session.selected;
      let stopVideo = () => {};
      const startVideo = () => {
        if (document.hidden) return;
        let painted = false;
        const timer = device.platform === "ios" ? setTimeout(() => {
          void phoneCall<DeviceFrame>(taskId, { type: "frame" }).then(still => {
            if (!painted && activeKey(still.device) === selectedKey) setPoster({ ...still, target });
          }).catch(() => { /* Video and its normal fallback remain available. */ });
        }, 800) : undefined;
        const clearPoster = () => { painted = true; clearTimeout(timer); };
        const stop = startPhoneVideo({
          taskId, device, canvas: () => canvasNode.current,
          size: (width, height) => {
            clearPoster();
            setPoster(undefined);
            setVideo({ key: selectedKey, width, height });
          },
          failed: () => { clearPoster(); setPoster(undefined); setVideoOff(selectedKey); },
        });
        stopVideo = () => { clearPoster(); stop(); };
      };
      const visibility = () => { stopVideo(); stopVideo = () => {}; startVideo(); };
      startVideo();
      document.addEventListener("visibilitychange", visibility);
      return () => { stopVideo(); document.removeEventListener("visibilitychange", visibility); };
    }
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let previous: string | undefined;
    async function renderFrame() {
      try {
        if (!document.hidden) {
          const next = await phoneCall<DeviceFrame>(taskId, { type: "frame", previous, preview: true });
          if (!disposed && activeKey(next.device) === selectedKey) {
            previous = next.version;
            if (next.image) setFrame({ ...next, target });
            setFrameError("");
          }
        }
      } catch (reason) {
        if (!disposed) setFrameError(userFacingError(reason, failed));
      }
      if (!disposed) timer = setTimeout(renderFrame, document.hidden ? 500 : 50);
    }
    let stop = () => {};
    function start() {
      if (document.hidden || disposed) return;
      if (!streamVideo || !("__TAURI_INTERNALS__" in window)) { void renderFrame(); return; }
      const subscriptionId = ulid();
      const channel = new Channel<DeviceFrame | { error: string }>();
      let retired = false;
      channel.onmessage = next => {
        if (disposed || retired) return;
        if ("error" in next) { setFrameError(userFacingError(next.error, failed)); return; }
        if (activeKey(next.device) === selectedKey && next.image) { setFrame({ ...next, target }); setFrameError(""); }
      };
      const started = invoke("core_phone_watch", { taskId, device: session.selected, subscriptionId, onFrame: channel });
      void started.catch(() => { if (!retired && !disposed) void renderFrame(); });
      stop = () => {
        retired = true;
        void started.then(() => invoke("core_unsubscribe", { subscriptionId })).catch(() => {});
      };
    }
    const visibility = () => { stop(); clearTimeout(timer); if (!document.hidden) start(); };
    start();
    document.addEventListener("visibilitychange", visibility);
    return () => { disposed = true; clearTimeout(timer); stop(); document.removeEventListener("visibilitychange", visibility); };
  }, [taskId, ready, selectedKey, failed, visible, videoMode]);

  // The appearance button shows the one it switches to, so read the current one.
  useEffect(() => {
    setAppearance(null);
    if (!ready) return;
    let disposed = false;
    void phoneCall<DeviceSettings>(taskId, { type: "settings" })
      .then(settings => { if (!disposed) setAppearance(settings.appearance ?? null); })
      .catch(() => {});
    return () => { disposed = true; };
  }, [taskId, ready, selectedKey]);

  async function operation<T>(call: Parameters<typeof phoneCall>[1], done?: (result: T) => void) {
    if (busy) return;
    ++revision.current;
    setBusy(true);
    setError("");
    ++pending.current;
    try {
      await queue.current;
      const result = await phoneCall<T>(taskId, call);
      if (mounted.current) done?.(result);
    } catch (reason) {
      if (mounted.current) setError(userFacingError(reason, failed));
    } finally {
      --pending.current;
      ++revision.current;
      if (mounted.current) setBusy(false);
      refreshDevices.current();
    }
  }

  function toggleControl() {
    const enabled = !session.manual;
    const owner = enabled ? controlOwner : undefined;
    const request = operation<DeviceState>({ type: "manual", enabled, owner }, result => {
      manual.current = enabled && result.manual;
      setSession(result);
    });
    controlRequest.current = request;
    void request.finally(() => { if (controlRequest.current === request) controlRequest.current = null; });
  }

  // Input the device cannot take yet is dropped rather than queued behind it, and says so.
  const skippedTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  function skipped() {
    const message = t("phoneUse.inputSkipped");
    setError(message);
    clearTimeout(skippedTimer.current);
    skippedTimer.current = setTimeout(() => setError(current => current === message ? "" : current), 4000);
  }
  useEffect(() => () => clearTimeout(skippedTimer.current), []);

  function act(action: DeviceAction) {
    if (!canInput || !ready) return;
    if (busy || pending.current > 8) { skipped(); return; }
    const epoch = inputEpoch.current;
    ++pending.current;
    queue.current = queue.current.then(async () => {
      try {
        if (mounted.current && epoch === inputEpoch.current) await phoneCall(taskId, { type: "act", action, device: session.selected ?? undefined });
      } catch (reason) {
        if (mounted.current) setError(userFacingError(reason, failed));
      } finally {
        --pending.current;
      }
    });
  }

  // A live touch keeps its phases in order on the input queue. Pointer moves coalesce
  // into one queued move, so a fast drag never builds a backlog behind the device.
  function touch(phase: "begin" | "move" | "end", at: Point, device?: DeviceRef) {
    const epoch = inputEpoch.current;
    if (phase === "move") {
      const queued = nextMove.current !== undefined;
      nextMove.current = at;
      if (queued) return;
    }
    ++pending.current;
    queue.current = queue.current.then(async () => {
      let target = at;
      if (phase === "move") {
        target = nextMove.current ?? at;
        nextMove.current = undefined;
      }
      try {
        // An end is always sent once its touch began, or the simulator keeps the finger down.
        if (phase === "end" || (mounted.current && epoch === inputEpoch.current))
          await phoneCall(taskId, { type: "act", action: { type: "touch", phase, point: target }, device });
      } catch (reason) {
        if (mounted.current && phase !== "move") setError(userFacingError(reason, failed));
      } finally {
        --pending.current;
      }
    });
  }

  function releaseTouch() {
    const held = pointer.current;
    pointer.current = undefined;
    if (held?.live) touch("end", held.last, held.device);
  }

  function flushText() {
    clearTimeout(typingTimer.current);
    if (typed.current) act({ type: "text", text: typed.current });
    typed.current = "";
  }

  function enterText(text: string) {
    typed.current += text;
    clearTimeout(typingTimer.current);
    typingTimer.current = setTimeout(flushText, 55);
  }

  // A trackpad can deliver hundreds of events per second. Keep at most one
  // swipe in flight and one accumulated delta, never a backlog of gestures.
  useEffect(() => {
    const image: HTMLElement | null = videoMode ? canvasNode.current : imageNode.current;
    if (!image || !visible || !ready || !canInput || busy || !hasScreen) return;
    let disposed = false;
    let scheduled = false;
    let delta = 0;
    let x = 0.5;
    let y = 0.5;
    let timer: ReturnType<typeof setTimeout>;
    const swipe = () => {
      scheduled = false;
      if (disposed || document.hidden || pointer.current || Math.abs(delta) < 0.012) {
        delta = 0;
        return;
      }
      const mid = Math.max(0.08 + Math.abs(delta) / 2, Math.min(0.92 - Math.abs(delta) / 2, y));
      act({ type: "gesture", start: { x, y: mid + delta / 2 }, end: { x, y: mid - delta / 2 } });
      delta = 0;
      scheduled = true;
      void queue.current.then(() => {
        if (disposed) return;
        scheduled = false;
        if (delta) swipe();
      });
    };
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey || !event.deltaY || pointer.current) return;
      const bounds = image.getBoundingClientRect();
      if (!bounds.width || !bounds.height) return;
      event.preventDefault();
      x = Math.max(0.06, Math.min(0.94, (event.clientX - bounds.left) / bounds.width));
      y = (event.clientY - bounds.top) / bounds.height;
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? bounds.height : 1;
      const distance = event.deltaY * unit / bounds.height;
      if (distance * delta < 0) delta = 0;
      delta = Math.max(-0.62, Math.min(0.62, delta + distance));
      if (!scheduled) {
        scheduled = true;
        timer = setTimeout(swipe, 32);
      }
    };
    image.addEventListener("wheel", wheel, { passive: false });
    return () => {
      disposed = true;
      clearTimeout(timer);
      image.removeEventListener("wheel", wheel);
    };
  }, [taskId, selectedKey, canInput, visible, ready, busy, hasScreen, videoMode]);

  function openTool(next: Tool) {
    setTool(next);
    setToolValue("");
    setToolApp("");
    setToolOutput("");
    setToolError("");
    if (next === "inspect" || next === "apps") {
      setToolLoading(true);
      void phoneCall<{ summary?: string; tree?: string; apps?: string }>(taskId, { type: next })
        .then(result => setToolOutput(result.summary ?? result.tree ?? result.apps ?? ""))
        .catch(reason => setToolError(userFacingError(reason, failed)))
        .finally(() => setToolLoading(false));
    }
  }

  async function submitTool() {
    const value = toolValue.trim();
    if (!canInput || !ready || !tool || !value || toolLoading) return;
    let action: DeviceAction;
    switch (tool) {
      case "install": action = { type: tool, path: value }; break;
      case "launch":
      case "prepareInspector": action = { type: tool, app: value }; break;
      case "openUrl": action = { type: tool, url: value }; break;
      case "text": action = { type: tool, text: toolValue }; break;
      case "push":
        if (!toolApp.trim()) return;
        action = { type: tool, app: toolApp.trim(), payload: value };
        break;
      case "permission": action = { type: tool, app: value, permission, decision }; break;
      case "location": {
        const [latitude, longitude] = value.split(/[,\s]+/).map(Number);
        if (!(Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180)) {
          setToolError(t("phoneUse.locationInvalid"));
          return;
        }
        action = { type: tool, latitude, longitude };
        break;
      }
      default: return;
    }
    setToolLoading(true);
    setToolError("");
    try {
      await phoneCall(taskId, { type: "act", action, device: session.selected ?? undefined });
      setTool(undefined);
    } catch (reason) {
      setToolError(userFacingError(reason, failed));
    } finally {
      setToolLoading(false);
    }
  }

  function screenshot(attach = Boolean(onAttach)) {
    const canvas = canvasNode.current;
    if (currentVideo && canvas) {
      const name = `${session.selected?.platform ?? "device"}-screen.png`;
      canvas.toBlob(blob => { if (blob) deliverScreenshot(new File([blob], name, { type: "image/png" }), attach); }, "image/png");
      return;
    }
    const file = currentFrame && phoneScreenshot(currentFrame);
    if (file) deliverScreenshot(file, attach);
  }

  function deliverScreenshot(file: File, attach: boolean) {
    if (attach && onAttach) onAttach([file]);
    else void file.arrayBuffer().then(buffer => exportAttachment(file.name, new Uint8Array(buffer)))
      .catch(reason => setError(userFacingError(reason, failed)));
  }

  function toggleRecording() {
    if (stopRecording.current) { stopRecording.current(); return; }
    try {
      stopRecording.current = startPreviewRecording(() => videoMode ? canvasNode.current : imageNode.current, result => {
        stopRecording.current = null;
        if (result) {
          unsavedClips.delete(taskId);
          unsavedClips.set(taskId, result);
          if (unsavedClips.size > 4) unsavedClips.delete(unsavedClips.keys().next().value!);
        }
        if (mounted.current) {
          setRecording(false);
          if (result) setClip(result);
          else setError(failed);
        }
      }, 1280);
      setRecording(true);
    } catch { setError(failed); }
  }

  async function saveRecording() {
    if (!clip) return;
    const ext = clip.type.includes("mp4") ? "mp4" : "webm";
    try {
      if (await exportAttachment(`device-recording.${ext}`, new Uint8Array(await clip.arrayBuffer()))) {
        unsavedClips.delete(taskId);
        setClip(undefined);
      }
    } catch (reason) { setError(userFacingError(reason, failed)); }
  }

  const ios = session.selected?.platform === "ios";
  // The menus mark what the device has now, so read it before showing them.
  const readSettings = () => phoneCall<DeviceSettings>(taskId, { type: "settings" });
  async function textSizeMenu() {
    const current = (await readSettings().catch(() => ({} as DeviceSettings))).textSize;
    replaceContextMenu(([["small", "sizeSmall"], ["default", "sizeDefault"], ["large", "sizeLarge"], ["extraLarge", "sizeExtraLarge"]] as const)
      .map(([size, label]) => ({ label: t(`phoneUse.${label}`), hint: current === size ? "✓" : undefined, onSelect: () => act({ type: "textSize", size }) })));
  }
  async function accessibilityMenu() {
    const settings = await readSettings();
    replaceContextMenu(settingOrder.filter(setting => typeof settings[setting] === "boolean").map(setting => ({
      label: t(`phoneUse.${setting}`), hint: settings[setting] ? "✓" : undefined,
      onSelect: () => act({ type: "setting", setting, enabled: !settings[setting] }),
    })));
  }
  const title = tool ? t(`phoneUse.${tool}`) : "";
  const openDevice = (device: Device) => {
    const ref = { id: device.id, platform: device.platform };
    releaseTouch();
    setOpening(hostKey(device));
    const nextHost = device.target === undefined ? target : device.target;
    const request = inventory?.target !== undefined || nextHost !== target
      ? { type: "openDevice" as const, device: ref, target: nextHost, boot: !device.ready }
      : { type: device.ready ? "select" as const : "boot" as const, device: ref };
    void operation<DeviceState>(request, next => {
      setListError("");
      if (nextHost !== target) {
        setFrame(undefined);
        setPoster(undefined);
        setVideo(undefined);
        setInventory({ devices: [device], session: next, target: nextHost, available: true });
      }
      setSession(next);
    })
      .finally(() => { if (mounted.current) setOpening(undefined); });
  };
  function leave() {
    const close = () => {
      releaseTouch();
      void operation<DeviceState>({ type: "close" }, state => {
        manual.current = false;
        setSession(state);
        if (listError) catalog.refresh();
      });
    };
    if (session.manual && shell) shell.leave(close);
    else close();
  }
  // The video canvas and the still image take the same touches.
  const screenEvents = {
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      if (!canInput || busy || event.button !== 0 || !event.isPrimary || !hasScreen) return;
      flushText();
      releaseTouch();
      event.currentTarget.setPointerCapture(event.pointerId);
      const start = point(event);
      const device = session.selected ?? undefined;
      pointer.current = { id: event.pointerId, start, last: start, live: liveTouch, device };
      if (liveTouch) touch("begin", start, device);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const held = pointer.current;
      if (!held?.live || held.id !== event.pointerId) return;
      held.last = point(event);
      touch("move", held.last, held.device);
    },
    onPointerUp: (event: PointerEvent<HTMLElement>) => {
      const held = pointer.current;
      if (held?.id !== event.pointerId) return;
      held.last = point(event);
      if (held.live) releaseTouch();
      else {
        pointer.current = undefined;
        if (!canInput) return;
        act({ type: "gesture", start: held.start, end: held.last });
      }
      field.current?.focus({ preventScroll: true });
    },
    onPointerCancel: releaseTouch,
    onLostPointerCapture: releaseTouch,
  };
  const shownSize = currentVideo ?? currentFrame;
  const landscape = Boolean(shownSize && shownSize.width > shownSize.height);
  const android = session.selected?.platform === "android";
  const nextAppearance = appearance === "dark" ? "light" : "dark";
  const controls: { icon: keyof typeof glyphs; label: string; action: DeviceAction; hidden?: boolean }[] = [
    { icon: "back", label: t("phoneUse.back"), action: { type: "key", key: "back" }, hidden: !android },
    { icon: "home", label: t("phoneUse.home"), action: { type: "key", key: "home" } },
    { icon: "recents", label: t("phoneUse.recents"), action: { type: "key", key: "recents" }, hidden: !android },
    { icon: "rotate", label: t("phoneUse.rotate"), action: { type: "rotate", orientation: landscape ? "portrait" : "landscape" } },
  ];
  const state = (device: Device) => t(device.ready ? "phoneUse.running" : device.starting ? "phoneUse.starting" : "phoneUse.stopped");
  const describe = (device: Device, includeKind = false) => [device.version || (device.platform === "ios" ? "iOS" : "Android"), includeKind && t(device.physical ? "phoneUse.physical" : "phoneUse.simulator"), state(device)]
    .filter(Boolean).join(" · ");
  const tabLabel = (device: Device) => multiple ? device.name + " · " + hostName(device.target) : device.name;
  const tabDetails = (device: Device) => {
    const current = catalog.devices.find(item => hostKey(item) === hostKey(device)) ?? (catalog.hosts.includes(device.target ?? null) ? device : undefined);
    return tabLabel(device) + " · " + (current ? describe(current, true) : t("backendText.targetDeviceNotConnected"));
  };
  const screenLabel = selected?.name ?? t("phoneUse.simulator");

  // An operation's failure stays until it is closed; preview and listing failures clear themselves.
  const errors = <>
    {error && <InlineError className="phone-panel-error" onDismiss={() => setError("")}>{error}</InlineError>}
    {[...new Set([frameError, listError])].filter(text => text && text !== error)
      .map(text => <InlineError key={text} className="phone-panel-error">{text}</InlineError>)}
  </>;
  const shell = useWorkspaceStatus("phone", visible, recording ? "recording" : frameError ? "error" : ready ? "active" : undefined,
    recording ? "recording" : session.manual ? "manual" : undefined, taskId);
  const deviceView = <>
    <div className="phone-device-bar">
      <button type="button" className="panel-toggle" aria-label={t("phoneUse.allDevices")} data-tooltip={t("phoneUse.allDevices")}
        disabled={busy || recording || (session.manual && !shell)} onClick={leave}><Glyph icon="chevron" /></button>
      <div className="phone-device-title">
        <strong>{selected ? [selected.version || (selected.platform === "ios" ? "iOS" : "Android"),
          t(selected.physical ? "phoneUse.physical" : "phoneUse.simulator")].join(" · ") : screenLabel}</strong>
        {selected && <span>{state(selected)}</span>}
      </div>
      {selected && !selected.ready && !selected.starting && <DialogButton tone="primary" disabled={busy}
        onClick={() => openDevice(selected)}>{t("phoneUse.boot")}</DialogButton>}
      <button ref={stopButton} className="panel-toggle" type="button" aria-label={t("phoneUse.more")} data-tooltip={t("phoneUse.more")} aria-haspopup="menu"
        onClick={event => showContextMenu(event, [
          selected?.physical && session.selected && {label:t("phoneUse.ime"),hint:session.testIme?"✓":undefined,disabled:busy||!canInput,onSelect:()=>{
            if(session.selected)void operation<DeviceState>({type:"testIme",device:session.selected,enabled:!session.testIme},setSession);
          }},
          // As in the browser panel: the screenshot button attaches when there is a composer, the menu also saves.
          !!onAttach && hasScreen && { label: t("phoneUse.screenshot"), onSelect: () => screenshot(false) },
          ready && canInput && { label: t("phoneUse.lock"), onSelect: () => act({ type: "key", key: "lock" }) },
          ready && canInput && !selected?.physical && { label: `${t("phoneUse.stop")}…`, onSelect: () => setConfirmStop(true) },
        ], event.currentTarget)}><Glyph icon="more" /></button>
    </div>
    {(agentActive || session.manual || session.controlBlocked) && <div className="phone-panel-access">
      <span>{t(session.controlBlocked ? "phoneUse.controlBlocked" : canInput ? "phoneUse.userControl" : "phoneUse.agentControl")}</span>
      {!session.controlBlocked && (agentActive || session.manual) && <DialogButton disabled={busy || recording} onClick={toggleControl}>
        {t(session.manual ? "phoneUse.release" : "phoneUse.takeover")}
      </DialogButton>}
    </div>}
    {errors}
    {setup.feedback && <div className="phone-setup-status">{setup.feedback}</div>}
    <div className="phone-stage" data-rail={ready || undefined}>
      <div className="phone-frame" data-platform={session.selected?.platform} data-landscape={landscape || undefined}>
        {videoMode && <canvas key={selectedKey} ref={canvasNode} role="img" aria-label={screenLabel} className={canInput ? "is-interactive" : undefined}
          style={currentVideo ? undefined : { display: "none" }} {...screenEvents} />}
        {!videoMode && currentFrame?.image && <img ref={imageNode} src={`data:${currentFrame.mimeType ?? "image/png"};base64,${currentFrame.image}`} alt={screenLabel} draggable={false}
          className={canInput ? "is-interactive" : undefined} {...screenEvents} />}
        {showPoster && <img src={`data:image/png;base64,${poster.image}`} alt={screenLabel} draggable={false} />}
        {!setup.blocked && !hasScreen && !showPoster && <div className="phone-frame-screen">
            {selected && !ready && !busy && !selected.starting
              ? <p className="phone-panel-status">{t("phoneUse.startPreview")}</p>
              : !frameError && <LoadingStatus layout="panel">{t(selected?.starting || busy ? "phoneUse.starting" : "phoneUse.loading")}</LoadingStatus>}
          </div>}
      </div>
      {ready && <div className="phone-rail" role="toolbar" aria-orientation="vertical" aria-label={t("phoneUse.controls")}>
        {controls.filter(control => !control.hidden).map(({ icon, label, action }) => <button key={icon} type="button" data-tooltip={label}
          aria-label={label} disabled={!canInput || busy} onClick={() => act(action)}><Glyph icon={icon} /></button>)}
        <span className="phone-rail-divider" aria-hidden="true" />
        <button type="button" data-tooltip={t(`phoneUse.${nextAppearance}`)} aria-label={t(`phoneUse.${nextAppearance}`)} disabled={!canInput || busy}
          onClick={() => { act({ type: "appearance", appearance: nextAppearance }); setAppearance(nextAppearance); }}>
          <Glyph icon={nextAppearance === "dark" ? "moon" : "sun"} />
        </button>
        <button type="button" data-tooltip={t(onAttach ? "phoneUse.attach" : "phoneUse.screenshot")}
          aria-label={t(onAttach ? "phoneUse.attach" : "phoneUse.screenshot")} disabled={!hasScreen} onClick={() => screenshot()}><Glyph icon="screenshot" /></button>
        <button type="button" className={recording ? "is-recording" : undefined} aria-pressed={recording}
          data-tooltip={t(recording ? "phoneUse.stopRecording" : "phoneUse.record")} aria-label={t(recording ? "phoneUse.stopRecording" : "phoneUse.record")}
          disabled={!recording && !hasScreen} onClick={toggleRecording}><Glyph icon="record" /></button>
        {clip && <button type="button" data-tooltip={t("phoneUse.saveRecording")} aria-label={t("phoneUse.saveRecording")}
          onClick={() => void saveRecording()}><Glyph icon="download" /></button>}
        <button ref={buttons} type="button" data-tooltip={t("phoneUse.tools")} aria-label={t("phoneUse.tools")} aria-haspopup="menu"
          onClick={event => showContextMenu(event, [
            { label: t("phoneUse.inspect"), onSelect: () => openTool("inspect") },
            ios && { label: `${t("phoneUse.prepareInspector")}…`, disabled: !canInput, onSelect: () => openTool("prepareInspector") },
            { label: t("phoneUse.apps"), onSelect: () => openTool("apps") },
            "separator",
            ...(["text", "launch", "install", "openUrl"] as const).map(item => ({
              label: `${t(`phoneUse.${item}`)}…`, disabled: !canInput, onSelect: () => openTool(item),
            })),
            "separator",
            { label: t("phoneUse.textSize"), disabled: !canInput, onSelect: textSizeMenu },
            { label: t("phoneUse.accessibility"), disabled: !canInput, onSelect: accessibilityMenu },
            "separator",
            // Only the Android Emulator can set a location, not a connected phone.
            !selected?.physical && { label: `${t("phoneUse.location")}…`, disabled: !canInput, onSelect: () => openTool("location") },
            ios && { label: t("phoneUse.clearLocation"), disabled: !canInput, onSelect: () => act({ type: "clearLocation" }) },
            { label: `${t("phoneUse.permission")}…`, disabled: !canInput, onSelect: () => openTool("permission") },
            ios && { label: `${t("phoneUse.push")}…`, disabled: !canInput, onSelect: () => openTool("push") },
          ], event.currentTarget)}><Glyph icon="tools" /></button>
      </div>}
      {hasScreen && canInput && <textarea className="phone-keyboard" ref={field} tabIndex={-1} aria-label={t("phoneUse.text")}
        autoComplete="off" spellCheck={false} onCompositionStart={() => { composition.current = true; }}
        onCompositionEnd={event => {
          composition.current = false;
          enterText(event.currentTarget.value);
          event.currentTarget.value = "";
        }}
        onChange={event => {
          if (!composition.current) {
            enterText(event.currentTarget.value);
            event.currentTarget.value = "";
          }
        }}
        onKeyDown={event => {
          if (composition.current || event.nativeEvent.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
          const key = editingKeys[event.key];
          // Shift+Tab leaves the screen for the panel's controls.
          if (!key || (key === "tab" && event.shiftKey)) return;
          event.preventDefault();
          flushText();
          act({ type: "key", key });
        }} />}
    </div>
  </>;

  const groups = [
    { kind: "simulator", title: t("phoneUse.simulators"), devices: catalog.devices.filter(device => !device.physical) },
    { kind: "physical", title: t("phoneUse.physicalDevices"), devices: catalog.devices.filter(device => device.physical) },
  ].filter(group => group.devices.length);
  const deviceList = <div className="phone-devices">
    {error && <InlineError className="phone-panel-error" onDismiss={() => setError("")}>{error}</InlineError>}
    {listError && listError !== error && <InlineError className="phone-panel-error">{listError}</InlineError>}
    {catalog.failures.map(id => <InlineError key={id ?? "local"} onRetry={catalog.refresh}>
      {hostName(id)} · {t("backendText.targetDeviceNotConnected")}
    </InlineError>)}
    {!groups.length && ((!inventory && !listError) || catalog.pending) && <LoadingStatus layout="panel">{t("phoneUse.finding")}</LoadingStatus>}
    {inventory && !catalog.pending && !groups.length && <div className="phone-panel-empty">
      <PhoneIcon />
      <strong>{t("phoneUse.emptyTitle")}</strong>
      <p>{t(catalog.available ? "phoneUse.empty" : "phoneUse.setup")}</p>
    </div>}
    {groups.map(({ kind, title, devices }) => <section key={kind} data-kind={kind} className="phone-device-group" aria-labelledby={`phone-group-${kind}`}>
      <h3 id={`phone-group-${kind}`}>{title}</h3>
      {(["ios", "android"] as const).map(platform => {
        const rows = devices.filter(device => device.platform === platform);
        if (!rows.length) return null;
        const headingId = `phone-group-${kind}-${platform}`;
        return <div key={platform} className="phone-device-platform">
          <h4 id={headingId}>{platform === "ios" ? "iOS" : "Android"}</h4>
          <ul aria-labelledby={headingId}>
            {rows.map(device => {
              const label = t(device.ready ? "phoneUse.open" : "phoneUse.boot");
              return <li key={hostKey(device)} className="phone-device-row" data-platform={device.platform} data-running={device.ready || undefined}>
                <span className="phone-device-tile" aria-hidden="true"><PhoneIcon /></span>
                <span className="phone-device-text"><strong>{device.name}</strong><span>{describe(device)}</span></span>
                {multiple && <span className="phone-source-name" data-tooltip={hostName(device.target)}>{hostName(device.target)}</span>}
                {device.starting || opening === hostKey(device) && !device.ready
                  ? <LoadingStatus>{t("phoneUse.starting")}</LoadingStatus>
                  : <DialogButton tone={device.ready ? "primary" : "default"} aria-label={`${label} ${tabLabel(device)}`}
                    disabled={busy || recording || session.manual} onClick={() => openDevice(device)}>
                    <Glyph icon={device.ready ? "open" : "play"} />{label}
                  </DialogButton>}
              </li>;
            })}
          </ul>
        </div>;
      })}
    </section>)}
  </div>;


  return <aside className="phone-panel" aria-label={t("phoneUse.title")}
    hidden={!visible} style={visible ? dock.style : { display: "none" }}>
    {!shell && <header className="phone-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="phone" onChange={onWorkspaceTab} onBrowser={onBrowser} onPhone={() => {}} />
        : <><PhoneIcon /><strong>{t("phoneUse.title")}</strong></>}
      {dock.controls}
    </header>}
    <div className="preview-tabs phone-tabs workspace-toolbar">
      {tabs.length ? <TabBar label={t("phoneUse.title")} selected={selectedKey} onSelect={id => {
        if (busy || recording || session.manual || id === selectedKey) return;
        const device = catalog.devices.find(item => hostKey(item) === id) ??
          tabs.find(item => hostKey(item) === id && item.target !== target && catalog.hosts.includes(item.target ?? null));
        if (device) openDevice(device);
        else { setError(t("backendText.targetDeviceNotConnected")); refreshDevices.current(); catalog.refresh(); }
      }} items={tabs.map(device => ({
        id: hostKey(device), label: tabLabel(device), tooltip: tabDetails(device),
        close: {
          label: t("common.close"), disabled: busy || (hostKey(device) === selectedKey && (recording || session.manual)),
          onClose: () => {
            const remove = () => setTabs(items => items.filter(item => hostKey(device) !== hostKey(item)));
            if (hostKey(device) === selectedKey) void operation<DeviceState>({type:"close"}, next => { setSession(next); remove(); });
            else remove();
          },
        },
      }))}/> : <span>{t("phoneUse.allDevices")}</span>}
      {session.selected && <button className="panel-toggle" aria-label={t("phoneUse.addDevice")} data-tooltip={t("phoneUse.addDevice")} type="button" disabled={busy || recording || (session.manual && !shell)} onClick={leave}><Glyph icon="plus" /></button>}
      {!session.selected && <button className="panel-toggle" type="button" disabled={busy}
        aria-label={t("reviewPanel.refresh")} data-tooltip={t("reviewPanel.refresh")}
        onClick={() => { refreshDevices.current(); catalog.refresh(); }}><Glyph icon="refresh" /></button>}
      {deviceSetup && <button ref={sourcesButton} className="panel-toggle" type="button" aria-haspopup="dialog" aria-expanded={sourcesOpen}
        aria-label={t("phoneUse.sources")} data-tooltip={t("phoneUse.sources")} onClick={() => setSourcesOpen(true)}>
        <Glyph icon="sources" />
      </button>}
    </div>
    {sourcesOpen && visible && <PhoneSourceSettings returnFocus={sourcesButton} detachedTask={shell?.standalone ? taskId : undefined}
      onClose={() => setSourcesOpen(false)} onManage={onManageTargets && (() => {
        setSourcesOpen(false);
        if (shell) shell.leave(onManageTargets);
        else onManageTargets();
      })} />}
    {session.selected ? deviceView : deviceList}
    {confirmStop && <ConfirmDialog title={t("phoneUse.stop")} tone="danger" returnFocus={stopButton} confirmLabel={t("phoneUse.stop")}
      busy={busy} onCancel={() => setConfirmStop(false)}
      onConfirm={() => void operation<DeviceState>({ type: "stop" }, state => { setSession(state); setConfirmStop(false); })}>
      <p>{t("phoneUse.stopHint")}</p>
    </ConfirmDialog>}
    {tool && <AppDialog title={title} returnFocus={buttons} onCancel={() => { if (!toolLoading) setTool(undefined); }}
      onSubmit={tool === "inspect" || tool === "apps" ? undefined : () => void submitTool()} actions={<>
        <DialogButton disabled={toolLoading} onClick={() => setTool(undefined)}>{t("common.close")}</DialogButton>
        {tool === "inspect" || tool === "apps"
          ? <DialogButton disabled={!toolOutput} onClick={() => void copyText(toolOutput).catch(reason => setToolError(userFacingError(reason, failed)))}>{t("common.copy")}</DialogButton>
          : <DialogButton type="submit" tone="primary" disabled={!toolValue.trim() || (tool === "push" && !toolApp.trim()) || toolLoading || !canInput}>{title}</DialogButton>}
      </>}>
      {toolLoading && <LoadingStatus>{t("phoneUse.loading")}</LoadingStatus>}
      {toolError && <InlineError>{toolError}</InlineError>}
      {tool === "inspect" || tool === "apps"
        ? toolOutput && <pre className="phone-tool-output" tabIndex={0}>{toolOutput}</pre>
        : <>
          {tool === "push" && <input data-dialog-default aria-label={t("phoneUse.appId")} value={toolApp} placeholder="com.example.app"
            onChange={event => setToolApp(event.currentTarget.value)} />}
          {tool === "permission" && <label htmlFor="phone-permission-app">{t("phoneUse.appId")}</label>}
          <input id={tool === "permission" ? "phone-permission-app" : undefined} data-dialog-default={tool === "push" ? undefined : true} aria-label={tool === "push" ? t("phoneUse.message") : tool === "permission" || tool === "prepareInspector" ? t("phoneUse.appId") : title}
            value={toolValue} onChange={event => setToolValue(event.currentTarget.value)}
            placeholder={tool === "install" ? "build/MyApp.app" : tool === "launch" || tool === "permission" || tool === "prepareInspector" ? "com.example.app" : tool === "openUrl" ? "https://example.com" : tool === "location" ? "37.3349, -122.0090" : undefined} />
          {tool === "permission" && <div className="phone-tool-row">
            <label>{t("phoneUse.permissionKind")}
              <SelectField aria-label={t("phoneUse.permissionKind")} value={permission} onChange={event => setPermission(event.currentTarget.value as Permission)}>
                {devicePermissions.filter(item => ios || !iosOnlyPermissions.has(item)).map(item => <option key={item} value={item}>{t(`phoneUse.${permissionLabels[item]}`)}</option>)}
              </SelectField>
            </label>
            <div className="phone-decision">
              <span>{t("phoneUse.decision")}</span>
              <SegmentedControl label={t("phoneUse.decision")} value={decision} onChange={setDecision}
                options={(["grant", "revoke", "reset"] as const).map(value => ({ value, label: t(`phoneUse.${value}`) }))} />
            </div>
          </div>}
        </>}
    </AppDialog>}
  </aside>;
}
