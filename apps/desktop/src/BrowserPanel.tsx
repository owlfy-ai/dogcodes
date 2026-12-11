import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type FormEvent, type MouseEvent, type WheelEvent, type PointerEvent } from "react";
import { LoadingStatus } from "./LoadingStatus";
import { useI18n } from "./i18n";
import { useLoadingVisibility } from "./useLoadingVisibility";
import { annotationFiles, annotationText, type BrowserAnnotation, type BrowserPoint } from "./browserAnnotation";
import { startPreviewRecording } from "./previewRecording";
import { WorkspaceTabs, type WorkspaceTab } from "./WorkspaceTabs";
import { copyText } from "./clipboard";
import { exportAttachment } from "./attachmentExport";
import { AppDialog, DialogButton } from "./AppDialog";
import { BrowserButton, BrowserIcon } from "./BrowserButton";
import { showContextMenu } from "./ContextMenu";
import { InlineError } from "./InlineError";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { userFacingError } from "./userFacingError";
import "./browserPanel.css";

type Page = {
  open: boolean;
  manual: boolean;
  url?: string;
  title?: string;
  image?: string;
  profile?: string | null;
  canGoBack?: boolean;
  canGoForward?: boolean;
};

const unsavedRecordings = new Map<string, Blob>();
const emptyPage: Page = { open: false, manual: false };
const editingKeys = new Set([
  "Backspace", "Tab", "Enter", "PageUp", "PageDown", "End", "Home",
  "ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown", "Delete",
]);

function coordinates(event: MouseEvent<HTMLImageElement> | WheelEvent<HTMLImageElement> | PointerEvent<HTMLImageElement>) {
  const bounds = event.currentTarget.getBoundingClientRect();
  return {
    x: Math.max(0, Math.min(1, (event.clientX - bounds.left) / bounds.width)),
    y: Math.max(0, Math.min(1, (event.clientY - bounds.top) / bounds.height)),
  };
}

export function BrowserPanel({ taskId, open, running, onAgentOpen, onHide, onWorkspaceTab, onPhone, onAttach, remote = false, compactTabs = false }: {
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
  const [page, setPage] = useState<Page>(emptyPage);
  const [address, setAddress] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const loading = useLoadingVisibility((pending || page.open) && !page.image);
  const [error, setError] = useState("");
  const [frameError, setFrameError] = useState("");
  const [profiles, setProfiles] = useState<string[]>([]);
  const [profileName, setProfileName] = useState<string | null>(null);
  const [importSite, setImportSite] = useState<string | null>(null);
  const [mode, setMode] = useState<"element" | "region" | null>(null);
  const [drag, setDrag] = useState<{ start: BrowserPoint; end: BrowserPoint } | null>(null);
  const [annotation, setAnnotation] = useState<BrowserAnnotation | null>(null);
  const [note, setNote] = useState("");
  const [notice, setNotice] = useState("");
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
  const queuedInputs = useRef(0);
  const lastScroll = useRef(0);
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
    const refresh = async () => {
      const revision = generation.current;
      if (!document.hidden) {
        try {
          const next = await invoke<Page>("core_browser_use", { taskId, call: { type: open ? "frame" : "status" } });
          if (disposed) return;
          if (revision === generation.current) {
            if (next.open && !seenOpen.current && !open) onAgentOpen(taskId);
            seenOpen.current = next.open;
            setPage(next);
            setFrameError("");
          }
        } catch (reason) {
          if (open && !disposed && revision === generation.current) {
            setFrameError(String(reason));
          }
        }
      }
      if (!disposed && (open || running)) timer = setTimeout(refresh, open ? (recording ? 120 : 350) : 900);
    };
    void refresh();
    return () => { disposed = true; clearTimeout(timer); };
  }, [taskId, open, running, pending, recording, onAgentOpen]);

  useEffect(() => {
    if (!open || !page.open || recording || annotation || mode || !viewport.current || typeof ResizeObserver === "undefined") return;
    let timer: ReturnType<typeof setTimeout>;
    const resize = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const width = Math.round(entry.contentRect.width);
      const height = Math.round(entry.contentRect.height);
      if (width < 1 || height < 1) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        void invoke("core_browser_use", { taskId, call: { type: "resize", width, height } }).catch(() => {});
      }, 160);
    });
    resize.observe(viewport.current);
    return () => { resize.disconnect(); clearTimeout(timer); };
  }, [taskId, open, page.open, recording, annotation, mode]);

  async function command(type: string, args: Record<string, string | null> = {}) {
    ++generation.current;
    setPending(true);
    setError("");
    setNotice("");
    try {
      // Finish the user's queued keystrokes before changing control or navigating.
      await input.current;
      const next = await invoke<Page>("core_browser_use", { taskId, call: { type, ...args } });
      seenOpen.current = next.open;
      if (type === "close") {
        stopRecording.current?.();
        setMode(null);
        setDrag(null);
      }
      if (type === "profile" && next.profile) setProfiles(items => [...new Set([...items, next.profile!])].sort());
      setPage(previous => next.open && previous.open ? { ...next, image: previous.image } : next);
      setAddress(null);
      return true;
    } catch (reason) {
      setError(showError(reason));
      return false;
    } finally {
      setPending(false);
    }
  }

  function send(type: string, args: Record<string, string | number>) {
    if (pending || !page.manual || queuedInputs.current >= 32) return;
    ++queuedInputs.current;
    input.current = input.current.then(async () => {
      try {
        if (active.current) await invoke("core_browser_use", { taskId, call: { type, ...args } });
      } catch (reason) {
        if (active.current) setError(showError(reason));
      } finally {
        --queuedInputs.current;
      }
    });
  }

  async function capture(start: BrowserPoint, end?: BrowserPoint) {
    setMode(null);
    setDrag(null);
    setError("");
    setNote("");
    try {
      setAnnotation(await invoke<BrowserAnnotation>("core_browser_use", { taskId, call: { type: "annotate", start, end } }));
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
      });
      setRecording(true);
    } catch { setError(t("browserUse.recordFailed")); }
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
    ++generation.current;
    setPending(true);
    setError("");
    setNotice("");
    try {
      const result = await invoke<(Page & { imported: number }) | null>("core_browser_import", { taskId, site });
      if (result) {
        setPage(result);
        setNotice(t("browserUse.imported", { count: result.imported }));
        setImportSite(null);
      }
    } catch (reason) { setError(showError(reason)); }
    finally { setPending(false); }
  }

  function navigate(event: FormEvent) {
    event.preventDefault();
    const destination = (address ?? page.url ?? "").trim();
    if (destination && !pending && (!page.open || page.manual)) void command("navigate", {
      url: destination.includes("://") ? destination : `http://${destination}`,
    });
  }

  if (!open) return null;
  const profileLabel = page.profile ?? t("browserUse.temporary");
  const controlLabel = t(page.manual ? "browserUse.release" : "browserUse.takeover");
  const destination = (address ?? page.url ?? "").trim();
  const canNavigate = !pending && (!page.open || page.manual);
  const canImport = Boolean(page.profile) && (!page.open || page.manual);
  const modal = profileName !== null ? "profile" : importSite !== null ? "import" : null;
  const dialogValue = modal === "profile" ? profileName : importSite;
  const feedback = (modal ? "" : error) || (frameError && showError(frameError));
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
  return <aside className="browser-panel" data-compact={compactTabs || undefined} aria-label={t("browserUse.title")} onKeyDown={event => {
    if (event.key === "Escape" && mode && !modal && !event.defaultPrevented) {
      event.stopPropagation();
      setMode(null);
      setDrag(null);
    }
  }}>
    <header className="browser-panel-header">
      {onWorkspaceTab ? <WorkspaceTabs value="browser" onChange={onWorkspaceTab} onBrowser={() => {}} onPhone={onPhone} compact={compactTabs} /> : <strong>{t("browserUse.title")}</strong>}
      <div className="browser-buttons">
        {page.open && <BrowserButton icon={page.manual ? "release" : "control"} label={controlLabel}
          className="browser-control" aria-pressed={page.manual} disabled={pending}
          onClick={() => void command(page.manual ? "release" : "takeover")}>
          <span>{controlLabel}</span>
        </BrowserButton>}
        <BrowserButton icon="close" label={t("browserUse.hide")} onClick={onHide} />
      </div>
    </header>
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
                label: t("browserUse.import"), onSelect: () => { setError(""); setImportSite(""); },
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
          {page.open && <BrowserButton icon="more" label={t("browserUse.more")} aria-haspopup="menu" disabled={pending}
            onClick={event => showContextMenu(event, [{
              label: t("browserUse.closePage"), onSelect: () => { void command("close"); },
            }], event.currentTarget)} />}
        </div>
      </div>}
    </div>
    {notice && <p className="browser-feedback" role="status">{notice}</p>}
    {feedback && <InlineError className="browser-feedback">{feedback}</InlineError>}
    {modal && <AppDialog title={t(modal === "profile" ? "browserUse.newProfile" : "browserUse.import")} returnFocus={profileButton}
      onCancel={closeDialog} onSubmit={modal === "profile" ? submitProfile : () => void importSession()} actions={<>
        <DialogButton disabled={pending} onClick={closeDialog}>{t("common.cancel")}</DialogButton>
        <DialogButton type="submit" tone="primary" disabled={pending || !dialogValue?.trim() || (modal === "profile" ? page.open : !canImport)}>
          {t(modal === "profile" ? "browserUse.create" : "browserUse.chooseCookies")}
        </DialogButton>
      </>}>
      <label className="browser-dialog-field">
        <span>{t(modal === "profile" ? "browserUse.profile" : "browserUse.site")}</span>
        <input data-dialog-default readOnly={pending} placeholder={modal === "import" ? "example.com" : undefined}
          value={dialogValue ?? ""} onChange={event => {
            if (modal === "profile") setProfileName(event.currentTarget.value);
            else setImportSite(event.currentTarget.value);
          }} />
      </label>
      {error && <InlineError>{error}</InlineError>}
    </AppDialog>}
    <div className="browser-stage">
      <div ref={viewport} className={`browser-viewport${page.manual ? " manual" : ""}`}>
        {page.image && !loading.pending && <div className={`browser-canvas${mode ? " selecting" : ""}`}><img ref={image} draggable={false} src={`data:image/jpeg;base64,${page.image}`}
          alt={page.title || t("browserUse.viewport")}
          onClick={event => {
            if (endedDrag.current) { endedDrag.current = false; return; }
            if (mode === "element") { void capture(coordinates(event)); return; }
            if (mode || !page.manual) return;
            keyboard.current?.focus({ preventScroll: true });
            send("click", coordinates(event));
          }}
          onPointerDown={event => {
            endedDrag.current = false;
            if (mode !== "region" || event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            const start = coordinates(event);
            setDrag({ start, end: start });
          }}
          onPointerMove={event => {
            if (drag) setDrag({ start: drag.start, end: coordinates(event) });
          }}
          onPointerUp={event => {
            if (!drag) return;
            endedDrag.current = true;
            void capture(drag.start, coordinates(event));
          }}
          onPointerCancel={() => setDrag(null)}
          onWheel={event => {
            if (mode) return;
            const now = performance.now();
            if (now - lastScroll.current < 65) return;
            lastScroll.current = now;
            send("scroll", { ...coordinates(event), delta: event.deltaY * (event.deltaMode === 1 ? 16 : 1) });
          }}
        />{drag && <span className="browser-selection" style={{
          left: `${Math.min(drag.start.x, drag.end.x) * 100}%`,
          top: `${Math.min(drag.start.y, drag.end.y) * 100}%`,
          width: `${Math.abs(drag.start.x - drag.end.x) * 100}%`,
          height: `${Math.abs(drag.start.y - drag.end.y) * 100}%`,
        }} />}</div>}
        {loading.visible && <LoadingStatus layout="panel">{t("browserUse.opening")}</LoadingStatus>}
        {!loading.pending && !page.open && <ReviewEmptyState kind="browser" title={t("browserUse.emptyTitle")} description={t("browserUse.empty")} />}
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
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              void command("release");
              return;
            }
            // Shift+Tab leaves the viewport for the panel controls.
            if (!event.metaKey && !event.ctrlKey && !event.altKey && !(event.shiftKey && event.key === "Tab") && editingKeys.has(event.key)) {
              event.preventDefault();
              send("key", { key: event.key });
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
