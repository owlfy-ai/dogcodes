import { invoke } from "./projectRuntime";

type Platform = "ios" | "android";
export type DeviceRef = { platform: Platform; id: string };
/** `physical` marks a connected phone, which is always running and is not started or stopped here. */
export type Device = DeviceRef & { target?: string | null; name: string; ready: boolean; starting?: boolean; avd?: string; version?: string; physical?: boolean };
export type DeviceState = { previewReady?: boolean; testIme?: boolean; selected: DeviceRef | null; agentEnabled: boolean; agentActive?: boolean; manual: boolean; controlBlocked?: boolean; agentOpen: number; revision?: number };
export type DeviceInventory = { target?: string | null; devices: Device[]; available: boolean; session: DeviceState; iosAvailable?: boolean };
export type DeviceFrame = { image: string | null; version: string; width: number; height: number; device: DeviceRef; mimeType: "image/png" | "image/jpeg" };
export type Point = { x: number; y: number };
export type DeviceKey = "home" | "back" | "recents" | "lock" | "enter" | "backspace" | "delete" | "tab" | "left" | "right" | "up" | "down";
/** Keys typed into the panel's hidden field that go to the device as key presses. */
export const editingKeys: Record<string, DeviceKey> = {
  Enter: "enter", Backspace: "backspace", Delete: "delete", Tab: "tab",
  ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down",
};

export type DeviceAction =
  | { type: "gesture"; start: Point; end: Point }
  | { type: "touch"; phase: "begin" | "move" | "end"; point: Point }
  | { type: "text"; text: string }
  | { type: "key"; key: DeviceKey }
  | { type: "rotate"; orientation: "portrait" | "landscape" }
  | { type: "appearance"; appearance: "light" | "dark" }
  | { type: "launch" | "terminate" | "prepareInspector"; app: string }
  | { type: "openUrl"; url: string }
  | { type: "install"; path: string }
  | { type: "tap"; element: string }
  | { type: "textSize"; size: TextSize }
  | { type: "location"; latitude: number; longitude: number }
  | { type: "clearLocation" }
  | { type: "permission"; app: string; permission: typeof devicePermissions[number]; decision: "grant" | "revoke" | "reset" }
  | { type: "push"; app: string; payload: string | Record<string, unknown> }
  | { type: "setting"; setting: DeviceSetting; enabled: boolean };
export type TextSize = "small" | "default" | "large" | "extraLarge";
export type DeviceSetting = "reduceMotion" | "increaseContrast" | "reduceTransparency" | "showBorders" | "voiceOver" | "network";
/** What the host could read; a setting it can't read or change is absent. */
export type DeviceSettings = Partial<Record<DeviceSetting, boolean | null>> & { appearance?: string | null; textSize?: TextSize | null };
export const devicePermissions = ["camera", "microphone", "photos", "contacts", "calendar", "reminders", "location", "notifications", "motion", "media-library", "faceid"] as const;
/** Not available on Android. */
export const iosOnlyPermissions = new Set(["reminders", "media-library", "faceid"]);

type DeviceRequest =
  | { type: "discover"; target: string | null }
  | { type: "openDevice"; target: string | null; boot: boolean; device: DeviceRef }
  | { type: "sources" }
  | { type: "source"; target: string | null; follow: boolean }
  | { type: "testIme"; device: DeviceRef; enabled: boolean }
  | { type: "status" | "list" | "apps" | "settings" | "stop" }
  | { type: "inspect"; app?: string }
  | { type: "close"; shutdown?: boolean }
  | { type: "select" | "boot"; device: DeviceRef }
  | { type: "frame"; preview?: boolean; previous?: string }
  | { type: "manual"; enabled: boolean; owner?: string }
  | { type: "act"; action: DeviceAction; device?: DeviceRef };

export const deviceKey = ({ platform, id }: DeviceRef) => `${platform}:${id}`;
export const phoneCall = <T>(taskId: string, call: DeviceRequest, expectedTarget?: string | null) =>
  invoke<T>("core_phone_use", { taskId, call: expectedTarget === undefined ? call : { ...call, expectedTarget } });
export const noDevice: DeviceState = { selected: null, agentEnabled: true, agentActive: false, manual: false, agentOpen: 0 };

export function phoneScreenshot(frame: DeviceFrame): File | undefined {
  if (!frame.image) return undefined;
  const mime = frame.mimeType ?? "image/png";
  const extension = mime === "image/jpeg" ? "jpg" : "png";
  return new File([Uint8Array.from(atob(frame.image), value => value.charCodeAt(0))], `${frame.device.platform}-screen.${extension}`, { type: mime });
}
