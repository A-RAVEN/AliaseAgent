import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { gatewayAcceptance } from './edit_heartbeat_stage2_gateway.mjs';
import { sendFixtureChat } from './provider_catalog_chat.mjs';
import { startRealCore, waitFor } from './real_core.mjs';

const [program, option] = process.argv.slice(2);
const mode = option?.split('=', 1)[0];
assert(program && process.argv.length <= 4 &&
  (!option || option === '--preflight' || ['--readback', '--continue'].some(flag => option.startsWith(flag + '='))),
  'node web/e2e/stage3_group_overlap.mjs <isolated-release-dir> [--preflight | --readback=<test-root> | --continue=<test-root>]');
const programRoot = fs.realpathSync.native(program);
const manifestPath = path.join(programRoot, 'release-manifest.json');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
const digest = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
function artifact(key, expected) {
  if (key) assert.equal(manifest[key], expected);
  const file = path.resolve(programRoot, expected);
  assert.equal(fs.realpathSync.native(file).toLowerCase(), file.toLowerCase());
  assert(manifest.files.some(entry => entry.path === expected &&
    entry.sha256.toLowerCase() === digest(file)), 'Manifest artifact hash mismatch');
  return file;
}
assert.equal(manifest.transport, 'rust');
const host = artifact('host', 'core/aliasagent-core.exe');
const vm = artifact('runtime', 'core/dartvm.exe');
const kernel = artifact('core', 'core/alias_agent_core.dill');
const cli = artifact('cli', 'aliasagent.exe');
artifact(null, 'web/dist/index.html');
const sidecar = artifact(null, 'native/sidecar.dll');
const build = { manifestSha256: digest(manifestPath), hostSha256: digest(host),
  workerSha256: digest(kernel), cliSha256: digest(cli), sidecarSha256: digest(sidecar) };
const { call: cliCall } = gatewayAcceptance(cli, programRoot);
if (option === '--preflight') {
  console.log(JSON.stringify({ stage3GroupOverlapPreflight: true, version: manifest.version, ...build }));
  process.exit(0);
}

const prefix = 'stage3-group-overlap-';
const marker = /(?:^|\s)host_group_orchestration=v1 group_dispatch\s*$/gm;
const fields = ['steps', 'routingDecisions', 'publicMessages', 'toolSummaries'];
const ownerName = '隔离群主';
const reviewerName = '复核成员';
const dutyName = '值班成员';
const names = { A: reviewerName, B: dutyName };
const files = { A: 'stage3-alpha.txt', B: 'stage3-bravo.txt' };
const privateText = { A: 'STAGE3_PRIVATE_ALPHA', B: 'STAGE3_PRIVATE_BRAVO' };
const delivery = stage => 'STAGE3_PUBLIC_' + stage;
const releaseA = Promise.withResolvers();
const releaseInitialDuty = Promise.withResolvers();
const releaseRetry = Promise.withResolvers();
const reads = { A: 0, B: 0, C: 0, D: 0 };
const modelStarts = { A: 0, B: 0, C: 0, D: 0 };
const reviewerStarts = { C: 0, D: 0 };
const chosen = new Set();
const review = { filename: 'stage3-charlie.txt', expectedText: 'STAGE3_PRIVATE_CHARLIE',
  onRead: tag => { reads[tag.endsWith('-d') ? 'D' : 'C']++; } };
const isTerminal = task => ['completed', 'superseded', 'failed', 'cancelled', 'interrupted'].includes(task.status);
let core, state, checkpointPath, phase = 'preflight', fixtureFailed = false, providerCalls = 0, dispatchBase = 0;
let retryStartCount;
let provider;
const rpc = (method, params) => cliCall(core, method, params);

function checkpoint(label) {
  phase = label;
  state.phase = label;
  state.localRustDispatchCount = localDispatchCount();
  state.rustDispatchCount = dispatchBase + state.localRustDispatchCount;
  const pending = checkpointPath + '.tmp';
  fs.writeFileSync(pending, JSON.stringify(state, null, 2));
  fs.renameSync(pending, checkpointPath);
}

function localDispatchCount() {
  return [...fs.readFileSync(core.logPath, 'utf8').matchAll(marker)].length;
}

function stageFor(turn) {
  for (const stage of ['A', 'B', 'C', 'D']) {
    if (turn.input.includes(state.turns[stage].text)) return stage;
  }
}

function scenarioReply(turn, tools) {
  const stage = stageFor(turn);
  if (!stage || stage === 'C' || stage === 'D') return undefined;
  if (tools.has('group_route')) {
    const replyTriggered = Object.keys(names).some(key =>
      turn.projected.some(text => text.startsWith(names[key] + ' 说：' + delivery(key))));
    if (replyTriggered) return {name: 'group_route', input: {pass: true, message: '', members: []}};
    const shouldRoute = !chosen.has(stage);
    chosen.add(stage);
    if (shouldRoute) assert.equal(turn.actor, ownerName);
    return {name: 'group_route', input: {pass: true, message: '',
      members: shouldRoute ? [names[stage]] : []}};
  }
  if (!tools.has('group_react')) return undefined;
  assert.equal(turn.actor, names[stage]);
  const other = stage === 'A' ? 'B' : 'A';
  const continuation = JSON.stringify(turn.toolResults);
  assert(!continuation.includes(privateText[other]), 'Another member private tool result reached this model');
  if (!turn.toolCalls.some(call => call.name === 'read_file')) {
    assert(tools.has('read_file'));
    reads[stage]++;
    return {name: 'read_file', input: {path: files[stage]}};
  }
  assert(continuation.includes(privateText[stage]), 'Tool result did not reach its owning model');
  return {name: 'group_react', input: {pass: false, message: delivery(stage)}};
}

async function beforeReply(turn, tools) {
  const stage = stageFor(turn);
  if (!stage || !tools.has('group_react')) return;
  if (turn.actor === (names[stage] ?? dutyName)) modelStarts[stage]++;
  if ((stage === 'C' || stage === 'D') && turn.actor === reviewerName) reviewerStarts[stage]++;
  if (stage === 'A' && modelStarts.A === 1) await releaseA.promise;
  if (stage === 'C' && turn.actor === dutyName && modelStarts.C === 1) await releaseInitialDuty.promise;
  if (stage === 'C' && turn.actor === dutyName && retryStartCount !== undefined) await releaseRetry.promise;
}

async function listen(server, port = 0) {
  return await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => {
      server.off('error', reject);
      resolve(server.address().port);
    });
  });
}

function makeProvider(toolsAllowed) {
  return http.createServer(async (request, response) => {
    if (request.method !== 'POST' || request.url !== '/v1/messages') {
      response.writeHead(404).end();
      return;
    }
    providerCalls++;
    if (!toolsAllowed) {
      response.writeHead(503).end();
      return;
    }
    try {
      await sendFixtureChat(request, response, 'e2e-model', { groupReview: review,
        groupScenario: { reply: scenarioReply, beforeReply } });
    } catch {
      fixtureFailed = true;
      response.destroy();
    }
  });
}

const taskKey = stage => ({groupId: state.groupId, clientSendId: state.turns[stage].clientSendId});
function firstPage(stage) {
  return rpc('group.task.get', {...taskKey(stage), pageSize: 1});
}
async function task(stage) {
  const entries = Object.fromEntries(fields.map(field => [field, []]));
  let cursor;
  for (let pages = 1; pages <= 256; pages++) {
    const page = await rpc('group.task.get', {...taskKey(stage), pageSize: 2,
      ...(cursor !== undefined && {cursor})});
    assert.equal(page.clientSendId, state.turns[stage].clientSendId);
    if (state.turns[stage].triggerSeq) assert.equal(page.userSeq, state.turns[stage].triggerSeq);
    for (const key of fields) entries[key].push(...page[key]);
    if (page.nextCursor == null) return {...page, ...entries, pages};
    assert(Number.isInteger(page.nextCursor) && page.nextCursor > (cursor ?? 0));
    cursor = page.nextCursor;
  }
  assert.fail('Task cursor limit exceeded');
}
const history = () => rpc('message.query', {sessionId: state.groupId, pageSize: 100});
async function send(stage) {
  const turn = state.turns[stage];
  turn.attempted = true;
  checkpoint(stage + '-sending');
  const result = await rpc('group.send', {...taskKey(stage), text: turn.text});
  assert.equal(result.status, 'started');
  assert(Number.isInteger(result.triggerSeq));
  turn.triggerSeq = result.triggerSeq;
  checkpoint(stage + '-accepted');
  return result;
}
function verifyRoute(record, stage, selectedMemberIds) {
  const turn = state.turns[stage];
  const route = record.routingDecisions.find(item => item.triggerSeq === turn.triggerSeq &&
    item.selectedMemberIds?.length);
  assert(route, 'Missing owner route for original trigger');
  assert.equal(route.ownerMemberId, state.members.owner);
  assert.equal(route.fallback, false);
  assert.deepEqual(route.selectedMemberIds, selectedMemberIds);
}
function verifyOverlapTask(record, stage, messages) {
  const turn = state.turns[stage];
  const memberId = state.members[stage];
  assert.equal(record.status, 'completed');
  assert.equal(record.evidenceCompleteness, 'complete');
  assert.equal(record.receipt.status, 'completed');
  assert.equal(record.receipt.userSeq, turn.triggerSeq);
  assert(record.pages > 1, 'Fixture did not exercise pagination');
  verifyRoute(record, stage, [memberId]);
  const tools = record.toolSummaries.filter(item => item.toolName === 'read_file');
  assert.equal(tools.length, 1);
  assert.equal(tools[0].memberId, memberId);
  assert.equal(tools[0].status, 'done');
  assert(tools[0].callId);
  const replies = record.publicMessages.filter(message => message.role === 'assistant');
  assert.equal(replies.length, 1);
  const reply = replies[0];
  assert.equal(reply.author, memberId);
  assert.equal(reply.visibility, 'public');
  assert.equal(reply.content, delivery(stage));
  assert(record.steps.some(step => step.memberId === memberId && step.publicSeq === reply.seq));
  assert.equal(messages.filter(row => row.role === 'user' && row.content === turn.text).length, 1);
  assert.equal(messages.filter(row => row.seq === reply.seq && row.content === reply.content).length, 1);
  assert(!messages.some(row => row.visibility === 'public' && JSON.stringify(row).includes(privateText[stage])));
  // The operator activity ID and provider tool-call ID are deliberately distinct.
  const matchesActivity = tool => tool.runId === tools[0].runId && tool.startOrder === tools[0].order;
  const toolRow = messages.find(row => row.author === memberId && row.visibility === 'private-to-author' &&
    row.toolCalls?.some(matchesActivity));
  const ownTool = toolRow?.toolCalls.find(matchesActivity);
  assert(ownTool && JSON.stringify(ownTool).includes(privateText[stage]), 'Owner tool evidence is missing');
  return {stage, status: record.status, userSeq: turn.triggerSeq, publicSeq: reply.seq, pages: record.pages};
}

async function reservePort() {
  const listener = net.createServer();
  const port = await listen(listener);
  await new Promise((resolve, reject) => listener.close(error => error ? reject(error) : resolve()));
  return port;
}
async function start(providerPort, restartRoot) {
  core = await startRealCore({
    tempPrefix: prefix, retainOnFailure: true, restartRoot,
    providerBaseUrl: 'http://127.0.0.1:' + providerPort,
    coreCommand: {
      executable: host, args: ['--worker', vm, '--worker-arg=--no-dds', '--worker-arg=' + kernel],
      programRoot, webRoot: path.join(programRoot, 'web', 'dist'), port: await reservePort(),
    },
    prepareConfig(configFile) {
      const config = JSON.parse(fs.readFileSync(configFile, 'utf8'));
      config.agent_types.general.tools = ['read_file'];
      config.core.health = {vm_service: false};
      fs.writeFileSync(configFile, JSON.stringify(config));
    },
  });
}

async function overlap() {
  await send('A');
  await waitFor(() => modelStarts.A === 1 || fixtureFailed, 'model A entered gated SSE', 35000);
  assert(!fixtureFailed);
  checkpoint('A-member-in-flight');
  await send('B');
  assert(state.turns.A.triggerSeq < state.turns.B.triggerSeq);
  const held = await task('A');
  assert(!isTerminal(held) && held.publicMessages.length === 0, 'A published before B was accepted');
  assert.equal(modelStarts.B, 0, 'B bypassed the in-flight owner batch');
  checkpoint('B-accepted-before-A-delivery');
  releaseA.resolve();
  await waitFor(() => modelStarts.B > 0 || fixtureFailed, 'model B started after the owner batch', 35000);
  assert(!fixtureFailed);
  await Promise.all(['A', 'B'].map(async stage => {
    await waitFor(async () => isTerminal(await firstPage(stage)) || fixtureFailed, 'overlap task terminal', 35000);
    assert(!fixtureFailed);
  }));
  await verifyDurableOverlap();
  await Promise.all(['A', 'B'].map(async stage => {
    const view = await rpc('group.view', {groupId: state.groupId, memberId: state.members[stage]});
    assert(view.snapshot, 'No actual member context snapshot');
    assert(!JSON.stringify(view.snapshot).includes(privateText[stage === 'A' ? 'B' : 'A']));
  }));
  state.originalLiveSnapshotsVerified = true;
  checkpoint('overlap-verified');
}

async function verifyDurableOverlap() {
  const [{messages}, firstTask, secondTask] = await Promise.all([history(), task('A'), task('B')]);
  state.overlap = [
    verifyOverlapTask(firstTask, 'A', messages),
    verifyOverlapTask(secondTask, 'B', messages),
  ];
  if (mode !== '--continue') assert.deepEqual([reads.A, reads.B], [1, 1]);
}

async function waitForPause(stage) {
  let paused;
  await waitFor(async () => {
    const chain = await rpc('group.chain', {groupId: state.groupId});
    paused = chain.triggerSeq >= state.turns[stage].triggerSeq && chain.steps.find(step =>
      step.memberId === state.members.B && step.canRetry && step.canEnd);
    return paused && ['failed', 'completed'].includes(chain.status);
  }, 'Member has an actual retryable correction pause', 45000);
  const correction = {groupId: state.groupId, stepId: paused.stepId, attemptId: paused.attemptId};
  assert(correction.stepId && correction.attemptId);
  state.turns[stage].correction = correction;
  return correction;
}

async function retry() {
  await send('C');
  await waitFor(async () => {
    if (fixtureFailed) return true;
    if (modelStarts.C !== 1 || reviewerStarts.C === 0) return false;
    const chain = await rpc('group.chain', {groupId: state.groupId});
    return chain.steps.some(step => step.memberId === state.members.A && step.status === 'replied' &&
      Number.isInteger(step.publicSeq));
  }, 'C reviewer published while the parallel duty response was held', 45000);
  assert(!fixtureFailed);
  const overlapProof = await task('C');
  assert(!isTerminal(overlapProof) && modelStarts.C === 1);
  assert.equal(overlapProof.publicMessages.filter(row => row.author === state.members.A).length, 1);
  assert.equal(overlapProof.publicMessages.filter(row => row.author === state.members.B).length, 0);
  state.parallelPartial = {reviewerStarted: true, dutyStarted: true, reviewerPublishedDuringDuty: true};
  checkpoint('C-both-parallel-members-started-reviewer-published');
  releaseInitialDuty.resolve();
  const correction = await waitForPause('C');
  const before = await task('C');
  verifyRoute(before, 'C', [state.members.A, state.members.B]);
  const firstReply = before.publicMessages.filter(row => row.author === state.members.A);
  assert.equal(firstReply.length, 1);
  assert.equal(before.publicMessages.filter(row => row.author === state.members.B).length, 0);
  assert.equal(reads.C, 1);
  const dutyBefore = modelStarts.C;
  const reviewerBefore = reviewerStarts.C;
  retryStartCount = dutyBefore;
  checkpoint('C-paused-before-competing-retry');
  await Promise.all([rpc('group.step.retry', correction), rpc('group.step.retry', correction)]);
  await waitFor(() => modelStarts.C > retryStartCount || fixtureFailed, 'C retry SSE entered the gated response', 35000);
  assert(!fixtureFailed);
  assert.equal(modelStarts.C, retryStartCount + 1);
  checkpoint('C-competing-retries-returned-with-one-model-in-flight');
  releaseRetry.resolve();
  await waitFor(async () => {
    const chain = await rpc('group.chain', {groupId: state.groupId});
    return chain.status === 'completed' &&
      chain.steps.some(step => step.memberId === state.members.B && step.status === 'replied');
  }, 'C correction completed', 45000);
  await rpc('group.step.retry', correction);
  const replay = await rpc('group.send', {...taskKey('C'), text: state.turns.C.text});
  assert.equal(replay.triggerSeq, state.turns.C.triggerSeq);
  const record = await task('C');
  assert.equal(record.status, 'completed');
  assert.equal(record.receipt.userSeq, before.receipt.userSeq);
  assert.equal(record.receipt.clientSendId, before.receipt.clientSendId);
  assert.deepEqual(record.publicMessages.filter(row => row.author === state.members.A), firstReply);
  assert.equal(record.publicMessages.filter(row => row.author === state.members.B).length, 1);
  assert.equal(record.toolSummaries.filter(tool => tool.toolName === 'read_file' &&
    tool.memberId === state.members.A && tool.status === 'done').length, 1);
  assert.equal(reads.C, 1);
  assert.equal(modelStarts.C - dutyBefore, 1);
  assert.equal(reviewerStarts.C - reviewerBefore, 0);
  const {messages} = await history();
  assert.equal(messages.filter(row => row.role === 'user' && row.content === state.turns.C.text).length, 1);
  const [reviewerView, dutyView] = await Promise.all(['A', 'B'].map(stage =>
    rpc('group.view', {groupId: state.groupId, memberId: state.members[stage]})));
  assert(reviewerView.snapshot && dutyView.snapshot, 'Missing live member snapshots after C');
  assert(!JSON.stringify(dutyView.snapshot).includes(review.expectedText), 'Reviewer private result leaked to duty member');
  state.retry = {userSeq: record.userSeq, reviewerReads: reads.C, reviewerStartsAfterRetry: 0,
    dutyStartsAfterRetry: modelStarts.C - dutyBefore, liveMemberVisibilityVerified: true,
    publicSeqs: record.publicMessages.map(row => row.seq), pages: record.pages};
  checkpoint('retry-verified');
}

async function staleAfterRevision() {
  await rpc('group.update', {groupId: state.groupId, parallelEnabled: false});
  await send('D');
  const correction = await waitForPause('D');
  const before = await task('D');
  const dutyBefore = modelStarts.D;
  checkpoint('D-paused-before-member-revision');
  const { member } = await rpc('group.member.update', {
    groupId: state.groupId, memberId: state.members.B, overrides: {systemPromptAppend: 'Stage 3 revised assignment'},
  });
  assert.equal(member.id, state.members.B);
  await rpc('group.step.retry', correction);
  const saved = await rpc('group.chain', {groupId: state.groupId});
  const stale = saved.steps.find(step => step.stepId === correction.stepId);
  assert(!stale?.canRetry, 'Previous attempt is still claimable after the member revision');
  const after = await task('D');
  assert.equal(after.status, before.status);
  assert.deepEqual(after.publicMessages, before.publicMessages);
  assert.equal(modelStarts.D, dutyBefore);
  assert.equal(reads.D, 1);
  state.revision = {previousAttemptExpired: true, newDutyStarts: 0};
  checkpoint('stale-attempt-verified');
}

async function run() {
  provider = makeProvider(mode !== '--readback');
  if (mode === '--readback' || mode === '--continue') {
    const root = fs.realpathSync.native(option.slice(mode.length + 1));
    const parent = fs.realpathSync.native(process.env.ALIASAGENT_TEST_PARENT ?? os.tmpdir());
    assert.equal(path.dirname(root).toLowerCase(), parent.toLowerCase());
    assert(path.basename(root).startsWith(prefix));
    checkpointPath = path.join(root, 'stage3-checkpoint.json');
    state = JSON.parse(fs.readFileSync(checkpointPath, 'utf8'));
    assert.deepEqual(state.build, build);
    if (mode === '--continue') {
      assert(state.overlap?.length === 2 || (state.phase === 'B-accepted-before-A-delivery' &&
        state.turns.A.attempted && state.turns.B.attempted), 'Continue requires the original gated A and B submissions');
      assert(!state.turns.C.attempted || state.retry, 'C was already submitted; only read back its original ID');
      assert(!state.turns.D.attempted || state.revision, 'D was already submitted; only read back its original ID');
      assert(!state.revision, 'No remaining model task to continue');
    }
    const config = JSON.parse(fs.readFileSync(path.join(root, 'data', 'config.json'), 'utf8'));
    assert.deepEqual(Object.keys(config.providers), ['e2e-provider']);
    assert.equal(config.providers['e2e-provider'].base_url, 'http://127.0.0.1:' + state.providerPort);
    const originalLog = path.join(root, 'core.log');
    const preserved = path.join(root, 'stage3-prior-' + Date.now() + '.log');
    if (fs.existsSync(originalLog)) {
      fs.copyFileSync(originalLog, preserved, fs.constants.COPYFILE_EXCL);
      const oldLocal = [...fs.readFileSync(preserved, 'utf8').matchAll(marker)].length;
      dispatchBase = state.rustDispatchCount +
        Math.max(0, oldLocal - (state.localRustDispatchCount ?? state.rustDispatchCount));
    }
    await listen(provider, state.providerPort);
    await start(state.providerPort, root);
    assert.notEqual(core.launchId, state.launchId);
    const result = {};
    for (const stage of ['A', 'B', 'C', 'D']) {
      if (!state.groupId || !state.turns[stage]?.attempted) continue;
      const record = await task(stage);
      result[stage] = { status: record.status, userSeq: record.userSeq,
        publicSeqs: record.publicMessages.map(row => row.seq), pages: record.pages };
      const saved = state.overlap?.find(item => item.stage === stage);
      if (saved) assert.deepEqual([record.userSeq, result[stage].publicSeqs], [saved.userSeq, [saved.publicSeq]]);
      if (stage === 'C' && state.retry) {
        assert.equal(record.status, 'completed');
        assert.deepEqual(result.C.publicSeqs, state.retry.publicSeqs);
      }
    }
    assert.equal(providerCalls, 0, 'Readback unexpectedly entered the model provider');
    if (mode === '--continue') {
      if (!state.overlap) {
        await verifyDurableOverlap();
        assert.equal(providerCalls, 0, 'Overlap readback unexpectedly called the model');
        checkpoint('overlap-verified-by-same-root-readback');
      }
      if (!state.retry) await retry();
      if (!state.revision) await staleAfterRevision();
      await report();
      return;
    }
    await core.stop({keepData: true, requestShutdown: () => rpc('core.shutdown')});
    assert.equal(core.child.exitCode, 0);
    console.log(JSON.stringify({stage3GroupOverlapReadback: true, checkpoint: state.phase, result, ...build}));
    return;
  }
  const providerPort = await listen(provider);
  await start(providerPort);
  checkpointPath = path.join(core.tempRoot, 'stage3-checkpoint.json');
  const id = randomUUID().slice(0, 12);
  const turns = Object.fromEntries(['A', 'B', 'C', 'D'].map(stage => [
    stage, {clientSendId: randomUUID(), text: 'STAGE3_' + id + '_' + stage},
  ]));
  turns.C.text = '[qa-retry:' + id + '-c] ' + turns.C.text;
  turns.D.text = '[qa-end:' + id + '-d] ' + turns.D.text;
  state = {build, providerPort, turns, launchId: core.launchId};
  checkpoint('isolated-core-started');
  const workspace = path.join(core.configDir, 'stage3-workspace');
  fs.mkdirSync(workspace);
  for (const stage of ['A', 'B']) fs.writeFileSync(path.join(workspace, files[stage]), privateText[stage]);
  fs.writeFileSync(path.join(workspace, review.filename), review.expectedText);
  state.groupId = (await rpc('group.create', {title: 'Stage 3 isolated group', workspace,
    reactionsEnabled: true, parallelEnabled: true})).group.id;
  const add = async name => (await rpc('group.member.add', {
    groupId: state.groupId, name, templateName: 'general',
  })).member.id;
  state.members = {owner: await add(ownerName), A: await add(reviewerName), B: await add(dutyName)};
  await rpc('group.update', {groupId: state.groupId, ownerMemberId: state.members.owner});
  checkpoint('group-ready');
  await overlap();
  await retry();
  await staleAfterRevision();
  await report();
}

async function report() {
  const rustDispatchCount = dispatchBase + localDispatchCount();
  assert(rustDispatchCount >= 4, 'Expected Rust-owned dispatch diagnostics');
  await core.stop({keepData: true, requestShutdown: () => rpc('core.shutdown')});
  assert.equal(core.child.exitCode, 0);
  checkpoint('completed');
  console.log(JSON.stringify({stage3GroupOverlap: true, ...build, rustDispatchCount,
    overlap: state.overlap, originalLiveSnapshotsVerified: state.originalLiveSnapshotsVerified ?? false,
    parallelPartial: state.parallelPartial, retry: state.retry,
    revision: state.revision, testRoot: core.tempRoot}));
}

try {
  await run();
} catch (error) {
  const source = error.stack?.split('\n').find(line => line.includes('stage3_group_overlap.mjs'))?.trim();
  console.error(JSON.stringify({stage3GroupOverlap: false, phase, fixtureFailed, modelStarts, reads,
    testRoot: core?.tempRoot ?? error.testRoot, source}));
  process.exitCode = 1;
} finally {
  releaseA.resolve();
  releaseInitialDuty.resolve();
  releaseRetry.resolve();
  try {
    if (core && core.child.exitCode === null && core.child.signalCode === null) {
      await core.stop({keepData: true, requestShutdown: () => rpc('core.shutdown')});
    }
  } finally {
    provider?.closeAllConnections();
    provider?.close();
  }
}
