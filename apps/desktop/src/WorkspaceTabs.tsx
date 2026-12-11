import { TabBar } from "./TabBar";
import { translate as t } from "./i18n";
export type WorkspaceTab = "files" | "changes" | "run";

const tabs: { id: WorkspaceTab; label: string; path: string }[] = [
  { id: "changes", label: "reviewPanel.tab.changes", path: "M6 8v8m0-8a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm0 14a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm3-3c6 0 9-5 9-10m0 0a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z" },
  { id: "files", label: "reviewPanel.tab.files", path: "M9 3h7l5 5v10H9V3Zm7 0v5h5M6 7H3v14h12v-3" },
  { id: "run", label: "reviewPanel.tab.run", path: "M6 3l15 9-15 9Z" },
];

export function WorkspaceTabs({ value, onChange, onBrowser, compact = false }: {
  value: WorkspaceTab | "browser";
  onChange: (tab: WorkspaceTab) => void;
  onBrowser?: () => void;
  compact?: boolean;
}) {
  const choices = onBrowser ? [...tabs, {
    id: "browser", label: "browserUse.title",
    path: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM2 12h20M12 2a18 18 0 0 1 0 20m0-20a18 18 0 0 0 0 20",
  }] : tabs;
  return <TabBar iconOnly={compact || value !== "browser"} label={t("workspaceTabs.label")} selected={value}
    onSelect={id => { if (id === "browser") onBrowser?.(); else onChange(id as WorkspaceTab); }}
    items={choices.map(({ id, label, path }) => ({
      id, label: t(label), iconOnly: value === "browser" && id !== "browser",
      icon: <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={path} /></svg>,
    }))} />;
}
