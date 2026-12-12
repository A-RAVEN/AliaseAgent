// Called inside the one existing desktop run. Only the packaged CLI can
// change product state. The listener below is a synthetic model, not a core.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import fs from 'node:fs'
import http from 'node:http'
import net from 'node:net'
import path from 'node:path'

const hash = data => createHash('sha256').update(data).digest('hex')
const digest = value => hash(JSON.stringify(value))
const chatModel = 'qa-local-chat'
const imageModel = 'qa-local-image'
const intro = '我先读一下验收记录，再按记录生成一张样图。'
const prompt = '生成一张验收用的彩色图标。'
const finalText = id => '验收记录已核对，样图如下。\n\n![验收样图](attachment:' + id + ')'
const original = 'e2e-provider'

function stream(res, blocks, id) {
  res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' })
  const event = (type, fields) => res.write('data: ' + JSON.stringify({ type, ...fields }) + '\n\n')
  event('message_start', { message: { id, type: 'message', role: 'assistant', model: chatModel,
    content: [], usage: { input_tokens: 75, output_tokens: 0 } } })
  for (const [index, block] of blocks.entries()) {
    const text = typeof block === 'string'
    event('content_block_start', { index, content_block: text ? { type: 'text', text: '' }
      : { type: 'tool_use', id: block.id, name: block.name, input: {} } })
    event('content_block_delta', { index, delta: text ? { type: 'text_delta', text: block }
      : { type: 'input_json_delta', partial_json: JSON.stringify(block.input) } })
    event('content_block_stop', { index })
  }
  event('message_delta', { delta: { stop_reason: typeof blocks.at(-1) === 'string' ? 'end_turn' : 'tool_use' },
    usage: { output_tokens: 14 } })
  event('message_stop', {})
  res.end()
}

function modelServer(log, save, image) {
  const respond = (res, data) => {
    res.writeHead(200, { 'Content-Type': 'application/json' })
    res.end(JSON.stringify({ data }))
  }
  return http.createServer(async (req, res) => {
    try {
      const record = kind => { log.requests.push({ kind, time: Date.now() }); save() }
      if (req.method === 'GET' && req.url === '/v1/models') {
        record('chat-catalog')
        return respond(res, [{ id: chatModel, context_window: 100000, modalities: { input: ['text'], output: ['text'] } }])
      }
      if (req.method === 'GET' && req.url === '/v1/models?kind=image') {
        record('image-catalog')
        return respond(res, [{ id: imageModel, kind: 'image', native_endpoints: ['/v1/images/generations'] }])
      }
      if (req.method !== 'POST' || !['/v1/messages', '/v1/images/generations'].includes(req.url)) {
        res.writeHead(404).end()
        return
      }
      const chunks = []
      for await (const bytes of req) chunks.push(bytes)
      const body = JSON.parse(Buffer.concat(chunks))
      if (req.url === '/v1/images/generations') {
        assert(body.model === imageModel && body.prompt === prompt && body.n === 1)
        assert(!log.requests.some(row => row.kind === 'image'), 'Image request repeated')
        record('image')
        return respond(res, [{ b64_json: image.toString('base64') }])
      }
      assert.equal(body.model, chatModel)
      const tools = body.tools.map(tool => tool.name)
      assert(tools.includes('read_file') && tools.includes('generate_image'))
      const results = body.messages.flatMap(m => Array.isArray(m.content) ? m.content : [])
        .filter(block => block.type === 'tool_result')
      const first = results.find(block => block.tool_use_id === log.readId)
      const second = results.find(block => block.tool_use_id === log.imageId)
      if (!first) {
        assert(!log.requests.some(row => row.kind === 'read'), 'Missing read_file continuation')
        record('read')
        return stream(res, [intro, { name: 'read_file', id: log.readId, input: { path: log.filename } }], 'start-' + log.tag)
      }
      assert(!first.is_error && JSON.stringify(first.content).includes(log.tag), 'Read result missing')
      if (!second) {
        assert(!log.requests.some(row => row.kind === 'generate'), 'Missing generate_image continuation')
        record('generate')
        return stream(res, [{ name: 'generate_image', id: log.imageId, input: { prompt } }], 'next-' + log.tag)
      }
      assert(!second.is_error, 'The image tool returned an error')
      const id = /\bimg_[a-f0-9-]{36}\b/i.exec(JSON.stringify(second.content))?.[0]
      assert(id, 'The image tool returned no attachment ID')
      log.attachmentId = id
      record('final')
      return stream(res, [finalText(id)], 'final-' + log.tag)
    } catch (error) {
      log.fixtureFailure ??= { category: error.name, message: error.message.slice(0, 180) }
      save()
      if (!res.headersSent) res.writeHead(400)
      res.end()
    }
  })
}

export async function remaining({ rpc, step, state, workspace, capture, save, data, root }) {
  if (state.steps.remainingComplete) return
  assert.equal(path.basename(data), '.aliasagent-dev')
  assert(path.basename(root).startsWith('stage5-native-'))
  assert.equal(path.join(root, '.aliasagent-dev', 'workspace'), workspace)
  const tag = state.remaining?.tag ?? randomUUID().slice(0, 10)
  const log = state.remaining ??= { tag, readId: 'read-' + tag, imageId: 'generate-' + tag,
    filename: 'qa-' + tag + '.txt', requests: [], attempts: [] }
  const attempt = { startedAt: Date.now() }
  log.attempts.push(attempt)
  const providerName = 'local-' + tag
  const templateName = 'sample-' + tag
  const initial = await rpc('config.get')
  assert.deepEqual(Object.keys(initial.providers), [original])
  const base = 'http://127.0.0.1:' + state.providerPort
  assert.equal(initial.providers[original].baseUrl, base)
  assert(initial.agentTypes.general && !initial.agentTypes[templateName])
  const originalSpec = { [original]: { base_url: base } }
  const owner = state.steps.upload.path
  assert.equal(path.dirname(owner).toLowerCase(), path.join(data, 'attachments').toLowerCase())
  const image = fs.readFileSync(owner)
  assert.equal(hash(image), state.steps.uploadRead.hash)
  assert.equal(image.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
  const sample = path.join(workspace, log.filename)
  const material = Array.from({ length: 60 }, (_, i) =>
    tag + ' 验收记录 ' + (i + 1) + '，请核对图标和模型返回的附件。').join('\n')
  if (!fs.existsSync(sample)) fs.writeFileSync(sample, material, { flag: 'wx' })
  assert.equal(hash(fs.readFileSync(sample)), hash(material))
  attempt.configBefore = digest(initial)
  save()
  await step('remainingMcp', async () => {
    const status = await rpc('mcp.status')
    assert.deepEqual(status.servers, [])
    return { servers: status.servers.length }
  })
  await step('remainingPublish', async () => {
    const sceneId = state.management.createScene
    const body = '核对本地生成的图标，并保留附件编号。'
    const { item } = await rpc('prompt.save', { sceneId, kind: 'fragment', name: '样图核验 ' + tag,
      summary: '隔离测试资料', body })
    const key = { id: item.id, revision: item.revision }
    const { item: shared } = await rpc('prompt.publish', { sceneId, ...key })
    assert(shared.id !== item.id && shared.sceneId === 'shared' && shared.body === body)
    assert.deepEqual(shared.publishedFrom, key)
    const archived = await rpc('prompt.archive', { sceneId: 'shared', id: shared.id, revision: shared.revision })
    assert(archived.ok && (await rpc('prompt.archive', { sceneId, ...key })).ok)
    return { sceneId, ...key, publishedId: shared.id, archived: true, bodySha256: hash(body) }
  })
  const service = modelServer(log, save, image)
  await new Promise((resolve, reject) => service.once('error', reject).listen(0, '127.0.0.1', resolve))
  attempt.port = service.address().port
  const baseUrl = 'http://127.0.0.1:' + attempt.port
  const apiKey = 'synthetic-' + tag
  let sessionId = state.steps.remainingSession
  let failure
  try {
    await step('remainingProfile', async () => {
      const { profile } = await rpc('profile.save', { avatarPath: owner })
      assert.equal(profile.avatarPath, owner)
      assert.deepEqual((await rpc('config.get')).profile, profile)
      return { avatarSha256: hash(image) }
    })
    await step('remainingProbeFetch', async () => {
      const probe = await rpc('provider.probeFetch', { providerName, baseUrl, apiKey })
      assert(probe.ok && probe.providerName === providerName && probe.entries[0].id === chatModel)
      assert(!Object.hasOwn((await rpc('config.get')).providers, providerName))
      return { model: chatModel, transient: true }
    })
    if (!state.steps.remainingSent) {
      // Omit the original key so the CLI keeps the existing credential.
      await rpc('config.save', { providers: { ...originalSpec, [providerName]: { base_url: baseUrl, api_key: apiKey } } })
      const probe = await rpc('provider.probe', { providerName })
      assert(probe.ok && probe.entries[0].id === chatModel && probe.image_discovery_status === 'ready')
      assert.deepEqual(probe.image_models, [imageModel])
      const target = { provider_id: probe.provider_id, model: imageModel, source: 'catalog' }
      assert(target.provider_id)
      attempt.probe = { providerName, target, chatModel }
      const selected = await rpc('imageGeneration.setDefault', { target })
      assert.deepEqual(selected.target, target)
      assert.deepEqual((await rpc('config.get')).image_generation_default, target)
      attempt.defaultSelected = true
      await rpc('template.save', { name: templateName, provider: providerName, model: chatModel, systemPrompt: '',
        tools: ['read_file', 'generate_image'], inputModalities: ['text'], maxContextTokens: 100000 })
      if (sessionId) await rpc('session.switchTemplate', { sessionId, templateName })
      else sessionId = await step('remainingSession', async () => (await rpc('session.create', {
        title: '样图与工具记录 ' + tag, workspace, agentType: templateName,
      })).session.id)
      await step('remainingNoBrowser', async () => {
        await assert.rejects(() => rpc('browser.screenshot', { sessionId }),
          e => e.code === -32603 && e.message.includes('no_session'))
        return { sessionId, code: -32603, reason: 'no_session' }
      })
      await step('remainingSent', async () => {
        const clientSendId = log.clientSendId ??= randomUUID()
        save()
        const sent = await rpc('agent.send', { sessionId, clientSendId, text: '请读取验收记录并生成图标样图。' })
        assert.equal(sent.status, 'completed')
        assert(log.attachmentId && sent.finalText === finalText(log.attachmentId))
        assert.equal(log.requests.filter(row => row.kind === 'image').length, 1)
        return { sessionId, clientSendId, attachmentId: log.attachmentId }
      })
    }
    await step('remainingImage', async () => {
      const { mediaType, base64 } = await rpc('generatedImage.read', { sessionId, attachmentId: log.attachmentId })
      const bytes = Buffer.from(base64, 'base64')
      assert.equal(mediaType, 'image/png')
      assert.equal(hash(bytes), hash(image))
      return { sessionId, attachmentId: log.attachmentId, mediaType, sha256: hash(bytes), bytes: bytes.length }
    })
    const { messages } = await rpc('message.query', { sessionId, pageSize: 20, compact: true })
    const calls = messages.flatMap(row => row.toolCalls ?? [])
    await step('remainingToolDetail', async () => {
      const read = calls.find(call => call.id === log.readId)
      assert(read?.detailRef && read.detailMessageId && !read.result)
      const full = await rpc('tool.detail', { sessionId, messageId: read.detailMessageId,
        toolCallId: read.id, detailRef: read.detailRef })
      assert(full.id === read.id && full.status === 'done' && full.input.path === log.filename)
      assert(full.result.length > 1000 && full.result.includes(tag) && full.result.includes('验收记录 60'))
      return { sessionId, detailRef: read.detailRef, messageId: read.detailMessageId, toolCallId: read.id,
        resultLength: full.result.length, sha256: hash(full.result) }
    })
    await step('remainingDisplayParts', async () => {
      const user = messages.find(m => m.role === 'user')
      const parts = messages.filter(m => m.role === 'assistant').flatMap(row => row.displayParts ?? [])
      log.display = { sessionId, seq: messages.map(row => row.seq), parts }
      save()
      assert.deepEqual(calls.map(call => call.id), [log.readId, log.imageId])
      assert(calls.every(call => call.status === 'done'))
      assert.deepEqual(parts.map(part => part.kind), ['text', 'tool', 'tool', 'text'])
      assert.deepEqual(parts.map(part => part.order), [0, 1, 2, 3])
      assert(parts.every(part => part.turnId === user.id))
      assert.deepEqual(parts.map(part => part.text ?? part.toolId),
        [intro, log.readId, log.imageId, finalText(log.attachmentId)])
      return { sessionId, turnId: user.id, parts: parts.length, sha256: digest(parts) }
    })
  } catch (error) {
    failure = error
    attempt.failedAt = state.pending
  } finally {
    // Preserve the only visible readback even when a history assertion fails.
    if (state.steps.remainingSent && !state.steps.remainingVisible) {
      try {
        await step('remainingVisible', () => capture('sample-' + tag, 'session', sessionId))
      } catch (error) {
        attempt.captureError = error.message.slice(0, 180)
        failure ??= error
      }
      if (attempt.failedAt) state.pending = attempt.failedAt
    }
    // Keep the session and generated image readable. Release the temporary
    // template and provider references before closing the loopback listener.
    attempt.cleanupErrors = []
    const clean = async (label, action) => {
      try { await action() } catch (error) {
        attempt.cleanupErrors.push({ label, code: error.code, message: error.message.slice(0, 180) })
        failure ??= error
      }
    }
    await clean('avatar', () => rpc('profile.save', { avatarPath: initial.profile.avatarPath ?? '' }))
    await clean('default', () => rpc('imageGeneration.setDefault', { target: initial.image_generation_default ?? null }))
    if (sessionId && !state.steps.remainingComplete) {
      await clean('session', () => rpc('session.switchTemplate', { sessionId, templateName: 'general' }))
    }
    await clean('template', async () => {
      if ((await rpc('config.get')).agentTypes[templateName]) await rpc('template.delete', { templateName })
    })
    await clean('provider', async () => {
      if ((await rpc('config.get')).providers[providerName]) await rpc('config.save', { providers: originalSpec })
      attempt.configAfter = digest(await rpc('config.get'))
      assert.equal(attempt.configAfter, attempt.configBefore, 'Synthetic root configuration differs after cleanup')
    })
    await new Promise(resolve => { service.close(resolve); service.closeAllConnections() })
    attempt.closed = !service.listening
    await clean('port', async () => {
      const probe = net.createServer()
      await new Promise((resolve, reject) => probe.once('error', reject).listen(
        { host: '127.0.0.1', port: attempt.port, exclusive: true }, () => probe.close(resolve)))
      attempt.portReleased = true
    })
    save()
  }
  if (failure) throw failure
  assert(!log.fixtureFailure && attempt.closed)
  await step('remainingComplete', async () => ({ sessionId, restored: true }))
}
