/** Return focus to the prompt belonging to the control that was just selected. */
export function focusComposerInput(control: HTMLElement | null): boolean {
  const input = control?.closest("form.composer")?.querySelector<HTMLElement>("textarea, .composer-inline");
  if (!input || !input.isConnected || input.matches(':disabled, [aria-disabled="true"]')) return false;
  input.focus({ preventScroll: true });
  return true;
}
