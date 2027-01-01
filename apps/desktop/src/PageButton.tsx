import type { ComponentPropsWithoutRef } from "react";
import "./pageKit.css";

const icons = {
  add: "M12 4v16M4 12h16",
  connect: "M13 4H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5M12 18v3M8 21h8M19 2v8m-4-4h8",
  refresh: "M20 11a8 8 0 0 0-14.6-4.5L4 8M4 4v4h4m-4 5a8 8 0 0 0 14.6 4.5L20 16M20 20v-4h-4",
  close: "M6 6l12 12M18 6 6 18",
  note: "M12 4H5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2v-7M18 3l3 3-10 10-4 1 1-4z",
  back: "M20 12H4m7-7-7 7 7 7",
  next: "M4 12h16m-7-7 7 7-7 7",
  workspace: "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  pause: "M8 5v14M16 5v14",
  play: "M6 4v16l14-8z",
  stop: "M5 5h14v14H5z",
  share: "M12 16V3m-5 5 5-5 5 5M4 13v6a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-6",
} as const;

type PageButtonProps = ComponentPropsWithoutRef<"button"> & {
  icon?: keyof typeof icons;
  tone?: "ghost" | "danger" | "primary";
};

export function PageButton({ icon, tone, children, className = "", type = "button", ...props }: PageButtonProps) {
  return <button {...props} type={type} className={`page-button ${className}`.trim()} data-tone={tone}>
    {icon && <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={icons[icon]} />
    </svg>}
    {children}
  </button>;
}
