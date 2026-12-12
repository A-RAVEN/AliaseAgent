// All command output stays in memory. Return only a small allowlist of
// observations tied to the selected package and its own renderer PIDs.
import { isIP } from 'node:net';

export function networkState(dump) {
  const result = { ready: false, state: dump ? 'default-unavailable' : 'query-failed' };
  const id = /^\s*Active default network:\s*(\d+)\b/im.exec(dump ?? '')?.[1];
  if (!id) return result;
  result.defaultId = Number(id);
  const networks = dump.split(/^\s*NetworkAgentInfo(?=\{|\s+\[)/m).slice(1);
  const block = networks.find(value =>
    (/^\{network\{(\d+)\}/.exec(value)?.[1] ?? /^\s*\[[^\]\n]* - (\d+)\]/.exec(value)?.[1]) === id);
  if (!block) return { ...result, state: 'default-details-unavailable' };
  // Ignore later request logs and snapshots of other networks.
  const row = block.split(/\n\s*(?:Network Requests|Requests:|NetworkAgentInfo|Current Networks:|\n)/i, 1)[0];
  result.connected = /\bCONNECTED\b/.test(row) && !/\bDISCONNECTED\b/.test(row);
  const created = /\bcreated=([0-9T:.+-]+Z)/.exec(row)?.[1];
  if (created && Number.isFinite(Date.parse(created))) result.createdAtMs = Date.parse(created);
  const dns = /\b(?:DnsAddresses|DNS servers)\s*[:=]\s*(?:\[([^\]]*)\]|([^\n}]+))/i.exec(row);
  const addresses = (dns?.[1] ?? dns?.[2] ?? '').split(/[\s,]+/)
    .map(value => value.replace(/^\//, '').split('%')[0])
    .filter(value => isIP(value) && value !== '0.0.0.0' && value !== '::');
  result.dnsCount = addresses.length;
  result.hasEmulatorDns = addresses.some(address => address === '10.0.2.3' || address === '127.0.0.2');
  result.ready = result.connected && addresses.length > 0;
  result.state = result.ready ? 'connected-with-dns' : !result.connected ? 'not-connected'
    : dns ? 'dns-unassigned' : 'dns-field-unavailable';
  return result;
}

function epochMs(line) {
  const epoch = /^\s*(\d{10})\.(\d{3})/.exec(line);
  return epoch ? Number(epoch[1] + epoch[2]) : undefined;
}

const rendererName = /^(?:com\.(?:google\.android\.webview|android\.(?:webview|chrome))|org\.chromium\.webview)(?::sandboxed_process|:privileged_process)/;
const owns = (name, pkg) => name === pkg || rendererName.test(name);
const asLines = value => (value ?? '').split(/\r?\n/);
function lifecycle(events, packageName) {
  const observations = [];
  for (const line of asLines(events)) {
    const event = /\b(am_proc_start|am_proc_bound|am_proc_died|am_kill|am_crash|am_anr)\s*:\s*\[([^\]]+)\]/.exec(line);
    if (!event) continue;
    const fields = event[2].split(',').map(item => item.trim());
    const pid = Number(fields[1]);
    const name = fields[event[1] === 'am_proc_start' ? 3 : 2] ?? '';
    if (!Number.isSafeInteger(pid) || pid < 1 || !owns(name, packageName)) continue;
    observations.push({ pid, name, kind: event[1], time: epochMs(line),
      owned: name === packageName || fields.some(value => value.includes(packageName + '/')) });
  }
  return observations;
}

function timeOf(line, launchAtMs) {
  const time = epochMs(line);
  return time ? { time, sinceLaunchMs: time - launchAtMs } : {};
}

export function runtimeEvents({ events, apk, packageName, pid, launchAtMs }) {
  const relevant = lifecycle(events, packageName);
  const processes = new Map();
  const add = (id, origin) => {
    if (!processes.has(id)) processes.set(id, { pid: id, origin, events: [] });
    return processes.get(id);
  };
  if (pid) add(pid, 'apk-pid');
  for (const event of relevant) {
    if (event.name === packageName && event.kind === 'am_proc_start' && event.time >= launchAtMs - 1000) {
      add(event.pid, 'apk-start');
    } else if (event.owned && rendererName.test(event.name)) {
      add(event.pid, 'apk-service');
    }
  }
  const errors = [];
  for (const line of asLines(apk)) {
    const crash = /\bRenderer process\s*\((\d+)\).*?crash detected(?:.*?\bcode[ :=]+(-?\d+))?/i.exec(line);
    if (crash) {
      const renderer = add(Number(crash[1]), 'apk-renderer-report');
      renderer.report = { ...timeOf(line, launchAtMs), crashCode: crash[2] ? Number(crash[2]) : null };
    }
    const network = /\b(net_error|ssl_error|netError|error[_ ]code)\s*[:=]?\s*(-?\d+)/i.exec(line);
    const name = /\bnet::(ERR_[A-Z0-9_]+)\b/.exec(line)?.[1];
    const type = /Failed to read DnsConfig/i.test(line) ? 'dns-config-unavailable'
      : /(?:certificate|cert_verify|SSL handshake|handshake failed)/i.test(line) ? 'tls'
      : network || name ? 'network' : null;
    if (type && errors.length < 24) errors.push({ ...timeOf(line, launchAtMs), type, name,
      ...(network ? { code: Number(network[2]) } : {}) });
  }
  for (const event of relevant) {
    const target = processes.get(event.pid);
    if (!target) continue;
    target.events.push({ kind: event.kind, time: event.time, sinceLaunchMs: event.time - launchAtMs });
  }
  return { processes: [...processes.values()], errors };
}

// Only record fields from PID- and package-matched records. The text of a
// process description, command line, trace path or package list is private.
function exitRecord(dump, process, packageName) {
  if (dump === null) return { state: 'query-failed' };
  if (/Permission Denial|Permission denied/i.test(dump)) return { state: 'denied' };
  const records = dump.split(/ApplicationExitInfo\s*#\d+:?/i).slice(1);
  for (const text of records) {
    const name = /\bprocess=([^\s,]+)/.exec(text)?.[1] ?? '';
    if (Number(/\bpid=(\d+)/.exec(text)?.[1]) !== process.pid) continue;
    if (process.origin.startsWith('apk-pid') || process.origin === 'apk-start') {
      if (name !== packageName) continue;
    } else if (!rendererName.test(name)) continue;
    const number = re => Number(re.exec(text)?.[1] ?? NaN);
    const timestamp = /\btimestamp=([\d-]{10} [\d:.]+)/.exec(text)?.[1];
    const trace = /\btrace(?:File)?=([^\s,]+)/.exec(text)?.[1];
    return { state: 'record-found', timestamp, reason: number(/\breason=(\d+)/),
      subreason: number(/\bsubreason=(\d+)/), status: number(/\bstatus=(-?\d+)/),
      trace: trace === 'null' ? 'none' : trace ? 'referenced' : 'unknown',
      path: allowedTrace(trace) };
  }
  return { state: records.length ? 'no-matching-record' : 'no-records' };
}

function allowedTrace(path) {
  return /^\/data\/(?:tombstones\/tombstone_\d+|anr\/anr_[\d-_.:]+)$/.test(path ?? '') ? path : undefined;
}

function crashReport(dump, process, packageName) {
  const report = { buffer: dump === null ? 'query-failed' : 'no-matching-report' };
  for (const block of (dump ?? '').split(/\*{3} \*{3} \*{3}|(?=^.*\bpid: \d+, tid:)/m)) {
    const owner = /\bpid:\s*(\d+),[^\n]+>>>\s*(\S+)\s*<<</.exec(block);
    if (!owner || Number(owner[1]) !== process.pid || !owns(owner[2], packageName)) continue;
    report.buffer = 'owned-native-crash';
    report.signal = Number(/\bsignal (\d+)\b/.exec(block)?.[1] ?? NaN);
    report.path = allowedTrace(/Tombstone written to:\s*(\S+)/.exec(block)?.[1]);
    report.frames = filteredFrames(block);
    break;
  }
  return report;
}

function filteredFrames(text) {
  const lines = [];
  for (const line of asLines(text)) {
    const frame = /#(\d{2,3})\s+pc\s+([0-9a-f]+)\s+(\S+)/i.exec(line);
    if (frame) {
      const library = frame[3].split('/').pop();
      lines.push('#' + frame[1] + ' pc ' + frame[2] + ' ' +
        (/^[\w.-]+\.(?:so|apk)$/.test(library) ? library : 'unknown'));
    }
    if (lines.length >= 80) break;
  }
  return lines;
}

export async function collectRuntime({ read, pid, packageName, launchAtMs, save }) {
  const query = (...args) => read(...args).catch(() => null);
  const [events, apk, exits, crash] = await Promise.all([
    query('logcat', '-b', 'events', '-d', '-v', 'epoch', '-t', '5000',
      'am_proc_start:I', 'am_proc_bound:I', 'am_proc_died:I', 'am_kill:I', 'am_crash:I', 'am_anr:I', '*:S'),
    pid ? query('logcat', '-d', '-v', 'epoch', '--pid=' + pid, '-t', '1200') : null,
    query('dumpsys', 'activity', 'exit-info', packageName),
    query('logcat', '-b', 'crash', '-d', '-v', 'epoch', '-t', '600'),
  ]);
  const report = runtimeEvents({ events, apk, packageName, pid, launchAtMs });
  report.state = events === null || apk === null ? 'partial' : 'read';
  report.eventLog = events === null ? 'query-failed' : 'read';
  report.apkLog = apk === null ? 'unavailable' : 'read';
  for (const process of report.processes) {
    const renderer = lifecycle(events, packageName).find(event =>
      event.pid === process.pid && rendererName.test(event.name));
    let exit = exitRecord(exits, process, packageName);
    if (renderer && exit.state !== 'record-found') {
      const provider = renderer.name.split(':')[0];
      exit = exitRecord(await query('dumpsys', 'activity', 'exit-info', provider), process, packageName);
    }
    const { path: trace, ...summary } = exit;
    process.exit = summary;
    const { path: tombstone, frames, ...buffer } = crashReport(crash, process, packageName);
    process.crash = buffer;
    const file = trace ?? tombstone;
    let filtered = frames ?? [];
    if (file) {
      const bytes = await query('head', '-c', '65536', file);
      if (!bytes) process.dump = 'not-readable';
      else if (Number(/\bpid:\s*(\d+)/.exec(bytes)?.[1]) !== process.pid) process.dump = 'owner-unconfirmed';
      else {
        process.dump = 'readable';
        filtered = filteredFrames(bytes);
      }
    } else if (process.report || process.crash.buffer === 'owned-native-crash' || exit.reason === 5) {
      const names = await query('ls', '-1', '/data/tombstones');
      process.dump = names === null || /(?:denied|not permitted)/i.test(names)
        ? 'tombstones-inaccessible' : 'no-owned-tombstone-reference';
    } else process.dump = 'not-referenced';
    if (filtered.length) {
      try {
        save('native-' + process.pid + '-frames.txt', filtered.join('\n') + '\n');
        process.crash.savedFrames = filtered.length;
      } catch { process.crash.saveFailed = true; }
    }
  }
  return report;
}
