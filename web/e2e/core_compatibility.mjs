import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import { REPO_ROOT, startRealCore } from './real_core.mjs';
import { runChatCompatibility } from './core_compat_chat.mjs';
import { runCompactionCompatibility } from './core_compat_compaction.mjs';

const { values } = parseArgs({ options: {
  release: { type: 'string' },
  core: { type: 'string' },
  'core-arg': { type: 'string', multiple: true },
  report: { type: 'string' },
} });
if ((values.release && values.core) || (values['core-arg'] && !values.core)) {
  throw new Error('选择 --release 或 --core；--core-arg 只能搭配 --core');
}

function digest(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

function target() {
  if (values.release) {
    const programRoot = fs.realpathSync.native(path.resolve(values.release));
    const manifestPath = path.join(programRoot, 'release-manifest.json');
    const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
    const executable = path.resolve(programRoot, manifest.runtime);
    const kernel = path.resolve(programRoot, manifest.core);
    return {
      identity: {
        kind: 'release', version: manifest.version, programRoot, executable,
        manifestSha256: digest(manifestPath), runtimeSha256: digest(executable),
        coreSha256: digest(kernel),
      },
      command: { executable, args: [kernel], programRoot, webRoot: path.resolve(programRoot, manifest.webRoot) },
    };
  }
  if (values.core) {
    const executable = fs.realpathSync.native(path.resolve(values.core));
    return {
      identity: { kind: 'candidate', executable, sha256: digest(executable) },
      command: { executable, args: values['core-arg'] ?? [] },
    };
  }
  return { identity: {
    kind: 'source', root: REPO_ROOT,
    revision: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: REPO_ROOT, encoding: 'utf8' }).trim(),
    modified: Boolean(execFileSync('git', ['status', '--porcelain'], { cwd: REPO_ROOT, encoding: 'utf8' }).trim()),
  } };
}

const selected = target();
const report = { target: selected.identity, startedAt: new Date().toISOString(), scenarios: {} };
const startCore = options => startRealCore({ ...options, coreCommand: selected.command });
try {
  for (const [name, run] of Object.entries({
    chat: runChatCompatibility, compaction: runCompactionCompatibility,
  })) {
    try {
      report.scenarios[name] = { passed: true, observations: await run({ startCore }) };
    } catch (error) {
      report.scenarios[name] = { passed: false, error: error.message };
      console.error(error);
      process.exitCode = 1;
    }
  }
  report.passed = Object.values(report.scenarios).every(scenario => scenario.passed);
} finally {
  report.finishedAt = new Date().toISOString();
  const json = JSON.stringify(report, null, 2) + '\n';
  if (values.report) fs.writeFileSync(values.report, json);
  process.stdout.write(json);
}
