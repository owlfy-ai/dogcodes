import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type PointerEvent } from "react";
import { DialogButton } from "./AppDialog";
import { InlineError } from "./InlineError";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import { userFacingError } from "./userFacingError";
import "./phonePanel.css";

type Device = { platform: "ios" | "android"; id: string; name: string; ready: boolean };
type Inventory = { devices: Device[]; available: boolean };
type Point = { x: number; y: number };
const deviceKey = ({ platform, id }: Device) => `${platform}:${id}`;

export function PhoneIcon() {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden="true">
    <rect x="6" y="2.5" width="12" height="19" rx="2.4" /><path d="M11 18.5h2" />
  </svg>;
}

function point(event: PointerEvent<HTMLImageElement>): Point {
  const image = event.currentTarget;
  const rect = image.getBoundingClientRect();
  const pixel = (delta: number, extent: number, natural: number) =>
    Math.max(0, Math.min(natural - 1, Math.floor(delta * natural / extent)));
  return {
    x: pixel(event.clientX - rect.left, rect.width, image.naturalWidth),
    y: pixel(event.clientY - rect.top, rect.height, image.naturalHeight),
  };
}

export function PhonePanel({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const [inventory, setInventory] = useState<Inventory>();
  const [selection, setSelection] = useState<string>();
  const [frame, setFrame] = useState<{ key: string; image: string }>();
  const [error, setError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [booting, setBooting] = useState<string>();
  const gesture = useRef<{ pointer: number; start: Point } | null>(null);
  const sending = useRef(false);
  const selected = inventory?.devices.find(device => deviceKey(device) === selection) ?? inventory?.devices[0];
  const id = selected?.id;
  const platform = selected?.platform;
  const key = selected && deviceKey(selected);
  const ready = selected?.ready;
  const image = frame?.key === key ? frame?.image : undefined;
  const failed = t("phoneUse.failed");

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function list() {
      try {
        const next = await invoke<Inventory>("core_phone_use", { call: { type: "list" } });
        if (!disposed) setInventory(next);
      } catch {
        if (!disposed) setInventory({ devices: [], available: false });
      }
      if (!disposed) timer = setTimeout(list, 2500);
    }
    void list();
    return () => { disposed = true; clearTimeout(timer); };
  }, []);

  useEffect(() => {
    setFrame(undefined);
    setFrameError("");
    gesture.current = null;
    if (!ready || !key || !platform || !id) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function capture() {
      try {
        if (!document.hidden && !sending.current) {
          const result = await invoke<{ image: string }>("core_phone_use", { call: { type: "frame", platform, id } });
          if (!disposed) { setFrame({ key: key!, image: result.image }); setFrameError(""); }
        }
      } catch (reason) {
        if (!disposed) setFrameError(userFacingError(reason, failed));
      }
      if (!disposed) timer = setTimeout(capture, 700);
    }
    void capture();
    return () => { disposed = true; clearTimeout(timer); };
  }, [ready, key, platform, id, failed]);

  async function boot() {
    if (!key || !id || booting) return;
    setError("");
    setBooting(key);
    try {
      await invoke("core_phone_use", { call: { type: "boot", id } });
      const next = await invoke<Inventory>("core_phone_use", { call: { type: "list" } });
      setInventory(next);
    } catch (reason) {
      setError(userFacingError(reason, failed));
    } finally {
      setBooting(undefined);
    }
  }

  async function finishGesture(event: PointerEvent<HTMLImageElement>) {
    const start = gesture.current;
    gesture.current = null;
    if (sending.current || start?.pointer !== event.pointerId || !id) return;
    sending.current = true;
    setError("");
    try {
      await invoke("core_phone_use", { call: { type: "gesture", id, start: start.start, end: point(event) } });
    } catch (reason) {
      setError(userFacingError(reason, failed));
    } finally {
      sending.current = false;
    }
  }

  const close = t("phoneUse.hide");
  return <aside className="phone-panel" aria-label={t("phoneUse.title")}>
    <header className="phone-panel-header"><PhoneIcon /><strong>{t("phoneUse.title")}</strong>
      <button className="panel-toggle" type="button" aria-label={close} data-tooltip={close} onClick={onClose}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden="true"><path d="m6 6 12 12M18 6 6 18" /></svg>
      </button>
    </header>
    {selected && <div className="phone-panel-toolbar">
      <select aria-label={t("phoneUse.simulator")} value={key} onChange={event => {
        setSelection(event.currentTarget.value); setError("");
      }}>
        {inventory?.devices.map(device => <option key={deviceKey(device)} value={deviceKey(device)}>
          {device.platform === "ios" ? "iOS" : "Android"} · {device.name}
        </option>)}
      </select>
      {!ready && <DialogButton tone="primary" onClick={() => void boot()} disabled={!!booting}>{t("phoneUse.boot")}</DialogButton>}
    </div>}
    {(error || frameError) && <InlineError className="phone-panel-error">{error || frameError}</InlineError>}
    <div className="phone-panel-screen">
      {image && <img src={`data:image/png;base64,${image}`} alt={selected?.name} draggable={false}
        className={platform === "android" ? "is-interactive" : undefined}
        onPointerDown={platform === "android" ? event => {
          if (event.button !== 0 || !event.isPrimary || !event.currentTarget.naturalWidth) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          gesture.current = { pointer: event.pointerId, start: point(event) };
        } : undefined}
        onPointerUp={platform === "android" ? event => void finishGesture(event) : undefined}
        onPointerCancel={() => { gesture.current = null; }} />}
      {!image && (!inventory || (ready && !frameError) || booting) && <LoadingStatus layout="panel">{t("phoneUse.loading")}</LoadingStatus>}
      {selected && !ready && !booting && <p className="phone-panel-status">{t("phoneUse.startPreview")}</p>}
      {inventory && !selected && <div className="phone-panel-empty">
        <PhoneIcon />
        <strong>{t("phoneUse.emptyTitle")}</strong>
        <p>{t(inventory.available ? "phoneUse.empty" : "phoneUse.setup")}</p>
      </div>}
    </div>
    {platform === "ios" && image && <p className="phone-panel-status">{t("phoneUse.iosPreview")}</p>}
  </aside>;
}
