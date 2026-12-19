import { AgentIcon } from "../agentPresentation";
import { FileIcon } from "../FileIcon";
import type { Ref } from "./context";

const paths = {
  file: "M2 6a2 2 0 0 1 2-2h5l2 2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z",
  changes: "M6 3v12m0 0a3 3 0 1 0 0 6 3 3 0 1 0 0-6Zm12-6a3 3 0 1 0 0-6 3 3 0 1 0 0 6ZM9 18q9 0 9-9",
  issue: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM12 7v6m0 4h.01",
  findings: "M3 7l2 2 4-5m3 3h9M3 16l2 2 4-5m3 3h9",
  skill: "M10 3q1 8 8 9-7 1-8 9-1-8-8-9 7-1 8-9ZM19 2v6m-3-3h6",
  history: "M3 10a9 9 0 1 1 1 7M3 4v6h6m3-3v5l3 2",
  message: "M6 4h12a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H9l-6 3V7a3 3 0 0 1 3-3Z",
  memory: "M5 21V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16l-7-5z",
  project: "M3 4h7v7H3zM14 4h7v7h-7zM3 15h7v6H3zM14 15h7v6h-7z",
  bot: "M7 7h10a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3ZM12 7V3H9m0 9v2m6-2v2M2 12v3m20-3v3",
  peer: "M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM8 21h8m-4-4v4",
};

export function ReferenceIcon({ value }: { value: Ref }) {
  return (
    <span className="composer-ref-icon" aria-hidden="true">
      {value.kind === "agent" ? (
        <AgentIcon providerId={value.executor.providerId} size="small" />
      ) : value.kind === "file" && !value.file.directory ? (
        <FileIcon path={value.file.path} />
      ) : (
        <svg
          viewBox="0 0 24 24"
          stroke="currentColor"
          strokeWidth="1.75"
          strokeLinecap="round"
          strokeLinejoin="round"
          fill="none"
        >
          <path d={paths[value.kind === "machine" ? "peer" : value.kind === "remoteBot" ? "bot" : value.kind]} />
        </svg>
      )}
    </span>
  );
}
