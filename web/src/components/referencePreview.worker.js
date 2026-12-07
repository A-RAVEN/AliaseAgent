// Runs in a dedicated worker created by an opaque, CSP-restricted document.
// The native worker has no Window, browsing context, WebRTC or desktop bridge.
const publish = postMessage.bind(globalThis);
const WorkerEvent = globalThis.Event;
const eventTypes = ['click', 'input', 'change', 'submit'];
const readyEvents = ['DOMContentLoaded', 'load'];
const elementIds = new WeakMap();
const canvases = new WeakMap();
let elements = new Map();
let nextId = 0;
let document;
let queued = false;
let scriptError = false;
let lastMarkup;
let lastScriptError;

function reportScriptError(error) {
  scriptError = true;
  console.warn(error?.stack ?? error);
  scheduleRender();
}

function render() {
  queued = false;
  const painted = [];
  elements = new Map();
  for (const element of document.querySelectorAll('*')) {
    let id = elementIds.get(element);
    if (!id) {
      id = String(++nextId);
      elementIds.set(element, id);
    }
    if (element.getAttribute('data-preview-node') !== id) {
      element.setAttribute('data-preview-node', id);
    }
    elements.set(id, element);
    const drawing = canvases.get(element);
    if (drawing?.dirty) {
      drawing.dirty = false;
      // Snapshot without emptying the backing drawing surface.
      const snapshot = new OffscreenCanvas(drawing.canvas.width, drawing.canvas.height);
      snapshot.getContext('2d').drawImage(drawing.canvas, 0, 0);
      painted.push({ id, image: snapshot.transferToImageBitmap() });
    }
  }
  const markup = document.toString();
  if (markup === lastMarkup && scriptError === lastScriptError && painted.length === 0) return;
  lastMarkup = markup;
  lastScriptError = scriptError;
  publish({ markup, painted, scriptError }, painted.map(({ image }) => image));
}

function scheduleRender() {
  if (queued) return;
  queued = true;
  setTimeout(render, 0);
}

function setControl(element, value, checked) {
  if (element.localName === 'select') {
    for (const option of element.options) option.toggleAttribute('selected', option.value === value);
  } else if (element.localName === 'textarea') {
    element.value = value;
  } else if (element.localName === 'input') {
    element.value = value;
    element.toggleAttribute('checked', checked);
  }
}

function initialize(html) {
  const virtual = parseHTML(html);
  document = virtual.document;
  if (!document.documentElement || document.documentElement.localName !== 'html') {
    document = parseHTML('<!doctype html><html><head></head><body>' + html + '</body></html>').document;
  }
  const window = document.defaultView;
  Object.assign(globalThis, {
    document, window: globalThis, Node: window.Node, Element: window.Element,
    HTMLElement: window.HTMLElement, Event: window.Event, CustomEvent: window.CustomEvent,
    MutationObserver: window.MutationObserver,
    requestAnimationFrame: (callback) => setTimeout(() => callback(performance.now()), 16),
    cancelAnimationFrame: clearTimeout,
  });
  const canvas = document.createElement('canvas');
  Object.getPrototypeOf(canvas).getContext = function (type) {
    if (type !== '2d') return null;
    let drawing = canvases.get(this);
    if (!drawing) {
      const width = Math.min(2048, Math.max(1, Number(this.getAttribute('width') ?? 300)));
      const height = Math.min(2048, Math.max(1, Number(this.getAttribute('height') ?? 150)));
      const surface = new OffscreenCanvas(width, height);
      const state = { canvas: surface, dirty: true };
      const context = surface.getContext('2d');
      drawing = { ...state, context: new Proxy(context, {
        get(target, key) {
          const value = Reflect.get(target, key, target);
          if (typeof value !== 'function') return value;
          return (...args) => {
            drawing.dirty = true;
            scheduleRender();
            return value.apply(target, args);
          };
        },
        set: (target, key, value) => Reflect.set(target, key, value, target),
      }) };
      canvases.set(this, drawing);
      scheduleRender();
    }
    return drawing.context;
  };
  const select = document.createElement('select');
  Object.defineProperty(Object.getPrototypeOf(select), 'value', {
    get() { return (Array.from(this.options).find(option => option.hasAttribute('selected')) ?? this.options[0])?.value ?? ''; },
    set(value) { setControl(this, String(value)); },
  });
  const bindOutput = (element) => {
    if (element.localName !== 'output' || 'value' in element) return element;
    Object.defineProperty(element, 'value', {
      get() { return this.textContent; },
      set(value) { this.textContent = String(value); },
    });
    return element;
  };
  document.querySelectorAll('output').forEach(bindOutput);
  const createElement = document.createElement.bind(document);
  document.createElement = (...args) => bindOutput(createElement(...args));
  new MutationObserver(scheduleRender).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  for (const script of document.querySelectorAll('script:not([src])')) {
    if (script.type && !['text/javascript', 'application/javascript'].includes(script.type)) continue;
    try { (0, eval)(script.textContent); } catch (error) { reportScriptError(error); }
  }
  for (const kind of readyEvents) {
    document.dispatchEvent(new Event(kind));
    dispatchEvent(new WorkerEvent(kind));
  }
  scheduleRender();
}

addEventListener('message', ({ data }) => {
  if (!document && typeof data.html === 'string') {
    initialize(data.html);
    return;
  }
  if (!document || !eventTypes.includes(data.type)) return;
  const element = elements.get(data.id);
  if (!element) return;
  if (typeof data.value === 'string') setControl(element, data.value, data.checked);
  const event = new Event(data.type, { bubbles: true, cancelable: true });
  try { element.dispatchEvent(event); } catch (error) { reportScriptError(error); }
  for (let current = element; current; current = current.parentElement) {
    const handler = current.getAttribute('on' + data.type);
    if (handler) {
      try { Function('event', handler).call(current, event); } catch (error) { reportScriptError(error); }
    }
  }
  scheduleRender();
});
