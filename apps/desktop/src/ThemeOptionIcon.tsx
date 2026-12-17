export type UiTheme = "system" | "light" | "dark";

export function ThemeOptionIcon({ kind }: { kind: UiTheme }) {
  return <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "system" ? <>
      <rect x="2.75" y="3.5" width="14.5" height="10" rx="1.5" />
      <path d="M7 16.75h6M10 13.5v3.25" />
    </> : kind === "light" ? <>
      <circle cx="10" cy="10" r="3.25" />
      <path d="M10 2.5v1.5M10 16v1.5M2.5 10H4M16 10h1.5M4.7 4.7l1.06 1.06M14.24 14.24l1.06 1.06M4.7 15.3l1.06-1.06M14.24 5.76l1.06-1.06" />
    </> : <path d="M16.25 12.1A6.75 6.75 0 0 1 7.9 3.75a6.75 6.75 0 1 0 8.35 8.35Z" />}
  </svg>;
}
