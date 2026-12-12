(() => {
  if (!document.hasFocus()) return false;
  let el = document.activeElement;
  while (el) {
    if (el.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    else if (el.localName === "iframe") el = el.contentDocument?.activeElement;
    else break;
  }
  if (!el || el.matches(':disabled,[readonly],[aria-readonly="true"],[aria-disabled="true"]')) return false;
  return el.isContentEditable || el.localName === "textarea" ||
    (el.localName === "input" && ["text","email","number","password","search","tel","url"].includes(el.type));
})()
