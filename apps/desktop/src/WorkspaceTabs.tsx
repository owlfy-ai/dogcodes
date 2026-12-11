import { TabBar } from "./TabBar";
import { translate as t } from "./i18n";
export type WorkspaceTab = "files" | "changes" | "run";

const tabs: { id: WorkspaceTab; label: string; path: string }[] = [
  { id: "changes", label: "reviewPanel.tab.changes", path: "M6 8v8m0-8a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm0 14a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm3-3c6 0 9-5 9-10m0 0a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z" },
  { id: "files", label: "reviewPanel.tab.files", path: "M9 3h7l5 5v10H9V3Zm7 0v5h5M6 7H3v14h12v-3" },
  { id: "run", label: "reviewPanel.tab.run", path: "M6 3l15 9-15 9Z" },
];

export function WorkspaceTabs({ value, onChange, onBrowser, onPhone, compact = false }: {
  value: WorkspaceTab | "browser" | "phone";
  onChange: (tab: WorkspaceTab) => void;
  onBrowser?: () => void;
  onPhone?: () => void;
  compact?: boolean;
}) {
  const extra = [
    { id: "browser", label: "browserUse.title", enabled: onBrowser,
      path: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM2 12h20M12 2a18 18 0 0 1 0 20m0-20a18 18 0 0 0 0 20" },
    { id: "phone", label: "phoneUse.title", enabled: onPhone,
      path: "M8 2.5h8a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2ZM11 18.5h2" },
  ];
  const showTitle = value === "browser" || value === "phone";
  return <TabBar iconOnly={compact || !showTitle} className="workspace-tabs" label={t("workspaceTabs.label")} selected={value}
    onSelect={id => { if (id === "browser") onBrowser?.(); else if (id === "phone") onPhone?.(); else onChange(id as WorkspaceTab); }}
    items={[...tabs, ...extra.filter(item => item.enabled)].map(({ id, label, path }) => ({
      id, label: t(label), iconOnly: showTitle && id !== value,
      icon: <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={path} /></svg>,
    }))} />;
}
