// Shared by the package preflight, group runner and its browser-free checker tests.
import path from 'node:path';
import fs from 'node:fs';
import { createHash } from 'node:crypto';

export function artifact(dist) {
  const real = fs.realpathSync(dist);
  const snapshot = new Map();
  if (real !== path.resolve(dist)) throw Error('检查目录指向其他位置 ' + real);
  const hash = createHash('sha256');
  function scan(dir) {
    for (const name of fs.readdirSync(dir).sort()) {
      const file = path.join(dir, name);
      const stat = fs.lstatSync(file);
      if (stat.isSymbolicLink()) throw Error('检查目录含链接 ' + file);
      if (stat.isDirectory()) scan(file);
      else {
        const bytes = fs.readFileSync(file);
        hash.update(JSON.stringify([path.relative(dist, file), bytes.length])).update(bytes);
        snapshot.set(file, bytes);
      }
    }
  }
  scan(real);
  return { real, sha256: hash.digest('hex'), read: file => snapshot.get(file) };
}

export async function closeServers(sockets, ...servers) {
  for (const socket of sockets) socket.terminate();
  const results = await Promise.allSettled(servers.map(server => new Promise((resolve, reject) => {
    server.close(error => error ? reject(error) : resolve());
  })));
  const errors = results.filter(r => r.status === 'rejected').map(r => r.reason);
  if (errors.length) throw new AggregateError(errors, errors.map(String).join(', '));
}

export function selection(env, dist, full) {
  const overrides = ['GROUP_TEST_DIST', 'GROUP_TEST_FILTER', 'GROUP_DEFAULT', 'CHAT_OPS_DIST']
    .filter(key => env[key] !== undefined);
  if (full && overrides.length) throw Error('全量检查不允许覆盖 ' + overrides.join(', '));
  return {
    source: 'web-fixture', productAcceptance: false,
    mode: overrides.length ? 'targeted' : full ? 'full' : 'standalone', overrides,
    dist: path.resolve(env.GROUP_TEST_DIST ?? dist),
    filter: env.GROUP_TEST_FILTER || '', keep: env.GROUP_KEEP === '1',
  };
}

export function groupRun(options, log = console.log) {
  const state = { ...options, discovered: 0, selected: 0, skipped: 0, executed: 0,
    completed: 0, failures: 0, stages: [], discoveryComplete: false, interrupted: false };
  let finishPromise;
  function fail(stage, error) {
    const reason = String(error?.stack ?? error);
    state.stages.push({ stage, reason });
    log('[FAIL] ' + stage + ' ' + reason);
  }
  async function run(name, fn) {
    if (finishPromise || state.interrupted) throw Error('执行已中断');
    state.discovered++;
    if (!name.includes(options.filter)) { state.skipped++; return; }
    state.selected++;
    const start = Date.now();
    state.executed++;
    try {
      await fn();
      log('[PASS] ' + name + ' ' + (Date.now() - start) + 'ms');
    } catch (e) {
      state.failures++;
      fail(name, e);
    } finally {
      state.completed++;
    }
  }
  function complete() {
    if (state.interrupted) return;
    state.discoveryComplete = true;
    if (state.selected === 0) fail('selection', '没有命中任何用例');
  }
  function finish(cleanup, signal) {
    if (signal && !state.discoveryComplete) state.interrupted = true;
    return finishPromise ??= (async () => {
      for (const [stage, fn] of Object.entries(cleanup)) {
        try { await fn(); } catch (e) { fail(stage, e); }
      }
      const code = state.interrupted ? 130 :
        !state.discoveryComplete || !state.selected || state.completed !== state.selected ||
        state.stages.length || state.failures ? 1 : 0;
      state.exitCode = code;
      log('[群视图夹具] ' + JSON.stringify(state));
      return code;
    })();
  }
  return { run, state, complete, fail, finish };
}
