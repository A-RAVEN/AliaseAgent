// Protocol probes only. Never point a socket at a real mobile gateway. The
// hostname is used for TLS and HTTP identity, not for network resolution.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import tls from 'node:tls'
import net from 'node:net'
import https from 'node:https'
import { once } from 'node:events'
import { setTimeout as sleep } from 'node:timers/promises'
import WebSocket from 'ws'
import { Rpc } from './real_core.mjs'

const domain = 'aliasagent-fixture.cpolar.cn'
const origin = 'https://' + domain
const tlsPort = 19466
const host = '127.0.0.1'
const ms = start => Math.round(performance.now() - start)

export async function mobileFixture({ data, cli, state, save, listen }) {
  const dir = path.join(process.env.TEMP, 'aliasagent-mobile-test-tls-a9aefdc3f4cb4bc1b0e3e536c0173d1d')
  const ca = fs.readFileSync(path.join(dir, 'ca.crt'))
  const cert = fs.readFileSync(path.join(dir, 'fixture.crt'))
  const sockets = new Set()
  const report = state.transport = { tlsPort, health: 0, errors: 0, upgrades: 0, heartbeats: [] }
  const marker = path.join(data, 'mobile-fixture-port')
  assert(!fs.existsSync(marker))
  fs.writeFileSync(path.join(data, 'mobile-fixture.json'), JSON.stringify({ origin, tlsPort }), { flag: 'wx' })
  fs.writeFileSync(path.join(data, 'mobile-fixture-ca.pem'), ca, { flag: 'wx' })
  const relay = tls.createServer({ cert, key: fs.readFileSync(path.join(dir, 'fixture.key')) }, client => {
    client.on('error', () => {})
    let port
    try {
      const info = fs.lstatSync(marker)
      assert(info.isFile() && info.size <= 8)
      port = Number(fs.readFileSync(marker, 'ascii').trim())
      assert(client.servername === domain && Number.isInteger(port) && port > 1024 && port <= 65535 &&
        ![tlsPort, state.port, state.providerPort].includes(port))
    } catch { report.errors++; client.destroy(); return }
    report.listener = port
    const upstream = net.connect(port, host)
    for (const [current, other] of [[client, upstream], [upstream, client]]) {
      sockets.add(current)
      current.on('error', () => other.destroy())
      current.on('close', () => { sockets.delete(current); other.destroy() })
    }
    let line = ''
    function observe(chunk) {
      line += chunk.subarray(0, 96 - line.length).toString('ascii')
      if (line.length < 96 && !line.includes('\n')) return
      client.off('data', observe)
      if (line.startsWith('GET /mobile-health HTTP/')) report.health++
      line = ''
    }
    client.on('data', observe)
    client.pipe(upstream).pipe(client)
  })
  relay.on('tlsClientError', () => { report.errors++ })
  await listen(relay, tlsPort)
  const connection = { host, port: tlsPort, ca, servername: domain, rejectUnauthorized: true }
  function request(route, cookie, body) {
    const headers = { Host: domain, Origin: origin, ...(cookie && { Cookie: cookie }) }
    return new Promise((resolve, reject) => {
      const req = https.request({ ...connection, headers, method: body === undefined ? 'GET' : 'POST',
        agent: false, path: route, timeout: 5000 }, response => {
        response.once('error', reject)
        response.once('end', () => resolve(response))
        response.resume()
      })
      req.once('timeout', () => req.destroy(new Error('fixture HTTP timeout')))
      req.once('error', reject)
      req.end(body)
    })
  }
  function grant(response, name) {
    assert.equal(response.statusCode, 204)
    const values = response.headers['set-cookie']?.filter(value => value.startsWith('__Host-aa_' + name + '='))
    assert(values?.length === 1)
    const [cookie, ...attrs] = values[0].toLowerCase().split(';').map(value => value.trim())
    assert(cookie && ['secure', 'httponly', 'samesite=strict', 'path=/'].every(value => attrs.includes(value)))
    return values[0].split(';')[0]
  }
  async function pair() {
    const invite = new URL((await cli(['mobile', 'pair'])).url)
    assert(invite.origin === origin && invite.pathname === '/pair' && invite.hash.length > 1)
    const response = await request('/pair/exchange', null, invite.hash.slice(1))
    return { session: grant(response, 'session'), device: grant(response, 'device') }
  }
  async function renew(device) {
    return grant(await request('/pair/renew', device, ''), 'session')
  }
  async function connect(cookie) {
    const socket = new WebSocket('wss://127.0.0.1:' + tlsPort + '/ws', {
      ca, servername: domain, origin, headers: { Host: domain, Cookie: cookie },
      handshakeTimeout: 5000, rejectUnauthorized: true,
    })
    socket.on('error', () => { report.errors++ })
    await once(socket, 'open')
    report.upgrades++
    return new Rpc(socket)
  }
  async function idle(keepAlive) {
    const socket = tls.connect(connection)
    socket.on('error', () => { report.errors++ })
    await once(socket, 'secureConnect', { signal: AbortSignal.timeout(5000) })
    if (keepAlive) {
      const first = await new Promise((resolve, reject) => {
        let text = ''
        function consume(chunk) {
          text += chunk.toString('latin1')
          const boundary = text.indexOf('\r\n\r\n')
          const size = /^content-length:\s*(\d+)$/im.exec(text)?.[1]
          if (boundary < 0 || !size || text.length < boundary + 4 + Number(size)) return
          socket.off('data', consume)
          resolve(text.slice(0, boundary))
        }
        socket.on('data', consume)
        socket.setTimeout(5000, () => { socket.destroy(); reject(new Error('keep-alive GET timeout')) })
        socket.write('GET /pair HTTP/1.1\r\nHost: ' + domain + '\r\nConnection: keep-alive\r\n\r\n')
      })
      socket.setTimeout(0)
      assert.match(first, /^HTTP\/1\.1 200 /)
      assert.doesNotMatch(first, /^connection:\s*close$/im)
    }
    const started = performance.now()
    socket.resume()
    await once(socket, 'close', { signal: AbortSignal.timeout(135000) })
    const elapsed = ms(started)
    report[keepAlive ? 'keepaliveIdleClosedMs' : 'firstRequestIdleClosedMs'] = elapsed
    save()
    assert(elapsed >= 119000 && elapsed <= 135000, 'unexpected mobile idle interval')
  }
  async function observe(run) {
    const { session, device } = await pair()
    const devices = (await cli(['mobile', 'status'])).devices
    assert.equal(devices.length, 1)
    const resident = await connect(session)
    const ping = async () => {
      const start = performance.now()
      assert.equal((await resident.request('core.ping', {}, 5000)).ok, true)
      return ms(start)
    }
    const guard = new AbortController()
    try {
      report.initialPingMs = await ping()
      const start = performance.now()
      const beat = async () => {
        while (!guard.signal.aborted) {
          await sleep(10000, undefined, { signal: guard.signal })
          const row = { atMs: ms(start), edit: state.edit?.pending === true }
          report.heartbeats.push(row)
          try { row.latencyMs = await ping() }
          catch (error) {
            row.delayed = true
            if (!row.edit || resident.socket.readyState !== WebSocket.OPEN) throw error
          } finally { save() }
        }
      }
      const periodic = beat().catch(error => {
        if (!guard.signal.aborted) { report.heartbeatFailure = error.name; save() }
      })
      const workload = async () => {
        await run({ resident, session, connect, pair, renew })
        await sleep(Math.max(0, 181000 - ms(start)))
      }
      // Collect independent results even if the workload fails mid-run.
      const checks = await Promise.allSettled([idle(false), idle(true), workload(), sleep(181000)])
      guard.abort()
      await periodic
      report.observationMs = ms(start)
      report.finalPingMs = await ping()
      report.samePairedWebSocketStillOpen = resident.socket.readyState === WebSocket.OPEN
      report.newHttpsStatus = (await request('/pair')).statusCode
      const fresh = await connect(session)
      try { report.newPairedSocketAnswered = (await fresh.request('core.ping', {}, 5000)).ok }
      finally { fresh.close() }
      const closed = once(resident.socket, 'close', { signal: AbortSignal.timeout(8000) })
      closed.catch(() => {})
      await cli(['mobile', 'revoke'], { id: devices[0].id })
      report.revokedClose = (await closed)[0]
      report.revokedRenew = (await request('/pair/renew', device, '')).statusCode
      save()
      assert.equal(report.revokedClose, 4003)
      assert.equal(report.revokedRenew, 401)
      for (const check of checks) if (check.status === 'rejected') throw check.reason
      assert(report.observationMs >= 180000 && report.samePairedWebSocketStillOpen &&
        report.newPairedSocketAnswered && report.newHttpsStatus === 200 && !report.heartbeatFailure &&
        report.heartbeats.filter(row => !row.delayed).length >= 10)
    } finally {
      guard.abort()
      resident.close()
    }
  }
  async function withConnection(run) {
    const { session } = await pair()
    const resident = await connect(session)
    try { await run({ resident, session, connect }) }
    finally { resident.close() }
  }
  return { origin, observe, withConnection, async close() {
    for (const socket of sockets) socket.destroy()
    await new Promise(resolve => relay.close(resolve))
  } }
}
