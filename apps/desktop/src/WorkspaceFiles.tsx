import { recordWorkspacePath, clearWorkspacePaths } from "./recentWorkspaceFiles";
import { useWorkspaceStatus } from "./WorkspaceShell";
import { ReviewFilesSplit } from "./ReviewFilesSplit";
import { TabBar } from "./TabBar";
import { watchWorkspaceDirectory } from "./workspaceWatch";
import { TreeChevron } from "./TreeChevron";
import { ReviewFileLoading } from "./ReviewFileLoading";
import { LoadingStatus } from "./LoadingStatus";
import { InlineError } from "./InlineError";
import { userFacingError } from "./userFacingError";
import { ReviewEmptyState } from "./ReviewEmptyState";
import { isWorkspaceNoise } from "./workspaceNoise";
import { WorkspaceFileFilter } from "./WorkspaceFileFilter";
import { WorkspaceFilePreview } from "./WorkspaceFilePreview";
import { FileIcon } from "./FileIcon";
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "./projectRuntime";
import { directoryName } from "./ReviewFileTree";
import { showContextMenu } from "./ContextMenu";
import { workspaceEntryMenu } from "./workspaceFileMenu";
import { translate as t } from "./i18n";

type Entry = { name: string; path: string; directory: boolean };
type Preview = { text: string | null; image: string | null };
type Selection = { root: number; path: string };
function Folder({ taskId, root, rootPath, remote, path, name, selected, onSelect, collapseVersion, visible, reveal, hideNoise, scopeChanged }: { taskId: string; root: number; rootPath: string; remote: boolean; path: string; name: string; selected: Selection | null; onSelect: (selection: Selection) => void; collapseVersion: number; visible: boolean; hideNoise: boolean; scopeChanged: () => void; reveal?: { root: number; path: string; id: number } }) {
  const [open, setOpen] = useState(false);
  useEffect(() => { setOpen(false); }, [collapseVersion]);
  useEffect(() => { if (reveal?.root === root && (!path || reveal.path.startsWith(`${path}/`))) setOpen(true); }, [reveal, root, path]);
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [error, setError] = useState("");
  const [watchError, setWatchError] = useState("");
  useEffect(() => {
    if (!open || !visible) return;
    let active = true;
    let epoch = 0;
    const refresh = () => {
      const current = ++epoch;
      void invoke<Entry[]>("core_workspace_directory", { taskId, root, path }).then(value => {
        if (active && current === epoch) { setEntries(value); setError(""); }
      }).catch(cause => { if (active && current === epoch) setError(userFacingError(cause, t("workspaceFiles.directoryFailed"))); });
    };
    const stop = watchWorkspaceDirectory({ taskId, root, path }, {
      refresh, error: message => { if (active) setWatchError(message); }, scopeChanged,
    });
    setWatchError("");
    return () => { active = false; stop(); };
  }, [taskId, root, path, open, visible, scopeChanged]);
  const shown = entries?.filter(entry => !hideNoise || !isWorkspaceNoise(entry.path));
  return <div className="review-directory">
    <button className="review-folder" type="button" aria-expanded={open} data-tooltip={path || name} onClick={() => setOpen(value => !value)} onContextMenu={event => showContextMenu(event, workspaceEntryMenu({ taskId, root: rootPath, path, directory: true, remote }))}><TreeChevron expanded={open} /><span className="review-entry-name">{name}</span></button>
    <div className="review-tree-children" hidden={!open}>
      {watchError && <InlineError role="status">{watchError}</InlineError>}
      {error ? <InlineError>{error}</InlineError> : !shown ? <LoadingStatus>{t("workspaceFiles.reading")}</LoadingStatus> : shown.length === 0 ? <p className="review-tree-message">{t(entries?.length ? "workspaceFiles.nothingToShow" : "workspaceFiles.emptyDirectory")}</p> : shown.map(entry => entry.directory ? <Folder key={entry.path} {...{ taskId, root, rootPath, remote, selected, onSelect, collapseVersion, reveal, hideNoise, scopeChanged }} path={entry.path} name={entry.name} visible={visible && open} /> : <button key={entry.path} className={`workspace-file${selected?.root === root && selected.path === entry.path ? " selected" : ""}`} type="button" data-tooltip={entry.path} aria-pressed={selected?.root === root && selected.path === entry.path} ref={node => { if (node && reveal?.root === root && reveal.path === entry.path && selected?.root === root && selected.path === entry.path && visible && open) node.scrollIntoView?.({ block: "nearest" }); }} onClick={() => onSelect({ root, path: entry.path })} onContextMenu={event => showContextMenu(event, workspaceEntryMenu({ taskId, root: rootPath, path: entry.path, directory: false, remote }))}><FileIcon path={entry.path} /><span className="review-entry-name">{entry.name}</span></button>)}
    </div>
  </div>;
}
export function WorkspaceFiles({ taskId, visible = true, reveal, onEditProject, remote = false }: { taskId: string; visible?: boolean; remote?: boolean; reveal?: { path: string; id: number }; onEditProject?: () => void }) {
  const [hideNoise, setHideNoise] = useState(() => {
    try { return localStorage.getItem("dogcodes.files.hideNoise") === "true"; } catch { return false; }
  });
  useEffect(() => {
    try { localStorage.setItem("dogcodes.files.hideNoise", String(hideNoise)); } catch { /* Storage is optional. */ }
  }, [hideNoise]);
  const [collapseVersion, setCollapseVersion] = useState(0);
  const [filter, setFilter] = useState("");
  const searchInput = useRef<HTMLInputElement>(null);
  const [rootsVersion, setRootsVersion] = useState(0);
  const scopeChanged = useCallback(() => { clearWorkspacePaths(taskId); setRootsVersion(value => value + 1); setRecent([]); setSelection(null); setRevealSelection(undefined); }, [taskId]);
  const [roots, setRoots] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [revealSelection, setRevealSelection] = useState<{ root: number; path: string; id: number }>();
  const [recent, setRecent] = useState<Selection[]>([]);
  const [notice, setNotice] = useState("");
  const [retry, setRetry] = useState(0);
  const [watchError, setWatchError] = useState("");
  const id = (file: Selection) => file.root + ":" + file.path;
  const select = (file: Selection) => {
    setNotice("");
    setSelection(file);
    setRecent(items => items.some(item => id(item) === id(file)) ? items : [...items.slice(-7), file]);
  };
  const close = () => {
    setSelection(null);
    setRevealSelection(undefined);
    requestAnimationFrame(() => searchInput.current?.focus());
  };
  const [preview, setPreview] = useState<Preview | null>(null);
  const [previewError, setPreviewError] = useState("");
  useWorkspaceStatus("files", visible, error || previewError || watchError ? "error" : undefined);
  useEffect(() => {
    let active = true;
    setLoaded(false); setError("");
    void invoke<string[]>("core_workspace_roots", { taskId }).then(value => { if (active) setRoots(value); }).catch(cause => { if (active) setError(userFacingError(cause, t("workspaceFiles.rootsFailed"))); }).finally(() => { if (active) setLoaded(true); });
    return () => { active = false; };
  }, [taskId, rootsVersion]);
  useEffect(() => {
    setPreview(null);
    setPreviewError("");
    setWatchError("");
  }, [taskId, selection]);
  useEffect(() => {
    if (!selection || !visible) return;
    let sequence = 0;
    const refresh = async () => {
      const token = ++sequence;
      try {
        const next = await invoke<Preview>("core_workspace_preview", { taskId, ...selection });
        if (token !== sequence) return;
        setPreviewError("");
        recordWorkspacePath(taskId, { root: selection.root, path: selection.path, directory: false });
        setPreview(old => old?.text === next.text && old?.image === next.image ? old : next);
      } catch (cause) {
        if (token === sequence) setPreviewError(userFacingError(cause, t("reviewPanel.previewFailed")));
      }
    };
    const path = selection.path.slice(0, Math.max(0, selection.path.lastIndexOf("/")));
    const stop = watchWorkspaceDirectory({ taskId, root: selection.root, path }, {
      refresh, error: setWatchError, scopeChanged,
    });
    window.addEventListener("focus", refresh);
    return () => { ++sequence; stop(); window.removeEventListener("focus", refresh); };
  }, [taskId, selection, visible, retry, scopeChanged]);
  useEffect(() => {
    if (!reveal || !loaded) return;
    const normalize = (path: string) => path.replaceAll("\\", "/").replace(/\/+$/, "");
    const target = normalize(reveal.path);
    const matches = roots.map((path, root) => ({ path: normalize(path), root })).filter(item => target.startsWith(`${item.path}/`)).sort((a, b) => b.path.length - a.path.length);
    const match = matches[0];
    if (!match) { setNotice(t("workspaceFiles.outsideTree")); return; }
    const selected = { root: match.root, path: target.slice(match.path.length + 1), id: reveal.id };
    if (isWorkspaceNoise(selected.path)) setHideNoise(false);
    setFilter(""); select({ root: selected.root, path: selected.path }); setRevealSelection(selected);
  }, [reveal, roots, loaded]);
  const filtering = loaded && !error && roots.length > 0 && Boolean(filter.trim());
  const available = recent.filter(item => !hideNoise || !isWorkspaceNoise(item.path));
  return <>
    {notice && <InlineError onDismiss={() => setNotice("")}>{notice}</InlineError>}
    {available.length > 1 && <TabBar className="workspace-recent workspace-toolbar" label={t("workspaceFiles.tree")}
      selected={selection && id(selection)} onSelect={key => { const item = available.find(file => id(file) === key); if (item) select(item); }}
      items={available.map(item => ({ id: id(item), label: directoryName(item.path), tooltip: roots[item.root] + "/" + item.path,
        close: { label: t("reviewPanel.closePreview") + " · " + item.path, onClose: () => {
          setRecent(items => items.filter(file => id(file) !== id(item)));
          if (selection && id(item) === id(selection)) close();
        } },
      }))} />}
    <ReviewFilesSplit className="workspace-files" active={!!selection} busy={!loaded} files={
    <nav aria-label={t("workspaceFiles.tree")}><div className="workspace-file-search workspace-toolbar"><input ref={searchInput} type="search" disabled={!loaded || !roots.length} aria-label={t("workspaceFiles.filter")} placeholder={t("workspaceFiles.filterPlaceholder")} data-tooltip={t("workspaceFiles.filterTooltip")} value={filter} onChange={event => setFilter(event.target.value)} onKeyDown={event => { if (event.key === "Escape") setFilter(""); }} /><button type="button" className="workspace-collapse-all" aria-label={t("workspaceFiles.collapseAll")} data-tooltip={t("workspaceFiles.collapseAllTooltip")} onClick={() => setCollapseVersion(value => value + 1)}><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.2" aria-hidden="true"><path d="M5 2h9v9M2 5h9v9H2zM4 9.5h5" /></svg></button><button type="button" className="workspace-noise-toggle" aria-label={t("workspaceFiles.hideNoise")} aria-pressed={hideNoise} data-tooltip={t(hideNoise ? "fileFilter.showAll" : "workspaceFiles.hideNoiseTooltip")} onClick={() => {
      setHideNoise(value => !value);
      if (!hideNoise && selection && isWorkspaceNoise(selection.path)) { setSelection(null); setRevealSelection(undefined); }
    }}><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinejoin="round" aria-hidden="true"><path d="M2 3h12L9.5 8v4.5l-3 1V8L2 3Z" /></svg></button></div>{filtering && <WorkspaceFileFilter taskId={taskId} remote={remote} query={filter.trim()} roots={roots} selected={selection} onSelect={select} visible={visible} collapseVersion={collapseVersion} hideNoise={hideNoise} onClear={() => { setFilter(""); searchInput.current?.focus(); }} onShowAll={() => setHideNoise(false)} />}<div className={`workspace-directory-list${loaded && !error && !roots.length ? " workspace-directory-list--empty" : ""}`} hidden={filtering}>{error ? <InlineError onRetry={() => setRootsVersion(n => n + 1)}>{error}</InlineError> : !loaded ? <LoadingStatus layout="panel">{t("workspaceFiles.reading")}</LoadingStatus> : roots.length === 0 ? <ReviewEmptyState kind="folder" title={t("projectRun.noDirectoriesTitle")} description={t(onEditProject ? "workspaceFiles.addDirectory" : "workspaceFiles.addDirectoryLeft")} action={onEditProject && <button type="button" className="review-empty-action" onClick={onEditProject}>{t("projectRun.addDirectory")}</button>} /> : roots.map((path, root) => <Folder key={`${root}:${path}`} taskId={taskId} root={root} rootPath={path} remote={remote} path="" name={directoryName(path)} selected={selection} onSelect={select} collapseVersion={collapseVersion} reveal={revealSelection} hideNoise={hideNoise} scopeChanged={scopeChanged} visible={visible && !filter.trim()} />)}</div></nav>
    }>
      {selection && <div className="review-file-body" key={id(selection)} onKeyDown={event => {
        if (event.key === "Escape" && !event.defaultPrevented) { event.stopPropagation(); close(); }
      }}>
        <div className="review-file-heading">
          <strong data-tooltip={`${roots[selection.root]}/${selection.path}`}>{directoryName(roots[selection.root] ?? "")}/{selection.path}</strong>
          <button type="button" className="review-icon-button review-preview-close" aria-label={t("reviewPanel.closePreview")}
            data-tooltip={t("reviewPanel.closePreview")} onClick={close}>
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true"><path d="m4 4 8 8M12 4l-8 8"/></svg>
          </button>
        </div>
        {watchError && <InlineError role="status">{watchError}</InlineError>}
        {previewError ? <InlineError onRetry={() => setRetry(n => n + 1)}>{previewError}</InlineError>
          : !preview ? <ReviewFileLoading /> : <WorkspaceFilePreview preview={preview} path={selection.path} />}
      </div>}
    </ReviewFilesSplit>
  </>;
}
