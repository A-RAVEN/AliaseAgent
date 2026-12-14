import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { inTransaction, insertMessageRow, openTempDb, Rpc, waitFor } from './real_core.mjs';

const tempPrefix = 'aliasagent-core-compaction-';
const foldedMarker = 'COMPAT_FOLDED_RAW_HISTORY';
const foldedText = foldedMarker + ' 旧任务记录。'.repeat(450);
const members = [
  { name: '兼容甲', pending: 'COMPAT_PENDING_ALPHA', private: 'COMPAT_PRIVATE_ALPHA', trigger: 'COMPAT_RESUME_ALPHA' },
  { name: '兼容乙', pending: 'COMPAT_PENDING_BETA', private: 'COMPAT_PRIVATE_BETA', trigger: 'COMPAT_RESUME_BETA' },
];

async function seedHistory(dbPath, groupId, memberIds) {
  const db = await openTempDb(dbPath);
  try {
    inTransaction(db, () => {
      const summary = db.prepare(`
        INSERT INTO summary_nodes (
          session_id, member_id, level, start_seq, end_seq, node_type,
          summary_json, token_cost, summary_prompt_version, model,
          covered_min_seq, covered_max_seq, source_proof
        ) VALUES (?, ?, 1, 1, 1, 'summary', ?, 60, 1, 'e2e-model', 1, 1, ?)
      `);
      insertMessageRow(db, {
        id: 'compat-folded-history', seq: 1, sessionId: groupId, role: 'user', content: foldedText,
      });
      // Scope proofs are computed over each member's projected source rows.
      // Both members see this public user row unchanged.
      const proof = createHash('sha256').update(JSON.stringify([
        [1, 'user', null, null, foldedText, null, null, [], []],
      ])).digest('hex');
      for (const [index, member] of members.entries()) {
        summary.run(groupId, memberIds[index], JSON.stringify({
          role: 'user', content: [{ type: 'text', text: `${member.name}尚未完成 ${member.pending}。` }],
        }), proof);
        insertMessageRow(db, {
          id: `compat-public-bridge-${index}`, seq: index * 2 + 2, sessionId: groupId,
          role: 'user', content: `继续保留第 ${index + 1} 次认领的工作记录。` + ' 例行跟进。'.repeat(120),
        });
        insertMessageRow(db, {
          id: `compat-private-${index}`, seq: index * 2 + 3, sessionId: groupId,
          role: 'assistant', author: memberIds[index], visibility: 'private-to-author', content: member.private,
        });
      }
    });
  } finally {
    db.close();
  }
}

function reply(response, text) {
  response.writeHead(200, { 'Content-Type': 'text/event-stream' });
  const event = data => response.write(`data: ${JSON.stringify(data)}\n\n`);
  event({ type: 'message_start', message: { usage: { input_tokens: 50, output_tokens: 0 } } });
  event({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
  event({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text } });
  event({ type: 'content_block_stop', index: 0 });
  event({ type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 5 } });
  event({ type: 'message_stop' });
  response.end();
}

function checkProjection(input, member, other, label) {
  assert.ok(JSON.stringify(input.system).includes(`你就是「${member.name}」本人`), `${label} lacks member identity`);
  const messages = JSON.stringify(input.messages);
  for (const marker of [member.pending, member.private, member.trigger]) {
    assert.ok(messages.includes(marker), `${label} lacks ${marker}`);
  }
  for (const marker of [other.pending, other.private, foldedMarker]) {
    assert.ok(!messages.includes(marker), `${label} exposed ${marker}`);
  }
}

export async function runCompactionCompatibility({ startCore }) {
  const requests = new Map();
  let gatewayError;
  const gateway = http.createServer(async (request, response) => {
    try {
      let body = '';
      for await (const chunk of request) body += chunk;
      const input = JSON.parse(body);
      const latest = JSON.stringify(input.messages.at(-1));
      const member = members.find(candidate => latest.includes(candidate.trigger));
      assert.ok(member, 'Unexpected compaction fixture model request');
      assert.ok(!requests.has(member.trigger), 'Duplicate compaction fixture model request');
      checkProjection(input, member, members.find(candidate => candidate !== member), 'Gateway input');
      requests.set(member.trigger, input);
      reply(response, `ACK ${member.trigger}`);
    } catch (error) {
      gatewayError ??= error;
      response.writeHead(500).end();
    }
  });
  await new Promise((resolve, reject) => {
    gateway.once('error', reject);
    gateway.listen(0, '127.0.0.1', resolve);
  });

  let core;
  let rpc;
  let restartRoot;
  try {
    core = await startCore({
      tempPrefix,
      providerBaseUrl: `http://127.0.0.1:${gateway.address().port}`,
      prepareConfig(configPath) {
        const config = JSON.parse(readFileSync(configPath, 'utf8'));
        config.agent_types.general.max_context_tokens = 12500;
        config.agent_types.general.compaction_threshold_percent = 2;
        writeFileSync(configPath, JSON.stringify(config));
      },
    });
    rpc = await Rpc.connect(core.wsUrl);
    const { group } = await rpc.request('group.create', { owner: {name:members[0].name, templateName:'general'},
      title: '压缩历史兼容验收', reactionsEnabled: false, parallelEnabled: false,
    });
    const memberIds = [group.ownerMemberId];
    for (const { name } of members.slice(1)) {
      const { member } = await rpc.request('group.member.add', { groupId: group.id, name, templateName: 'general' });
      memberIds.push(member.id);
    }
    const dbPath = core.dbPath;
    restartRoot = core.tempRoot;
    rpc.close();
    rpc = undefined;
    await core.stop({ keepData: true });
    core = undefined;

    // Populate a historical profile while the candidate does not hold SQLite open.
    await seedHistory(dbPath, group.id, memberIds);
    core = await startCore({ tempPrefix, restartRoot });
    rpc = await Rpc.connect(core.wsUrl);

    for (const [index, member] of members.entries()) {
      const memberId = memberIds[index];
      const receipt = await rpc.request('group.send', { groupId: group.id, speaker: memberId, text: member.trigger });
      assert.equal(receipt.status, 'started');
      await waitFor(async () => {
        if (gatewayError) throw gatewayError;
        const chain = await rpc.request('group.chain', { groupId: group.id });
        if (chain.status === 'running') return false;
        assert.equal(chain.status, 'completed', `Compaction turn ended as ${chain.status}`);
        assert.ok(requests.has(member.trigger), 'Compaction turn did not reach the gateway');
        return true;
      }, `Compaction turn for ${member.name}`, 30000);
      const { snapshot } = await rpc.request('group.view', { groupId: group.id, memberId });
      assert.ok(snapshot, 'Group view did not retain the member snapshot');
      checkProjection(snapshot, member, members[1 - index], 'Group view');
    }
    return { memberViews: members.length, gatewayRequests: requests.size };
  } finally {
    rpc?.close();
    try {
      if (core) await core.stop();
      else if (restartRoot) rmSync(restartRoot, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } finally {
      await new Promise((resolve, reject) => gateway.close(error => error ? reject(error) : resolve()));
    }
  }
}
