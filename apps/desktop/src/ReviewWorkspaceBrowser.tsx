import { InlineError } from "./InlineError";
import { userFacingError } from "./userFacingError";
import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FloatingPopover } from "./FloatingPopover";
import type { WorkspaceTab } from "./WorkspaceTabs";
import "./reviewWorkspaces.css";
import { translate as t } from "./i18n";
import { projectDisplayName } from "./displayNames";

export interface ReviewWorkspace {
  taskId: string; name: string; conversationTitle: string; path: string;
  branch: string | null; head: string | null; changedFiles: number | null;
  current: boolean; primary: boolean; git: boolean; running: boolean; error: string | null;
}
export interface ReviewWorkspaceApi { list(taskId: string): Promise<ReviewWorkspace[]> }
export const reviewWorkspaceApi: ReviewWorkspaceApi = {
  list: taskId => invoke("core_review_workspaces", { taskId }),
};
export const workspaceBranch = (item: ReviewWorkspace) => !item.git ? t("workspaces.folder") : item.branch || (item.head ? t("workspaces.detachedHead", { head: item.head.slice(0, 8) }) : t("workspaces.branchUnknown"));
const changeState = (item: ReviewWorkspace) => !item.git || item.changedFiles === null ? "unknown" : item.changedFiles === 0 ? "clean" : "dirty";
const changes = (item: ReviewWorkspace) => !item.git ? t("workspaces.noGit") : item.changedFiles === null ? t("workspaces.statusUnknown") : item.changedFiles === 0 ? t("workspaces.clean") : t("workspaces.changedFiles", { count: item.changedFiles });

export function ReviewWorkspaceBrowser({ taskId, running, page = "changes", visible = true, fileRequestId, requestedPath, api = reviewWorkspaceApi, onOpenConversation, children }: {
  taskId: string; running: boolean; page?: WorkspaceTab; visible?: boolean; fileRequestId?: number; requestedPath?: string;
  api?: ReviewWorkspaceApi; onOpenConversation?: (taskId: string) => void;
  children: (target: { taskId: string; running: boolean; visible: boolean; current: boolean; header: ReactNode; onBusy: (busy: boolean) => void; onChanged: () => void }) => ReactNode;
}) {
  const [items, setItems] = useState<ReviewWorkspace[]>([]);
  const [viewed, setViewed] = useState(taskId);
  const [visited, setVisited] = useState([taskId]);
  const [operations, setOperations] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(true), [error, setError] = useState("");
  const [revision, setRevision] = useState(0), [open, setOpen] = useState(false);
  const host = useRef<HTMLDivElement>(null), trigger = useRef<HTMLButtonElement>(null);
  const focusAfterSwitch = useRef(false);
  const refresh = useCallback(() => setRevision(value => value + 1), []);
  const current = items.find(item => item.current);
  const target = items.find(item => item.taskId === viewed) ?? current;
  const selectedId = target?.taskId ?? taskId;
  const showGit = page === "changes";
  const other = selectedId !== taskId;
  const locked = Boolean(operations[selectedId]);
  useEffect(() => {
    if (focusAfterSwitch.current) { focusAfterSwitch.current = false; trigger.current?.focus(); }
  }, [selectedId]);
  useEffect(() => {
    if (!visible) return;
    let active = true;
    const load = async () => {
      setLoading(true);
      try {
        const next = await api.list(taskId);
        if (!next.some(item => item.current && item.taskId === taskId)) throw new Error(t("workspaces.currentUnavailable"));
        if (active) {
          setItems(next); setError("");
          setViewed(previous => next.some(item => item.taskId === previous) ? previous : taskId);
        }
      } catch (cause) { if (active) setError(userFacingError(cause, t("workspaces.listFailed"))); }
      finally { if (active) setLoading(false); }
    };
    void load();
    return () => { active = false; };
  }, [api, taskId, visible, revision]);
  // Read once for workspace discovery. Only Changes needs live Git metadata.
  const previousPage = useRef({ showGit, running, visible });
  useEffect(() => {
    const last = previousPage.current;
    previousPage.current = { showGit, running, visible };
    if (!visible || !showGit) return;
    if (last.visible && (!last.showGit || running !== last.running)) refresh();
  }, [visible, showGit, running, refresh]);
  useEffect(() => {
    if (!visible || !showGit || loading) return;
    const timer = window.setInterval(() => { if (!document.hidden) refresh(); }, 15000);
    window.addEventListener("focus", refresh);
    return () => { clearInterval(timer); window.removeEventListener("focus", refresh); };
  }, [visible, showGit, loading, refresh]);
  useEffect(() => { setOpen(false); }, [visible, page, selectedId]);
  // A file opened from the chat always belongs to that chat's workspace.
  const lastRequest = useRef({ requestedPath, fileRequestId });
  useEffect(() => {
    const previous = lastRequest.current;
    lastRequest.current = { requestedPath, fileRequestId };
    if (requestedPath && (previous.requestedPath !== requestedPath || previous.fileRequestId !== fileRequestId)) {
      setViewed(taskId); setOpen(false);
    }
  }, [taskId, requestedPath, fileRequestId]);
  const close = () => { setOpen(false); trigger.current?.focus(); };
  useEffect(() => {
    if (!open) return;
    host.current?.querySelector<HTMLButtonElement>('[role="menuitemradio"][aria-checked="true"]')?.focus();
    const outside = (event: PointerEvent) => { if (!host.current?.contains(event.target as Node)) setOpen(false); };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape") { event.preventDefault(); close(); } };
    document.addEventListener("pointerdown", outside); document.addEventListener("keydown", escape);
    return () => { document.removeEventListener("pointerdown", outside); document.removeEventListener("keydown", escape); };
  }, [open]);
  const choose = (id: string) => {
    if (locked) return;
    setVisited(previous => previous.includes(id) ? previous : [...previous, id]);
    focusAfterSwitch.current = id !== selectedId;
    setViewed(id); close();
  };
  const multiple = items.length > 1;
  const showHeader = multiple || (showGit && (target?.git || target?.error)) || error;
  const header = !showHeader ? null : (
    <div className={showGit ? "review-workspace" : "review-workspace workspace-toolbar"} ref={host} data-other={other || undefined}>
      {target && <div className="review-workspace-heading">
        <button ref={trigger} type="button" className="review-workspace-trigger" aria-label={t("workspaces.switchLabel")}
          aria-haspopup="menu" aria-expanded={open} disabled={locked}
          data-tooltip={[target.path, workspaceBranch(target), t("workspaces.switchTooltip")].join("\n")}
          onClick={() => setOpen(value => !value)} onKeyDown={event => {
            if (["ArrowDown", "ArrowUp"].includes(event.key)) { event.preventDefault(); setOpen(true); }
          }}>
          {multiple && <span className="review-workspace-name">{projectDisplayName(target.name)}</span>}
          {target.git && <span className="review-workspace-branch">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" aria-hidden="true"><circle cx="4.5" cy="3.5" r="1.6" /><circle cx="4.5" cy="12.5" r="1.6" /><circle cx="11.5" cy="5" r="1.6" /><path d="M4.5 5.1v5.8M11.5 6.6c0 3-3 3.2-6.4 4.6" /></svg>
            <span>{workspaceBranch(target)}</span>
          </span>}
          <svg className="review-workspace-caret" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="m4.5 6.5 3.5 3.5 3.5-3.5" /></svg>
        </button>
        {other && <button type="button" className="review-workspace-return" disabled={locked}
          aria-label={t("workspaces.backToCurrent")} data-tooltip={t("workspaces.backToCurrent")} onClick={() => choose(taskId)}>
          <span>{t("workspaces.viewing")}</span>
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M6 3 2 7l4 4M3 7h7a4 4 0 0 1 4 4v2"/></svg>
        </button>}
        {showGit && target.git && <span className="review-workspace-changes" data-state={changeState(target)}
          aria-label={changes(target)} data-tooltip={changes(target) + " · " + t("workspaces.changesTooltip")}>
          <span>{changes(target)}</span>
          <span className="review-workspace-count" aria-hidden="true">{target.changedFiles ?? "–"}</span>
        </span>}
      </div>}
      {showGit && target?.error && <p className="review-workspace-error" role="status">{t("workspaces.statusFailed", { error: target.error })}</p>}
      {error && <InlineError className="review-workspace-error" retryDisabled={loading || locked} onRetry={refresh}>{error}</InlineError>}
      {open && <FloatingPopover className="review-workspace-menu" role="menu" aria-label={t("workspaces.list")}
        placement="bottom" align="start" onKeyDown={event => {
          const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]:not(:disabled)')];
          const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
          const next = event.key === "ArrowDown" ? (index + 1) % buttons.length
            : event.key === "ArrowUp" ? (index - 1 + buttons.length) % buttons.length
            : event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : null;
          if (next !== null) { event.preventDefault(); buttons[next]?.focus(); }
          if (event.key === "Tab") setOpen(false);
        }}>
        <header>
          <strong>{t("workspaces.switchTitle")}</strong>
          <button type="button" role="menuitem" className="review-workspace-refresh" aria-label={t("workspaces.refresh")}
            disabled={loading || locked} onClick={() => { close(); refresh(); }}>{t("workspaces.refresh")}</button>
          <small>{t("workspaces.switchSubtitle")}</small>
        </header>
        {other && <div className="review-workspace-context">
          <p>{t("workspaces.stillUsesBefore")}<strong>{current ? projectDisplayName(current.name) : t("workspaces.originalWorkspace")}</strong>{t("workspaces.stillUsesAfter")}</p>
          {onOpenConversation && <button type="button" disabled={locked} data-tooltip={target?.conversationTitle} role="menuitem"
            onClick={() => { close(); onOpenConversation(selectedId); }}>{t("workspaces.openConversation")}</button>}
        </div>}
        {items.map(item => <button type="button" role="menuitemradio" aria-checked={item.taskId === selectedId} key={item.taskId}
          disabled={locked} onClick={() => choose(item.taskId)}>
          <span className="review-workspace-option-title">
            <strong>{projectDisplayName(item.name)}</strong>
            <small>{item.current ? t("workspaces.usedByCurrent") : item.primary ? t("workspaces.primary") : t("workspaces.worktree")}</small>
          </span>
          <span className="review-workspace-meta">
            <span>{workspaceBranch(item)}</span>
            {showGit && <span>{changes(item)}</span>}
            {item.running && <span>{t("workspaces.agentWorking")}</span>}
          </span>
          <span className="review-workspace-path">{item.path}</span>
        </button>)}
      </FloatingPopover>}
    </div>
  );
  return <>{visited.filter(id => id === taskId || items.some(item => item.taskId === id)).map(id => {
    const item = items.find(item => item.taskId === id);
    // Keep each reader directly in the app grid so the existing dock layout applies.
    return <Fragment key={id}>
      {children({ taskId: id, current: id === taskId, running: Boolean(item?.running || (id === taskId && running)), visible: visible && id === selectedId,
        header: id === selectedId ? header : null,
        onBusy: busy => setOperations(previous => previous[id] === busy ? previous : { ...previous, [id]: busy }), onChanged: refresh })}
    </Fragment>;
  })}</>;
}
