import { useEffect, useState } from "react";
// Isolated visual fixture for the Device panel: answers its native calls with sample devices and a drawn screen.
import { createRoot } from "react-dom/client";
import { ContextMenuHost } from "../ContextMenu";
import { I18nProvider } from "../i18n";
import { PhonePanel } from "../PhonePanel";
import { Tooltips } from "../Tooltips";
import { deviceKey, noDevice, type Device, type DeviceRef, type DeviceState } from "../phoneUse";
import "../styles.css";

const params = new URLSearchParams(location.search);
const scenario = params.get("state") ?? "list";
if (params.get("theme")) document.documentElement.dataset.theme = params.get("theme")!;

const devices: Device[] = scenario === "empty" ? [] : [
  { platform: "ios", id: "A1", name: "iPhone 17 Pro", ready: true, version: "iOS 27.0" },
  { platform: "ios", id: "A2", name: "iPhone 17e", ready: false, starting: scenario === "starting", version: "iOS 27.0" },
  { platform: "ios", id: "A3", name: "iPad Air 13-inch (M4)", ready: false, version: "iOS 27.0" },
  { platform: "android", id: "emulator-5554", name: "Pixel 9", ready: true, avd: "Pixel_9" },
  { platform: "android", id: "avd:Medium_Phone_API_37.0", name: "Medium Phone API 37.0", ready: false, avd: "Medium_Phone_API_37.0" },
];
// "many": enough simulators that the list scrolls.
if (params.get("many")) devices.splice(3, 0, ...Array.from({ length: 12 }, (_, index) =>
  ({ platform: "ios" as const, id: `M${index}`, name: `iPad ${index + 1}`, ready: false, version: "iOS 27.0" })));
let session: DeviceState = {
  ...noDevice,
  agentEnabled: scenario === "agent",
  selected: scenario === "ios" || scenario === "agent" ? devices[0]! : scenario === "android" || scenario === "landscape" ? devices[3]! : scenario === "stopped" ? devices[2]! : null,
};

/** A home screen drawn on a canvas, so the fixture ships no screenshots. */
function screen(platform: DeviceRef["platform"], landscape: boolean) {
  const [width, height] = landscape ? [844, 390] : [390, 844];
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const context = canvas.getContext("2d")!;
  const gradient = context.createLinearGradient(0, 0, width, height);
  gradient.addColorStop(0, platform === "ios" ? "#3a4d7a" : "#20463a");
  gradient.addColorStop(1, platform === "ios" ? "#c27b6b" : "#9fc76a");
  context.fillStyle = gradient;
  context.fillRect(0, 0, width, height);
  const colors = ["#f6f6f4", "#ffcf4a", "#5ac8fa", "#4cd964", "#ff6b5e", "#af8cff", "#ff9f40", "#2bd2c4"];
  const columns = landscape ? 8 : 4;
  const cell = width / columns;
  for (let index = 0; index < (landscape ? 16 : 20); index++) {
    const x = (index % columns) * cell + cell * 0.2;
    const y = (landscape ? 40 : 80) + Math.floor(index / columns) * cell * 1.15;
    context.fillStyle = colors[index % colors.length]!;
    context.beginPath();
    context.roundRect(x, y, cell * 0.6, cell * 0.6, cell * 0.14);
    context.fill();
  }
  context.fillStyle = "#ffffffcc";
  context.font = "600 15px -apple-system, system-ui, sans-serif";
  context.fillText("9:41", 28, 26);
  return { image: canvas.toDataURL("image/png").split(",")[1]!, width, height };
}

let listings = 0;
const delay = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
async function respond(call: { type: string; device?: DeviceRef; enabled?: boolean }) {
  switch (call.type) {
    case "list":
      // "flaky": a slow first listing, then every other listing fails, as while the service restarts.
      if (scenario === "flaky") {
        await delay(listings++ ? 300 : 900);
        if (listings % 2 === 0) throw new Error("service connection closed");
      }
      return { devices, available: scenario !== "empty", iosAvailable: true, session };
    case "select": session = { ...session, selected: call.device ?? null }; return session;
    case "boot": {
      const device = devices.find(item => item.id === call.device?.id)!;
      device.starting = true;
      await delay(1500);
      Object.assign(device, { starting: false, ready: true });
      session = { ...session, selected: call.device ?? null };
      return session;
    }
    case "close": session = { ...session, selected: null }; return session;
    case "stop": {
      const device = devices.find(item => session.selected && deviceKey(item) === deviceKey(session.selected));
      if (device) device.ready = false;
      session = { ...session, selected: null };
      return session;
    }
    case "allowAgent": session = { ...session, agentEnabled: Boolean(call.enabled) }; return null;
    case "manual": session = { ...session, manual: Boolean(call.enabled) }; return null;
    case "settings": return { appearance: "light", textSize: "default", reduceMotion: false };
    case "frame": {
      const device = session.selected!;
      return { ...screen(device.platform, scenario === "landscape"), version: "fixture", device, mimeType: "image/png" };
    }
    default: return null;
  }
}
Object.assign(window, { __TAURI_INTERNALS__: { invoke: (_: string, args: { call: { type: string } }) => respond(args.call) } });

// "switch": hide the panel behind another one every 2 s, as switching workspace tabs does.
function Switching() {
  const [shown, setShown] = useState(true);
  useEffect(() => { const timer = setInterval(() => setShown(value => !value), 2000); return () => clearInterval(timer); }, []);
  return <>
    <PhonePanel taskId="fixture" visible={shown} onClose={() => {}} onBrowser={() => {}} onWorkspaceTab={() => {}} />
    {!shown && <aside className="phone-panel"><p style={{ padding: 16 }}>Other panel</p></aside>}
  </>;
}

createRoot(document.getElementById("root")!).render(<I18nProvider language={params.get("lang") === "en" ? "en" : "zh-CN"}>
  <Tooltips />
  <div style={{ display: "grid", gridTemplateColumns: `minmax(0, 1fr) 0 ${params.get("width") ?? "400"}px`, height: "100vh" }}>
    <main className="conversation-column" style={{ gridArea: "1 / 1" }} />
    {params.get("switch") ? <Switching /> : <PhonePanel taskId="fixture" onClose={() => {}} onBrowser={() => {}} onWorkspaceTab={() => {}} />}
  </div>
  <ContextMenuHost />
</I18nProvider>);
