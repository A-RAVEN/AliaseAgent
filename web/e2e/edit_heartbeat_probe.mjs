import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { Rpc, startRealCore } from './real_core.mjs';

const args = process.argv.slice(2);
assert.ok(args.length === 0 || args.length === 3,
  'Usage: node web/e2e/edit_heartbeat_probe.mjs [<host.exe> <dartvm.exe> <worker.dill>]');
const [host, vm, worker] = args;

function provider() {
  return http.createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    const previous = body.messages.flatMap(({content}) => Array.isArray(content) ? content : []);
    const observed = previous.some(({tool_use_id}) => tool_use_id === 'read-probe-call');
    const applied = previous.some(({tool_use_id}) => tool_use_id === 'edit-probe-call');
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const event = (type, payload = {}) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...payload })}\n\n`);
    event('message_start', { message: { id: 'edit-probe', role: 'assistant', model: 'fixture-model',
      type: 'message', content: [], usage: { input_tokens: 10, output_tokens: 0 } } });
    event('content_block_start', { index: 0, content_block: applied ?
      { type: 'text', text: '' } : { type: 'tool_use', name: observed ? 'edit_file' : 'read_file', id: observed ? 'edit-probe-call' : 'read-probe-call', input: {} } });
    event('content_block_delta', { index: 0, delta: applied ? { type: 'text_delta', text: 'Probe done' } :
      { type: 'input_json_delta', partial_json: JSON.stringify(observed ? { path: 'probe.txt',
        edits: [{ old_text: 'old-mark', new_text: 'new-mark', replace_all: true }] } : { path: 'probe.txt', limit: 2 }) } });
    event('content_block_stop', { index: 0 });
    event('message_delta', { delta: { stop_reason: applied ? 'end_turn' : 'tool_use' }, usage: { output_tokens: 5 } });
    event('message_stop');
    response.end();
  });
}

function tcp(url) {
  const remote = new URL(url);
  return new Promise((resolve, reject) => {
    const socket = net.connect({ host: remote.hostname, port: Number(remote.port) });
    socket.once('error', reject);
    socket.setTimeout(32000, () => socket.destroy(new Error('TCP timeout')));
    socket.once('connect', () => { socket.destroy(); resolve(); });
  });
}

const elapsed = (start) => Math.round(performance.now() - start);
const wait = (ms) => new Promise(resolve => setTimeout(resolve, ms));
async function sample(label, count, coreCommand) {
  const source = ('old-mark=' + 'x'.repeat(27) + '\n').repeat(count);
  const gateway = provider();
  await new Promise((resolve) => gateway.listen(0, '127.0.0.1', resolve));
  let core, watch, send;
  try {
    core = await startRealCore({ tempPrefix: 'edit-heartbeat-probe-', coreCommand,
      providerBaseUrl: `http://127.0.0.1:${gateway.address().port}`,
      prepareConfig(configPath) {
        const cfg = JSON.parse(fs.readFileSync(configPath));
        cfg.agent_types.general.tools = ['read_file', 'edit_file'];
        fs.writeFileSync(configPath, JSON.stringify(cfg));
      }});
    const file = path.join(core.configDir, 'probe.txt');
    fs.writeFileSync(file, source);
    watch = await Rpc.connect(core.wsUrl);
    send = await Rpc.connect(core.wsUrl);
    const { session } = await send.request('session.create', { title: 'Edit probe', workspace: core.configDir });
    const clientSendId = randomUUID();
    const started = performance.now();
    const hit = Promise.withResolvers();
    watch.socket.on('message', (text) => {
      const obj = JSON.parse(text);
      if (obj.method === 'agent.event' && obj.params?.type === 'tool.call' && JSON.stringify(obj).includes('edit_file')) hit.resolve(elapsed(started));
    });
    const job = send.request('agent.send', { sessionId: session.id, text: 'Make the synthetic replacements', clientSendId }, 180000);
    job.catch(() => {});
    const toolStartMs = await Promise.race([hit.promise, new Promise((_, reject) => {
      const t = setTimeout(() => reject(new Error('No tool-call event')), 20000);
      t.unref();
    })]);
    const measured = performance.now();
    const round = async () => {
      const now = performance.now();
      const existingResult = watch.request('core.ping', {}, 165000).then(() => elapsed(now));
      const netResult = tcp(core.url).then(() => elapsed(now));
      const newResult = (async () => {
        const peer = await Rpc.connect(core.wsUrl, 165000);
        const handshake = elapsed(now);
        try { await peer.request('core.ping', {}, 165000); }
        finally { peer.close(); }
        const totalMs = elapsed(now);
        return { handshake, rpcAfterOpenMs: totalMs - handshake, totalMs };
      })();
      const templateResult = watch.request('template.list', {}, 165000).then(() => elapsed(now));
      const [existingWsPingMs, newTcpMs, newWs, templateListMs] = await Promise.all([
        existingResult, netResult, newResult, templateResult,
      ]);
      const sample = { offsetMs: Math.round(now - measured), existingWsPingMs, newTcpMs, newWs, templateListMs };
      console.log(JSON.stringify({ label, count, sample }));
    };
    const [outcome] = await Promise.all([job, ...[0, 100, 1100, 6100].map(async offset => {
      if (offset) await wait(offset);
      await round();
    })]);
    assert.equal(outcome.status, 'completed');
    const changed = fs.readFileSync(file, 'utf8');
    assert.ok(changed === source.replaceAll('old-mark', 'new-mark'), 'all synthetic lines must be replaced');
    console.log(JSON.stringify({ label, bytes: Buffer.byteLength(source), replacements: count, toolStartMs,
      observedWindowMs: elapsed(started), status: outcome.status }));
  } finally {
    watch?.close();
    send?.close();
    if (core) await core.stop();
    gateway.closeAllConnections();
    gateway.close();
  }
}

const command = host && { executable: path.resolve(host),
  args: ['--worker', path.resolve(vm), `--worker-arg=${path.resolve(worker)}`] };
const label = command ? 'Rust + Dart worker' : 'Dart';
const counts = (process.env.EDIT_TEST_COUNTS ?? '200,6000').split(',').map(Number);
assert.ok(counts.every(count => Number.isInteger(count) && count > 0 && count <= 24000),
  'EDIT_TEST_COUNTS must contain comma-separated integers between 1 and 24000');
for (const count of counts) {
  await sample(label, count, command);
}
