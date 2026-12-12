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

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  assert.deepEqual(process.argv.slice(2), ['19445', '19466']);
  const server = http.createServer((_request, response) => {
    console.log('ordinaryHttp');
    response.writeHead(403).end();
  });
  server.maxConnections = 24;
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
      console.log('upstreamConnected');
      client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head.length) fixture.write(head);
      client.pipe(fixture).pipe(client);
    });
  });
  server.listen(19445, '127.0.0.1', () => console.log('listening'));
}
