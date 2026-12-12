import assert from 'node:assert/strict';
import { once } from 'node:events';
import test from 'node:test';
import { WebSocketServer } from 'ws';
import path from 'node:path';
import { realpathSync } from 'node:fs';
import { nativeCommand, startRealCore } from './real_core.mjs';

test('foreign core receives only a read-only identity check', async () => {
  const foreign = new WebSocketServer({ host: '127.0.0.1', port: 0 });
  await once(foreign, 'listening');
  const methods = [];
  foreign.on('connection', ws => ws.on('message', data => {
    const request = JSON.parse(data);
    methods.push(request.method);
    ws.send(JSON.stringify({
      jsonrpc: '2.0', id: request.id,
      result: {
        ok: true, service: 'alias-agent-headless-core', protocolVersion: 1,
        profile: 'test', launchId: 'another-launch',
      },
    }));
  }));
  try {
    const url = 'http://127.0.0.1:' + foreign.address().port;
    const child = [
      '-e', 'console.log("URL: " + process.argv[1]); setInterval(() => {}, 1000);',
      '--', url,
    ];
    await assert.rejects(startRealCore({
      tempPrefix: 'aliasagent-identity-mismatch-',
      coreCommand: { executable: process.execPath, args: child },
    }), /核心身份验证失败/);
    assert.deepEqual(methods, ['core.ping']);
  } finally {
    await new Promise(resolve => foreign.close(resolve));
  }
});

test('source command uses the same native binary for host and worker unless explicitly paired', () => {
  const executable = realpathSync.native(process.execPath);
  const command = nativeCommand(executable);
  assert.equal(command.executable, executable);
  assert.deepEqual(command.args, ['--worker', executable, '--worker-arg=--native-worker']);
  assert.equal(command.webRoot, path.join(command.programRoot, 'web', 'dist'));
  const fixture = realpathSync.native(import.meta.filename);
  assert.deepEqual(nativeCommand(executable, fixture).args,
    ['--worker', fixture, '--worker-arg=--native-worker']);
});
