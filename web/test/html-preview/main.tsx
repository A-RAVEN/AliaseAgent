import '../../src/index.css';
import { createRoot } from 'react-dom/client';
import { ChatMarkdown } from '../../src/components/ChatMarkdown';
import { GeneratedImageClient } from '../../src/components/GeneratedImage';
import { ReferencePreview } from '../../src/components/ReferencePreview';
import type { CoreClient } from '../../src/protocol';

const port = new URLSearchParams(location.search).get('probe') ?? '9';
const endpoint = 'http://127.0.0.1:' + port + '/';
const external = 'http://localhost:' + port + '/';
const interactive = `<!doctype html><html><head>
<style>h1 { color: rgb(255, 0, 0); } .external { background-image: url(${external}css); }</style>
<meta http-equiv="refresh" content="0;url=${endpoint}refresh">
<link rel="preconnect" href="${external}">
</head><body>
<h1>Report</h1><div class="external">External style check</div>
<select id="month"><option value="1">Jan</option><option value="2">Feb</option></select>
<output id="result"></output><canvas id="graph" width="100" height="100"></canvas>
<svg viewBox="0 0 100 10" width="100" height="10"><rect id="bar" height="10"></rect></svg>
<img src="${endpoint}image"><script src="./adjacent.js"></script>
<iframe src="${endpoint}frame"></iframe><object data="${endpoint}object"></object>
<a id="popup" href="${endpoint}popup" target="_blank">Popup</a>
<a id="download" href="data:text/plain,download" download>Download</a>
<form id="sample-form" action="${endpoint}form"><button>Submit</button></form>
<script>
const show = () => {
  document.querySelector("#result").value = "Month " + document.querySelector("#month").value;
  document.querySelector("#bar").setAttribute("width", String(30 * Number(document.querySelector("#month").value)));
  const c = document.getElementById("graph").getContext("2d");
  c.fillStyle = "red";
  c.fillRect(0, 0, 50, 50);
};
document.querySelector("#month").addEventListener("change", show);
show();
document.getElementById("result").setAttribute("data-capabilities", [typeof RTCPeerConnection, typeof parent, typeof open, typeof chrome].join(","));
fetch("${endpoint}fetch").catch(() => {});
fetch("${external}cross-origin").catch(() => {});
fetch("./adjacent.txt").catch(() => {});
try { new WebSocket("ws://127.0.0.1:${port}/socket"); } catch {}
try { new WebTransport("https://localhost:${port}/transport").closed.catch(() => {}); } catch {}
try { location.href = "${endpoint}navigation"; } catch {}
try { chrome.webview.postMessage("preview"); } catch {}
</script></body></html>`;
const reports: Record<string, {content: string; truncated: boolean}> = {
  'interactive.html': {content: interactive, truncated: false},
  'static.html': {content: '<h1>Static report</h1><table><tr><td>Layout cell</td></tr></table>', truncated: false},
  'truncated.html': {content: '<h1>Source only</h1><script>window.wasExecuted=true;</script>', truncated: true},
};
const request = async (_method: string, {target}: {target: string}) => ({...reports[target], path: target, kind: 'html'});
createRoot(document.getElementById('root')!).render(
  <GeneratedImageClient.Provider value={{request} as unknown as CoreClient}>
    <ReferencePreview sessionId="verification">
      <ChatMarkdown scope={{seq: 1}} text="[Open interactive](interactive.html) [Open static](static.html) [Open truncated](truncated.html)" />
    </ReferencePreview>
  </GeneratedImageClient.Provider>
);
