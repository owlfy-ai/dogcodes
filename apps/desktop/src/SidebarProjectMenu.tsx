import { LanProjectRows, useLanItems } from "./LanProjects";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ProjectId, ProjectSummary } from "@dogcodes/protocol";
import { FloatingPopover } from "./FloatingPopover";
import { FolderIcon, ProjectIcon } from "./ProjectHoverCard";
import { SidebarNavIcon } from "./SidebarNavIcon";
import { useI18n } from "./i18n";
import { projectDisplayName, SCRATCH_PROJECT_NAME } from "./displayNames";
import { homeRelativePath, useHomeDirectory } from "./homeRelativePath";
import { targetRoute, tauriTargetApi, type TargetApi, type TargetEntry } from "./executionTargetClient";

const FILTER_KEY = "dogcodes.ui.projectFilter";

export function loadProjectFilter(): ProjectId | null {
  try { return (globalThis.localStorage?.getItem(FILTER_KEY) as ProjectId | null) || null; } catch { return null; }
}
export function saveProjectFilter(projectId: ProjectId | null) {
  try {
    if (projectId) globalThis.localStorage?.setItem(FILTER_KEY, projectId);
    else globalThis.localStorage?.removeItem(FILTER_KEY);
  } catch { /* the filter then lasts for this window only */ }
}

const PlusIcon = () => <svg className="workspace-folder" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M10 4v12M4 10h12" /></svg>;
const Check = () => <span className="project-picker-check" aria-hidden="true">✓</span>;

/**
 * The sidebar's Projects menu: add a local folder or one on a remote host, and choose
 * which project's conversations the list below shows.
 */
export interface SidebarProjectMenuProps {
  projects: ProjectSummary[];
  filter: ProjectId | null;
  onFilter: (projectId: ProjectId | null) => void;
  onOpenFolder: () => void;
  /** Both or neither: they make up the remote hosts menu. */
  onChooseHost?: (host: TargetEntry) => void;
  onNewHost?: () => void;
  targetApi?: Pick<TargetApi, "list">;
}

export function SidebarProjectMenu({ projects, filter, onFilter, onOpenFolder, onChooseHost, onNewHost, targetApi = tauriTargetApi, mode = "all" }: SidebarProjectMenuProps & {
  mode?: "all" | "add" | "filter";
}) {
  const { t } = useI18n();
  const home = useHomeDirectory();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const lan = useLanItems(query, open && mode !== "add");
  const [entries, setEntries] = useState<TargetEntry[]>([]);
  const [hostsOpen, setHostsOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const hostsMenu = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const offersHosts = Boolean(onChooseHost && onNewHost);
  const hosts = useMemo(() => new Map(entries.map(({ target }) => [target.targetId, target.displayName])), [entries]);
  const search = query.trim().toLocaleLowerCase();
  // "No project" sits last; it holds the conversations started outside any project.
  const listed = !open || mode === "add" ? [] : [...projects].sort((a, b) => Number(a.displayName === SCRATCH_PROJECT_NAME) - Number(b.displayName === SCRATCH_PROJECT_NAME))
    .filter(project => !search || `${projectDisplayName(project.displayName)} ${project.targetId ? hosts.get(project.targetId) ?? "" : ""} ${[project.path, ...project.additionalDirectories].flatMap(path => [path, homeRelativePath(path, home)]).join(" ")}`
      .toLocaleLowerCase().includes(search));
  const filtered = projects.find(project => project.projectId === filter);

  useEffect(() => {
    if (!open) { setHostsOpen(false); return; }
    if (!offersHosts && !projects.some(project => project.targetId)) return;
    let disposed = false;
    void targetApi.list().then(list => { if (!disposed) setEntries(list); }).catch(() => {});
    return () => { disposed = true; };
  }, [open, offersHosts, projects, targetApi]);
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!root.current?.contains(target)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);
  const finish = () => { setOpen(false); trigger.current?.focus(); };
  const choose = (projectId: ProjectId | null) => { finish(); onFilter(projectId); };
  const title = mode === "add" ? t("nav.newProject") : mode === "filter" ? t("projectPicker.filterProjects") : t("projectPicker.menuTitle");
  const label = mode === "all" && filtered ? t("projectPicker.showingOnly", { name: projectDisplayName(filtered.displayName) }) : title;

  return <div className="sidebar-project-menu" ref={root}
    onBlur={event => { if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}
    onKeyDown={event => { if (event.key === "Escape" && open) { event.preventDefault(); event.stopPropagation(); finish(); } }}>
    <button ref={trigger} type="button" className={mode === "all" ? "sidebar-project-trigger" : "history-section-action"} data-active={mode === "all" && filtered ? "" : undefined}
      aria-label={label} data-tooltip={label} aria-haspopup="dialog" aria-expanded={open}
      onClick={() => { setQuery(""); setOpen(!open); }}>
      {mode === "all" ? <FolderIcon open={false} /> : mode === "add" ? <PlusIcon /> :
        <svg className="history-sort-icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M2 4h16l-6.5 7v4.5l-3 1.5v-6z" /></svg>}
    </button>
    {open && <FloatingPopover align="end" placement="bottom" className="project-picker-menu sidebar-project-popover" role="dialog" aria-label={title}
      onMouseOver={event => { if (hostsOpen && !hostsMenu.current?.contains(event.target as Node)) setHostsOpen(false); }}>
      {mode !== "add" && <label className="project-picker-search">
        <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="9" cy="9" r="5.5" /><path d="m13 13 3.5 3.5" /></svg>
        <input autoFocus aria-label={t("projectPicker.searchProjects")} placeholder={t("projectPicker.searchProjects")} value={query}
          onChange={event => setQuery(event.target.value)} onKeyDown={event => {
            if (event.key === "Enter") { event.preventDefault(); if (search && listed[0]) choose(listed[0].projectId); else if (search && lan.items[0]) { finish(); lan.open?.(lan.items[0]); } }
            if (event.key === "ArrowDown") { event.preventDefault(); root.current?.querySelector<HTMLButtonElement>(".sidebar-project-popover button")?.focus(); }
          }} />
      </label>}
      {mode !== "filter" && !search && <div className="project-picker-actions sidebar-project-add">
        <button type="button" autoFocus={mode === "add"} onClick={() => { finish(); onOpenFolder(); }}><PlusIcon />{t("projectPicker.addFolder")}</button>
        {offersHosts && <div className="project-picker-hosts" ref={hostsMenu}>
          <button type="button" aria-haspopup="menu" aria-expanded={hostsOpen} onMouseEnter={() => setHostsOpen(true)} onClick={() => setHostsOpen(true)} onKeyDown={event => {
            if (event.key !== "ArrowRight") return;
            event.preventDefault(); setHostsOpen(true);
            setTimeout(() => hostsMenu.current?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus());
          }}><SidebarNavIcon kind="server" />{t("projectPicker.addRemoteFolder")}<svg className="project-picker-more" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg></button>
          {hostsOpen && <FloatingPopover placement="right" className="project-picker-menu project-picker-host-menu" role="menu" aria-label={t("executionTargets.title")}
            onKeyDown={event => { if (event.key === "ArrowLeft") { event.preventDefault(); setHostsOpen(false); hostsMenu.current?.querySelector("button")?.focus(); } }}>
            {entries.length > 0 && <div className="project-picker-list">{entries.map(entry => <button type="button" role="menuitem" key={entry.target.targetId} onClick={() => { finish(); onChooseHost!(entry); }}>
              <span className="project-picker-copy">{entry.target.displayName}<small>{targetRoute(entry.target.connection)}</small></span>
            </button>)}</div>}
            <div className={entries.length > 0 ? "project-picker-actions" : "project-picker-list"}>
              <button type="button" role="menuitem" onClick={() => { finish(); onNewHost!(); }}><PlusIcon />{t("executionTargets.newHost")}</button>
            </div>
          </FloatingPopover>}
        </div>}
      </div>}
      {mode !== "add" && <div className="project-picker-list sidebar-project-list" role="group" aria-label={t("projectPicker.filterTitle")}>
        {!search && <button type="button" aria-pressed={!filtered && !lan.selected} onClick={() => choose(null)}>
          <FolderIcon /><span className="project-picker-copy">{t("projectPicker.allProjects")}</span>{!filtered && !lan.selected && <Check />}
        </button>}
        {listed.map(project => <button type="button" key={project.projectId} aria-pressed={project.projectId === filter}
          data-tooltip={project.displayName === SCRATCH_PROJECT_NAME ? undefined : [project.path, ...project.additionalDirectories].join("\n")}
          onClick={() => choose(project.projectId)}>
          <ProjectIcon project={project} />
          <span className="project-picker-copy">{projectDisplayName(project.displayName)}</span>
          {project.targetId && <small className="sidebar-project-host"><SidebarNavIcon kind="server" />{hosts.get(project.targetId) ?? t("executionTargets.title")}</small>}
          {project.projectId === filter && <Check />}
        </button>)}
        <LanProjectRows list={lan} finish={finish} />
        {search && listed.length === 0 && !lan.items.length && !lan.loading && <p className="project-picker-empty">{t("projectPicker.noMatches")}</p>}
      </div>}
    </FloatingPopover>}
  </div>;
}

