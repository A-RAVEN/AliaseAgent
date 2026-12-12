// The dedicated Android acceptance emulator can only reach the local TLS
// fixture through this proxy. Emit fixed labels, never destinations or headers.
import assert from 'node:assert/strict';
import http from 'node:http';
import net from 'node:net';
import { fileURLToPath } from 'node:url';

const stages = [
  'listening', 'accepted', 'receivedBytes', 'ordinaryHttp', 'parseError',
  'connect', 'matchedHost', 'matchedIp', 'otherPort', 'otherTarget',
  'upstreamConnected', 'upstreamError',
];

export function proxyCounters() {
  return Object.fromEntries(stages.map(name => [name, 0]));
}

export function observeProxy(counters, line) {
  if (stages.includes(line)) counters[line]++;
}

export function classifyTarget(authority) {
  const [host, port, extra] = authority.toLowerCase().split(':');
  if (host !== 'aliasagent-fixture.cpolar.cn' && host !== '192.0.2.64') return 'otherTarget';
  if (port !== '443' || extra !== undefined) return 'otherPort';
  return host === '192.0.2.64' ? 'matchedIp' : 'matchedHost';
}

// Observation only. Do not normalize the authority before classifyTarget:
// only the two historical, exact destinations may reach the TLS listener.
export function destination(authority) {
  const parts = /^(?:\[([0-9a-f:.]+)\]|([^:\s/?#@]+)):(\d{1,5})$/i.exec(authority.toLowerCase());
  if (!parts || Number(parts[3]) > 65535) return 'invalid:invalid';
  const host = (parts[1] ?? parts[2]).replace(/\.$/, '');
  const kind = host === 'aliasagent-fixture.cpolar.cn' ? 'fixture-host'
    : host === '192.0.2.64' ? 'fixture-ip'
    : /^::ffff:(?:192\.0\.2\.64|c000:240)$/.test(host) ? 'fixture-mapped'
    : host === 'aliasagent-fixture-second.cpolar.cn' ? 'secondary'
    : host.endsWith('.cpolar.cn') ? 'other-cpolar'
    : /^(?:connectivitycheck\.gstatic\.com|clients3\.google\.com|connectivitycheck\.android\.com)$/.test(host) ? 'system-check'
    : /^10\.0\.2\.\d+$/.test(host) ? 'emulator-local'
    : net.isIPv4(host) ? 'other-ipv4' : net.isIPv6(host) ? 'other-ipv6' : 'other-name';
  return kind + ':' + (parts[3] === '443' ? 'https' : parts[3] === '80' ? 'http' : 'other');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  assert.deepEqual(process.argv.slice(2), ['19445', '19466']);
  const server = http.createServer((_request, response) => {
    console.log('ordinaryHttp');
    response.writeHead(403).end();
  });
  server.maxConnections = 24;
  let serial = 0;
  server.on('connection', socket => {
    console.log('accepted');
    socket.once('data', () => console.log('receivedBytes'));
  });
  server.on('clientError', (_error, socket) => {
    console.log('parseError');
    socket.destroy();
  });
  server.on('connect', (request, client, head) => {
    client.on('error', () => {});
    console.log('connect');
    const stage = classifyTarget(request.url);
    console.log(stage);
    const id = ++serial;
    const ua = /\bAliasAgentAndroid\/1\b/.test(request.headers['user-agent'] ?? '') ? 'apk' : 'unknown';
    console.log(['route', Date.now(), id, destination(request.url), stage, ua].join(':'));
    if (stage !== 'matchedHost' && stage !== 'matchedIp') {
      client.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      return;
    }
    const fixture = net.connect(19466, '127.0.0.1');
    client.once('close', () => fixture.destroy());
    fixture.once('close', () => client.end());
    fixture.once('error', () => {
      console.log('upstreamError');
      client.end('HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n');
    });
    fixture.once('connect', () => {
      // Ephemeral local port joins this tunnel to its TLS stream in memory.
      // Nothing identifying a network endpoint goes into the saved evidence.
      console.log(['tunnel', id, fixture.localPort].join(':'));
      console.log('upstreamConnected');
      client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head.length) fixture.write(head);
      client.pipe(fixture).pipe(client);
    });
  });
  server.listen(19445, '127.0.0.1', () => console.log('listening'));
}
