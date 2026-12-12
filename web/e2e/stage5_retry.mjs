// The parent owns the sole desktop process, CLI and checkpoint. This server
// only speaks the model protocol. All product operations use the same CLI.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import http from 'node:http'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

function stream(res, model, id) {
  res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' })
  const event = (type, data = {}) => res.write('data: ' + JSON.stringify({ type, ...data }) + '\n\n')
  event('message_start', { message: {
    id, type: 'message', role: 'assistant', model, content: [], usage: { input_tokens: 50 }
  } })
  function finish(reason) {
    event('content_block_stop', { index: 0 })
    event('message_delta', { delta: { stop_reason: reason }, usage: { output_tokens: 12 } })
    event('message_stop')
    res.end()
  }
  return {
    tool(name, input, call = id) {
      event('content_block_start', { index: 0, content_block: { type: 'tool_use', id: call, name, input: {} } })
      event('content_block_delta', { index: 0, delta: { type: 'input_json_delta', partial_json: JSON.stringify(input) } })
      finish('tool_use')
    },
    text(text) {
      event('content_block_start', { index: 0, content_block: { type: 'text', text: '' } })
      event('content_block_delta', { index: 0, delta: { type: 'text_delta', text } })
      finish('end_turn')
    }
  }
}

export async function retry({ rpc, workspace, step, state, save, capture }) {
  if (state.steps.retryVisible) return
  const { group: groupId, owner, member } = state.steps
  assert(groupId && member && owner && owner !== member)
  assert.equal(path.basename(path.dirname(workspace)), '.aliasagent-dev')
  const original = 'http://127.0.0.1:' + state.providerPort
  const provider = 'e2e-provider'
  const log = state.retryCase ??= {
    groupId, owner, member, tag: randomUUID().slice(0, 8),
    retryId: randomUUID(), endId: randomUUID(), requests: [], listeners: []
  }
  const cfg = await rpc('config.get')
  assert.deepEqual(Object.keys(cfg.providers), [provider])
  assert.equal(cfg.agentTypes.general.provider, provider)
  assert.equal(cfg.providers[provider].baseUrl, original)
  const update = base_url => rpc('config.save', { providers: { [provider]: { base_url } } })
  const first = '竞争重试 ' + log.tag + '，请安排复核员检查验收文件。'
  const second = '结束步骤 ' + log.tag + '，请停止尚未完成的复核。'
  const handoff = '已安排复核员检查，保留这条派工记录。' + log.tag
  const delivered = '复核已完成，原有检查结果已复用。' + log.tag
  const fileCall = 'read-' + log.tag
  const requests = log.requests
  const count = kind => requests.filter(r => r.kind === kind).length
  let release
  const gate = new Promise(resolve => { release = resolve })
  let failure
  const server = http.createServer(async (req, res) => {
    try {
      assert.equal(req.method, 'POST')
      assert.equal(req.url, '/v1/messages')
      const chunks = []
      for await (const chunk of req) chunks.push(chunk)
      const body = JSON.parse(Buffer.concat(chunks))
      const tools = body.tools.map(t => t.name)
      const messages = JSON.stringify(body.messages)
      const ending = messages.includes(second)
      assert(ending || messages.includes(first), 'Unexpected request outside the retry scenario')
      const route = tools.includes('group_route')
      assert.notEqual(route, tools.includes('group_react'))
      const results = body.messages.flatMap(m => Array.isArray(m.content) ? m.content : [])
        .filter(b => b.type === 'tool_result')
      const call = 'rc-' + log.tag + '-' + (requests.length + 1)
      function record(kind) {
        requests.push({ kind, call, at: new Date().toISOString() })
        save()
        return stream(res, body.model, call)
      }
      if (route) {
        const done = !ending && messages.includes(delivered)
        const name = ending ? 'endRoute' : done ? 'closeRoute' : 'handoff'
        assert.equal(count(name), 0, 'An already completed owner action ran twice')
        return record(name).tool('group_route', {
          pass: ending || done, message: ending || done ? '' : handoff, members: done ? [] : ['复核员']
        })
      }
      if (ending) {
        assert(count('missing') < 5, 'An ended step restarted')
        return record('missing').text('本轮尚未提交。')
      }
      if (count('read') === 0) {
        assert(tools.includes('read_file'))
        return record('read').tool('read_file', { path: '验收.md' }, fileCall)
      }
      const file = results.filter(r => r.tool_use_id === fileCall)
      assert.equal(file.length, 1, 'Missing or duplicated earlier tool result in the continuation')
      assert(!file[0].is_error && JSON.stringify(file[0].content).includes('文件校验通过。'))
      const errors = results.filter(r => r.is_error && r.tool_use_id.startsWith('rc-' + log.tag + '-'))
      assert.equal(errors.length, count('invalid'), 'Correction history was not retained')
      if (errors.length < 5) {
        return record('invalid').tool('group_react', { pass: 'wrong-type', message: '' })
      }
      assert(log.claiming, 'Continuation arrived before the retry was claimed')
      assert.equal(count('resume'), 0, 'Two concurrent claims both started the model')
      const response = record('resume')
      await gate
      response.tool('group_react', { pass: false, message: delivered })
    } catch (error) {
      failure ??= error
      log.fixtureFailure = { at: new Date().toISOString(), error: error.message }
      save()
      res.destroy()
    }
  })

  const task = clientSendId => rpc('group.task.get', { groupId, clientSendId })
  const chain = () => rpc('group.chain', { groupId })
  const poll = async (description, read) => {
    const until = Date.now() + 35000
    while (Date.now() < until) {
      if (failure) throw failure
      const result = await read()
      if (failure) throw failure
      if (result) return result
      await sleep(160)
    }
    throw new Error(description + ' timed out')
  }
  async function pause(label, clientSendId, text) {
    const sent = await step(label + 'Sent', () => rpc('group.send', { groupId, clientSendId, text }))
    assert.equal(sent.receipt.clientSendId, clientSendId)
    return step(label + 'Paused', async () => {
      const paused = await poll(label + ' correction pause', async () => {
        const result = await chain()
        log.lastChain = result
        if (result.status === 'running' || result.triggerSeq !== sent.triggerSeq) return false
        const match = result.steps.find(s => s.memberId === member && s.canRetry && s.canEnd)
        assert(match, 'No claimable correction in the terminal chain')
        return match
      })
      assert.equal(paused.reasonCode, 'protocol_corrections_exhausted')
      assert.equal(paused.correctionsUsed, 4)
      assert(paused.stepId && paused.attemptId)
      const record = await task(clientSendId)
      assert.equal(record.status, 'failed')
      assert.equal(record.userSeq, sent.triggerSeq)
      return { token: { groupId, stepId: paused.stepId, attemptId: paused.attemptId }, record }
    })
  }

  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
  const listener = { port: server.address().port, pid: process.pid, at: new Date().toISOString() }
  log.listeners.push(listener)
  try {
    await update('http://127.0.0.1:' + listener.port)
    const { token, record: before } = await pause('retry', log.retryId, first)
    const reads = record => record.toolSummaries.filter(t => t.memberId === member && t.toolName === 'read_file')
    assert.equal(count('invalid'), 5)
    assert.equal(before.publicMessages.length, 1)
    assert.equal(before.publicMessages[0].author, owner)
    assert.equal(before.publicMessages[0].content, handoff)
    assert.equal(reads(before).length, 1)
    assert.equal(reads(before)[0].status, 'done')
    await step('retryClaims', async () => {
      log.claiming = true
      save()
      try {
        const claims = await Promise.all([rpc('group.step.retry', token), rpc('group.step.retry', token)])
        await poll('retry model in flight', () => count('resume') > 0)
        assert.equal(count('resume'), 1)
        assert(claims.every(c => c.status === 'running' && c.runningMemberIds.includes(member)))
        return { calls: claims.length, modelStarts: count('resume'), held: true }
      } finally { release() }
    })
    await step('retryVerified', async () => {
      const record = await poll('retry settlement', async () => {
        const result = await task(log.retryId)
        return result.status !== 'running' && result
      })
      assert.equal(record.status, 'completed')
      assert.equal(record.userSeq, before.userSeq)
      assert.deepEqual(record.publicMessages.filter(m => m.author === owner), before.publicMessages)
      assert.deepEqual(record.publicMessages.filter(m => m.author === member).map(m => m.content), [delivered])
      assert.deepEqual(reads(record), reads(before))
      const resumed = record.steps.filter(s => s.stepId === token.stepId && s.status === 'replied')
      assert.equal(resumed.length, 1)
      assert.notEqual(resumed[0].attemptId, token.attemptId)
      const stale = await rpc('group.step.retry', token)
      assert.equal(stale.status, 'completed')
      assert.equal(count('resume'), 1)
      assert.equal(count('read'), 1)
      assert.equal(count('handoff'), 1)
      const view = await rpc('group.view', { groupId, memberId: member, compact: true })
      const capturedAt = view.snapshot.capturedAt
      const detail = await rpc('context.detail', { sessionId: groupId, memberId: member, capturedAt })
      assert(JSON.stringify(detail.messages).includes(fileCall))
      return { record, capturedAt }
    })
    const end = await pause('retryEnd', log.endId, second)
    await step('retryEndVerified', async () => {
      const n = requests.length
      assert.equal(count('missing'), 5)
      const ended = await Promise.all([rpc('group.step.end', end.token), rpc('group.step.end', end.token)])
      const stale = await rpc('group.step.retry', end.token)
      for (const result of [...ended, stale]) {
        const item = result.steps.find(s => s.stepId === end.token.stepId)
        assert.equal(item.resolution, 'ended')
        assert(!item.canRetry && !item.canEnd)
      }
      assert.deepEqual(await task(log.endId), end.record)
      assert.equal(end.record.publicMessages.length, 0)
      assert.equal(requests.length, n)
      return { ended: end.token, calls: ended.length, staleRetryStarted: false }
    })
    if (failure) throw failure
    await step('retryVisible', () => capture('retry', 'group', groupId))
  } finally {
    release()
    try {
      await update(original)
      assert.equal((await rpc('config.get')).providers[provider].baseUrl, original)
      listener.restored = true
    } finally {
      await new Promise(resolve => { server.close(resolve); server.closeAllConnections() })
      listener.closed = !server.listening
      save()
    }
  }
}
