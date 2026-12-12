import http from 'node:http';
import WebSocket, { WebSocketServer } from 'ws';

const cases = {
  A03: ({ method }) => method === 'config.get',
  S05: ({ method }) => method === 'session.create',
  S24: ({ method }) => method === 'agent.cancel',
  S28: ({ method }) => method === 'context.detail',
  G21: ({ method, params }) => method === 'group.update' && Object.hasOwn(params ?? {}, 'commonNotes'),
  G32: ({ method, params }) => method === 'group.view' && typeof params?.memberId === 'string',
};

export function createFaultController() {
  let pending;
  return {
    arm(surface, scenario) {
      if (!['pc', 'mobile'].includes(surface) || !Object.hasOwn(cases, scenario)) return false;
      pending = { surface, scenario };
      return true;
    },
    take(surface, call) {
      if (pending?.surface !== surface || call?.jsonrpc !== '2.0' || call.id == null ||
          !cases[pending.scenario](call)) return null;
      const { scenario } = pending;
      pending = undefined;
      console.log(`已注入一次 ${surface} ${scenario}；下次操作会转发至真实核心。`);
      return { jsonrpc: '2.0', id: call.id, error: { code: -32000, message: `隔离测试故障 ${scenario}，可以重试` } };
    },
  };
}

export function createSendFaults() {
  const attempts = new Map();
  return {
    interceptCall(call, connection) {
      if (call.method !== 'agent.send') return false;
      const { text, clientSendId, attachments } = call.params ?? {};
      const marker = typeof text === 'string' && text.match(/\[qa-send:(before|reply|busy)\]/)?.[1];
      if (!marker || typeof clientSendId !== 'string') return false;
      const encodedAttachments = JSON.stringify(attachments ?? []);
      if (attempts.has(clientSendId)) {
        console.log(`S20 retry: ${marker}; same clientSendId; attachments unchanged: ${attempts.get(clientSendId) === encodedAttachments}`);
        return false;
      }
      attempts.set(clientSendId, encodedAttachments);
      console.log(`S20 first: ${marker}; attachment count: ${Array.isArray(attachments) ? attachments.length : 0}`);
      if (marker === 'before') return true;
      if (marker === 'busy') {
        return { jsonrpc: '2.0', id: call.id, result: { sessionId: call.params.sessionId, status: 'busy' } };
      }
      connection.missingReply = call.id;
      return false;
    },
    interceptReply(message, connection) {
      if (connection.missingReply === undefined || message.id !== connection.missingReply) return false;
      console.log(`S20 reply removed after upstream returned ${message.error ? 'an error' : 'success'}.`);
      return true;
    },
  };
}

export function createFaultRelay({ surface, upstreamPort, controller, interceptCall, interceptReply, transformReply }) {
  function upstreamHeaders(request, port) {
    const headers = { ...request.headers };
    if (surface === 'pc') {
      const expectedOrigin = `http://${request.headers.host}`;
      headers.host = `127.0.0.1:${port}`;
      if (headers.origin === expectedOrigin) headers.origin = `http://${headers.host}`;
    }
    return headers;
  }

  const server = http.createServer((request, response) => {
    const port = upstreamPort();
    if (!port) {
      response.writeHead(503).end();
      return;
    }
    const target = http.request({ host: '127.0.0.1', port, path: request.url, method: request.method,
      headers: upstreamHeaders(request, port) }, (incoming) => {
      response.writeHead(incoming.statusCode, incoming.rawHeaders);
      incoming.pipe(response);
      incoming.on('error', () => response.destroy());
    });
    target.on('error', () => {
      if (response.headersSent) response.destroy();
      else response.writeHead(502).end();
    });
    response.on('close', () => target.destroy());
    request.pipe(target);
  });
  const peers = new Set();
  const upgraded = new WebSocketServer({ noServer: true });
  server.on('upgrade', (request, socket, head) => {
    const port = upstreamPort();
    if (!port || !/^\/ws(?:\?|$)/.test(request.url)) {
      socket.end('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      return;
    }
    const incoming = upstreamHeaders(request, port);
    const headers = Object.fromEntries(['host', 'origin', 'cookie', 'user-agent']
      .filter((key) => incoming[key]).map((key) => [key, incoming[key]]));
    const above = new WebSocket(`ws://127.0.0.1:${port}${request.url}`, { headers, handshakeTimeout: 5000 });
    peers.add(above);
    above.on('close', () => peers.delete(above));
    socket.on('close', () => { if (above.readyState === WebSocket.CONNECTING) above.terminate(); });
    let authorized = false;
    above.once('unexpected-response', (_, response) => {
      response.resume();
      socket.end(`HTTP/1.1 ${response.statusCode} ${http.STATUS_CODES[response.statusCode]}\r\nConnection: close\r\n\r\n`);
      above.terminate();
    });
    above.on('error', () => {
      if (!authorized && !socket.destroyed && !socket.writableEnded) {
        socket.end('HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n');
      }
    });
    above.once('open', () => {
      if (socket.destroyed) {
        above.close();
        return;
      }
      authorized = true;
      upgraded.handleUpgrade(request, socket, head, (below) => {
        peers.add(below);
        below.on('error', () => above.terminate());
        below.once('close', () => {
          peers.delete(below);
          above.close();
        });
        const connection = {};
        above.on('message', (body, binary) => {
          if (below.readyState !== WebSocket.OPEN) return;
          if (!binary && (interceptReply || transformReply)) {
            const message = JSON.parse(body.toString());
            if (interceptReply?.(message, connection)) {
              below.terminate();
              return;
            }
            const transformed = transformReply?.(message);
            if (transformed) {
              below.send(JSON.stringify(transformed));
              return;
            }
          }
          below.send(body, { binary });
        });
        above.once('close', (code, reason) => {
          if (code === 1006) below.terminate();
          else below.close(code, reason);
        });
        below.on('message', (body, binary) => {
          let injected;
          if (!binary) {
            try {
              const call = JSON.parse(body.toString());
              const interception = interceptCall?.(call, connection);
              if (interception === true) {
                below.terminate();
                return;
              }
              if (interception) {
                below.send(JSON.stringify(interception));
                return;
              }
              injected = controller?.take(surface, call);
            }
            catch { /* Forward malformed payloads for real protocol handling. */ }
          }
          if (injected) below.send(JSON.stringify(injected));
          else if (above.readyState === WebSocket.OPEN) above.send(body, { binary });
        });
      });
    });
  });
  return {
    server,
    close() {
      for (const peer of peers) peer.terminate();
      server.closeAllConnections();
      server.close();
    },
  };
}
