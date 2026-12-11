({ x, y, width, height }) => {
  const base = { url: location.href, title: document.title };
  if (width !== undefined) {
    if (width < 3 || height < 3) return null;
    return {
      ...base,
      clip: { x: x + scrollX, y: y + scrollY, width, height },
      region: { x, y, width, height },
    };
  }

  const element = document.elementFromPoint(x, y);
  if (!element) return null;
  const path = [];
  for (let node = element; node; node = node.parentElement) {
    if (node.id) {
      const selector = '#' + CSS.escape(node.id);
      if (document.querySelectorAll(selector).length === 1) {
        path.unshift(selector);
        break;
      }
    }
    const tag = CSS.escape(node.localName);
    let index = 1;
    for (let previous = node.previousElementSibling; previous; previous = previous.previousElementSibling) {
      if (previous.localName === node.localName) index++;
    }
    path.unshift(tag + ':nth-of-type(' + index + ')');
  }
  const rect = element.getBoundingClientRect();
  const left = Math.max(0, rect.left);
  const top = Math.max(0, rect.top);
  const shownWidth = Math.min(innerWidth, rect.right) - left;
  const shownHeight = Math.min(innerHeight, rect.bottom) - top;
  if (shownWidth < 1 || shownHeight < 1) return null;
  const computed = getComputedStyle(element);
  const styles = {};
  for (const name of [
    'display', 'position', 'width', 'height', 'color', 'background-color',
    'font-family', 'font-size', 'font-weight', 'line-height', 'letter-spacing',
    'padding', 'margin', 'border', 'border-radius', 'box-shadow', 'overflow',
    'gap', 'align-items', 'justify-content', 'grid-template-columns',
  ]) {
    styles[name] = computed.getPropertyValue(name);
  }

  // Clone before serializing so annotations do not carry live form values.
  const copy = element.cloneNode(true);
  for (const field of [copy, ...copy.querySelectorAll('input, textarea')]) {
    if (field.matches('input, textarea')) {
      field.removeAttribute('value');
      if (field.matches('textarea')) field.textContent = '';
    }
  }
  return {
    ...base,
    selector: path.join(' > '),
    html: copy.outerHTML.slice(0, 12000),
    styles,
    clip: { x: left + scrollX, y: top + scrollY, width: shownWidth, height: shownHeight },
  };
}
