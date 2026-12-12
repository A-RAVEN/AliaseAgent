import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

export async function openProcessObserver() {
  const script = fileURLToPath(new URL('./rust_listener_process_observer.ps1', import.meta.url));
  const child = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-File', script], {
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  let stderr = '';
  child.stderr.setEncoding('utf8').on('data', (chunk) => { stderr = (stderr + chunk).slice(-2000); });
  const pending = new Map();
  let nextId = 0;
  let processError;
  const requests = createInterface({ input: child.stdout });

  function settle(id, error, value) {
    const entry = pending.get(id);
    if (!entry) return;
    clearTimeout(entry.timer);
    pending.delete(id);
    if (error) entry.reject(error);
    else entry.resolve(value);
  }

  function rejectPending(error) {
    processError = error;
    for (const id of pending.keys()) settle(id, error);
  }

  function response(id, label, timeoutMs) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => settle(id, new Error(`Windows process observer timed out: ${label}`)), timeoutMs);
      pending.set(id, { timer, resolve, reject });
    });
  }

  requests.on('line', (line) => {
    try {
      const reply = JSON.parse(line);
      if (reply.ready) settle(0, null);
      else settle(reply.id, reply.error && new Error(reply.error), reply.value);
    } catch (error) {
      rejectPending(error);
    }
  });
  child.on('error', rejectPending);
  child.stdin.on('error', rejectPending);
  const closed = new Promise((resolve) => child.once('close', (code, signal) => {
    rejectPending(new Error(`Windows process observer exited (${code ?? signal}): ${stderr.trim()}`));
    resolve(code);
  }));

  async function close() {
    child.stdin.end();
    const timer = setTimeout(() => child.kill(), 8000);
    try {
      if (await closed !== 0) throw processError;
    } finally {
      clearTimeout(timer);
    }
  }

  try {
    await response(0, 'startup', 15000);
  } catch (error) {
    await close().catch(() => {});
    throw error;
  }

  function request(operation, args) {
    if (processError) throw processError;
    const id = ++nextId;
    const reply = response(id, `${operation} ${args.pid}`, 8000);
    child.stdin.write(JSON.stringify({ id, operation, ...args }) + '\n', (error) => {
      if (error) settle(id, error);
    });
    return reply;
  }

  const workerRequest = (operation, process) => request(operation, {
    pid: process.ProcessId,
    parentPid: process.ParentProcessId,
    executable: process.ExecutablePath,
    creationDate: process.CreationDate,
  });

  return {
    inspect: (pid) => request('inspect', { pid }),
    trackWorker: (pid) => request('track', { pid }),
    workerRunning: (worker) => workerRequest('running', worker),
    terminateWorker: (worker) => workerRequest('terminate', worker),
    close,
  };
}
