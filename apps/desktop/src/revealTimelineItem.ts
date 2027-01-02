import { revealRow } from "./ConversationRows";

const REVEAL_TIMEOUT_MS = 2000;
const REVEAL_STEP_MS = 50;
const HIGHLIGHT_MS = 2200;

const settling = new WeakMap<HTMLElement, () => void>();

// In WebKit a virtual row above the destination can turn out to be taller
// than the entire viewport. Keep the question in place during that layout,
// but relinquish control on the first manual input.
function settleJump(panel: HTMLElement, element: HTMLElement) {
  const row = element.closest<HTMLElement>("[data-scroll-row]");
  if (!row || typeof requestAnimationFrame === "undefined") return;
  row.dataset.revealAnchor = "";
  const inputs = ["wheel", "touchstart", "pointerdown", "keydown"];
  // Count painted frames, since a background WebView suspends rendering.
  let remaining = 20;
  let frame = requestAnimationFrame(align);
  function align() {
    if (!panel.contains(element) || !panel.clientHeight) return stop();
    const delta = element.getBoundingClientRect().top - panel.getBoundingClientRect().top;
    if (Math.abs(delta) > 1) panel.scrollTop += delta;
    if (--remaining) frame = requestAnimationFrame(align);
    else stop();
  }
  function stop() {
    cancelAnimationFrame(frame);
    delete row!.dataset.revealAnchor;
    inputs.forEach(name => panel.removeEventListener(name, stop, true));
    settling.delete(panel);
  }
  inputs.forEach(name => panel.addEventListener(name, stop, true));
  settling.set(panel, stop);
}

/** Scrolls to a message once it's on the page and marks it briefly. A message in a turn's
 * collapsed steps isn't rendered until that turn is open. Returns a way to cancel. */
export function revealTimelineItem(itemId: string, turnId: string | null, done: () => void, panel?: HTMLElement): () => void {
  if (panel) settling.get(panel)?.();
  revealRow(itemId);
  const started = Date.now();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let firstRetry = true;
  const find = (attribute: string, value: string) =>
    [...(panel ?? document).querySelectorAll<HTMLElement>(`[${attribute}]`)].find(element => element.getAttribute(attribute) === value);
  const step = () => {
    const element = find("data-timeline-item", itemId);
    if (element) {
      element.scrollIntoView?.({ block: panel ? "start" : "center" });
      if (panel) settleJump(panel, element);
      element.classList.add("timeline-item-revealed");
      setTimeout(() => element.classList.remove("timeline-item-revealed"), HIGHLIGHT_MS);
      done();
      return;
    }
    const steps = turnId ? find("data-turn-process", turnId) : undefined;
    if (steps instanceof HTMLDetailsElement && !steps.open) steps.open = true;
    // The conversation is open either way; a message that never renders just isn't shown.
    if (Date.now() - started >= REVEAL_TIMEOUT_MS) { done(); return; }
    // A virtual row normally mounts in the same React commit.
    timer = setTimeout(step, panel && firstRetry ? 16 : REVEAL_STEP_MS);
    firstRetry = false;
  };
  step();
  return () => clearTimeout(timer);
}
