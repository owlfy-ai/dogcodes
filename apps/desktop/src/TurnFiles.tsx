import { useTurnChangeSummary } from "./TurnChangeScope";
import { InlineError } from "./InlineError";
import { HistoricalTurnDiff } from "./HistoricalTurnDiff";
import { TurnUndoAction } from "./TurnUndoAction";
import { TurnCommitAction } from "./TurnCommitAction";
import { InlineFileEdit } from "./InlineFileEdit";
import { cachedTurnArtifact, loadTurnArtifact, loadTurnFile, turnArtifactKey, type TurnArtifact } from "./turnArtifactCache";
import { useContext, useEffect, useState } from "react";
import { OpenFileButton } from "./OpenFileButton";
import { showContextMenu } from "./ContextMenu";
import { RemoteConversationContext, messageFileMenu } from "./workspaceFileMenu";
import type {
  ArtifactMetadata,
  CoreClient,
  TaskId,
} from "@dogcodes/protocol";
import "./turnSummary.css";
import { translate as t } from "./i18n";
import { turnHasGitRoot, turnSharedWithOthers } from "./turnFileActions";

import { useTurnUndoFiles, undoReason } from "./useTurnUndoFiles";

export function TurnFiles({
  taskId,
  metadata,
  client,
  operation = false,
  confirmedPaths,
  providerId,
}: {
  taskId: TaskId;
  metadata: ArtifactMetadata;
  client: CoreClient;
  operation?: boolean;
  confirmedPaths?: ReadonlySet<string>;
  providerId?: string;
  onReviewFile?: (path: string) => void;
}) {
  const remote = useContext(RemoteConversationContext);
  const key = turnArtifactKey(taskId, metadata, confirmedPaths);
  const [loaded, setLoaded] = useState<{ key: string; artifact: TurnArtifact } | null>(null);
  const artifact = cachedTurnArtifact(client, taskId, metadata, confirmedPaths) ?? (loaded?.key === key ? loaded.artifact : null);
  const data = artifact?.data ?? null, diff = artifact?.diff ?? null;
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const [historicalOpen, setHistoricalOpen] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    setError("");
    if (!cachedTurnArtifact(client, taskId, metadata, confirmedPaths)) {
      void loadTurnArtifact(client, taskId, metadata, confirmedPaths).then(value => {
        if (active) setLoaded({ key, artifact: value });
      }).catch(() => { if (active) setError(t("turnFiles.loadFailed")); });
    }
    return () => { active = false; };
  }, [client, taskId, key, retry]);
  const paths = data?.files.map(file => file.path);
  useTurnChangeSummary(!operation && !!paths?.length);
  const undo = useTurnUndoFiles(taskId, metadata, operation ? undefined : paths);
  const allReady = !!paths?.length && paths.every(path => undo.states?.[path] === "ready");
  const reasons = new Set(paths?.map(path => undo.states?.[path] ?? "unavailable"));
  const allRestored = reasons.has("restored") && [...reasons].every(reason => reason === "restored" || reason === "unchanged");
  if (error && !data)
    return (
      <InlineError onRetry={() => setRetry((n) => n + 1)}>{error}</InlineError>
    );
  // Historical artifacts are already captured. Loading them must not insert a
  // temporary row that disappears when the saved change list is empty.
  if (!data) return null;
  if (!data.files.length) return null;
  const recovered = data.attribution === "workspace_recovery_interval" || data.recoveredAfterInterruption;
  const shared = turnSharedWithOthers(data);
  if (operation) return <>
    {recovered && <p className="subagent-notice">{t("turnFiles.recovered")}</p>}
    {shared && <p className="subagent-notice">{t("turnFiles.shared")}</p>}
    {data.files.map(f => <InlineFileEdit key={`${metadata.artifactId}:${f.path}`} path={f.path}
      file={diff?.files.find(d => (d.newPath || d.oldPath) === f.path)} loadFile={() => loadTurnFile(client, taskId, artifact!, f.path)} truncated={diff?.truncated}
      menu={() => messageFileMenu({ taskId, path: f.path, remote, deleted: f.status === "D" })}
      openControl={f.status === "D" || remote ? undefined : <OpenFileButton taskId={taskId} path={f.path} />} />)}
    {error && <p role="alert">{error}</p>}
  </>;
  return (
    <>
    {historicalOpen !== null && <HistoricalTurnDiff client={client} taskId={taskId} metadata={metadata} source={artifact!} initialPath={historicalOpen} onClose={() => setHistoricalOpen(null)}/>}
    <details ref={undo.ref} className="turn-files turn-summary" open={artifact?.expanded ?? false} onToggle={event => { if (artifact) artifact.expanded = event.currentTarget.open; if (event.currentTarget.open) undo.refresh(); }}>
      <summary className="turn-summary-heading">
        <svg className="turn-summary-chevron" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
        <strong>{t("turnFiles.changed", { count: data.files.length })}</strong>
        {diff && <button type="button" className="turn-summary-counts" aria-label={t("turnFiles.historicalTooltip")} data-tooltip={t("turnFiles.historicalTooltip")}
          onClick={event => { event.preventDefault(); event.stopPropagation(); setHistoricalOpen(data.files[0].path); }}>
          <span className="additions">+{diff.additions}</span><span className="deletions">−{diff.deletions}</span>
        </button>}
        {turnHasGitRoot(data) && <TurnCommitAction key={`commit-${key}`} taskId={taskId} data={data} providerId={providerId} hidden={allRestored} />}
        <TurnUndoAction key={key} taskId={taskId} metadata={metadata} count={data.files.length} paths={paths} onSettled={undo.refresh} available={allReady} />
        {allRestored && <small className="turn-summary-notice">{undoReason("restored")}</small>}
      </summary>
      <div className="turn-summary-list">
        {recovered && <p className="turn-summary-notice">{t("turnFiles.recovered")}</p>}

        {data.files.map(f => {
          const change = diff?.files.find(d => (d.newPath || d.oldPath) === f.path);
          const state = undo.states?.[f.path];
          const separator = Math.max(f.path.lastIndexOf("/"), f.path.lastIndexOf("\\"));
          const name = f.path.slice(separator + 1), directory = f.path.slice(0, separator + 1);
          const extension = name.split(".").pop()?.toLowerCase() ?? "";
          const language = ["ts", "tsx"].includes(extension) ? "TS" : ["js", "jsx", "cjs", "mjs"].includes(extension) ? "JS" : extension.slice(0, 3).toUpperCase() || "◇";
          return <div className="turn-summary-file" key={f.path} onContextMenu={event => showContextMenu(event, [
            { label: t("turnFiles.historical"), onSelect: () => setHistoricalOpen(f.path) },
            "separator",
            ...messageFileMenu({ taskId, path: f.path, remote, deleted: f.status === "D" }),
          ])}>
            <span className={`turn-summary-icon file-${language.toLowerCase()}`} aria-hidden="true">{language}</span>
            <span className="turn-summary-name" data-tooltip={f.path}>{name}</span>
            <span className="turn-summary-directory" data-tooltip={directory}>{directory}</span>
            <span className="turn-summary-file-changes">
              <button type="button" className="turn-summary-counts" data-tooltip={t("turnFiles.historicalTooltip")} aria-label={t("turnFiles.historicalLabel", { name })}
                onClick={() => setHistoricalOpen(f.path)}>
                {change && !change.binary && !change.countsUnavailable
                  ? <><span className="additions">+{change.additions}</span><span className="deletions">−{change.deletions}</span></>
                  : <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true"><path d="m5 4-4 4 4 4m6-8 4 4-4 4M9 3 7 13" /></svg>}
              </button>
              <TurnUndoAction taskId={taskId} metadata={metadata} count={1} file={f.path} paths={[f.path]} onSettled={undo.refresh}
                available={state === "ready"} tooltip={undo.states ? undoReason(state ?? "unavailable") : undefined} />
            </span>
            <span className="turn-summary-actions">
              {!remote && <OpenFileButton taskId={taskId} path={f.path} disabled={f.status === "D"} />}
            </span>
          </div>;
        })}
        {(diff?.truncated || diff?.files.some(file => file.countsUnavailable)) && <p className="turn-summary-notice">{t("turnFiles.partialStats")}</p>}
        {error && <p className="turn-summary-notice" role="alert">{error}</p>}
      </div>
    </details>
    </>
  );
}
