import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useId, useRef, useState } from "react";
import { ulid } from "ulid";
import { AppDialog, DialogButton } from "./AppDialog";
import { showContextMenu } from "./ContextMenu";
import { focusComposerInput } from "./composerFocus";
import { translate, type ResolvedLanguage } from "./i18n";
import "./composerVoiceInput.css";

type Activity = "idle" | "starting" | "recording" | "recognizing" | "downloading";
type Dialog = "setup" | "hotwords" | "error";
type Progress = { received: number; total: number };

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

export function ComposerVoiceInput({ lang, disabled, onTranscript }: {
  lang?: ResolvedLanguage;
  disabled?: boolean;
  onTranscript: (text: string) => void;
}) {
  const t = (key: string, params?: Record<string, number>) => translate(`voiceInput.${key}`, params, lang);
  const [activity, setActivity] = useState<Activity>("idle");
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hotwords, setHotwords] = useState("");
  const [progress, setProgress] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const mounted = useRef(false);
  const session = useRef<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const hotwordField = useId();
  const hotwordHelp = useId();

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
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
      const transcript = await invoke<string>("voice_input_finish", { id, hotwords: parseHotwords(readHotwords()) });
      if (session.current !== id) return;
      onTranscript(transcript);
      const control = button.current;
      if (control && (document.activeElement === control || document.activeElement === document.body)) {
        focusComposerInput(control);
      }
    } catch (reason) {
      if (session.current === id) report(reason);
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
    try {
      await invoke("voice_input_start", { id });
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
        setDialog("setup");
        setError(null);
        setProgress(0);
      } else report(reason);
    } finally {
      if (!recording && session.current === id) {
        session.current = null;
        setActivity("idle");
      }
    }
  }

  async function install() {
    setError(null);
    setActivity("downloading");
    try {
      const channel = new Channel<Progress>(status => {
        if (mounted.current) setProgress(Math.round(status.received / status.total * 100));
      });
      await invoke("voice_input_install", { progress: channel });
      if (mounted.current) setDialog(null);
    } catch (reason) {
      if (mounted.current) setError(reason === "downloading" ? "downloading" : "setupFailed");
    } finally {
      if (mounted.current) setActivity("idle");
    }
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
    session.current = null;
    clearTimeout(timer.current);
    timer.current = undefined;
    setActivity("idle");
  }

  const recording = activity === "recording";
  const recognizing = activity === "recognizing";
  const downloading = activity === "downloading";
  const idle = activity === "idle";
  const label = t(recording ? "stop" : recognizing ? "cancelRecognition" : idle ? "start" : activity);
  return <>
    <button type="button" ref={button} className="composer-icon composer-voice-button"
      aria-label={label} aria-pressed={recording} aria-busy={!idle && !recording}
      data-tooltip={idle ? t("tooltip") : label}
      disabled={(disabled && !recording && !recognizing) || activity === "starting"}
      onClick={() => {
        if (recording && session.current) void finish(session.current);
        else if (recognizing) cancel();
        else if (downloading) setDialog("setup");
        else if (idle) void start();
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
        : recognizing || downloading
          ? <svg viewBox="0 0 20 20" aria-hidden="true"><path className="composer-voice-spinner" d="M17 10a7 7 0 1 1-7-7" /></svg>
          : <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="7" y="2" width="6" height="10" rx="3" /><path d="M4 9v1a6 6 0 0 0 12 0V9m-6 7v3" /></svg>}
      <span className="composer-voice-status" role="status">{recording || recognizing ? t(activity) : ""}</span>
    </button>
    {dialog === "setup" && <AppDialog title={t("setupTitle")} returnFocus={button}
      onCancel={() => setDialog(null)}
      actions={<>
        <DialogButton onClick={() => setDialog(null)}>{translate(downloading ? "common.close" : "common.cancel", undefined, lang)}</DialogButton>
        <DialogButton tone="primary" icon="download" disabled={downloading} onClick={() => void install()}>
          {t(downloading ? "downloadProgress" : "download", { percent: progress })}
        </DialogButton>
      </>}>
      <p>{t("setupDescription")}</p>
      {downloading && <progress className="composer-voice-progress" aria-label={t("downloading")} max={100} value={progress} />}
      {error && <p role="alert">{t(error)}</p>}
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
