import { useEffect, useRef, useState, type FormEvent, type PointerEvent } from "react";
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

type Tool = "inspect" | "apps" | "install" | "launch" | "openUrl" | "text" | "location" | "push" | "permission";
type Permission = typeof devicePermissions[number];
const permissionLabels: Record<Permission, string> = {
  camera: "permCamera", microphone: "permMicrophone", photos: "permPhotos", contacts: "permContacts", calendar: "permCalendar",
  reminders: "permReminders", location: "permLocation", notifications: "permNotifications", motion: "permMotion",
  "media-library": "permMediaLibrary", faceid: "permFaceId",
};
const settingOrder: DeviceSetting[] = ["reduceMotion", "increaseContrast", "reduceTransparency", "showBorders", "voiceOver", "network"];
const sameDevice = (state: DeviceState, device: Device) => state.selected && deviceKey(state.selected) === deviceKey(device);

export function PhonePanel({ taskId, onClose, onAttach, onBrowser, onWorkspaceTab, compactTabs }: {
  taskId: string; onClose: () => void; onAttach?: (files: File[]) => void;
  onBrowser?: () => void; onWorkspaceTab?: (tab: WorkspaceTab) => void; compactTabs?: boolean;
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
  const selected = inventory?.devices.find(device => sameDevice(session, device));
  const selectedKey = session.selected ? deviceKey(session.selected) : "";
  const ready = selected?.ready === true;
  const currentFrame = frame && deviceKey(frame.device) === selectedKey ? frame : undefined;
  const canInput = !session.agentEnabled || session.manual;
  const failed = t("phoneUse.failed");

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      clearTimeout(typingTimer.current);
      stopRecording.current?.();
      if (manual.current) void phoneCall(taskId, { type: "manual", enabled: false }).catch(() => {});
    };
  }, [taskId]);

  useEffect(() => {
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
  }, [taskId, failed]);

  useEffect(() => {
    setFrame(undefined);
    setFrameError("");
    pointer.current = undefined;
    stopRecording.current?.();
    if (!ready) return;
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
    void renderFrame();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, ready, selectedKey, failed]);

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
      case "launch": action = { type: tool, app: value }; break;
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
  const choice = (event: FormEvent<HTMLSelectElement>) => {
    const device = inventory?.devices.find(device => deviceKey(device) === event.currentTarget.value);
    if (device) void operation<DeviceState>({ type: "select", device: { id: device.id, platform: device.platform } }, setSession);
  };
  const controls = [
    { icon: "back", label: t("phoneUse.back"), action: { type: "key", key: "back" } },
    { icon: "home", label: t("phoneUse.home"), action: { type: "key", key: "home" } },
    { icon: "recents", label: t("phoneUse.recents"), action: { type: "key", key: "recents" } },
    { icon: "rotate", label: t("phoneUse.rotate"), action: { type: "rotate", orientation: currentFrame && currentFrame.width > currentFrame.height ? "portrait" : "landscape" } },
  ] as const;

  return <aside className="phone-panel" data-compact={compactTabs || undefined} aria-label={t("phoneUse.title")}>
    <header className="phone-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="phone" onChange={onWorkspaceTab} onBrowser={onBrowser} onPhone={() => {}} compact={compactTabs} />
        : <><PhoneIcon /><strong>{t("phoneUse.title")}</strong></>}
      <button className="panel-toggle" type="button" aria-label={close} data-tooltip={close} onClick={onClose}><Glyph icon="close" /></button>
    </header>
    <div className="phone-panel-toolbar">
      <select aria-label={t("phoneUse.simulator")} value={selectedKey} disabled={busy || !inventory?.devices.length} onChange={choice}>
        <option value="" disabled>{t("phoneUse.simulator")}</option>
        {inventory?.devices.map(device => <option key={deviceKey(device)} value={deviceKey(device)}>
          {device.platform === "ios" ? "iOS" : "Android"} · {device.name}
        </option>)}
      </select>
      {selected && !ready && <DialogButton tone="primary" disabled={busy || !canInput || selected.starting}
        onClick={() => void operation<DeviceState>({ type: "boot", device: { id: selected.id, platform: selected.platform } }, setSession)}>
        {t("phoneUse.boot")}
      </DialogButton>}
      <button ref={stopButton} className="panel-toggle" type="button" aria-label={t("phoneUse.more")} data-tooltip={t("phoneUse.more")} aria-haspopup="menu"
        onClick={event => showContextMenu(event, [
          { label: t("phoneUse.allowAgent"), hint: session.agentEnabled ? "✓" : undefined,
            onSelect: () => void operation({ type: "allowAgent", enabled: !session.agentEnabled }, () => {
              setSession(state => ({ ...state, agentEnabled: !state.agentEnabled }));
            }) },
          inventory?.iosAvailable && { label: t("phoneUse.setupIos"), disabled: busy, onSelect: () => void operation({ type: "setupIos" }) },
          (recording || currentFrame) && { label: t(recording ? "phoneUse.stopRecording" : "phoneUse.record"), onSelect: toggleRecording },
          clip && { label: t("phoneUse.saveRecording"), onSelect: () => void saveRecording() },
          ready && canInput && { label: t("phoneUse.lock"), onSelect: () => act({ type: "key", key: "lock" }) },
          ready && { label: t("phoneUse.detach"), onSelect: () => void operation<DeviceState>({ type: "close" }, setSession) },
          ready && canInput && { label: `${t("phoneUse.stop")}…`, onSelect: () => setConfirmStop(true) },
        ], event.currentTarget)}><Glyph icon="more" /></button>
    </div>
    {ready && <div className="phone-panel-controls">
      {controls.map(({ icon, label, action }) => <button key={icon} type="button" className="panel-toggle" data-tooltip={label}
        aria-label={label} disabled={!canInput || busy} onClick={() => act(action)}><Glyph icon={icon} /></button>)}
      <span className="phone-panel-spacer" />
      <button type="button" className="panel-toggle" data-tooltip={t(onAttach ? "phoneUse.attach" : "phoneUse.screenshot")}
        aria-label={t(onAttach ? "phoneUse.attach" : "phoneUse.screenshot")} disabled={!currentFrame} onClick={screenshot}><Glyph icon="screenshot" /></button>
      <button ref={buttons} type="button" className="panel-toggle" data-tooltip={t("phoneUse.tools")} aria-label={t("phoneUse.tools")} aria-haspopup="menu"
        onClick={event => showContextMenu(event, [
          { label: t("phoneUse.inspect"), onSelect: () => openTool("inspect") },
          { label: t("phoneUse.apps"), onSelect: () => openTool("apps") },
          "separator",
          ...(["text", "launch", "install", "openUrl"] as const).map(item => ({
            label: `${t(`phoneUse.${item}`)}…`, disabled: !canInput, onSelect: () => openTool(item),
          })),
          "separator",
          { label: t("phoneUse.light"), disabled: !canInput, onSelect: () => act({ type: "appearance", appearance: "light" }) },
          { label: t("phoneUse.dark"), disabled: !canInput, onSelect: () => act({ type: "appearance", appearance: "dark" }) },
          { label: t("phoneUse.textSize"), disabled: !canInput, onSelect: textSizeMenu },
          { label: t("phoneUse.accessibility"), disabled: !canInput, onSelect: accessibilityMenu },
          "separator",
          { label: `${t("phoneUse.location")}…`, disabled: !canInput, onSelect: () => openTool("location") },
          ios && { label: t("phoneUse.clearLocation"), disabled: !canInput, onSelect: () => act({ type: "clearLocation" }) },
          { label: `${t("phoneUse.permission")}…`, disabled: !canInput, onSelect: () => openTool("permission") },
          ios && { label: `${t("phoneUse.push")}…`, disabled: !canInput, onSelect: () => openTool("push") },
        ], event.currentTarget)}><Glyph icon="tools" /></button>
    </div>}
    {recording && <button type="button" className="phone-panel-recording" onClick={toggleRecording}>
      <span aria-hidden="true" />{t("phoneUse.stopRecording")}
    </button>}
    {session.agentEnabled && <div className="phone-panel-access">
      <span>{t(session.manual ? "phoneUse.userControl" : "phoneUse.agentControl")}</span>
      <DialogButton disabled={busy} onClick={() => {
        const enabled = !session.manual;
        void operation({ type: "manual", enabled }, () => {
          manual.current = enabled;
          setSession(state => ({ ...state, manual: enabled }));
        });
      }}>{t(session.manual ? "phoneUse.release" : "phoneUse.takeover")}</DialogButton>
    </div>}
    {(error || frameError || listError) && <InlineError className="phone-panel-error">{error || frameError || listError}</InlineError>}
    <div className="phone-panel-screen">
      {currentFrame?.image && <img ref={imageNode} src={`data:${currentFrame.mimeType ?? "image/png"};base64,${currentFrame.image}`} alt={selected?.name} draggable={false}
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
        onPointerCancel={() => { pointer.current = undefined; }} />}
      {!currentFrame && (!listError && !inventory || ready && !frameError || busy || selected?.starting) && <LoadingStatus layout="panel">{t("phoneUse.loading")}</LoadingStatus>}
      {selected && !ready && !busy && !selected.starting && <p className="phone-panel-status">{t("phoneUse.startPreview")}</p>}
      {inventory && !selected && !busy && <div className="phone-panel-empty">
        <PhoneIcon />
        <strong>{t(inventory.devices.length ? "phoneUse.choose" : "phoneUse.emptyTitle")}</strong>
        {!inventory.devices.length && <p>{t(inventory.available ? "phoneUse.empty" : "phoneUse.setup")}</p>}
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
          <input data-dialog-default={tool === "push" ? undefined : true} aria-label={tool === "push" ? t("phoneUse.message") : tool === "permission" ? t("phoneUse.appId") : title}
            value={toolValue} onChange={event => setToolValue(event.currentTarget.value)}
            placeholder={tool === "install" ? "build/MyApp.app" : tool === "launch" || tool === "permission" ? "com.example.app" : tool === "openUrl" ? "https://example.com" : tool === "location" ? "37.3349, -122.0090" : undefined} />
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
