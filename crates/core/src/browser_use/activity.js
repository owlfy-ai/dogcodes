// Installed before the site's scripts, in a separate world. Send only input
// categories, never the key, field, clipboard data or composition text.
(() => {
  if (globalThis.dogActivityInstalled) return;
  globalThis.dogActivityInstalled = true;
  const signal = globalThis.dogActivity;
  const listen = (name, fn) => addEventListener(name, e => {
    if (e.isTrusted) fn(e);
  }, {capture:true, passive:true});
  listen("pointerdown", () => signal("down"));
  listen("pointerup", () => signal("up"));
  listen("pointercancel", () => signal("up"));
  listen("keydown", () => signal("key"));
  listen("beforeinput", () => signal("edit"));
  listen("compositionstart", () => signal("compose"));
  listen("compositionend", () => signal("commit"));
  listen("blur", e => { if (e.target === window) signal("blur"); });
  let last = -Infinity;
  listen("wheel", () => {
    const now = performance.now();
    if (now - last >= 60) {
      last = now;
      signal("wheel");
    }
  });
})();
