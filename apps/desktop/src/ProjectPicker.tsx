import { useHoverSubmenu } from "./useHoverSubmenu";
import { LanProjectRows, useLanItems } from "./LanProjects";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ProjectId, ProjectSummary } from "@dogcodes/protocol";
import { FloatingPopover } from "./FloatingPopover";
import { DropdownChevron } from "./DropdownChevron";
import { homeRelativePath, useHomeDirectory } from "./homeRelativePath";
import { FolderIcon, ProjectIcon } from "./ProjectHoverCard";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { useI18n } from "./i18n";
import { SCRATCH_PROJECT_NAME } from "./displayNames";
import { targetRoute, tauriTargetApi, type TargetApi, type TargetEntry } from "./executionTargetClient";

type TargetHosts = ReadonlyMap<string, string>;
const NO_HOSTS: TargetHosts = new Map();

export function projectOptions(projects: ProjectSummary[], query: string, home: string | null = null, hosts: TargetHosts = NO_HOSTS) {
  const search = query.trim().toLocaleLowerCase();
  return projects.filter(project => project.displayName !== SCRATCH_PROJECT_NAME
    && `${project.displayName} ${project.targetId ? hosts.get(project.targetId) ?? "" : ""} ${[project.path, ...(project.additionalDirectories??[])].flatMap(path => [path, homeRelativePath(path, home)]).join(" ")}`.toLocaleLowerCase().includes(search));
}

export function ProjectPicker({ showLan = false, emptyLabel, onClear, projects, selectedProject, disabled, onSelect, onOpenFolder, onChooseHost, onNewHost, targetApi = tauriTargetApi }: {
  showLan?: boolean;
  projects: ProjectSummary[];
  selectedProject: ProjectSummary | null;
  disabled: boolean;
  onSelect: (id: ProjectId) => void;
  onOpenFolder?: () => void;
  emptyLabel?: string;
  onClear?: () => void;
  /** Both or neither: they make up the remote hosts menu. */
  onChooseHost?: (host: TargetEntry) => void;
  onNewHost?: () => void;
  targetApi?: Pick<TargetApi, "list">;
}) {
  const { t } = useI18n();
  const home = useHomeDirectory();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const lan = useLanItems(query, showLan);
  const [entries, setEntries] = useState<TargetEntry[]>([]);
  const [hostsLoaded, setHostsLoaded] = useState(false);
  const hostMenu = useHoverSubmenu(open);
  const hostMenuRef = useRef<HTMLDivElement>(null);
  const hosts: TargetHosts = useMemo(() => new Map(entries.map(({ target }) => [target.targetId, target.connection.destination])), [entries]);
  const options = projectOptions(projects, query, home, hosts);
  // Projects grouped by where they live: this computer first, then each remote host.
  const groups = useMemo(() => {
    const byHost = new Map<string, ProjectSummary[]>();
    for (const project of options) {
      const key = project.targetId ?? "";
      byHost.set(key, [...byHost.get(key) ?? [], project]);
    }
    return [...byHost.entries()].sort(([a], [b]) => (a ? 1 : 0) - (b ? 1 : 0));
  }, [options]);
  const grouped = lan.items.length > 0 || groups.some(([targetId]) => targetId);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const scratch = projects.find(project => project.displayName === SCRATCH_PROJECT_NAME);
  const noProject = !selectedProject || selectedProject.projectId === scratch?.projectId;
  const hasRemoteProject = projects.some(project => project.targetId);
  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);
  const offersHosts = Boolean(onChooseHost && onNewHost);
  useEffect(() => {
    if (!open || !(hasRemoteProject || offersHosts)) return;
    let disposed = false;
    // Without the list a remote project is still grouped under "Remote hosts", its path on hover.
    void targetApi.list().then(entries => {
      if (!disposed) { setEntries(entries); setHostsLoaded(true); }
    }).catch(() => {});
    return () => { disposed = true; };
  }, [open, hasRemoteProject, offersHosts, targetApi]);
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  const choose = (id: ProjectId) => {
    setOpen(false);
    trigger.current?.focus();
    onSelect(id);
  };
  return <div className="composer-project project-picker" ref={root}
    onBlur={event => {
      // WKWebView/Safari does not focus buttons on pointer clicks. In that case
      // relatedTarget is null: unmounting here would swallow the ensuing click.
      // Pointer exits are handled by the document pointerdown listener instead.
      if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
    }}
    onKeyDown={event => {
      if (event.key === "Escape") { event.preventDefault(); setOpen(false); trigger.current?.focus(); }
    }}>
    <button className="project-picker-trigger" type="button" ref={trigger} disabled={disabled}
      data-tooltip={selectedProject ? [selectedProject.path, ...(selectedProject.additionalDirectories??[])].join("\n") : undefined} aria-label={t("projectPicker.selectDirectory")} aria-expanded={open} aria-haspopup="dialog"
      onClick={() => { setQuery(""); setOpen(!open); }}>
      {noProject ? <FolderIcon /> : <ProjectIcon project={selectedProject} />}<b>{noProject ? emptyLabel ?? t("app.noProject") : selectedProject.displayName}</b>{!!selectedProject?.additionalDirectories?.length && <small>{t("projectPicker.directoryCount", { count: selectedProject.additionalDirectories.length + 1 })}</small>}<DropdownChevron />
    </button>
    {open && <FloatingPopover align="start" className="project-picker-menu" role="dialog" aria-label={t("projectPicker.selectWorkspace")}
      onMouseOver={event => { if (hostMenu.open && !hostMenuRef.current?.contains(event.target as Node)) hostMenu.close(); }}>
      <label className="project-picker-search">
        <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="9" cy="9" r="5.5" /><path d="m13 13 3.5 3.5" /></svg>
        <input autoFocus aria-label={t("projectPicker.search")} placeholder={t("projectPicker.search")} value={query}
          onChange={event => setQuery(event.target.value)} onKeyDown={event => {
            if (event.key === "Enter") event.preventDefault();
            if (event.key === "ArrowDown") { event.preventDefault(); root.current?.querySelector<HTMLButtonElement>(".project-picker-list button")?.focus(); }
          }} />
      </label>
      <div className="project-picker-list">
        {groups.map(([targetId, members]) => {
          const host = targetId ? entries.find(entry => entry.target.targetId === targetId) : undefined;
          return <div className="project-picker-group" role="group" key={targetId || "local"} aria-label={grouped ? (targetId ? host?.target.displayName ?? t(hostsLoaded ? "projectPicker.unknownHost" : "executionTargets.title") : t("projectPicker.thisComputer")) : undefined}>
            {grouped && <p className="project-picker-group-title" aria-hidden="true">
              {targetId ? <><SidebarNavIcon kind="server" /><span>{host?.target.displayName ?? t(hostsLoaded ? "projectPicker.unknownHost" : "executionTargets.title")}</span>{host && host.target.displayName !== host.target.connection.destination && <small>{host.target.connection.destination}</small>}</> : <span>{t("projectPicker.thisComputer")}</span>}
            </p>}
            {members.map(project => <button type="button" key={project.projectId}
              data-tooltip={[project.path, ...(project.additionalDirectories??[])].join("\n")} aria-pressed={project.projectId === selectedProject?.projectId} onClick={() => choose(project.projectId)}>
              <ProjectIcon project={project} /><span className="project-picker-copy">{project.displayName}</span>
              {project.projectId === selectedProject?.projectId && <span className="project-picker-check" aria-hidden="true">✓</span>}
            </button>)}
          </div>;
        })}
        <LanProjectRows list={lan} finish={() => { setOpen(false); trigger.current?.focus(); }} />
        {options.length === 0 && !lan.items.length && !lan.loading && <p className="project-picker-empty">{t(query ? "projectPicker.noMatches" : "projectPicker.noProjects")}</p>}
      </div>
      <div className="project-picker-actions">
        {onOpenFolder && <button type="button" onClick={() => { setOpen(false); onOpenFolder(); }}><svg className="workspace-folder" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M10 4v12M4 10h12" /></svg>{t("projectPicker.createProject")}</button>}
        {onChooseHost && onNewHost && <div className="project-picker-hosts" ref={hostMenuRef}>
          <button type="button" aria-haspopup="menu" aria-expanded={hostMenu.open} onMouseEnter={hostMenu.preview} onClick={hostMenu.toggle} onKeyDown={event => {
            if (event.key !== "ArrowRight") return;
            event.preventDefault();
            hostMenu.activate();
            setTimeout(() => hostMenuRef.current?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus());
          }}><SidebarNavIcon kind="server" />{t("executionTargets.title")}<svg className="project-picker-more" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg></button>
          {hostMenu.open && <FloatingPopover placement="right" className="project-picker-menu project-picker-host-menu" role="menu" aria-label={t("executionTargets.title")}
            onKeyDown={event => { if (event.key === "ArrowLeft") { event.preventDefault(); hostMenu.close(); hostMenuRef.current?.querySelector("button")?.focus(); } }}>
            {entries.length > 0 && <div className="project-picker-list">{entries.map(entry => <button type="button" role="menuitem" key={entry.target.targetId} onClick={() => { setOpen(false); onChooseHost(entry); }}>
              <span className="project-picker-copy">{entry.target.displayName}<small>{targetRoute(entry.target.connection)}</small></span>
            </button>)}</div>}
            <div className={entries.length > 0 ? "project-picker-actions" : "project-picker-list"}>
              <button type="button" role="menuitem" onClick={() => { setOpen(false); onNewHost(); }}><svg className="workspace-folder" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M10 4v12M4 10h12" /></svg>{t("executionTargets.newHost")}</button>
            </div>
          </FloatingPopover>}
        </div>}
        {onClear ? <button type="button" aria-pressed={noProject} onClick={()=>{setOpen(false); onClear(); trigger.current?.focus();}}><FolderIcon/>{emptyLabel??t("projectPicker.withoutProject")}</button> : <button type="button" disabled={!scratch} aria-pressed={noProject} onClick={() => scratch && choose(scratch.projectId)}><svg className="workspace-folder" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M17 9.5a7 7 0 0 1-7 7H3l1-3A7 7 0 1 1 17 9.5Z" /></svg><span className="project-picker-copy">{t("projectPicker.withoutProject")}</span>{noProject && <span className="project-picker-check" aria-hidden="true">✓</span>}</button>}
      </div>
    </FloatingPopover>}
  </div>;
}
