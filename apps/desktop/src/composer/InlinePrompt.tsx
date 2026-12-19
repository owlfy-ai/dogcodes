import { useLayoutEffect, useRef, useState, type HTMLAttributes, type RefCallback } from "react";
import { createPortal } from "react-dom";
import { editableSelection } from "../ContextMenu";
import { translate } from "../i18n";
import { phrase } from "../i18n/composer";
import type { Binding } from "./context";
import { ReferenceIcon } from "./ReferenceIcon";
import { markerPattern } from "./syntax";

// The draft uses the same offsets and identifiers as a textarea. Never read
// button labels, icons or other presentation back into the model.
function serialize(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return node.textContent ?? "";
  if (node instanceof HTMLElement && node.dataset.token) return node.dataset.token;
  if (node.nodeName === "BR") return node.nextSibling ? "\n" : "";
  return Array.from(node.childNodes, serialize).join("");
}

// The editor is flat: text nodes and non-editable spans. Count siblings
// without cloning all preceding icons and controls on every keystroke.
function before(node: Node) {
  let count = 0;
  for (let prev = node.previousSibling; prev; prev = prev.previousSibling) count += serialize(prev).length;
  return count;
}

export function readEditor(el: HTMLElement) {
  if (el instanceof HTMLTextAreaElement) return el;
  const value = serialize(el);
  const selection = window.getSelection();
  const range = selection?.rangeCount ? selection.getRangeAt(0) : null;
  const offset = (node: Node, index: number) => {
    if (node === el) return index < el.childNodes.length ? before(el.childNodes[index]) : value.length;
    if (node.parentNode === el && node.nodeType === Node.TEXT_NODE) return before(node) + index;
    return value.length;
  };
  const selectionStart = range ? offset(range.startContainer, range.startOffset) : value.length;
  const selectionEnd = range && !range.collapsed ? offset(range.endContainer, range.endOffset) : selectionStart;
  return { value, selectionStart, selectionEnd };
}

export function setCaret(el: HTMLElement, caret: number) {
  if (el instanceof HTMLTextAreaElement) return el.setSelectionRange(caret, caret);
  const selection = window.getSelection();
  for (const node of el.childNodes) {
    const size = serialize(node).length;
    if (node.nodeType === Node.TEXT_NODE && caret <= size) return selection?.collapse(node, caret);
    if (caret < size) return selection?.collapse(el, Array.from(el.childNodes).indexOf(node));
    caret -= size;
  }
  selection?.collapse(el, el.childNodes.length);
}

type Host = { el: HTMLSpanElement; token: string };

export function InlinePrompt({
  draft,
  selected,
  inputRef,
  label,
  disabled,
  events,
  edit,
  put,
  view,
  remove,
}: {
  draft: string;
  selected: Binding[];
  inputRef: RefCallback<HTMLElement>;
  label?: string;
  disabled?: boolean;
  events: HTMLAttributes<HTMLElement>;
  edit: (text: string) => void;
  put: (text: string, caret: number) => void;
  view: (ref: Binding, offset: number) => void;
  remove: (token: string, offset: number) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [hosts, setHosts] = useState<Host[]>([]);
  const find = (token: string) => selected.find((b) => b.token === token);
  useLayoutEffect(() => {
    const editor = root.current!;
    // Keep native editing and IME composition intact on every ordinary input.
    // Only rebuild the text/atom boundary for external edits or changed bindings.
    if (serialize(editor) === draft && hosts.every((h) => editor.contains(h.el) && find(h.token))) return;
    const fragment = document.createDocumentFragment();
    const next: Host[] = [];
    let cursor = 0;
    for (const match of draft.matchAll(markerPattern)) {
      const token = match[0];
      if (!find(token)) continue;
      if (match.index > cursor) fragment.append(draft.slice(cursor, match.index));
      const el = document.createElement("span");
      el.dataset.token = token;
      el.className = "composer-ref";
      el.contentEditable = "false";
      fragment.append(el);
      next.push({ el, token });
      cursor = match.index + token.length;
    }
    if (cursor < draft.length) fragment.append(draft.slice(cursor));
    // A trailing newline alone has no caret position on the following line.
    if (draft.endsWith("\n")) fragment.append(document.createElement("br"));
    editor.replaceChildren(fragment);
    setHosts(next);
  }, [draft, selected]);

  useLayoutEffect(() => {
    if (!disabled) root.current?.focus({ preventScroll: true });
  }, []);

  function replaceSelection(text: string) {
    const { selectionStart, selectionEnd } = readEditor(root.current!);
    put(draft.slice(0, selectionStart) + text + draft.slice(selectionEnd), selectionStart + text.length);
  }
  return (
    <>
      <div
        {...events}
        className="composer-inline"
        role="textbox"
        aria-multiline="true"
        aria-label={label ?? translate("composer.placeholder")}
        aria-disabled={disabled}
        ref={(el) => {
          root.current = el;
          inputRef(el);
        }}
        contentEditable={disabled ? false : "plaintext-only"}
        onInput={(e) => {
          const { value, selectionStart } = readEditor(e.currentTarget);
          if (hosts.some((h) => !e.currentTarget.contains(h.el))) put(value, selectionStart);
          else edit(value);
          events.onInput?.(e);
        }}
        onCopy={(e) => {
          const selected = editableSelection(e.currentTarget);
          if (!selected?.text) return;
          e.clipboardData.setData("text/plain", selected.text);
          e.preventDefault();
        }}
        onCut={(e) => {
          const selected = editableSelection(e.currentTarget);
          if (!selected?.text || disabled) return;
          e.clipboardData.setData("text/plain", selected.text);
          e.preventDefault();
          replaceSelection("");
        }}
        onPaste={(e) => {
          events.onPaste?.(e);
          if (disabled || e.clipboardData.files.length || e.defaultPrevented) return;
          e.preventDefault();
          const text = e.clipboardData.getData("text/plain");
          if (text) replaceSelection(text.replace(/\r\n?/g, "\n"));
        }}
        onKeyDown={(e) => {
          if (e.target !== e.currentTarget || disabled) return;
          events.onKeyDown?.(e);
          if (e.defaultPrevented || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
          if (e.key === "Enter") {
            e.preventDefault();
            if (e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) replaceSelection("\n");
            else if (!e.repeat) e.currentTarget.closest("form")?.requestSubmit();
          }
          if ((e.key === "Backspace" || e.key === "Delete") && !e.metaKey && !e.ctrlKey && !e.altKey) {
            const { selectionStart: pos, selectionEnd } = readEditor(e.currentTarget);
            if (pos !== selectionEnd) return;
            for (const { token } of selected) {
              const start = e.key === "Delete" ? pos : pos - token.length - Number(draft[pos - 1] === " ");
              if (start >= 0 && draft.startsWith(token, start)) {
                e.preventDefault();
                remove(token, start);
                return;
              }
            }
          }
        }}
      />
      {hosts.map(({ el, token }, index) => {
        const item = find(token);
        if (!item) return null;
        const clear = phrase.remove() + " " + item.label;
        return createPortal(
          <>
            <button
              type="button"
              disabled={disabled}
              data-tooltip={item.hint || item.label}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => view(item, before(el))}
            >
              <ReferenceIcon value={item.ref} />
              <bdi>{item.label}</bdi>
            </button>
            <button
              type="button"
              disabled={disabled}
              aria-label={clear}
              data-tooltip={clear}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => remove(token, before(el))}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="m4 4 8 8m0-8-8 8" />
              </svg>
            </button>
          </>,
          el,
          String(index)
        );
      })}
    </>
  );
}
