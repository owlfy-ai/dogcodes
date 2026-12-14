import { useEffect, useState } from "react";
import type { WorkflowRequest } from "./types";

export type ProjectHint = {
  mention: string;
  project: { match: "unique" | "ambiguous" | "suggestions" | "missing"; ids: string[] };
};

export function useProjectHint(text: string, request: WorkflowRequest) {
  const [detected, setDetected] = useState<(ProjectHint & { prefix: string }) | null>(null);
  // Resolve only the project phrase while composing. The final send is
  // checked against the current registry again, including pasted messages.
  const prefix = /^(?:请?记住|remember )/i.test(text.trim())
    ? ""
    : text.trim().match(/^[^，,。？！\n]{1,30}?(?:项目|的)/u)?.[0] ?? "";
  useEffect(() => {
    if (!prefix) return;
    let active = true;
    const timer = setTimeout(() => {
      void request<ProjectHint | null>({ type: "resolve_project", text: prefix })
        .then((found) => {
          if (active) setDetected(found?.mention ? { prefix, ...found } : null);
        })
        .catch(() => {
          if (active) setDetected(null);
        });
    }, 300);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [prefix, request]);
  return prefix && detected?.prefix === prefix ? detected : null;
}
