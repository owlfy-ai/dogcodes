import { useRef, useState, type HTMLAttributes } from "react";
import { translate as t, type ResolvedLanguage } from "../i18n";

const hasFiles = (transfer: DataTransfer) => transfer.types.includes("Files");

/** Dropping, pasting and choosing files for the chat box of one page. */
export function useFileDrop({ lang, disabled, add, insertText }: {
  lang?: ResolvedLanguage;
  disabled: boolean;
  add: (files: File[]) => unknown;
  /** Text copied together with files, which the browser would otherwise drop. */
  insertText: (text: string) => void;
}) {
  const [dragging, setDragging] = useState(false);
  const depth = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const reset = () => { depth.current = 0; setDragging(false); };
  const target: HTMLAttributes<HTMLElement> & { "data-accepts-pasted-files": string } = {
    "data-accepts-pasted-files": "",
    onDragEnter: event => { if (hasFiles(event.dataTransfer)) { event.preventDefault(); depth.current++; setDragging(true); } },
    onDragOver: event => { if (hasFiles(event.dataTransfer)) { event.preventDefault(); event.dataTransfer.dropEffect = disabled ? "none" : "copy"; } },
    onDragLeave: event => { event.preventDefault(); if (--depth.current <= 0) reset(); },
    onDrop: event => { event.preventDefault(); reset(); if (!disabled) add(Array.from(event.dataTransfer.files)); },
    onPaste: event => {
      // React also delivers events from dialogs opened on this page.
      if (!event.currentTarget.contains(event.target as Node)) return;
      const files = Array.from(event.clipboardData.files);
      if (!files.length) return;
      event.preventDefault();
      if (disabled) return;
      add(files);
      const text = event.clipboardData.getData("text/plain");
      if (text) insertText(text);
    },
  };
  const elements = <>
    {dragging && <div className="attachment-drop-overlay">{t("welcome.dropFiles", undefined, lang)}</div>}
    <input ref={input} type="file" multiple hidden onChange={event => {
      if (!disabled) add(Array.from(event.target.files ?? []));
      event.target.value = "";
    }} />
  </>;
  return { target, elements, choose: () => input.current?.click() };
}
