// Evaluated only in the main frame's isolated world. The returned controller
// is retained as a CDP RemoteObject, never installed on the guest window.
(describe, labels) => {
  const host = document.createElement("div");
  const root = host.attachShadow({ mode: "closed" });
  const css = new CSSStyleSheet();
  css.replaceSync(`
    :host { all:initial!important; position:fixed!important; inset:0!important; margin:0!important;
      width:100vw!important; height:100vh!important; padding:0!important; border:none!important;
      background:transparent!important; pointer-events:none!important; overflow:hidden!important;
      z-index:2147483647!important; color-scheme:light dark!important; }
    * { box-sizing:border-box; }
    [hidden] { display:none!important }
    .bar { display:flex; position:absolute; pointer-events:auto; align-items:center; gap:3px;
      padding:5px; color:light-dark(#16171c,#f8f9ff); background:light-dark(white,#22242b);
      box-shadow:0 2px 4px #0001,0 8px 22px #0002; border:1px solid #8884; border-radius:11px;
      font:500 12px system-ui,sans-serif; max-width:calc(100% - 16px); }
    .tools { top:10px; left:50%; transform:translateX(-50%); overflow:auto; scrollbar-width:none }
    button { border:none; color:inherit; background:transparent; border-radius:6px; font:inherit;
      padding:0 10px; height:32px; white-space:nowrap; cursor:pointer; flex:none }
    button:hover { background:#8882 }
    button[aria-pressed=true] { color:light-dark(#1648e4,#adc3ff);background:#2354ec1b }
    button:focus-visible { outline:2px solid #2255ec }
    .form { width:370px; padding:7px; gap:6px }
    .form input { background:none; border:none; border-bottom:1px solid #8885; min-width:0;
      line-height:30px; font:400 13px system-ui; height:32px; flex:1; color:inherit; outline:none }
    .form input:focus { border-color:#2051eb }
    .form .attach { background:#2051eb; color:white }
    .icon { font-size:17px; padding:0 6px; opacity:.8 }
    .box,.label,svg { position:absolute; pointer-events:none }
    .box { outline:2px solid #2051eb; outline-offset:-1px; border-radius:3px; background:#2051eb17 }
    .label { padding:3px 5px; font:600 12px/16px system-ui; border-radius:5px;
      color:white; background:#2051eb; max-width:96%; overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
    svg { inset:0; width:100%; height:100%; stroke:#2051eb; stroke-linecap:round;
      stroke-linejoin:round; stroke-width:3; fill:none }
  `);
  root.adoptedStyleSheets = [css];
  function el(parent, tag, name, text) {
    const node = document.createElement(tag);
    if (name) node.className = name;
    if (text) node.textContent = text;
    parent.append(node);
    return node;
  }
  const events = new AbortController();
  function listen(node, type, fn, capture = false) {
    node.addEventListener(type, e => { if (e.isTrusted) fn(e); }, {capture, signal:events.signal});
  }
  const ns = "http://www.w3.org/2000/svg";
  const ink = document.createElementNS(ns,"svg");
  root.append(ink);
  const outline = el(root,"div","box");
  const label = el(root,"div","label");
  const tools = el(root,"div","bar tools");
  tools.setAttribute("role","toolbar");
  const form = el(root,"div","bar form");
  const button = (parent, text, title, fn, name) => {
    const b = el(parent,"button",name,text);
    b.type = "button";
    b.title = title;
    b.setAttribute("aria-label",title);
    listen(b, "click", fn);
    return b;
  };
  const shortcuts = ["v","r","d","e"];
  const buttons = labels.tools.map((text,i) =>
    button(tools,text,text+" ("+shortcuts[i].toUpperCase()+")",()=>choose(i)));
  const copy = button(form,"⧉",labels.copy,copyDetails,"icon");
  const input = el(form,"input");
  input.maxLength = 4096;
  input.autocomplete = "off";
  input.placeholder = labels.note;
  input.setAttribute("aria-label",labels.note);
  if (labels.attach) button(form,labels.attach,labels.attach,attach,"attach");
  button(form,"×",labels.close,reset,"icon");
  const original = document.activeElement;
  let tool = 0, selected, region, pointer, drag, strokes = [];
  let lastGeometry;
  let frame, closed = false, pending = false, ready = false;
  let lastRead = performance.now();
  const clamp = (v,min,max) => Math.max(min, Math.min(max,v));
  const px = v => v+"px";
  const point = e => ({x:e.clientX+scrollX, y:e.clientY+scrollY});
  const inUi = e => e.composedPath().includes(host);
  function dispose() {
    if (closed) return;
    closed = true;
    events.abort();
    cancelAnimationFrame(frame);
    host.remove();
    if (original?.isConnected && original !== document.body) original.focus({preventScroll:true});
  }
  function reset() {
    selected = region = drag = pointer = null;
    strokes = [];
    ink.replaceChildren();
    input.value = "";
    lastGeometry = null;
    copy.textContent = "⧉";
    form.hidden = outline.hidden = label.hidden = true;
    tools.style.top = "10px";
    host.focus({preventScroll:true});
  }
  function choose(index) {
    if (index !== 3 && !(index === 2 && strokes.length)) reset();
    tool = index;
    buttons.forEach((b,i) => b.setAttribute("aria-pressed",String(i === index)));
    host.focus({preventScroll:true});
  }
  function bounds(points, pad) {
    let x = Infinity, y = Infinity, right = -Infinity, bottom = -Infinity;
    for (const p of points) {
      x = Math.min(x,p.x); y = Math.min(y,p.y);
      right = Math.max(right,p.x); bottom = Math.max(bottom,p.y);
    }
    return {x:x-pad,y:y-pad,width:right-x+2*pad,height:bottom-y+2*pad};
  }
  function visible(r) {
    const x = Math.max(0,r.x), y = Math.max(0,r.y);
    const width = Math.min(innerWidth,r.x+r.width)-x, height = Math.min(innerHeight,r.y+r.height)-y;
    if (width > 0 && height > 0) return {x,y,width,height};
  }
  function regionRect() {
    if (region) return visible({...region, x:region.x-scrollX,y:region.y-scrollY});
  }
  function hit(p) {
    const node = document.elementFromPoint(p.x, p.y);
    return node !== host ? node : null;
  }
  function paint() {
    if (!host.isConnected || performance.now()-lastRead > 15000) { dispose(); return; }
    if (closed || pending) return;
    frame = requestAnimationFrame(paint);
    if (selected && !selected.isConnected) reset();
    const node = selected || (tool === 0 && pointer && hit(pointer));
    const r = node ? visible(node.getBoundingClientRect()) : regionRect();
    if (strokes.length) {
      const view = [scrollX,scrollY,innerWidth,innerHeight].join(" ");
      if (ink.getAttribute("viewBox") !== view) ink.setAttribute("viewBox",view);
    }
    const name = node ? (node.localName + (node.id ? "#"+node.id : "") +
      [...node.classList].slice(0,3).map(c=>"."+c).join("")).slice(0,160) : "";
    const showForm = !!r && !!(selected || region) && !drag && tool !== 3;
    const geometry = [r?.x,r?.y,r?.width,r?.height,innerWidth,innerHeight,name,showForm,!!strokes.length];
    if (lastGeometry && geometry.every((v,i)=>lastGeometry[i] === v)) return;
    lastGeometry = geometry;
    form.hidden = !showForm;
    outline.hidden = !r || !!strokes.length;
    label.hidden = !r || !node;
    if (!r) return;
    const {x,y,width,height} = r;
    Object.assign(outline.style,{left:px(x),top:px(y),width:px(width),height:px(height)});
    if (node) {
      if (label.textContent !== name) label.textContent = name;
      label.style.left = px(clamp(x,2,innerWidth-label.offsetWidth-2));
      label.style.top = px(y >= 23 ? y-23 : y+1);
    }
    if (!form.hidden) {
      const top = y+height+60 < innerHeight ? y+height+10 : y-60;
      form.style.left = px(clamp(x+width/2-form.offsetWidth/2,8,innerWidth-form.offsetWidth-8));
      form.style.top = px(clamp(top,6,innerHeight-form.offsetHeight-6));
      tools.style.top = top < 64 ? px(innerHeight-tools.offsetHeight-10) : "10px";
    }
  }
  function details() {
    if (selected?.isConnected) return describe({}, selected);
    const rect = regionRect();
    return rect && describe(rect);
  }
  function copyDetails() {
    const a = details();
    if (!a) return;
    const text = [input.value, a.title,a.url,a.selector, a.html,JSON.stringify(a.styles || a.region)].filter(Boolean).join("\n\n");
    const area = el(root,"textarea");
    area.value = text;
    area.select();
    if (document.execCommand("copy")) copy.textContent = "✓";
    area.remove();
    input.focus({preventScroll:true});
  }
  function attach() {
    if (!labels.attach || pending || !(selected || region) || drag) return;
    pending = true;
    form.hidden = tools.hidden = outline.hidden = label.hidden = true;
    // Leave only the ink visible for the cropped attachment.
    requestAnimationFrame(()=>requestAnimationFrame(()=>{ ready = true; }));
  }
  function erase(p) {
    if (strokes.length) {
      strokes = strokes.filter(({points,path})=>{
        const touched = points.some((a,i)=>{
          const b = points[i+1] || a;
          const dx=b.x-a.x, dy=b.y-a.y;
          const t=clamp(((p.x-a.x)*dx+(p.y-a.y)*dy)/(dx*dx+dy*dy||1),0,1);
          return Math.hypot(p.x-a.x-t*dx,p.y-a.y-t*dy)<12;
        });
        if (touched) path.remove();
        return !touched;
      });
      if (!strokes.length) reset();
      else region = bounds(strokes.flatMap(s=>s.points),10);
    } else {
      const r = selected?.getBoundingClientRect() || regionRect();
      if (r && p.x-scrollX>=r.x && p.x-scrollX<=r.x+r.width && p.y-scrollY>=r.y && p.y-scrollY<=r.y+r.height) reset();
    }
  }
  function block(e) {
    e.stopImmediatePropagation();
    e.preventDefault();
  }
  function down(e) {
    if (inUi(e)) return;
    block(e);
    if (pending || e.button !== 0 || drag) return;
    const p = point(e);
    if (tool === 0) {
      selected = hit({x:e.clientX,y:e.clientY});
      if (selected) {
        form.hidden = false;
        input.focus({preventScroll:true});
      }
    } else if (tool === 3) erase(p);
    else {
      if (tool === 1) reset();
      drag = {id:e.pointerId, start:p};
      if (tool === 2) {
        const path = document.createElementNS(ns,"polyline");
        ink.append(path);
        strokes.push({points:[],path});
        extend(p);
      }
      host.setPointerCapture(e.pointerId);
    }
  }
  function extend(p) {
    if (tool === 1) region = bounds([drag.start,p],0);
    if (tool === 2) {
      const line = strokes.at(-1);
      line.points.push(p);
      const dot = ink.createSVGPoint();
      dot.x = p.x; dot.y = p.y;
      line.path.points.appendItem(dot);
    }
  }
  function move(e) {
    if (pending) return;
    if (drag && drag.id === e.pointerId) {
      block(e);
      extend(point(e));
    } else pointer = inUi(e) ? null : {x:e.clientX,y:e.clientY};
  }
  function up(e) {
    if (!drag) { if (!inUi(e)) block(e); return; }
    if (e.pointerId !== drag.id) return;
    block(e);
    extend(point(e));
    drag = null;
    if (strokes.length) region = bounds(strokes.flatMap(s=>s.points),10);
    if (!region || region.width < 3 || region.height < 3) reset();
    else if (tool === 1) {
      form.hidden = false;
      input.focus({preventScroll:true});
    }
  }
  function key(e) {
    if (pending) { block(e); return; }
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "Escape") {
      block(e);
      if (selected || region || drag || strokes.length) reset();
      else dispose();
      return;
    }
    if (e.key === "Enter" && !form.hidden && (root.activeElement === input || !root.activeElement)) {
      block(e);
      attach();
      return;
    }
    if (root.activeElement === input) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const index = shortcuts.indexOf(e.key.toLowerCase());
    if (index >= 0) { block(e); choose(index); }
  }
  listen(window,"pointerdown",down,true);
  listen(window,"pointermove",move,true);
  listen(window,"pointerup",up,true);
  listen(window,"pointercancel",()=>{ if (drag) reset(); },true);
  listen(window,"keydown",key,true);
  for (const type of ["click","dblclick","auxclick","contextmenu","mousedown","mouseup","dragstart"]) {
    listen(window,type,e=>{ if (!inUi(e)) block(e); },true);
  }
  for (const type of ["keyup","keydown","keypress","input","beforeinput","paste","copy","cut"]) {
    listen(root,type,e=>e.stopPropagation());
  }
  // Chromium targets the synthetic click following a captured drag at the
  // capture host, not necessarily the hit-tested element or a shadow child.
  for (const type of ["pointerdown","pointerup","click","dblclick","auxclick","contextmenu","mousedown","mouseup"]) {
    listen(host,type,e=>e.stopPropagation());
  }
  listen(window,"pagehide",dispose);
  host.tabIndex = -1;
  host.popover = "manual";
  document.documentElement.append(host);
  try {
    host.showPopover();
    choose(0);
    paint();
  } catch (error) { dispose(); throw error; }
  return {
    dispose,
    read() {
      lastRead = performance.now();
      if (closed || !host.isConnected) return {closed:true};
      if (!ready) return null;
      const annotation = details();
      return annotation ? {annotation, note:input.value} : {closed:true};
    }
  };
}
