(() => {
  let doc = document;
  let el = doc.activeElement;
  while (el) {
    if (el.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    else if (el.localName === "iframe" && el.contentDocument) {
      doc = el.contentDocument;
      el = doc.activeElement;
    } else break;
  }
  if (el?.type === "password") return "";
  if (typeof el?.selectionStart === "number") return el.value.slice(el.selectionStart, el.selectionEnd);
  return doc.getSelection()?.toString() ?? "";
})()
