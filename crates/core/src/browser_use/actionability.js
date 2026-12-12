function (hit) {
  const target = this.nodeType === 3 ? this.parentElement : this;
  const parent = node => node.assignedSlot || node.parentNode || node.host;
  if (!target || !target.isConnected) return "Element detached";
  let inside = false;
  for (let node = hit; node; node = parent(node)) {
    if (node === target) inside = true;
    if (node.nodeType !== 1) continue;
    if (node.matches(':disabled,[inert],[aria-disabled="true"]')) return "Element disabled";
    if (getComputedStyle(node).visibility !== "visible" || getComputedStyle(node).opacity === "0")
      return "Element hidden";
    if (!inside && node.matches('a[href],button,input,select,textarea,[role="button"],[role="link"]'))
      return "Another control intercepts the click";
  }
  return inside ? "" : "Element covered by another element";
}
