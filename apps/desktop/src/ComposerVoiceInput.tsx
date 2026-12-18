import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { ulid } from "ulid";
import { AppDialog, DialogButton } from "./AppDialog";
import { showContextMenu } from "./ContextMenu";
import { focusComposerInput } from "./composerFocus";
import { translate, type ResolvedLanguage } from "./i18n";
import "./composerVoiceInput.css";

type Activity = "idle" | "starting" | "recording" | "recognizing";
type Dialog = "setup" | "hotwords" | "error";
type Progress = { received: number; total: number };
type Partial = { text: string };
type Download = { percent: number } | { error: string } | null;

const HOTWORDS_KEY = "dogcodes.voiceInput.hotwords";
const RECORDING_LIMIT_MS = 60_000;
const ERRORS = new Set([
  "unavailable", "macosVersion", "setupFailed", "downloading", "needsDownload", "busy", "microphone", "noSpeech", "invalidHotwords", "recognitionFailed",
]);

function readHotwords() {
  try { return localStorage.getItem(HOTWORDS_KEY) ?? ""; }
  catch { return ""; }
}

function parseHotwords(value: string) {
  const seen = new Set<string>();
  return value.split(/[\n,，]/).map(word => word.trim().replace(/\s+/gu, " ")).filter(word => {
    const key = word.toLowerCase();
    if (!word || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

function cancelRecording(id: string) {
  void invoke("voice_input_cancel", { id }).catch(() => {});
}

// The download outlives the button: the composer remounts for every conversation,
// so progress lives here and the next mounted button picks it up.
let download: Download = null;
const downloadListeners = new Set<() => void>();

function setDownload(next: Download) {
  download = next;
  downloadListeners.forEach(listener => listener());
}

function subscribeDownload(listener: () => void) {
  downloadListeners.add(listener);
  return () => { downloadListeners.delete(listener); };
}

function clearDownloadError() {
  if (download && "error" in download) setDownload(null);
}

async function installModel() {
  if (download && "percent" in download) return;
  let active = true;
  setDownload({ percent: 0 });
  try {
    const channel = new Channel<Progress>(({ received, total }) => {
      const percent = total > 0 ? Math.min(100, Math.floor(received / total * 100)) : 0;
      // Progress messages can trail the command's result; ignore them once it settled.
      if (active && download && "percent" in download && download.percent !== percent) setDownload({ percent });
    });
    await invoke("voice_input_install", { progress: channel });
    active = false;
    setDownload(null);
  } catch (reason) {
    active = false;
    setDownload({ error: reason === "downloading" ? "downloading" : "setupFailed" });
  }
}

export function ComposerVoiceInput({ lang, disabled, onTranscript }: {
  lang?: ResolvedLanguage;
  disabled?: boolean;
  /** Called with the whole transcript so far; it may rewrite earlier words until `done`. */
  onTranscript: (text: string, done: boolean) => void;
}) {
  const t = (key: string, params?: Record<string, number>) => translate(`voiceInput.${key}`, params, lang);
  const [activity, setActivity] = useState<Activity>("idle");
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hotwords, setHotwords] = useState("");
  const install = useSyncExternalStore(subscribeDownload, () => download);
  const [downloadBytes, setDownloadBytes] = useState<number | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const session = useRef<string | null>(null);
  // The transcript shown so far, while results may still arrive for it.
  const live = useRef<{ id: string; text: string } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const hotwordField = useId();
  const hotwordHelp = useId();

  useEffect(() => {
    return () => {
      clearTimeout(timer.current);
      if (session.current) cancelRecording(session.current);
      session.current = null;
    };
  }, []);

  function report(reason: unknown) {
    if (reason === "cancelled") return;
    setError(typeof reason === "string" && ERRORS.has(reason) ? reason : "recognitionFailed");
    setDialog("error");
  }

  async function finish(id: string) {
    if (session.current !== id || timer.current === undefined) return;
    clearTimeout(timer.current);
    timer.current = undefined;
    setActivity("recognizing");
    try {
      const transcript = await invoke<string>("voice_input_finish", { id });
      if (session.current !== id) return;
      live.current = null;
      onTranscript(transcript, true);
      const control = button.current;
      if (control && (document.activeElement === control || document.activeElement === document.body)) {
        focusComposerInput(control);
      }
    } catch (reason) {
      if (session.current === id) {
        // Keep what was already recognized: the user saw it and may want it.
        const shown = live.current?.id === id ? live.current.text : "";
        live.current = null;
        if (shown) onTranscript(shown, true);
        report(reason);
      }
    } finally {
      if (session.current === id) {
        session.current = null;
        setActivity("idle");
      }
    }
  }

  async function start() {
    if (session.current) return;
    const id = ulid();
    session.current = id;
    setActivity("starting");
    let recording = false;
    live.current = { id, text: "" };
    // Results can trail the command that ended the recording: drop them once it settled.
    const partial = new Channel<Partial>(({ text }) => {
      if (session.current !== id || live.current?.id !== id) return;
      live.current = { id, text };
      onTranscript(text, false);
    });
    try {
      await invoke("voice_input_start", { id, hotwords: parseHotwords(readHotwords()), partial });
      if (session.current !== id) {
        // Navigation may have happened while the OS asked for microphone access.
        cancelRecording(id);
        return;
      }
      recording = true;
      setActivity("recording");
      timer.current = setTimeout(() => void finish(id), RECORDING_LIMIT_MS);
    } catch (reason) {
      if (session.current !== id) return;
      if (reason === "needsDownload") {
        clearDownloadError();
        setDialog("setup");
      } else report(reason);
    } finally {
      if (!recording && session.current === id) {
        session.current = null;
        setActivity("idle");
      }
    }
  }

  function closeSetup() {
    setDialog(null);
    clearDownloadError();
  }

  function openHotwords() {
    setHotwords(readHotwords());
    setError(null);
    setDialog("hotwords");
  }

  function saveHotwords() {
    const words = parseHotwords(hotwords);
    const lengths = words.map(word => [...word].length);
    if (words.length > 100 || lengths.some(length => length > 64) ||
        lengths.reduce((sum, length) => sum + length, 0) > 2000) {
      setError("invalidHotwords");
      return;
    }
    try {
      localStorage.setItem(HOTWORDS_KEY, words.join("\n"));
      setDialog(null);
    } catch {
      setError("hotwordSaveFailed");
    }
  }

  function cancel() {
    if (session.current) cancelRecording(session.current);
    // Discarding takes the live text back out of the draft.
    if (live.current?.text) onTranscript("", true);
    live.current = null;
    session.current = null;
    clearTimeout(timer.current);
    timer.current = undefined;
    setActivity("idle");
  }

  const recording = activity === "recording";
  const recognizing = activity === "recognizing";
  const percent = install && "percent" in install ? install.percent : null;
  const downloading = percent !== null;
  const setupError = install && "error" in install ? install.error : null;
  const setupOpen = dialog === "setup" || (setupError !== null && !dialog);
  useEffect(() => {
    if (!setupOpen) return;
    // Ask each time: what is left to fetch shrinks once part of a failed download landed.
    let live = true;
    invoke<number>("voice_input_download_size").then(
      bytes => { if (live) setDownloadBytes(bytes); },
      reason => {
        if (!live) return;
        clearDownloadError();
        report(reason);
      },
    );
    return () => {
      live = false;
      setDownloadBytes(null);
    };
  }, [setupOpen]);
  const idle = activity === "idle";
  const label = recording ? t("stop") : recognizing ? t("cancelRecognition")
    : downloading ? t("downloadProgress", { percent }) : t(idle ? "start" : activity);
  return <>
    <button type="button" ref={button} className="composer-icon composer-voice-button"
      aria-label={label} aria-pressed={recording} aria-busy={downloading || (!idle && !recording)}
      data-tooltip={idle && !downloading ? t("tooltip") : label}
      disabled={(disabled && !recording && !recognizing && !downloading) || activity === "starting"}
      onClick={() => {
        if (recording && session.current) void finish(session.current);
        else if (recognizing) cancel();
        else if (idle && !downloading) void start();
      }}
      onContextMenu={event => showContextMenu(event, [
        idle && { label: t("hotwords"), onSelect: openHotwords },
        (recording || recognizing) && { label: t("discard"), onSelect: cancel },
      ])}
      onKeyDown={event => {
        if (idle && (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))) {
          event.preventDefault();
          openHotwords();
        }
        if (event.key === "Escape" && (recording || recognizing)) {
          event.stopPropagation();
          cancel();
        }
      }}>
      {recording
        ? <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="6" y="6" width="8" height="8" rx="1" fill="currentColor" stroke="none" /></svg>
        : downloading
          ? <svg className="composer-voice-ring" viewBox="0 0 28 28" aria-hidden="true">
              <circle className="composer-voice-ring-track" cx="14" cy="14" r="12.5" />
              <circle className="composer-voice-ring-bar" cx="14" cy="14" r="12.5" pathLength={100}
                strokeDasharray={`${percent} 100`} transform="rotate(-90 14 14)" />
              <text x="14" y="14">{percent}<tspan>%</tspan></text>
            </svg>
          : recognizing
            ? <svg viewBox="0 0 20 20" aria-hidden="true"><path className="composer-voice-spinner" d="M17 10a7 7 0 1 1-7-7" /></svg>
            : <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="7" y="2" width="6" height="10" rx="3" /><path d="M4 9v1a6 6 0 0 0 12 0V9m-6 7v3" /></svg>}
      <span className="composer-voice-status" role="status">{recording || recognizing ? t(activity) : ""}</span>
    </button>
    {setupOpen && downloadBytes !== null && <AppDialog title={t("setupTitle")} returnFocus={button}
      onCancel={closeSetup}
      actions={<>
        <DialogButton onClick={closeSetup}>{translate("common.cancel", undefined, lang)}</DialogButton>
        <DialogButton tone="primary" icon="download" onClick={() => { setDialog(null); void installModel(); }}>
          {t("download")}
        </DialogButton>
      </>}>
      <p>{t("setupDescription", { size: Math.max(1, Math.round(downloadBytes / 1024 / 1024)) })}</p>
      {setupError && <p role="alert">{t(setupError)}</p>}
    </AppDialog>}
    {dialog === "hotwords" && <AppDialog title={t("hotwords")} returnFocus={button} onCancel={() => setDialog(null)}
      actions={<>
        <DialogButton onClick={() => setDialog(null)}>{translate("common.cancel", undefined, lang)}</DialogButton>
        <DialogButton tone="primary" icon="check" onClick={saveHotwords}>{translate("common.save", undefined, lang)}</DialogButton>
      </>}>
      <label className="composer-voice-status" htmlFor={hotwordField}>{t("hotwords")}</label>
      <p id={hotwordHelp}>{t("hotwordHelp")}</p>
      <textarea id={hotwordField} className="composer-voice-hotwords" data-dialog-default
        aria-describedby={hotwordHelp} rows={5} value={hotwords}
        onChange={event => { setHotwords(event.target.value); setError(null); }} />
      {error && <p role="alert">{t(error)}</p>}
    </AppDialog>}
    {dialog === "error" && error && <AppDialog title={t("title")} returnFocus={button} onCancel={() => setDialog(null)}
      actions={<DialogButton onClick={() => setDialog(null)}>{translate("common.close", undefined, lang)}</DialogButton>}>
      <p role="alert">{t(error)}</p>
    </AppDialog>}
  </>;
}
