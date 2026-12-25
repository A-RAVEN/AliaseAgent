import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { selection, groupRun, closeServers, artifact } from './group_run.mjs';
const create = (env = {}) => groupRun(selection(env, 'dist', false), () => {});
const ok = async () => {};
const broken = async () => { throw Error('original failure'); };

test('full preflight blocks every override even before build', () => {
  for (const key of ['GROUP_TEST_FILTER', 'GROUP_TEST_DIST', 'GROUP_DEFAULT', 'CHAT_OPS_DIST']) {
    const env = { [key]: 'x' };
    assert.throws(() => selection(env, 'dist', true), new RegExp(key));
    assert.equal(create(env).state.mode, 'targeted');
  }
});
for (const [filter, selected, code] of [[undefined,2,0],['B',1,0],['Z',0,1]]) {
  test('selection ' + filter, async () => {
    const t = create(filter ? { GROUP_TEST_FILTER: filter } : {});
    await t.run('A', ok); await t.run('B', ok);
    t.complete();
    assert.equal(await t.finish({}), code);
    const s = t.state;
    assert.deepEqual([s.discovered,s.executed,s.skipped,s.completed], [2,selected,2-selected,selected]);
    assert.equal(s.productAcceptance, false);
  });
}
for (const keep of ['0','1']) for (const success of [true,false]) {
  test('stop after completion keep=' + keep + ' success=' + success, async () => {
    const t = create({ GROUP_KEEP: keep });
    await t.run('one', success ? ok : broken); t.complete();
    let cleaned = 0;
    const pending = t.finish({ server: async () => { await ok(); cleaned++; } }, keep === '1');
    assert.equal(await pending, success ? 0 : 1);
    assert.equal(await t.finish({}), success ? 0 : 1);
    assert.equal(cleaned, 1);
    if (!success) assert.match(t.state.stages[0].reason, /original failure/);
  });
}
test('interrupted discovery and stage or cleanup failure fail closed', async () => {
  const t = create();
  await t.run('one', ok);
  assert.equal(await t.finish({}, true), 130);
  assert.equal(t.state.discoveryComplete, false);
  const u = create();
  u.fail('launch', Error('startup'));
  assert.equal(await u.finish({}), 1);
  const v = create();
  await v.run('one', broken); v.complete();
  assert.equal(await v.finish({ browser: broken, server: broken }), 1);
  assert.deepEqual(v.state.stages.map(s => s.stage), ['one', 'browser', 'server']);
});

test('standalone has no build receipt and both close callbacks must settle', async () => {
  const t = create({ GROUP_KEEP: '1' });
  assert.equal(t.state.mode, 'standalone');
  await t.run('one', ok);
  t.complete();
  let waited = false;
  const server = { close: cb => setImmediate(() => { waited = true; cb(); }) };
  const socket = { close: cb => cb(Error('socket close failed')) };
  assert.equal(await t.finish({ server: () => closeServers([], socket, server) }, true), 1);
  assert.equal(waited, true);
  assert.match(t.state.stages[0].reason, /socket close failed/);
});

test('later builds cannot change served bytes under the original digest', t => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'group-run-')));
  const file = path.join(root, 'app.js');
  t.after(() => { fs.unlinkSync(file); fs.rmdirSync(root); });
  fs.writeFileSync(file, 'alpha');
  const original = artifact(root);
  fs.writeFileSync(file, 'bravo');
  assert.notEqual(original.sha256, artifact(root).sha256);
  assert.equal(original.read(file).toString(), 'alpha');
  assert.equal(original.read(path.join(root, '..', 'app.js')), undefined);
});
