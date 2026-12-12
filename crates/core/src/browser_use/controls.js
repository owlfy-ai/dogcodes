function (action, value) {
  const el = this;
  if (!el.isConnected || el.matches(':disabled,[aria-disabled="true"],[readonly],[aria-readonly="true"]'))
    throw Error("Control is disabled, detached or read-only");
  if (action === "fill") {
    if (!el.isContentEditable && !el.matches("textarea,input") ||
        el.matches('input:is([type=file],[type=radio],[type=checkbox],[type=hidden],[type=button],[type=submit])'))
      throw Error("Expected an editable text control");
    el.focus();
    if (el.getRootNode().activeElement !== el) throw Error("Focus did not reach the control");
    if (el.isContentEditable) {
      const range = document.createRange();
      range.selectNodeContents(el);
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
    } else {
      el.select();
    }
    return true;
  }
  if (action === "select") {
    if (!el.matches("select")) throw Error("Expected a select element");
    const option = [...el.options].find(o => o.value === value);
    if (!option || option.matches(":disabled")) throw Error("Option unavailable");
    el.value = value;
  } else if (action === "upload") {
    if (!el.matches('input[type="file"]')) throw Error("Expected a file input");
    const transfer = new DataTransfer();
    const data = Uint8Array.from(atob(value.content), ch => ch.charCodeAt(0));
    transfer.items.add(new File([data], value.name, {type: value.mime || "application/octet-stream"}));
    el.files = transfer.files;
  } else throw Error("Unknown control action");
  for (const type of ["input", "change"]) el.dispatchEvent(new Event(type, {bubbles:true}));
  return true;
}
