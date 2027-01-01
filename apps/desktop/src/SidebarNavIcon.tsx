export function SidebarNavIcon({ kind }: { kind: "github" | "chat" | "compose" | "agent" | "quota" | "phone" | "lan" | "server" }) {
  return <svg className="sidebar-nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {kind === "github" ? <>
      <circle cx="6" cy="5" r="2.3"/><circle cx="6" cy="19" r="2.3"/><circle cx="18" cy="19" r="2.3"/>
      <path d="M6 8v8m12 0V9q0-4-4-4h-3m3-3-3 3 3 3"/>
    </> : kind === "chat" ? <>
      <path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v8a2.5 2.5 0 0 1-2.5 2.5H10l-4.5 3.5V17A2.5 2.5 0 0 1 4 14.5Z" />
      <path d="M8.5 9h7M8.5 12.5h4.5" />
    </> : kind === "compose" ? <>
      <path d="M12 4H6.5A2.5 2.5 0 0 0 4 6.5v11A2.5 2.5 0 0 0 6.5 20h11a2.5 2.5 0 0 0 2.5-2.5V12" />
      <path d="M17.6 3.6a1.9 1.9 0 0 1 2.8 2.8L12.5 14.3 9 15l.7-3.5Z" />
    </> : kind === "phone" ? <>
      <rect x="6" y="2.5" width="12" height="19" rx="3" />
      <path d="M10 5.5h4M11 18.5h2" />
    </> : kind === "lan" ? <>
      <rect x="6" y="3" width="12" height="8" rx="1.5" />
      <path d="M12 11v4m-7 3v-3h14v3" />
      <rect x="2" y="18" width="6" height="3" rx="1" />
      <rect x="16" y="18" width="6" height="3" rx="1" />
    </> : kind === "server" ? <>
      <rect x="3" y="4" width="18" height="7" rx="2" />
      <rect x="3" y="13" width="18" height="7" rx="2" />
      <path d="M7 7.5h.01M7 16.5h.01" />
    </> : kind === "agent" ? <>
      <rect x="3" y="5" width="18" height="16" rx="4" />
      <path d="M12 2v3M8 11v2m8-2v2m-7 4h6" />
    </> : <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 3v9h9" />
    </>}
  </svg>;
}
