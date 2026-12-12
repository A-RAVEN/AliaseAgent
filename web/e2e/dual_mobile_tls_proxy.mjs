import assert from 'node:assert/strict';
import http from 'node:http';
import net from 'node:net';
import readline from 'node:readline';

const ports = process.argv.slice(2).map(Number);
assert.ok(ports.length === 3 && new Set(ports).size === 3 &&
  ports.every(port => Number.isInteger(port) && port >= 1025 && port <= 65535),
'Usage: node web/e2e/dual_mobile_tls_proxy.mjs <proxy port> <primary TLS port> <secondary TLS port>');
const [proxyPort, primary, secondary] = ports;
const destinations = new Map([
  ['aliasagent-fixture.cpolar.cn:443', primary],
  ['aliasagent-fixture-second.cpolar.cn:443', secondary],
]);
const tunnels = new Map();
let rejectSecondary = false;
const server = http.createServer((_, response) => response.writeHead(403, { Connection: 'close' }).end());
function reject(socket, status) {
  socket.end(`HTTP/1.1 ${status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`);
}
server.on('connect', (request, client, head) => {
  client.on('error', () => client.destroy());
  const port = destinations.get(request.url);
  if (!port) return reject(client, '403 Forbidden');
  if (port === secondary && rejectSecondary) return reject(client, '502 Bad Gateway');
  const target = net.connect(port, '127.0.0.1');
  tunnels.set(client, port);
  target.once('connect', () => {
    client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    if (head.length) target.write(head);
    client.pipe(target).pipe(client);
    client.resume();
  });
  target.on('error', () => client.destroy());
  target.on('close', () => client.destroy());
  client.on('close', () => {
    tunnels.delete(client);
    target.destroy();
  });
});
await new Promise((resolve, reject) => {
  server.once('error', reject);
  server.listen(proxyPort, '127.0.0.1', resolve);
});
console.log(`Strict dual-origin proxy listening on 127.0.0.1:${proxyPort}. Commands: block-secondary, allow-secondary, blank to stop.`);
try {
  for await (const input of readline.createInterface({ input: process.stdin })) {
    const command = input.trim();
    if (!command) break;
    if (command !== 'block-secondary' && command !== 'allow-secondary') continue;
    rejectSecondary = command === 'block-secondary';
    if (rejectSecondary) {
      for (const [client, port] of tunnels) if (port === secondary) client.destroy();
    }
    console.log(rejectSecondary ? 'Secondary unavailable through test-device proxy.' : 'Secondary available through test-device proxy.');
  }
} finally {
  for (const client of tunnels.keys()) client.destroy();
  server.closeAllConnections();
  await new Promise(resolve => server.close(resolve));
}
