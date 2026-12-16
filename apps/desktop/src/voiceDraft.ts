import { useCallback, useRef } from "react";

/** Where live voice text sits in the composer draft, so a later result can replace it. */
export type VoiceSpan = { start: number; separator: string; text: string };

const inserted = (span: VoiceSpan) => span.text ? span.separator + span.text : "";

/**
 * Puts the latest transcript into the draft. While the text inserted last is
 * still there it is replaced, so earlier words can be corrected; if the user
 * edited it, the transcript is appended instead and their edit is kept.
 */
export function spliceVoiceText(draft: string, span: VoiceSpan | null, text: string): { draft: string; span: VoiceSpan | null } {
  if (span) {
    const previous = inserted(span);
    // Typing before the live text moves it; follow it while it can be found unambiguously.
    const start = draft.slice(span.start, span.start + previous.length) === previous ? span.start
      : draft.indexOf(previous) === draft.lastIndexOf(previous) ? draft.indexOf(previous) : -1;
    if (start >= 0) {
      const next = { ...span, start, text };
      return {
        draft: draft.slice(0, start) + inserted(next) + draft.slice(start + previous.length),
        span: text ? next : null,
      };
    }
  }
  if (!text) return { draft, span: null };
  const next = { start: draft.length, separator: draft && !/\s$/u.test(draft) ? " " : "", text };
  return { draft: draft + inserted(next), span: next };
}

/** Feeds live transcripts into a draft; `done` ends the dictation. */
export function useVoiceDraft(draft: string, setDraft: (value: string) => void) {
  const current = useRef(draft);
  current.current = draft;
  const span = useRef<VoiceSpan | null>(null);
  return useCallback((text: string, done: boolean) => {
    const result = spliceVoiceText(current.current, span.current, text);
    span.current = done ? null : result.span;
    if (result.draft === current.current) return;
    // Keep the next result in the same tick from reading a stale draft.
    current.current = result.draft;
    setDraft(result.draft);
  }, [setDraft]);
}
