import { AgentIcon } from "./agentPresentation";

/** Compact artwork for the quota rail. Some app icons include a solid tile in the source. */
export function AgentMark({ providerId }: { providerId: string }) {
  const props = { className: "agent-icon small agent-" + providerId, viewBox: "0 0 24 24", "aria-hidden": true };
  switch (providerId) {
    case "kimi":
      return <svg {...props} fill="currentColor" viewBox="2 1 21 22">
        <path d="M4.5 6h3v6.5l7-6.5h4L10 13.5l9.5 7.5H15l-7.5-6v6h-3z" />
        <path fill="#1686ff" d="M18 5.5v-2a2 2 0 1 1 2 2h-2z" />
      </svg>;
    case "opencode":
      return <svg {...props} fill="currentColor">
        <path fillRule="evenodd" d="M3 1h18v22H3zM7.5 5.5v13h9v-13z" />
        <path opacity=".55" d="M7.5 10h9v8.5h-9z" />
      </svg>;
    case "qoder":
    case "qoder-cn":
      return <svg {...props} stroke="currentColor" fill="none" strokeWidth="1.9" strokeLinejoin="round">
        <path d="M10 22 4 19C2 18 1.5 16 1.5 14V10C1.5 4.5 7-.5 11.5 2L19 6C21.5 7 22 9 22 12V21Q22 23 20 22L17 20.5Q13.5 23.5 10 22Z" />
        <path d="M10 22V15C10 9 14.5 4.5 19 6M10 16Q16 12 15 5.8" />
        {providerId === "qoder-cn" && <text x="15" y="5" fontSize="6" fontWeight="700" fill="currentColor" stroke="none">CN</text>}
      </svg>;
    case "codebuddy":
    case "workbuddy":
      return <svg {...props} fill="currentColor">
        <g transform="rotate(-30 12 12)">
          <path fillRule="evenodd" d="M2 10V3Q2 1 4 2L9 5Q12 4 15 5L20 2Q22 1 22 3V10C25 16 21 22 12 22S-1 16 2 10ZM8 9C2 9 2 20 8 20H16C22 20 22 9 16 9Z" />
          <path d="M9 13v3m6-3v3" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
        </g>
      </svg>;
    default:
      return <AgentIcon providerId={providerId} size="small" />;
  }
}
