// The LAN session's scope already includes pairing revision, project version
// and task. It outlives the welcome composer when the first turn is accepted.
export const draftKey = (scope: string) => "dogcodes.ref-draft." + scope;

export function discardSentDraft(scope: string, draft: string) {
  try {
    const key = draftKey(scope);
    if (sessionStorage.getItem(key) === draft) sessionStorage.removeItem(key);
  } catch {
    // Draft persistence is optional.
  }
}
