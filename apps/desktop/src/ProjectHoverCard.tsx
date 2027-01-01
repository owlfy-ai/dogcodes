import { AttentionMark } from "./AttentionMark";
import type { AttentionKind } from "./conversationAttention";
import { useEffect, useId, useRef, useState, type HTMLAttributes } from "react";
import { homeRelativePath, useHomeDirectory } from "./homeRelativePath";
import { FloatingPopover } from "./FloatingPopover";
import "./projectHoverCard.css";
import { ProjectActions, projectMenu, type ProjectActionsProps } from "./ProjectActions";
import { showContextMenu } from "./ContextMenu";
import { translate as t } from "./i18n";
import { SCRATCH_PROJECT_NAME, projectDisplayName } from "./displayNames";
import { useProjectIcon } from "./projectIcons";
import type { ProjectSummary } from "@dogcodes/protocol";

export function FolderIcon({ open = true }: { open?: boolean }) {
  return <svg className="workspace-folder" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d={open
    ? "M4 16a1.5 1.5 0 0 1-1.48-1.25L1.5 6a1.5 1.5 0 0 1 1.5-1.75h4.25l2 2H15a1.5 1.5 0 0 1 1.5 1.5V9M4 16l2.05-5.97A1.5 1.5 0 0 1 7.47 9H17.5a1 1 0 0 1 .94 1.34l-1.7 4.67A1.5 1.5 0 0 1 15.33 16H4Z"
    : "M2.5 5.5A1.5 1.5 0 0 1 4 4h4l2 2h6a1.5 1.5 0 0 1 1.5 1.5v7A1.5 1.5 0 0 1 16 16H4a1.5 1.5 0 0 1-1.5-1.5V5.5Z"} /></svg>;
}

const projectColors = ["#087c72", "#6554bc", "#b14d32", "#2d69ad", "#af416b", "#57762c", "#975421", "#41648e", "#9248a3", "#b13844"];

function projectColor(name: string) {
  let hash = 0;
  for (const char of name.toLowerCase()) hash = (Math.imul(hash, 31) + char.codePointAt(0)!) >>> 0;
  return projectColors[hash % projectColors.length];
}

export function ProjectIcon({ project, open = true }: { project: ProjectSummary | undefined; open?: boolean }) {
  const icon = useProjectIcon(project);
  const [failed, setFailed] = useState<string>();
  if (icon && failed !== icon) {
    return <img className="workspace-folder project-icon" src={icon} alt="" aria-hidden="true" draggable={false} onError={() => setFailed(icon)} />;
  }
  const name = project?.displayName.trim();
  if (!name || name === SCRATCH_PROJECT_NAME) return <FolderIcon open={open} />;
  const initial = Array.from(name.match(/[\p{L}\p{N}]/u)?.[0].toUpperCase() ?? name)[0];
  return <span className="workspace-folder project-initial" aria-hidden="true" data-initial={initial} style={{ backgroundColor: projectColor(name) }} />;
}

export function ProjectHoverCard({ machine, project, onEdit, dragProps, conversationList, attention, ...actions }: ProjectActionsProps & {
  machine?: string;
  attention?: AttentionKind;
  dragProps?: HTMLAttributes<HTMLElement>;
  conversationList?: { id: string; expanded: boolean; onToggle: () => void };
}) {
  const [open, setOpen] = useState(false);
  const home = useHomeDirectory();
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const trigger = useRef<HTMLButtonElement>(null);
  const id = useId();
  const label = projectDisplayName(project.displayName);
  const directories = [project.path, ...project.additionalDirectories];
  const cancelTimer = () => clearTimeout(timer.current);
  const show = () => { cancelTimer(); setOpen(true); };
  const close = () => { cancelTimer(); setOpen(false); };
  useEffect(() => () => clearTimeout(timer.current), []);
  const editable = project.displayName === SCRATCH_PROJECT_NAME ? undefined : onEdit;
  return <header className="project-hover-anchor" data-info-open={open || undefined}
    onMouseEnter={() => { cancelTimer(); timer.current = setTimeout(() => setOpen(true), 280); }}
    onMouseLeave={() => { cancelTimer(); timer.current = setTimeout(() => setOpen(false), 180); }}
    onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) close(); }}
    onKeyDown={event => { if (event.key === "Escape") { event.stopPropagation(); trigger.current?.focus(); close(); } }}
    onContextMenu={event => {
      // The ⋯ menu and the card with its paths are drawn inside this header.
      if (event.target instanceof Element && event.target.closest(".project-action-menu, .project-hover-card")) return;
      close();
      showContextMenu(event, projectMenu({ project, onEdit: editable, ...actions }));
    }}>
    <button {...dragProps} onDragStart={event => { close(); dragProps?.onDragStart?.(event); }} ref={trigger} className="project-heading-trigger" type="button" aria-expanded={conversationList?.expanded ?? open} aria-controls={conversationList?.id ?? (open ? id : undefined)} onFocus={show}
      onClick={() => { if (conversationList) { close(); conversationList.onToggle(); } else show(); }}>
      <ProjectIcon project={project} open={conversationList?.expanded ?? true} /><span className="workspace-copy"><b>{label}</b></span>{machine && <small className="sidebar-project-host"><bdi>{machine}</bdi></small>}{attention && <AttentionMark kind={attention} />}{actions.pinned && <svg className="project-pin-mark" viewBox="0 0 20 20" fill="none" role="img" aria-label={t("projectCard.pinned")}><path d="M7 3h6M8 3v4l-4 4v2h12v-2l-4-4V3M10 13v5" /></svg>}
      {conversationList && <svg className="project-list-chevron" viewBox="0 0 16 16" aria-hidden="true" style={{ transform: conversationList.expanded ? undefined : "rotate(-90deg)" }}><path d="m4 6 4 4 4-4" /></svg>}
    </button>
    <div className="project-actions-anchor" onMouseEnter={close} onFocus={close}><ProjectActions project={project} onEdit={editable} {...actions} /></div>
    {open && <FloatingPopover placement="right" id={id} className="project-hover-card" role="region" aria-label={t("projectCard.info", { name: label })} onMouseEnter={cancelTimer}>
      <div className="project-hover-title"><ProjectIcon project={project} /><strong>{label}</strong></div>
      <div className="project-hover-count"><svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M17 9.5a7 7 0 0 1-7 7H3l1-3A7 7 0 1 1 17 9.5Z" /></svg>{t("projectCard.taskCount", { count: project.taskCount })}</div>
      <ul className="project-hover-directories">{directories.map((directory, index) => <li key={directory}><FolderIcon /><span data-tooltip={directory}>{homeRelativePath(directory, home)}</span>{directories.length > 1 && index === 0 && <small>{t("projectDialog.primary")}</small>}</li>)}</ul>
      {onEdit && project.displayName !== SCRATCH_PROJECT_NAME && <button className="project-hover-edit" type="button" onClick={() => { trigger.current?.focus(); close(); onEdit(project); }}>
        <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m12 3 5 5M3 17l4-1L17 6l-3-3L4 13l-1 4Z" /></svg>{t("nav.editProject")}
      </button>}
    </FloatingPopover>}
  </header>;
}
