import type { ComponentProps } from "react";

const paths = {
  display: "M11 17H3V5h18v6M15 14h7v6h-7z",
  back: "m12 6-6 6 6 6M6 12h13",
  forward: "m12 6 6 6-6 6M5 12h13",
  reload: "M20 5v5h-5M20 10a8 8 0 1 0-.8 7",
  globe: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM3 12h18M12 3a15 15 0 0 1 0 18m0-18a15 15 0 0 0 0 18",
  enter: "M20 6v6a3 3 0 0 1-3 3H5m5-5-5 5 5 5",
  close: "m6 6 12 12M18 6 6 18",
  profile: "M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z",
  chevron: "m7 10 5 5 5-5",
  control: "m5 3 14 10-7 1.5-3.5 6.5L5 3Z",
  release: "M9 4H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h4m0-8h11m-4-4 4 4-4 4",
  inspect: "m8 8 12 5-5 2-2 5-5-12ZM4 4l1.5 1.5M9 2v3M2 9h3",
  region: "M3 8V4a1 1 0 0 1 1-1h4m8 0h4a1 1 0 0 1 1 1v4m0 8v4a1 1 0 0 1-1 1h-4m-8 0H4a1 1 0 0 1-1-1v-4",
  record: "M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z",
  stop: "M7 7h10v10H7z",
  download: "M12 3v12m-4-4 4 4 4-4M4 16v4h16v-4",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  copy: "M8 8h12v12H8zM16 4H4v12",
  attach: "M20 11l-8 8a5 5 0 0 1-7-7l8-8a3 3 0 0 1 4 4l-8 8a1 1 0 0 1-1.5-1.5l7-7",
  agent: "M12 3 4.5 6v5.5c0 4.5 3.2 8.3 7.5 9.5 4.3-1.2 7.5-5 7.5-9.5V6L12 3Zm-3 9 2 2 4-4",
  plus: "M12 5v14M5 12h14",
  rotate: "M21 8v5h-5m5 0a8 8 0 1 0-2 5",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm0-5v2m0 14v2M5.6 5.6 7 7m10 10 1.4 1.4M3 12h2m14 0h2M5.6 18.4 7 17M17 7l1.4-1.4",
  moon: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z",
  screenshot: "M4 7h4l2-3h4l2 3h4v13H4zM15.5 13a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
  grip: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
} as const;

export function BrowserIcon({ icon }: { icon: keyof typeof paths }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={icon === "more" || icon === "grip" ? 3 : 1.65}
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={paths[icon]} /></svg>;
}

export function BrowserButton({ icon, label, tooltip = label, className = "", children, ...button }: ComponentProps<"button"> & {
  icon: keyof typeof paths;
  label: string;
  /** Hover text when it says more than the name, such as why the button is off. */
  tooltip?: string;
}) {
  return <button type="button" {...button} className={`browser-button ${className}`.trim()} aria-label={label} data-tooltip={tooltip}>
    <BrowserIcon icon={icon} />{children}
  </button>;
}
