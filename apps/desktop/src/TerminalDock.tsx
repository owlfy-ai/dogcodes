import { LoadingStatus } from "./LoadingStatus";
import { TabBar } from "./TabBar";
import { InlineError } from "./InlineError";
import { displayBackendText } from "./backendText";
import { userFacingError } from "./userFacingError";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { useCallback, useEffect, useRef, useState } from "react";
import { terminalClient, terminalEnded, type TerminalApi, type TerminalConnection, type TerminalOutput, type TerminalStatus } from "./terminalClient";
export { terminalClient, type TerminalApi } from "./terminalClient";
import { Terminal } from "@xterm/xterm";
import { installTerminalKeyboard } from "./terminalKeyboard";
import { installTerminalLinks, openTerminalLink, terminalUrlAtPoint } from "./terminalLinks";
import { claimContextMenu, showContextMenu } from "./ContextMenu";
import { copyText, readClipboard } from "./clipboard";
import { ConfirmDialog } from "./AppDialog";
import { terminalInput, type TerminalInputState } from "./terminalInput";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "./terminal.css";
import { useI18n } from "./i18n";

export function TerminalPane({ taskId, projectId, directoryIndex, visible, api, resourceId, operationId, onResource, onStatus, initialCommand }: {
  taskId?:string; projectId: string; directoryIndex: number; visible: boolean; api: TerminalApi; resourceId?: string; operationId?: string; onResource?: (id: string) => void; onStatus?: (status: TerminalStatus, epoch: string) => void;
  /** Typed into the shell once it's there, for something the person just asked to run in it. */
  initialCommand?: string;
}) {
  const { t, resolvedLanguage } = useI18n();
  const host = useRef<HTMLDivElement>(null);
  const runtime = useRef<{ fit: () => void; focus: () => void; setInputPaused: (paused: boolean) => void } | null>(null);
  const inputRuntime = useRef<ReturnType<typeof terminalInput> | null>(null);
  const inputApi = useRef(api); inputApi.current = api;
  const [inputState, setInputState] = useState<TerminalInputState>({ paused: false, busy: false, hasUnknown: false, canResume: true, message: null });
  const isVisible = useRef(visible);
  isVisible.current = visible;
  const [status, setStatus] = useState(() => t("terminal.starting"));
  const [starting, setStarting] = useState(true);
  const [generation, setGeneration] = useState(0);
  const launch = useRef({ id: operationId ?? crypto.randomUUID(), cols: 0, rows: 0 });
  const knownResource = useRef(resourceId);
  const [retry, setRetry] = useState(false);
  const commandTyped = useRef(false);
  const [failure, setFailure] = useState(0);
  const reconnect = useRef({ retry: false, delay: 1000 });
  reconnect.current.retry = retry;
  const resourceListener = useRef(onResource);
  resourceListener.current = onResource;
  const statusListener = useRef(onStatus);
  statusListener.current = onStatus;
  useEffect(() => {
    const controller = terminalInput({ get: id => inputApi.current.get(id), input: (id, request) => inputApi.current.input(id, request) }, value => {
      if (inputRuntime.current !== controller) return;
      setInputState(value); runtime.current?.setInputPaused(value.paused);
    });
    inputRuntime.current = controller; setInputState(controller.state);
    return () => { if (inputRuntime.current === controller) inputRuntime.current = null; controller.dispose(); };
  }, [projectId, directoryIndex]);
  useEffect(() => {
    const element = host.current!;
    const inputQueue = inputRuntime.current!;
    let disposed = false, exited = false, accepting = false, id: string | undefined, connection: TerminalConnection | undefined;
    setStatus(t(knownResource.current ? "terminal.connecting" : "terminal.starting")); setStarting(true); setRetry(false);
    const terminal = new Terminal({
      cursorBlink: true, fontSize: 13, lineHeight: 1.25, scrollback: 5000,
      fontFamily: 'Menlo, Monaco, Consolas, "Liberation Mono", monospace',
      allowProposedApi: false,
      overviewRuler: { width: 10 },
    });
    const fitAddon = new FitAddon();
    terminal.loadAddon(fitAddon);
    terminal.open(element);
    // Output-generated DSR/device replies must not claim input just by viewing.
    // Capture before the WebKit keyboard fix, which may stop propagation.
    let interacted = false;
    const interaction = () => { interacted = true; };
    const inputEvents = ["keydown", "paste", "compositionstart", "input", "drop"];
    for (const event of inputEvents) element.addEventListener(event, interaction, true);
    const mouseInteraction = () => { const mode = terminal.modes?.mouseTrackingMode; if (mode && mode !== "none") interacted = true; };
    const mouseEvents = ["pointerdown", "mousedown", "pointermove", "mousemove", "wheel", "touchstart"];
    for (const event of mouseEvents) element.addEventListener(event, mouseInteraction, true);
    const keyboardCleanup = installTerminalKeyboard(terminal, element);
    const links = installTerminalLinks(terminal, url => {
      void openTerminalLink(url).catch(() => { if (!disposed) setStatus(t("markdown.browserFailed")); });
    });
    const contextMenu = (event: MouseEvent) => {
      // A program that follows the mouse (vim, tmux) gets the click. Shift still opens this.
      const tracked = terminal.modes?.mouseTrackingMode;
      if (tracked && tracked !== "none" && !event.shiftKey) { claimContextMenu(event); return; }
      const link = terminalUrlAtPoint(terminal, event.clientX, event.clientY);
      const selected = terminal.getSelection();
      const finish = () => terminal.focus();
      showContextMenu(event, [
        !!link && { label: t("contextMenu.openLink"), onSelect: () => openTerminalLink(link) },
        !!link && { label: t("contextMenu.copyLink"), onSelect: () => copyText(link) },
        !!link && "separator",
        { label: t("contextMenu.copy"), disabled: !selected, onSelect: () => copyText(selected).finally(finish) },
        { label: t("contextMenu.paste"), disabled: !!terminal.options.disableStdin, onSelect: async () => {
          const { text } = await readClipboard();
          // Through xterm, which guards a multi-line paste when the shell asks it to.
          if (text) { interacted = true; terminal.paste(text); }
          finish();
        } },
        { label: t("contextMenu.selectAll"), onSelect: () => { terminal.selectAll(); finish(); } },
        "separator",
        { label: t("contextMenu.clear"), onSelect: () => { terminal.clear(); finish(); } },
      ]);
    };
    element.addEventListener("contextmenu", contextMenu);
    const theme = () => {
      const style = getComputedStyle(element);
      const foreground = style.getPropertyValue("--terminal-fg").trim();
      terminal.options.theme = {
        background: style.getPropertyValue("--terminal-bg").trim(),
        foreground: foreground && foreground !== "currentColor" ? foreground : style.color,
        cursor: foreground && foreground !== "currentColor" ? foreground : style.color,
        selectionBackground: "#6688bb66",
        scrollbarSliderBackground: style.getPropertyValue("--scrollbar-thumb").trim(),
        scrollbarSliderHoverBackground: style.getPropertyValue("--scrollbar-thumb-hover").trim(),
        scrollbarSliderActiveBackground: style.getPropertyValue("--scrollbar-thumb-hover").trim(),
      };
    };
    theme();
    const report = (error: unknown) => {
      if (!disposed && !exited) { setStarting(false); setStatus(userFacingError(error, t("terminalDock.error"))); }
    };
    let lastSize = "";
    const fit = () => {
      if (disposed || !element.clientWidth || !element.clientHeight) return;
      const scale = Number.parseFloat(getComputedStyle(element).getPropertyValue("--ui-scale")) || 1;
      const fontSize = 13 * scale;
      if (terminal.options.fontSize !== fontSize) terminal.options.fontSize = fontSize;
      fitAddon.fit();
      const nextSize = `${terminal.cols}:${terminal.rows}`;
      if (id && !exited && lastSize !== nextSize) {
        lastSize = nextSize;
        void api.resize(id, terminal.cols, terminal.rows).catch(report);
      }
    };
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    const themeObserver = new MutationObserver(() => { theme(); fit(); });
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style"] });
    const media = window.matchMedia("(prefers-color-scheme: light)");
    media.addEventListener("change", theme);
    runtime.current = { fit, focus: () => terminal.focus(), setInputPaused: paused => { terminal.options.disableStdin = paused || !accepting; } };
    fit();
    const send = (bytes: Uint8Array) => { if (!exited && !disposed && (interacted || inputQueue.attached)) inputQueue.push(bytes); };
    const input = terminal.onData(data => send(new TextEncoder().encode(data)));
    const binary = terminal.onBinary(data => send(Uint8Array.from(data, c => c.charCodeAt(0))));
    const receive = (event: TerminalOutput) => {
      if (disposed) return;
      if (event.kind === "data") terminal.write(new Uint8Array(event.bytes));
      else if (event.kind === "gap") terminal.write(`\r\n[${t("terminalDock.historyGap")}]\r\n`);
      else if (event.kind === "disconnected") {
        inputQueue.suspend(); exited = true; accepting = false; terminal.options.disableStdin = true;
        setStarting(false); setRetry(true); setFailure(n => n + 1); setStatus(userFacingError(event.error, t("terminalDock.disconnected")));
      } else {
        const info = event.info;
        setStarting(false);
        statusListener.current?.(info.status, info.epoch);
        accepting = info.status === "running";
        terminal.options.disableStdin = !accepting || inputQueue.state.paused;
        if (info.status === "running") { setStatus(""); }
        else if (info.status === "starting") setStatus(t("terminal.starting"));
        else if (info.status === "stopping") setStatus(t("terminalDock.stopping"));
        else {
          inputQueue.ended(); exited = true; terminal.options.disableStdin = true; setRetry(false);
          setStatus(info.status === "unknown" ? (info.error ? displayBackendText(info.error, resolvedLanguage) : t("terminalDock.unknownProcess"))
            : info.status === "failed" ? (info.error ? displayBackendText(info.error, resolvedLanguage) : t("terminalDock.startFailed")) : info.exitCode === null ? t("terminalDock.exited") : t("terminalDock.exitedWithCode", { code: info.exitCode }));
        }
      }
    };
    // StrictMode's discarded mount must not start a real shell.
    void Promise.resolve().then(async () => {
      if (disposed) return;
      if (knownResource.current) return api.attach(knownResource.current, receive);
      const intent = launch.current;
      if (!intent.cols) { intent.cols = terminal.cols; intent.rows = terminal.rows; }
      // Remember the identity before sending: a lost reply must only reconnect,
      // never launch another shell or replay terminal input.
      knownResource.current = intent.id;
      resourceListener.current?.(intent.id);
      return api.open(projectId, directoryIndex, intent.cols, intent.rows, receive, intent.id, ...(taskId ? [taskId] : []));
    }).then(attached => {
      if (!attached) return;
      connection = attached;
      if (disposed) { attached.detach(); return; }
      id = attached.id; knownResource.current = id; resourceListener.current?.(id); setStarting(false);
      if (!exited) {
        reconnect.current.delay = 1000; inputQueue.ready(id);
        // Once per shell, however many times this view reattaches to it.
        if (initialCommand && !commandTyped.current) { commandTyped.current = true; inputQueue.push(new TextEncoder().encode(`${initialCommand}\n`)); }
      }
      fit();
      if (isVisible.current && element.clientWidth) terminal.focus();
    }).catch(error => { if (!disposed) { inputQueue.suspend(); setStarting(false); setRetry(true); setFailure(n => n + 1); setStatus(userFacingError(error, t("terminalDock.connectFailed"))); } });
    return () => {
      disposed = true;
      inputQueue.suspend();
      runtime.current = null;
      observer.disconnect(); themeObserver.disconnect(); media.removeEventListener("change", theme);
      for (const event of inputEvents) element.removeEventListener(event, interaction, true);
      for (const event of mouseEvents) element.removeEventListener(event, mouseInteraction, true);
      element.removeEventListener("contextmenu", contextMenu);
      keyboardCleanup(); links.dispose(); input.dispose(); binary.dispose(); terminal.dispose();
      connection?.detach();
    };
  }, [projectId, directoryIndex, generation, api, taskId]);
  useEffect(() => {
    if (!visible || !retry) return;
    const timer = setTimeout(() => setGeneration(n => n + 1), reconnect.current.delay);
    reconnect.current.delay = Math.min(reconnect.current.delay * 2, 15000);
    return () => clearTimeout(timer);
  }, [visible, retry, failure]);
  useEffect(() => {
    if (!visible) return;
    runtime.current?.fit(); runtime.current?.focus();
    if (reconnect.current.retry) setGeneration(n => n + 1);
  }, [visible]);
  const continueInput = async () => {
    const controller = inputRuntime.current;
    if (controller && await controller.recover() && inputRuntime.current === controller && isVisible.current) runtime.current?.focus();
  };
  return <div className="terminal-pane" role="tabpanel" hidden={!visible}>
    {status && <div className="terminal-status" role={starting || retry ? undefined : "status"}>{starting ? <LoadingStatus>{status}</LoadingStatus>
      : retry ? <InlineError>{status} {t("terminal.reconnecting")}</InlineError> : status}</div>}
    {inputState.paused && !retry && !inputState.busy && <div className="terminal-input-recovery">
      <InlineError>{inputState.message ?? t("terminalInput.paused")}</InlineError>
      {inputState.canResume && <div><button type="button" onClick={() => void continueInput()}>{t("terminalDock.resume")}</button></div>}
    </div>}
    {!inputState.paused && inputState.message && <div className="terminal-input-recovery" role="status"><span>{inputState.message}</span></div>}
    <div className="terminal-emulator" ref={host} />
  </div>;
}

export function TerminalDock({ taskId, singleInitialShell, projectId, directories, open, onClose, api = terminalClient, onEditProject }: {
  taskId?:string; singleInitialShell?: boolean; projectId: string; directories: string[]; open: boolean; onClose: () => void; api?: TerminalApi; onEditProject?: () => void;
}) {
  const { t } = useI18n();
  const [opened, setOpened] = useState(open);
  type Tab = { id: string; directoryIndex: number; ordinal: number; resourceId?: string; status?: TerminalStatus; epoch?: string; closed?: boolean };
  const [selected, setSelected] = useState("");
  const [tabs, setTabs] = useState<Tab[]>([]);
  const latestTabs = useRef(tabs);
  latestTabs.current = tabs;
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [closeError, setCloseError] = useState("");
  const [closing, setClosing] = useState<string[]>([]);
  const closingRequests = useRef(new Set<string>());
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    if (!open) return;
    let valid = true;
    void api.list(projectId).then(resources => {
      if (!valid) return;
      const shells = resources.filter(info => info.taskId === (taskId ?? null) && (!taskId || (info.command === null && info.commandId === null)));
      setTabs(current => {
        const next = [...current];
        for (const info of shells) {
          if (next.some(tab => tab.id === info.id || tab.resourceId === info.id) || terminalEnded(info)) continue;
          next.push({ id: info.id, resourceId: info.id, status: info.status, epoch: info.epoch, directoryIndex: info.directoryIndex,
            ordinal: 1 + next.filter(tab => tab.directoryIndex === info.directoryIndex).length });
        }
        // Opening the panel with nothing to show starts a shell instead of an empty state.
        if (!next.some(tab => !tab.closed)) {
          if (!singleInitialShell && !loaded && current.length === 0) directories.forEach((_, directoryIndex) => next.push({ id: crypto.randomUUID(), directoryIndex, ordinal: 1 }));
          else if (directories.length) next.push({ id: crypto.randomUUID(), directoryIndex: 0, ordinal: 1 });
        }
        return next;
      });
      setLoaded(true); setLoadError("");
    }).catch(error => { if (valid) setLoadError(userFacingError(error, t("terminalDock.listFailed"))); });
    return () => { valid = false; };
    // Directory changes must not relaunch existing shells. A new shell always
    // resolves the selected root through the backend at creation time.
  }, [projectId, taskId, open, api, refresh]);
  const rememberResource = useCallback((tabId: string, resourceId: string) => {
    setTabs(current => current.map(tab => tab.id === tabId && tab.resourceId !== resourceId ? { ...tab, resourceId } : tab));
  }, []);
  const rememberStatus = useCallback((tabId: string, status: TerminalStatus, epoch: string) => {
    setTabs(current => current.map(tab => tab.id === tabId && (tab.status !== status || tab.epoch !== epoch) ? { ...tab, status, epoch } : tab));
  }, []);
  const visibleTabs = tabs.filter(tab => !tab.closed);
  useEffect(() => {
    if (!visibleTabs.some(tab => tab.id === selected)) setSelected(visibleTabs[0]?.id ?? "");
  }, [tabs, selected]);
  const addControl = useRef<HTMLDivElement>(null);
  const directoryName = (index: number) => directories[index]?.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || t("terminalDock.workspace");
  const addTab = (directoryIndex: number) => {
    const id = crypto.randomUUID();
    setTabs(current => [...current, { id, directoryIndex, ordinal: Math.max(0, ...current.filter(tab => tab.directoryIndex === directoryIndex).map(tab => tab.ordinal)) + 1 }]);
    setSelected(id);
  };
  const requestTerminal = () => {
    if (!loaded || !directories.length) return;
    const directoryIndex = visibleTabs.find(tab => tab.id === selected)?.directoryIndex ?? 0;
    addTab(directories[directoryIndex] ? directoryIndex : 0);
  };
  const removeTab = (id: string) => {
    const visible = latestTabs.current.filter(tab => !tab.closed);
    const index = visible.findIndex(tab => tab.id === id);
    const remaining = visible.filter(tab => tab.id !== id);
    // Keep its identity so a stale inventory cannot restore a stopped terminal.
    setTabs(current => current.map(tab => tab.id === id ? { ...tab, closed: true } : tab));
    setSelected(current => current === id ? remaining[Math.min(index, remaining.length - 1)]?.id ?? "" : current);
    if (!remaining.length) addControl.current?.querySelector("button")?.focus();
  };
  const closeTab = async (id: string) => {
    const tab = latestTabs.current.find(tab => tab.id === id && !tab.closed);
    if (!tab?.resourceId || !tab.epoch || closingRequests.current.has(id)) return;
    closingRequests.current.add(id); setClosing(current => [...current, id]); setCloseError("");
    try {
      await api.close(tab.resourceId, tab.epoch);
      if (!mounted.current) return;
      removeTab(tab.id);
    } catch (cause) {
      if (mounted.current) setCloseError(userFacingError(cause, t("terminalDock.closeFailed")));
    } finally {
      closingRequests.current.delete(id);
      if (mounted.current) setClosing(current => current.filter(item => item !== id));
    }
  };
  const closable = (tab: Tab) => !!tab.resourceId && !!tab.epoch && !closing.includes(tab.id);
  const [closingRunning, setClosingRunning] = useState<Tab[] | null>(null);
  const closeMany = async (list: Tab[]) => { for (const tab of list) await closeTab(tab.id); };
  // Closing several at once is easy to do without looking at each, so ask if it stops anything.
  const requestClose = (list: Tab[]) => {
    if (list.some(tab => tab.status === "running")) setClosingRunning(list);
    else void closeMany(list);
  };
  const tabMenu = (tab: Tab) => {
    const index = visibleTabs.indexOf(tab);
    const others = visibleTabs.filter(other => other !== tab && closable(other));
    const right = visibleTabs.slice(index + 1).filter(closable);
    return [
      { label: t("contextMenu.close"), disabled: !closable(tab), onSelect: () => void closeTab(tab.id) },
      { label: t("contextMenu.closeOthers"), disabled: !others.length, onSelect: () => requestClose(others) },
      { label: t("contextMenu.closeRight"), disabled: !right.length, onSelect: () => requestClose(right) },
    ];
  };
  const tabLabel = (tab: typeof tabs[number]) => directoryName(tab.directoryIndex) + (tab.ordinal > 1 ? ` · ${tab.ordinal}` : "");
  const [height, setHeight] = useState(260);
  const drag = useRef<{ y: number; height: number } | null>(null);
  useEffect(() => { if (open) setOpened(true); }, [open]);
  if (!opened) return null;
  return <section className="terminal-panel" aria-label={t("terminal.projectTerminal")} hidden={!open} style={{ height }}>
    <div className="terminal-resize" role="separator" aria-label={t("terminal.adjustHeight")} aria-orientation="horizontal" tabIndex={0}
      aria-valuemin={140} aria-valuemax={650} aria-valuenow={height}
      onKeyDown={e => { if (e.key === "ArrowUp" || e.key === "ArrowDown") { e.preventDefault(); setHeight(h => Math.min(650, Math.max(140, h + (e.key === "ArrowUp" ? 20 : -20)))); } }}
      onPointerDown={e => { e.preventDefault(); drag.current = { y: e.clientY, height }; e.currentTarget.setPointerCapture(e.pointerId); }}
      onPointerMove={e => { if (drag.current) setHeight(Math.min(650, Math.max(140, drag.current.height + drag.current.y - e.clientY))); }}
      onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }} />
    <header className="terminal-toolbar"><strong>{t("terminal.title")}</strong><TabBar label={t("terminal.projectTerminal")} selected={selected} onSelect={setSelected} revealKey={open} items={visibleTabs.map(tab => ({
      id: tab.id, label: tabLabel(tab), menu: () => tabMenu(tab),
      close: { label: `${t("terminal.closeTerminal")} ${tabLabel(tab)}`, tooltip: t("terminal.closeTerminal"), disabled: closing.includes(tab.id) || !tab.resourceId || !tab.epoch, busy: closing.includes(tab.id), onClose: () => void closeTab(tab.id) },
    }))} />
    <div className="terminal-add-control" ref={addControl}>
      <button className="terminal-add" aria-label={t("terminal.newTerminal")} data-tooltip={t("terminal.newTerminal")} disabled={!directories.length || !loaded}
        onClick={requestTerminal}>+</button>
    </div>
    <button className="terminal-close" aria-label={t("header.collapseTerminal")} data-tooltip={t("header.collapseTerminal")} onClick={onClose}>×</button></header>
    <div className="terminal-panes">{closeError && <InlineError>{closeError}</InlineError>}{loadError && <InlineError onRetry={() => setRefresh(n => n + 1)}>{loadError}</InlineError>}
    {!loaded && !loadError && <LoadingStatus>{t("terminalDock.listing")}</LoadingStatus>}
    {loaded && visibleTabs.length === 0 && <div className="terminal-empty"><ReviewEmptyState kind="terminal" compact title={t(directories.length ? "terminalDock.emptyTitle" : "projectRun.noDirectoriesTitle")}
      description={t(directories.length ? "terminalDock.emptyDescription" : "terminalDock.noDirectories")}
      action={directories.length ? <button type="button" className="review-empty-action" onClick={requestTerminal}>{t("terminal.newTerminal")}</button> : onEditProject && <button type="button" className="review-empty-action" onClick={onEditProject}>{t("projectRun.addDirectory")}</button>} /></div>}{visibleTabs.map(tab => <TerminalPane taskId={taskId} key={tab.id} operationId={tab.id} resourceId={tab.resourceId} onResource={id => rememberResource(tab.id, id)} onStatus={(status, epoch) => rememberStatus(tab.id, status, epoch)} projectId={projectId} directoryIndex={tab.directoryIndex} visible={open && selected === tab.id} api={api} />)}</div>
    {closingRunning && <ConfirmDialog title={t("contextMenu.closeRunningTitle")} tone="danger" icon="trash" confirmLabel={t("contextMenu.close")}
      onCancel={() => setClosingRunning(null)} onConfirm={() => { const list = closingRunning; setClosingRunning(null); void closeMany(list); }}>
      <p>{t("contextMenu.closeRunningBody", { count: closingRunning.filter(tab => tab.status === "running").length })}</p>
    </ConfirmDialog>}
  </section>;
}
