import { once } from 'node:events'
import assert from 'node:assert/strict'

// The shell has a private redirected stdin for this launch only. Stopping
// core.shutdown directly would race the running shell's crash handler.
export async function exitDesktop(shell) {
  assert(shell.pid && shell.exitCode === null && shell.signalCode === null)
  const signal = AbortSignal.timeout(20000)
  const stopped = once(shell, 'exit', { signal })
  const flushed = once(shell.stdin, 'finish', { signal })
  shell.stdin.end('exit ' + shell.pid + '\n')
  const [[code]] = await Promise.all([stopped, flushed])
  assert.equal(code, 0, 'Desktop did not complete its own graceful shutdown')
}
