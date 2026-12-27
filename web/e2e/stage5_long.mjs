// Isolated 1D liveness assertions on a native candidate. No browser controls,
// no database writes, and no change to the source release. All app operations
// use the candidate CLI. The separate mobile probe speaks loopback TLS only.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import http from 'node:http'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { spawn, execFileSync } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { setTimeout as sleep } from 'node:timers/promises'
import { REPO_ROOT } from './real_core.mjs'
import { sendFixtureChat } from './provider_catalog_chat.mjs'
import { mobileFixture } from './stage5_long_transport.mjs'
import { exitDesktop } from './desktop_exit.mjs'
import { findPowerShell } from './edge.mjs'

const [releaseArg, fixtureArg, name, extra] = process.argv.slice(2)
const editOnly = extra === '--edit-only'
const groupOnly = extra === '--group-only'
assert(releaseArg && fixtureArg && /^stage5-long-[A-Za-z0-9_-]+$/.test(name) && (!extra || editOnly || groupOnly),
  'node web/e2e/stage5_long.mjs <release-directory> <mobile-fixture.exe> stage5-long-<run>')
const source = fs.realpathSync.native(releaseArg)
const fixture = fs.realpathSync.native(fixtureArg)
const build = path.join(REPO_ROOT, 'build')
const output = path.join(build, '1d-transport-discovery', name)
const sha = bytes => createHash('sha256').update(bytes).digest('hex')
const read = file => fs.readFileSync(file)
const same = (left, right) => !!left && path.normalize(left).toLowerCase() === path.normalize(right).toLowerCase()
const contained = (root, file) => file.toLowerCase().startsWith(root.toLowerCase() + path.sep)
assert(contained(build, fixture) && !contained(source, fixture) && fixture.endsWith('.exe'))
assert(!contained(source, output) && !fs.existsSync(output))
const input = read(path.join(source, 'release-manifest.json'))
const manifest = JSON.parse(input)
assert(manifest.nativeRust && manifest.transport === 'rust' && manifest.shell === 'AliasAgent.Desktop.exe' &&
  manifest.host === 'core/aliasagent-core.exe' && manifest.worker === 'core/aliasagent-worker.exe' &&
  manifest.cli === 'aliasagent.exe')
const bytes = read(fixture)
assert(bytes.includes('TLS fixture requires the isolated test profile') &&
  bytes.includes('[fixture] trusted TLS and challenge verified') && bytes.includes('mobile-fixture-port'),
  'Expected the separate mobile-fixture build')
const home = fs.mkdtempSync(path.join(os.tmpdir(), 'stage5-long-'))
const parent = path.join(home, 'roots')
const program = path.join(home, 'qa-only')
const shellPath = path.join(program,manifest.shell)
const exe = name => path.join(program, name)
fs.mkdirSync(parent)
fs.mkdirSync(output, { recursive: true })
const state = { version: manifest.version, sourceManifestSha256: sha(input), fixtureSha256: sha(bytes),
  source, program, profile: 'test', mode: 'isolated-mobile-fixture', calls: [], stages: [], model: [] }
const save = () => {
  const report = path.join(output, 'checkpoint.json')
  fs.writeFileSync(report + '.tmp', JSON.stringify(state, null, 2) + '\n')
  fs.renameSync(report + '.tmp', report)
}
const mark = key => {
  state.pending = key
  state.stages.push({ key, time: Date.now() })
  save()
  console.log(name, key)
}
function prepare() {
  const files = new Set()
  for (const entry of manifest.files) {
    const file = path.join(source, entry.path)
    const target = exe(entry.path)
    assert(contained(source, file) && contained(program, target) &&
      same(fs.realpathSync.native(file), file) && !files.has(target.toLowerCase()))
    files.add(target.toLowerCase())
    const original = read(file)
    assert.equal(sha(original), entry.sha256.toLowerCase())
    fs.mkdirSync(path.dirname(target), { recursive: true })
    const replace = entry.path === manifest.host || entry.path === manifest.worker
    if (replace) {
      assert(!original.includes('TLS fixture requires the isolated test profile'))
      assert.notEqual(sha(original), state.fixtureSha256)
      entry.sha256 = state.fixtureSha256
    }
    fs.writeFileSync(target, replace ? bytes : original, { flag: 'wx' })
  }
  for (const key of ['host', 'worker', 'shell', 'cli']) {
    const file = exe(manifest[key])
    state[key + 'Sha256'] = sha(read(file))
  }
  assert.equal(state.hostSha256, state.fixtureSha256)
  assert.equal(state.workerSha256, state.fixtureSha256)
  manifest.qaOnly = 'mobile-fixture'
  const localManifest = JSON.stringify(manifest, null, 2)
  fs.writeFileSync(exe('release-manifest.json'), localManifest, { flag: 'wx' })
  state.qaManifestSha256 = sha(localManifest)
}
const env = { SystemRoot: process.env.SystemRoot, WINDIR: process.env.WINDIR, ComSpec: process.env.ComSpec,
  PATH: path.join(process.env.SystemRoot, 'System32'), TEMP: home, TMP: home,
  USERPROFILE: home, HOME: home, APPDATA: home, LOCALAPPDATA: home }
const listen = async (server, port = 0) => {
  await new Promise((resolve, reject) => server.once('error', reject).listen(port, '127.0.0.1', resolve))
  return server.address().port
}
async function free(port) {
  const server = net.createServer()
  const selected = await listen(server, port)
  await new Promise(resolve => server.close(resolve))
  return selected
}
async function until(test, label, timeout = 30000, interval = 300) {
  const start = Date.now()
  while (Date.now() - start < timeout) {
    const value = await test()
    if (value) return value
    await sleep(interval)
  }
  throw new Error(label)
}
const ps = args => execFileSync(findPowerShell(), ['-NoProfile', '-NonInteractive', ...args],
  { windowsHide: true, timeout: 15000, encoding: 'utf8' }).trim()
const running = child => !!child?.pid && child.exitCode === null && child.signalCode === null
let shell, data, mobile, provider, config, workspace, fixtureError
const invocations = new Set()
async function cli(command, params, timeout = 20000) {
  const args = ['--profile', 'test', '--config', config, '--port', String(state.port), ...command]
  const child = spawn(exe(manifest.cli), args, { cwd: home, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'],
    env: { ...env, ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: data, ALIASAGENT_PROGRAM_ROOT: program } })
  invocations.add(child)
  const row = { command: command.slice(0, 2), pid: child.pid, at: Date.now(), request: sha(JSON.stringify(params ?? {})),
    id: params?.groupId ?? params?.sessionId, send: params?.clientSendId }
  state.calls.push(row)
  save()
  const out = [], err = []
  child.stdout.on('data', b => out.push(b))
  child.stderr.on('data', b => err.push(b))
  child.stdin.on('error', () => {})
  child.stdin.end(params === undefined ? undefined : JSON.stringify(params))
  const timer = setTimeout(() => {
    row.timeout = true
    try { preserveDump(child.pid, 'cli'); preserveDump(state.workerPid, 'worker') }
    finally { child.kill() }
  }, timeout)
  try {
    const [exit] = await once(child, 'close')
    row.exit = exit
    row.elapsedMs = Date.now() - row.at
    const content = Buffer.concat(out)
    row.response = sha(content)
    if (exit !== 0) {
      const message = Buffer.concat(err)
      try { row.code = JSON.parse(message.toString().trim().split(/\r?\n/).at(-1)).error?.code } catch {}
      if (message.length && command[1] !== 'pair') {
        fs.writeFileSync(path.join(home, 'cli-' + child.pid + '-' + row.at + '.log'), message, { flag: 'wx' })
      }
      throw Object.assign(new Error('CLI ' + row.command.join(' ') + ' exited ' + exit), { exit })
    }
    return JSON.parse(content)
  } finally { clearTimeout(timer); invocations.delete(child); save() }
}
const rpc = (method, params) => cli(['call', method, ...(params === undefined ? ['--empty'] : [])],
  params, method === 'agent.send' ? 90000 : 20000)
function inventory() {
  const rows = JSON.parse(ps(['-Command', 'ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Process | ' +
    'Where-Object Name -in "AliasAgent.Desktop.exe","aliasagent-core.exe","aliasagent-worker.exe","emulator.exe","qemu-system-x86_64.exe","aliasagent.exe" | ' +
    'Select-Object ProcessId,ParentProcessId,ExecutablePath,Name)']))
  const matches = file => rows.find(row => same(row.ExecutablePath, exe(file)))
  return { rows, host: matches(manifest.host), worker: matches(manifest.worker) }
}
async function start() {
  mark('shell-spawn')
  shell = spawn(shellPath, ['--profile', 'test', '--data-root', parent, '--port', String(state.port), '--exit-stdin'],
    { cwd: home, env, windowsHide: false, stdio: ['pipe','ignore','ignore'] })
  shell.on('error', error => { state.spawnError = error.code })
  state.shellPid = shell.pid
  mark('identify-shell-host-worker')
  await until(async () => {
    assert(running(shell), 'shell exited during startup')
    const roots = fs.readdirSync(parent).filter(name => /^aliasagent-test-[0-9a-f]{32}$/.test(name))
    if (roots.length !== 1) return false
    data = path.join(parent, roots[0])
    state.data = data
    config = path.join(data, 'config.json')
    workspace = path.join(data, 'workspace')
    const { host, worker } = inventory()
    if (host?.ParentProcessId !== shell.pid) return false
    state.hostPid = host.ProcessId
    if (worker?.ParentProcessId !== state.hostPid) return false
    state.workerPid = worker.ProcessId
    const stats = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'], { windowsHide: true, encoding: 'utf8' })
    state.listenerOwned = stats.split(/\r?\n/).some(line => {
      const row = line.trim().split(/\s+/)
      return row[1] === '127.0.0.1:' + state.port && row[2]?.endsWith(':0') && Number(row.at(-1)) === state.hostPid
    })
    save()
    return state.listenerOwned
  }, 'shell, host, worker or listener identity missing')
  mark('packaged-cli-business-ping')
  const ping = await until(async () => {
    assert(running(shell), 'shell exited before CLI ping')
    try { return await rpc('core.ping') }
    catch (e) { if (e.exit !== 3) throw e }
  }, 'CLI ping unavailable')
  assert(ping.ok && ping.pid === state.workerPid && ping.profile === 'test' &&
    same(ping.dataRoot, data) && ping.launchId)
  state.launchId = ping.launchId
}

const delivery = '夹具交付成功'
const reviewText = 'QA_GROUP_REVIEW_REAL_READ'
const reviewFile = 'qa-group-review.txt'
const editFile = 'qa-preview-large-edit.txt'
function reply(turn, tools) {
  const count = kind => state.model.filter(row => row.kind === kind).length
  const record = (kind, name, input) => {
    state.model.push({ kind, at: Date.now() })
    save()
    return { name, input }
  }
  if (tools.has('group_route')) {
    return record('route', 'group_route', { pass: true, message: '',
      members: count('route') ? [] : ['复核成员', '值班成员'] })
  }
  if (tools.has('group_react')) {
    if (tools.has('read_file')) {
      if (!count('read')) return record('read', 'read_file', { path: reviewFile })
      assert(JSON.stringify(turn.toolResults).includes(reviewText), 'real read result missing')
      return record('reviewed', 'group_react', { pass: false, message: delivery + '（复核成员）' })
    }
    if (count('correction') < 5) return record('correction', 'group_react', { pass: 'invalid', message: '' })
    assert(state.group?.disconnectedAt && state.group?.retryAt, 'unexpected retry before disconnect')
    return record('duty', 'group_react', { pass: false, message: delivery + '（重试后的值班成员）' })
  }
  assert(tools.has('edit_file'), 'expected isolated large edit')
  if (!count('observe-file')) return record('observe-file', 'read_file', { path: editFile, limit: 2 })
  if (count('edit')) return { text: '收到本轮真实编辑结果。' }
  assert(JSON.stringify(turn.toolResults).includes('QA_EDIT_BEFORE'), 'missing pre-edit read')
  return record('edit', 'edit_file', { path: editFile, edits: [
    { old_text: 'QA_EDIT_BEFORE', new_text: 'QA_EDIT_AFTER', replace_all: true },
  ] })
}
async function configure() {
  mark('configure-local-provider')
  provider = http.createServer(async (req, res) => {
    if (req.method !== 'POST' || req.url !== '/v1/messages') { res.writeHead(404).end(); return }
    try { await sendFixtureChat(req, res, 'e2e-model', { groupScenario: { reply } }) }
    catch (error) { fixtureError ??= error; res.destroy() }
  })
  state.providerPort = await listen(provider)
  fs.mkdirSync(workspace, { recursive: true })
  fs.writeFileSync(path.join(workspace, reviewFile), reviewText + '\n', { flag: 'wx' })
  fs.writeFileSync(path.join(workspace, editFile), 'QA_EDIT_BEFORE\n'.repeat(24000), { flag: 'wx' })
  const base = 'http://127.0.0.1:' + state.providerPort
  await rpc('config.save', { providers: { 'e2e-provider': { base_url: base, api_key: 'e2e-fake-key' } } })
  const templates = [['general', ['read_file','edit_file']], ['qa-group-reviewer', ['read_file']]]
  templates.push(['qa-duty', []])
  for (const [name, tools] of templates) {
    if (editOnly && name !== 'general') continue
    await rpc('template.save', { name, provider: 'e2e-provider', model: 'e2e-model', systemPrompt: '',
      maxContextTokens: 100000, tools, inputModalities: ['text'] })
  }
  const cfg = await rpc('config.get')
  assert.equal(cfg.providers['e2e-provider'].baseUrl, base)
  mark('enable-isolated-mobile-tls')
  mobile ??= await mobileFixture({ data, cli, state, save, listen })
  await cli(['mobile', 'enable', '--empty'])
  await until(async () => (await cli(['mobile', 'status'])).origin === mobile.origin && state.transport.health,
    'local TLS challenge not verified')
}

async function groupRecovery({ pair, connect, renew }) {
  mark('paired-group')
  const device = await pair()
  let peer = await connect(device.session)
  try {
    const group = state.group = { clientSendId: randomUUID() }
    const { group: { id: groupId, ownerMemberId } } = await rpc('group.create', {
      owner: {name:'隔离群主', templateName:'general'},
      title: '长时验收 · 断线重试 ' + name.slice(-8), workspace, reactionsEnabled: true, parallelEnabled: false,
    })
    group.groupId = groupId
    const add = async (name, templateName = 'general') =>
      (await rpc('group.member.add', { groupId, name, templateName })).member.id
    group.owner = ownerMemberId
    group.reviewer = await add('复核成员', 'qa-group-reviewer')
    group.duty = await add('值班成员', 'qa-duty')
    await rpc('group.update', { groupId, ownerMemberId: group.owner })
    const { clientSendId } = group
    const key = { sessionId: groupId, clientSendId }
    const text = '[qa-retry:protocol-retry] 请群主派工，请复核成员读取并交付。'
    group.userSeq = (await rpc('group.send', { groupId, text, clientSendId })).triggerSeq
    mark('wait-for-retry')
    const paused = await until(async () => {
      if (fixtureError) throw fixtureError
      const chain = await rpc('group.chain', { groupId })
      return chain.steps.find(row => row.memberId === group.duty && row.canRetry && row.canEnd)
    }, 'no paused duty member', 35000, 500)
    const before = await peer.request('send.status', key)
    assert.equal(before.userSeq, group.userSeq)
    const closed = once(peer.socket, 'close')
    peer.socket.terminate()
    await closed
    group.disconnectedAt = Date.now()
    mark('complete-while-offline')
    group.retryAt = Date.now()
    await rpc('group.step.retry', { groupId, stepId: paused.stepId, attemptId: paused.attemptId })
    const task = await cli(['task', 'wait', '--group', groupId, '--send-id', clientSendId, '--timeout', '35'],
      undefined, 48000)
    group.completedAt = Date.now()
    assert(task.clientSendId === clientSendId && task.userSeq === before.userSeq && task.status === 'completed')
    group.taskStatus = task.status
    group.successfulReads = task.toolSummaries.filter(row => row.memberId === group.reviewer &&
      row.toolName === 'read_file' && row.status === 'done').length
    assert.equal(group.successfulReads, 1)
    assert.equal(state.model.filter(row => row.kind === 'read').length, 1)
    mark('renew-and-reconcile')
    peer = await connect(await renew(device.device))
    group.reconnectedAt = Date.now()
    const after = await peer.request('send.status', key)
    assert(after.clientSendId === clientSendId && after.userSeq === before.userSeq &&
      after.status === task.receipt.status)
    group.receiptStatus = after.status
    const chain = await peer.request('group.chain', { groupId })
    assert(chain.steps.some(step => step.memberId === group.duty && step.status === 'replied'))
    const { messages } = await peer.request('message.query', { sessionId: groupId, pageSize: 30 })
    group.userMessages = messages.filter(row => row.role === 'user' && row.content === text).length
    assert.equal(group.userMessages, 1)
    group.delivery = {}
    for (const role of ['reviewer', 'duty']) {
      const deliveries = rows => rows.filter(row => row.author === group[role] && row.content.startsWith(delivery))
      const a = deliveries(task.publicMessages), b = deliveries(messages)
      assert(a.length === 1 && b.length === 1 && a[0].content === b[0].content)
      group.delivery[role] = { cli: a.length, mobile: b.length, contentSha256: sha(a[0].content) }
    }
    group.confirmed = true
    save()
  } finally { peer.close() }
}

async function largeEdit({ resident, connect, session }) {
  mark('large-edit')
  const { session: { id } } = await rpc('session.create', { title: '受控大编辑', workspace })
  const edit = state.edit = { id, pending: true, rows: 24000 }
  const began = performance.now()
  // Start the paired handshake directly on tool.call instead of sleeping or
  // polling a busy worker. A fast native edit may finish before the handshake.
  let probe
  const event = raw => {
    const message = JSON.parse(raw.toString())
    const notice = message.params
    if (message.method !== 'agent.event' || notice?.sessionId !== id || notice.data?.toolName !== 'edit_file') return
    if (notice.type === 'tool.result') edit.resultAtMs = Math.round(performance.now() - began)
    if (notice.type !== 'tool.call' || probe) return
    edit.toolCallAtMs = Math.round(performance.now() - began)
    probe = (async () => {
      const start = performance.now()
      let client
      try {
        client = await connect(session)
        edit.handshakeMs = Math.round(performance.now() - start)
        const at = performance.now()
        edit.businessAnswered = (await client.request('core.ping', {}, 5000)).ok
        edit.businessMs = Math.round(performance.now() - at)
      } catch (error) {
        edit.error = error.name
        const total = Math.round(performance.now() - start)
        if (client) edit.businessMs = total - edit.handshakeMs
        else edit.handshakeMs = total
      } finally { edit.handshakeAnswered = !!client; client?.close(); save() }
    })()
  }
  resident.socket.on('message', event)
  try {
    edit.clientSendId = randomUUID()
    const result = await rpc('agent.send', { sessionId: id, clientSendId: edit.clientSendId, text: '[qa-preview:large-edit]' })
    edit.elapsedMs = Math.round(performance.now() - began)
    assert.equal(result.status, 'completed')
    await until(() => !!probe, 'no edit_file event', 5000)
    await probe
    const actual = read(path.join(workspace, editFile))
    const history = await rpc('message.query',{sessionId:id,pageSize:10})
    edit.tools=history.messages.flatMap(m=>m.toolCalls??[]).map(t=>({name:t.name,id:t.id,status:t.status,
      preview:t.resultPreview?.slice(0,200)}))
    edit.outputSha256 = sha(actual)
    save()
    assert.equal(edit.outputSha256, sha('QA_EDIT_AFTER\n'.repeat(edit.rows)))
    edit.localRecovery = (await rpc('core.ping')).launchId === state.launchId
    const recovered = await connect(session)
    try { edit.newPairedSocketAfterRecovery = (await recovered.request('core.ping', {}, 5000)).ok }
    finally { recovered.close() }
    assert(edit.localRecovery && edit.newPairedSocketAfterRecovery)
    edit.confirmed = true
  } finally {
    edit.pending = false
    resident.socket.off('message', event)
    save()
  }
}

async function capture() {
  mark('visible-shell-readback')
  const id = editOnly ? state.edit.id : state.group.groupId
  assert.equal((await rpc('workspace.show', { target: editOnly?'session':'group', id })).requested, true)
  await sleep(1800)
  const file = path.join(output, editOnly?'desktop-edit.png':'desktop-group.png')
  ps(['-File', path.join(REPO_ROOT, 'scripts', 'capture_windows_release_window.ps1'),
    '-WindowPid', String(shell.pid), '-ShellPath', shellPath, '-Dest', file])
  state.screenshot = { [editOnly?'sessionId':'groupId']: id, pid: shell.pid, file, sha256: sha(read(file)), visualReview: 'pending' }
  save()
}
function describe(error) {
  return { stage: state.pending, category: error.name, code: error.code, exit: error.exit,
    message: error.message.slice(0, 180), location: error.stack?.split('\n').find(line => line.includes('stage5_long')) }
}
async function workload(probes) {
  state.workloadFailures = []
  try { await groupRecovery(probes) } catch (error) { state.workloadFailures.push(describe(fixtureError ?? error)); save() }
  if (!groupOnly) {
    try { await largeEdit(probes) } catch (error) { state.workloadFailures.push(describe(error)); save() }
  }
  if (state.group?.confirmed) {
    try { await capture() } catch (error) { state.workloadFailures.push(describe(error)); save() }
  }
  mark('observe-idle-and-heartbeat')
}
function preserveDump(pid, role) {
  if (!pid) return
  const target = path.join(home, role+'-'+pid+'-'+Date.now()+'.dmp')
  const script = '$a=[Reflection.Assembly]::LoadFrom($env:QA_LIB);$w=[Activator]::CreateInstance($a.GetType("AliasAgent.Desktop.MiniDumpWriter",$true),[object[]]@(,$null));$w.Write([int]$env:QA_PID,$env:QA_FILE,0x1000)|ConvertTo-Json|Set-Content -LiteralPath ($env:QA_FILE+".json")'
  try {
    execFileSync(findPowerShell(),['-NoProfile','-Command',script],{windowsHide:true,
      env:{...process.env,QA_LIB:exe('AliasAgent.Desktop.dll'),QA_PID:String(pid),QA_FILE:target}})
  } catch(error) { fs.writeFileSync(target+'.error', error.message) }
}
function preserve() {
  if (!data) return
  const file = path.join(data, 'logs', 'desktop-shell.log')
  state.diagnostics = { logAvailable: fs.existsSync(file) }
  if (state.diagnostics.logAvailable) {
    const bytes = read(file)
    fs.writeFileSync(path.join(home, 'desktop-shell-before-cleanup.log'), bytes)
    const text = bytes.toString()
    Object.assign(state.diagnostics, {
      sha256: sha(bytes), bound: text.includes('[rust-core] loopback bound'),
      workerReady: text.includes('[rust-core] worker ready'),
      tlsVerified: text.includes('[fixture] trusted TLS and challenge verified'),
      shellRecoveryLogged: text.includes('本地核心连接已恢复'),
    })
  }
  for (const subdir of ['logs/incidents', 'crashes']) {
    const src = path.join(data, subdir)
    if (fs.existsSync(src)) fs.cpSync(src, path.join(home, subdir), { recursive: true })
  }
}
async function cleanup() {
  const report = state.cleanup = { failures: [], ports: [] }
  async function check(label, fn) {
    try { await fn() } catch (error) { report.failures.push({ label, category: error.name, code: error.code }) }
  }
  await check('preserve', async () => preserve())
  for (const child of invocations) if (running(child)) child.kill()
  if (running(shell) && state.launchId) {
    await check('shutdown', async () => {
      const ping = await rpc('core.ping')
      const { host, worker } = inventory()
      assert(same(ping.dataRoot, data) && ping.profile === 'test' && host?.ParentProcessId === shell.pid &&
        worker?.ParentProcessId === host.ProcessId && worker.ProcessId === ping.pid)
      if (ping.launchId !== state.launchId) report.recoveredWorker = ping.pid
      await exitDesktop(shell)
      await until(() => {
        try { process.kill(ping.pid, 0); return false } catch (e) { return e.code === 'ESRCH' }
      }, 'worker still running', 15000)
      report.normalShutdown = true
    })
  }
  if (running(shell)) {
    if (!report.normalShutdown) {
      for (const [role, item] of Object.entries(inventory())) {
        if (item?.ProcessId) preserveDump(item.ProcessId, role)
      }
      preserveDump(shell.pid, 'shell')
    }
    await check('shell-exit', async () => {
      shell.kill()
      await until(() => !running(shell), 'shell survived cleanup', 6000)
    })
  }
  if (mobile) await check('close-tls', () => mobile.close())
  if (provider?.listening) await check('close-model', async () => {
    provider.closeAllConnections()
    await new Promise(resolve => provider.close(resolve))
  })
  if (shell?.pid) {
    report.shellExit = shell.exitCode
    report.shellSignal = shell.signalCode
    await check('owned-processes', async () => {
      await until(() => inventory().rows.every(row => !row.ExecutablePath || !contained(program, row.ExecutablePath)),
        'owned process still present', 10000, 750)
      report.processesReleased = true
    })
  }
  for (const port of [state.port, state.providerPort, state.transport?.tlsPort, state.transport?.listener]) {
    if (!port) continue
    await check('port-' + port, async () => {
      await until(() => free(port).catch(() => false), 'port remains busy', 5000)
      report.ports.push(port)
    })
  }
  report.confirmed = report.failures.length === 0
  if (!report.confirmed) { process.exitCode = 1; state.passed = false }
  save()
}

try {
  mark('verify-isolated-package')
  prepare()
  mark('inventory')
  const present = inventory().rows
  state.preexisting = present.map(row => ({ name: row.Name, pid: row.ProcessId }))
  assert(!present.length, 'Existing desktop, core, CLI or emulator found')
  await free(19466)
  state.port = await free()
  await start()
  await configure()
  if (editOnly) {
    state.workloadFailures=[]
    await mobile.withConnection(largeEdit)
    await capture()
  } else {
    mark('start-long-observation')
    await mobile.observe(workload)
  }
  assert(!state.workloadFailures.length, 'workload assertions incomplete')
  if (fixtureError) throw fixtureError
  state.passed = true
  mark('assertions-complete')
} catch (error) {
  state.failure = describe(fixtureError ?? error)
  state.passed = false
  console.error(JSON.stringify(state.failure))
  process.exitCode = 1
} finally {
  await cleanup()
  console.log(JSON.stringify({ output, home, passed: state.passed, cleanup: state.cleanup }))
}
