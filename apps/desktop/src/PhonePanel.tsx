import { useEffect, useRef, useState, type ComponentProps, type PointerEvent } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { ulid } from "ulid";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { InlineError } from "./InlineError";
import { LoadingStatus } from "./LoadingStatus";
import { replaceContextMenu, showContextMenu } from "./ContextMenu";
import { WorkspaceTabs, type WorkspaceTab } from "./WorkspaceTabs";
import { copyText } from "./clipboard";
import { exportAttachment } from "./attachmentExport";
import { startPreviewRecording } from "./previewRecording";
import { useI18n } from "./i18n";
import { userFacingError } from "./userFacingError";
import { deviceKey, devicePermissions, iosOnlyPermissions, noDevice, phoneCall, phoneScreenshot, type Device, type DeviceAction, type DeviceFrame, type DeviceInventory, type DeviceSetting, type DeviceSettings, type DeviceState, type Point } from "./phoneUse";
import "./agentManagement.css";
import "./phonePanel.css";

const glyphs = {
  phone: "M8 2.5h8a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2ZM11 18.5h2",
  close: "m6 6 12 12M18 6 6 18",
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
} as const;

function Glyph({ icon }: { icon: keyof typeof glyphs }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={icon === "more" ? 3 : 1.6}
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={glyphs[icon]} /></svg>;
}

export function PhoneIcon() { return <Glyph icon="phone" />; }

function point(event: PointerEvent<HTMLImageElement>): Point {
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

export function PhonePanel({ taskId, visible = true, onClose, onAttach, onBrowser, onWorkspaceTab }: {
  taskId: string; onClose: () => void; onAttach?: (files: File[]) => void;
  /** A hidden panel stays mounted, like the other workspace tabs, but reads nothing. */
  visible?: boolean;
  onBrowser?: () => void; onWorkspaceTab?: (tab: WorkspaceTab) => void;
}) {
  const { t } = useI18n();
  const [inventory, setInventory] = useState<DeviceInventory>();
  const [session, setSession] = useState<DeviceState>(noDevice);
  const [frame, setFrame] = useState<DeviceFrame>();
  const [error, setError] = useState("");
  const [listError, setListError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirmStop, setConfirmStop] = useState(false);
  const [clip, setClip] = useState(() => unsavedClips.get(taskId));
  const [recording, setRecording] = useState(false);
  const stopRecording = useRef<(() => void) | null>(null);
  const imageNode = useRef<HTMLImageElement>(null);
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
  const pointer = useRef<{ id: number; start: Point } | undefined>(undefined);
  const field = useRef<HTMLTextAreaElement>(null);
  const buttons = useRef<HTMLButtonElement>(null);
  const stopButton = useRef<HTMLButtonElement>(null);
  const mounted = useRef(false);
  const revision = useRef(0);
  const queue = useRef(Promise.resolve());
  const pending = useRef(0);
  const typed = useRef("");
  const typingTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const composition = useRef(false);
  const manual = useRef(false);
  const [controlOwner] = useState(ulid);
  const controlRequest = useRef<Promise<void> | null>(null);
  const selected = inventory?.devices.find(device => sameDevice(session, device));
  const selectedKey = session.selected ? deviceKey(session.selected) : "";
  const ready = selected?.ready === true;
  const currentFrame = frame && deviceKey(frame.device) === selectedKey ? frame : undefined;
  const canInput = !session.controlBlocked && (!session.agentEnabled || session.manual);
  const failed = t("phoneUse.failed");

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
  useEffect(() => { if (!visible) release.current(); }, [visible]);

  useEffect(() => {
    if (!visible) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function list() {
      const tick = revision.current;
      try {
        const next = await phoneCall<DeviceInventory>(taskId, { type: "list" });
        if (!disposed && tick === revision.current) {
          setInventory(next);
          setSession(next.session);
          setListError("");
        }
      } catch (reason) {
        if (!disposed) setListError(userFacingError(reason, failed));
      }
      if (!disposed) timer = setTimeout(list, 1800);
    }
    void list();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, failed, visible]);

  useEffect(() => {
    // Showing the panel again keeps this running device's last screen until a new frame replaces it.
    setFrame(previous => ready && previous && deviceKey(previous.device) === selectedKey ? previous : undefined);
    setFrameError("");
    pointer.current = undefined;
    stopRecording.current?.();
    if (!ready || !visible) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let previous: string | undefined;
    async function renderFrame() {
      try {
        if (!document.hidden && pending.current === 0) {
          const next = await phoneCall<DeviceFrame>(taskId, { type: "frame", previous, preview: true });
          if (!disposed && deviceKey(next.device) === selectedKey) {
            previous = next.version;
            if (next.image) setFrame(next);
            setFrameError("");
          }
        }
      } catch (reason) {
        if (!disposed) setFrameError(userFacingError(reason, failed));
      }
      if (!disposed) timer = setTimeout(renderFrame, 115);
    }
    let stop = () => {};
    function start() {
      if (document.hidden || disposed) return;
      if (!("__TAURI_INTERNALS__" in window)) { void renderFrame(); return; }
      const subscriptionId = ulid();
      const channel = new Channel<DeviceFrame | { error: string }>();
      let retired = false;
      channel.onmessage = next => {
        if (disposed || retired) return;
        if ("error" in next) { setFrameError(userFacingError(next.error, failed)); return; }
        if (deviceKey(next.device) === selectedKey && next.image) { setFrame(next); setFrameError(""); }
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
  }, [taskId, ready, selectedKey, failed, visible]);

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

  function act(action: DeviceAction) {
    if (!canInput || !ready || busy || pending.current > 8) return;
    ++pending.current;
    queue.current = queue.current.then(async () => {
      try {
        if (mounted.current) await phoneCall(taskId, { type: "act", action, device: session.selected ?? undefined });
      } catch (reason) {
        if (mounted.current) setError(userFacingError(reason, failed));
      } finally {
        --pending.current;
      }
    });
  }

  function flushText() {
    clearTimeout(typingTimer.current);
    if (typed.current) act({ type: "text", text: typed.current });
    typed.current = "";
  }

  function enterText(text: string) {
    typed.current += text;
    clearTimeout(typingTimer.current);
    typingTimer.current = setTimeout(flushText, 100);
  }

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

  function screenshot() {
    const file = currentFrame && phoneScreenshot(currentFrame);
    if (!file) return;
    if (onAttach) onAttach([file]);
    else void file.arrayBuffer().then(buffer => exportAttachment(file.name, new Uint8Array(buffer)))
      .catch(reason => setError(userFacingError(reason, failed)));
  }

  function toggleRecording() {
    if (stopRecording.current) { stopRecording.current(); return; }
    try {
      stopRecording.current = startPreviewRecording(() => imageNode.current, result => {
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

  const ios = selected?.platform === "ios";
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
  const close = t("phoneUse.hide");
  const title = tool ? t(`phoneUse.${tool}`) : "";
  const openDevice = (device: Device) => {
    const ref = { id: device.id, platform: device.platform };
    setOpening(deviceKey(device));
    void operation<DeviceState>(device.ready ? { type: "select", device: ref } : { type: "boot", device: ref }, setSession)
      .finally(() => { if (mounted.current) setOpening(undefined); });
  };
  const leave = () => void operation<DeviceState>({ type: "close" }, setSession);
  const setAgent = (enabled: boolean) => void operation<DeviceState>({ type: "allowAgent", enabled }, setSession);
  const landscape = Boolean(currentFrame && currentFrame.width > currentFrame.height);
  const android = session.selected?.platform === "android";
  const nextAppearance = appearance === "dark" ? "light" : "dark";
  const controls: { icon: keyof typeof glyphs; label: string; action: DeviceAction; hidden?: boolean }[] = [
    { icon: "back", label: t("phoneUse.back"), action: { type: "key", key: "back" }, hidden: !android },
    { icon: "home", label: t("phoneUse.home"), action: { type: "key", key: "home" } },
    { icon: "recents", label: t("phoneUse.recents"), action: { type: "key", key: "recents" }, hidden: !android },
    { icon: "rotate", label: t("phoneUse.rotate"), action: { type: "rotate", orientation: landscape ? "portrait" : "landscape" } },
  ];
  const state = (device: Device) => t(device.ready ? "phoneUse.running" : device.starting ? "phoneUse.starting" : "phoneUse.stopped");
  const describe = (device: Device) => [device.version ?? (device.platform === "ios" ? "iOS" : "Android"), device.physical && t("phoneUse.physical"), state(device)]
    .filter(Boolean).join(" · ");
  const screenLabel = selected?.name ?? t("phoneUse.simulator");

  const deviceView = <>
    <div className="phone-device-bar">
      <button type="button" className="panel-toggle" aria-label={t("phoneUse.allDevices")} data-tooltip={t("phoneUse.allDevices")}
        disabled={busy} onClick={leave}><Glyph icon="chevron" /></button>
      <div className="phone-device-title">
        <strong>{screenLabel}</strong>
        {selected && <span>{describe(selected)}</span>}
      </div>
      {selected && !ready && !selected.starting && <DialogButton tone="primary" disabled={busy || !canInput}
        onClick={() => openDevice(selected)}>{t("phoneUse.boot")}</DialogButton>}
      <button ref={stopButton} className="panel-toggle" type="button" aria-label={t("phoneUse.more")} data-tooltip={t("phoneUse.more")} aria-haspopup="menu"
        onClick={event => showContextMenu(event, [
          { label: t("phoneUse.allowAgent"), hint: session.agentEnabled ? "✓" : undefined, onSelect: () => setAgent(!session.agentEnabled) },
          inventory?.iosAvailable && { label: t("phoneUse.setupIos"), disabled: busy, onSelect: () => void operation({ type: "setupIos" }) },
          clip && { label: t("phoneUse.saveRecording"), onSelect: () => void saveRecording() },
          ready && canInput && { label: t("phoneUse.lock"), onSelect: () => act({ type: "key", key: "lock" }) },
          ready && canInput && !selected?.physical && { label: `${t("phoneUse.stop")}…`, onSelect: () => setConfirmStop(true) },
        ], event.currentTarget)}><Glyph icon="more" /></button>
    </div>
    {(session.agentEnabled || session.manual || session.controlBlocked) && <div className="phone-panel-access">
      <span>{t(session.controlBlocked ? "phoneUse.controlBlocked" : session.manual ? "phoneUse.userControl" : "phoneUse.agentControl")}</span>
      {!session.controlBlocked && <DialogButton disabled={busy} onClick={toggleControl}>
        {t(session.manual ? "phoneUse.release" : "phoneUse.takeover")}
      </DialogButton>}
    </div>}
    {(error || frameError || listError) && <InlineError className="phone-panel-error">{error || frameError || listError}</InlineError>}
    <div className="phone-stage" data-rail={ready || undefined}>
      <div className="phone-frame" data-platform={session.selected?.platform} data-landscape={landscape || undefined}>
        {currentFrame?.image
          ? <img ref={imageNode} src={`data:${currentFrame.mimeType ?? "image/png"};base64,${currentFrame.image}`} alt={screenLabel} draggable={false}
            className={canInput ? "is-interactive" : undefined}
            onPointerDown={event => {
              if (!canInput || busy || event.button !== 0 || !event.isPrimary || !event.currentTarget.naturalWidth) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              pointer.current = { id: event.pointerId, start: point(event) };
            }}
            onPointerUp={event => {
              const start = pointer.current;
              pointer.current = undefined;
              if (start?.id !== event.pointerId || !canInput) return;
              act({ type: "gesture", start: start.start, end: point(event) });
              field.current?.focus({ preventScroll: true });
            }}
            onPointerCancel={() => { pointer.current = undefined; }} />
          : <div className="phone-frame-screen">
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
          aria-label={t(onAttach ? "phoneUse.attach" : "phoneUse.screenshot")} disabled={!currentFrame} onClick={screenshot}><Glyph icon="screenshot" /></button>
        <button type="button" className={recording ? "is-recording" : undefined} aria-pressed={recording}
          data-tooltip={t(recording ? "phoneUse.stopRecording" : "phoneUse.record")} aria-label={t(recording ? "phoneUse.stopRecording" : "phoneUse.record")}
          disabled={!recording && !currentFrame} onClick={toggleRecording}><Glyph icon="record" /></button>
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
      {currentFrame && canInput && <textarea className="phone-keyboard" ref={field} tabIndex={-1} aria-label={t("phoneUse.text")}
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
          if (!composition.current && event.key === "Enter") {
            event.preventDefault();
            flushText();
            act({ type: "key", key: "enter" });
          }
        }} />}
    </div>
  </>;

  const groups = (["ios", "android"] as const)
    .map(platform => ({ platform, devices: inventory?.devices.filter(device => device.platform === platform) ?? [] }))
    .filter(group => group.devices.length);
  const deviceList = <div className="phone-devices">
    {(error || listError) && <InlineError className="phone-panel-error">{error || listError}</InlineError>}
    {!inventory && !listError && <LoadingStatus layout="panel">{t("phoneUse.finding")}</LoadingStatus>}
    {inventory && !groups.length && <div className="phone-panel-empty">
      <PhoneIcon />
      <strong>{t("phoneUse.emptyTitle")}</strong>
      <p>{t(inventory.available ? "phoneUse.empty" : "phoneUse.setup")}</p>
    </div>}
    {groups.map(({ platform, devices }) => <section key={platform} className="phone-device-group" aria-labelledby={`phone-group-${platform}`}>
      <h3 id={`phone-group-${platform}`}>{t(platform === "ios" ? "phoneUse.iosSimulators" : "phoneUse.androidDevices")}</h3>
      <ul>
        {devices.map(device => {
          const label = t(device.ready ? "phoneUse.open" : "phoneUse.boot");
          return <li key={deviceKey(device)} className="phone-device-row" data-running={device.ready || undefined}>
            <span className="phone-device-tile" aria-hidden="true"><PhoneIcon /></span>
            <span className="phone-device-text"><strong>{device.name}</strong><span>{describe(device)}</span></span>
            {device.starting || opening === deviceKey(device) && !device.ready
              ? <LoadingStatus>{t("phoneUse.starting")}</LoadingStatus>
              : <DialogButton tone={device.ready ? "primary" : "default"} aria-label={`${label} ${device.name}`}
                disabled={busy || (!device.ready && !canInput)} onClick={() => openDevice(device)}>
                <Glyph icon={device.ready ? "open" : "play"} />{label}
              </DialogButton>}
          </li>;
        })}
      </ul>
    </section>)}
    {inventory && <div className="phone-devices-footer">
      <label className="phone-agent-toggle">
        <button type="button" role="switch" className="agent-enabled-switch" aria-checked={session.agentEnabled} disabled={busy}
          onClick={() => setAgent(!session.agentEnabled)}><span /></button>
        {t("phoneUse.allowAgent")}
      </label>
      {inventory.iosAvailable && <button type="button" className="phone-link" disabled={busy}
        onClick={() => void operation({ type: "setupIos" })}>{t("phoneUse.setupIos")}</button>}
    </div>}
  </div>;

  return <aside className="phone-panel" aria-label={t("phoneUse.title")}
    hidden={!visible} style={visible ? undefined : { display: "none" }}>
    <header className="phone-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="phone" onChange={onWorkspaceTab} onBrowser={onBrowser} onPhone={() => {}} />
        : <><PhoneIcon /><strong>{t("phoneUse.title")}</strong></>}
      <button className="panel-toggle" type="button" aria-label={close} data-tooltip={close} onClick={onClose}><Glyph icon="close" /></button>
    </header>
    {session.selected ? deviceView : deviceList}
    {confirmStop && <ConfirmDialog title={t("phoneUse.stop")} tone="danger" returnFocus={stopButton} confirmLabel={t("phoneUse.stop")}
      busy={busy} onCancel={() => setConfirmStop(false)}
      onConfirm={() => void operation<DeviceState>({ type: "stop" }, state => { setSession(state); setConfirmStop(false); })} />}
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
          <input data-dialog-default={tool === "push" ? undefined : true} aria-label={tool === "push" ? t("phoneUse.message") : tool === "permission" || tool === "prepareInspector" ? t("phoneUse.appId") : title}
            value={toolValue} onChange={event => setToolValue(event.currentTarget.value)}
            placeholder={tool === "install" ? "build/MyApp.app" : tool === "launch" || tool === "permission" || tool === "prepareInspector" ? "com.example.app" : tool === "openUrl" ? "https://example.com" : tool === "location" ? "37.3349, -122.0090" : undefined} />
          {tool === "permission" && <div className="phone-tool-row">
            <select aria-label={t("phoneUse.permissionKind")} value={permission} onChange={event => setPermission(event.currentTarget.value as Permission)}>
              {devicePermissions.filter(item => ios || !iosOnlyPermissions.has(item)).map(item => <option key={item} value={item}>{t(`phoneUse.${permissionLabels[item]}`)}</option>)}
            </select>
            <select aria-label={t("phoneUse.decision")} value={decision} onChange={event => setDecision(event.currentTarget.value as typeof decision)}>
              {(["grant", "revoke", "reset"] as const).map(item => <option key={item} value={item}>{t(`phoneUse.${item}`)}</option>)}
            </select>
          </div>}
        </>}
    </AppDialog>}
  </aside>;
}
