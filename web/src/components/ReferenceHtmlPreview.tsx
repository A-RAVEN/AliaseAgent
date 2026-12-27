import { useEffect, useRef, useState } from 'react';
import DOMPurify from 'dompurify';
import linkedomSource from 'linkedom/worker?raw';
import workerSource from './referencePreview.worker.js?raw';

const denyResources = "default-src 'none'; connect-src 'none'; base-uri 'none'; form-action 'none'; object-src 'none'";
const rendererDocument = `<!doctype html><meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="${denyResources}; style-src 'unsafe-inline'; img-src data:; font-src data:">
  <meta http-equiv="x-dns-prefetch-control" content="off"><body></body>`;

// The bootstrap never parses the report. It creates a blob worker so
// the worker inherits this opaque origin and restrictive CSP, and cleans up
// any prior worker/blob URL on StrictMode re-mount, prop updates, or dispose.
const workerContainer = `<!doctype html><meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="${denyResources}; script-src 'nonce-bootstrap' 'unsafe-eval' blob:; worker-src blob:">
  <script nonce="bootstrap">
    let activeWorker = null;
    let activeUrl = null;
    let activePort = null;
    const teardown = () => {
      if (activeWorker) {
        try { activeWorker.terminate(); } catch {}
        activeWorker = null;
      }
      if (activeUrl) {
        try { URL.revokeObjectURL(activeUrl); } catch {}
        activeUrl = null;
      }
      if (activePort) {
        try { activePort.close(); } catch {}
        activePort = null;
      }
    };
    addEventListener('message', (event) => {
      if (event.source !== parent) return;
      if (event.data && event.data.dispose === true) {
        teardown();
        return;
      }
      if (event.ports.length !== 1) return;
      teardown();
      const port = event.ports[0];
      activePort = port;
      const moduleUrl = (source) => URL.createObjectURL(new Blob([source], {type:'text/javascript'}));
      try {
        const entry = moduleUrl(event.data.worker);
        activeUrl = entry;
        const worker = new Worker(entry);
        activeWorker = worker;
        worker.onmessage = (event) => {
          if (worker !== activeWorker) return;
          const message = event.data;
          if (typeof message?.markup !== 'string' || !Array.isArray(message.painted)) return;
          const painted = message.painted.filter(item => item?.image instanceof ImageBitmap);
          port.postMessage({markup:message.markup, painted, scriptError:message.scriptError === true},
            painted.map(item => item.image));
        };
        worker.onerror = (event) => {
          if (worker !== activeWorker) return;
          console.warn(event.message || 'HTML preview worker failed to load');
          port.postMessage({failed:true});
        };
        port.onmessage = (event) => {
          if (worker === activeWorker) worker.postMessage(event.data);
        };
        worker.postMessage({html:event.data.html});
      } catch (error) {
        console.warn(error);
        port.postMessage({failed:true});
      }
    });
  </script>`;

const eventTypes = ['click', 'input', 'change', 'submit'];
const resourceAttributes = new Set(['href', 'xlink:href', 'src']);
const blockedElements = [
  'script', 'iframe', 'frame', 'frameset', 'object', 'embed', 'applet', 'link', 'meta', 'base',
  'template', 'portal', 'fencedframe', 'foreignobject', 'animate', 'set', 'animatemotion', 'animatetransform',
];

function renderMarkup(doc: Document, markup: string) {
  // Parse in an inert template before sanitizing, so resource-bearing
  // elements cannot begin loading while the sanitizer is walking the tree.
  const template = doc.createElement('template');
  template.innerHTML = markup;
  const sanitized = DOMPurify.sanitize(template.content, {
    RETURN_DOM_FRAGMENT: true,
    ADD_TAGS: ['style', 'canvas'],
    FORBID_TAGS: blockedElements,
    FORBID_ATTR: ['srcset', 'ping', 'action', 'formaction', 'download', 'target', 'srcdoc', 'poster', 'background'],
  });
  if (!sanitized) return;
  for (const node of sanitized.querySelectorAll('*')) {
    for (const attribute of [...node.attributes]) {
      if (!resourceAttributes.has(attribute.name)) continue;
      const embeddedRaster = node.localName === 'img' && attribute.name === 'src' &&
        /^data:image\/(png|jpeg|gif|webp|avif|bmp|x-icon);base64,/i.test(attribute.value);
      const fragment = node.namespaceURI === 'http://www.w3.org/2000/svg' &&
        node.localName !== 'a' && attribute.name.endsWith('href') && attribute.value.startsWith('#');
      if (!embeddedRaster && !fragment) node.removeAttribute(attribute.name);
    }
  }
  for (const input of sanitized.querySelectorAll('input[type="file" i]')) input.setAttribute('disabled', '');
  doc.body.replaceChildren(doc.importNode(sanitized, true));
}

type WorkerRender = { markup: string; painted: { id: string; image: ImageBitmap }[]; scriptError: boolean };

export function ReferenceHtmlPreview({ html, close }: { html: string; close: () => void }) {
  const renderer = useRef<HTMLIFrameElement>(null);
  const container = useRef<HTMLIFrameElement>(null);
  const [renderReady, setRenderReady] = useState(false);
  const [workerReady, setWorkerReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const [scriptError, setScriptError] = useState(false);
  useEffect(() => {
    if (!renderReady || !workerReady || !renderer.current?.contentDocument || !container.current?.contentWindow) return;
    const doc = renderer.current.contentDocument;
    const containerWindow = container.current.contentWindow;
    renderMarkup(doc, html);
    const { port1, port2 } = new MessageChannel();
    const domSource = linkedomSource.replace(/^export \{[^\n]*\};?$/m, '');
    // LinkeDOM's module declarations remain private to its setup, including
    // names such as fetch that also exist on the native worker global.
    const worker = `(() => {const parseHTML = (() => {${domSource}\nreturn parseHTML;})();\n${workerSource}})();`;
    containerWindow.postMessage({ html, worker }, '*', [port2]);
    let lastMarkup = html;
    port1.onmessage = ({ data }: MessageEvent<WorkerRender | { failed: true }>) => {
      if ('failed' in data) {
        setFailed(true);
        return;
      }
      if (data.scriptError) setScriptError(true);
      const focused = doc.activeElement?.getAttribute('data-preview-node');
      const selector = (id: string) => `[data-preview-node="${CSS.escape(id)}"]`;
      // Preserve canvas surfaces while an interaction updates surrounding DOM.
      if (data.markup !== lastMarkup) {
        const canvases = new Map(Array.from(doc.querySelectorAll<HTMLCanvasElement>('canvas[data-preview-node]'),
          node => [node.getAttribute('data-preview-node'), node]));
        renderMarkup(doc, data.markup);
        lastMarkup = data.markup;
        for (const [id, oldCanvas] of canvases) {
          if (!id) continue;
          const current = doc.querySelector<HTMLCanvasElement>('canvas' + selector(id));
          if (!current) continue;
          current.getContext('2d')?.drawImage(oldCanvas, 0, 0);
        }
      }
      for (const { id, image } of data.painted) {
        try {
          if (typeof id !== 'string') continue;
          const canvas = doc.querySelector<HTMLCanvasElement>('canvas' + selector(id));
          if (!canvas) continue;
          canvas.width = image.width;
          canvas.height = image.height;
          canvas.getContext('2d')?.drawImage(image, 0, 0);
        } finally {
          image.close();
        }
      }
      if (focused) doc.querySelector<HTMLElement>(selector(focused))?.focus({ preventScroll: true });
    };
    const send = (event: Event) => {
      const target = event.target as HTMLElement;
      if (event.type === 'submit' || target.closest('a, area')) event.preventDefault();
      const id = target.getAttribute('data-preview-node');
      if (!id) return;
      const control = target as HTMLInputElement;
      port1.postMessage({ id, type: event.type, value: control.value, checked: control.checked });
    };
    const keydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close();
    };
    eventTypes.forEach(type => doc.addEventListener(type, send));
    doc.addEventListener('keydown', keydown);
    return () => {
      try { containerWindow.postMessage({ dispose: true }, '*'); } catch {}
      port1.close();
      eventTypes.forEach(type => doc.removeEventListener(type, send));
      doc.removeEventListener('keydown', keydown);
    };
  }, [renderReady, workerReady, html, close]);
  if (failed) return <>
    <p role="status" className="px-4 py-2 text-warn">当前环境无法启动 HTML 脚本隔离，仅显示源码</p>
    <pre className="whitespace-pre-wrap break-words p-4 text-sm">{html}</pre>
  </>;
  return <>
    {scriptError && <p role="status" className="px-4 py-2 text-warn">报告的部分脚本无法运行，部分交互可能不可用</p>}
    <iframe title="HTML 交互预览" sandbox="allow-same-origin" referrerPolicy="no-referrer"
      className="preview-html" srcDoc={rendererDocument} ref={renderer} onLoad={() => setRenderReady(true)} />
    <iframe title="HTML 脚本隔离" hidden sandbox="allow-scripts" referrerPolicy="no-referrer"
      srcDoc={workerContainer} ref={container} onLoad={() => setWorkerReady(true)} />
  </>;
}
