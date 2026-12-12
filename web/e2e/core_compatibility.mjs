import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import { REPO_ROOT, startRealCore } from './real_core.mjs';
import { runChatCompatibility } from './core_compat_chat.mjs';
import { runCompactionCompatibility } from './core_compat_compaction.mjs';
import { nativeTarget, startNative, readCliEvidence } from './core_compat_native.mjs';

// Protocol checks are independent of the packaged CLI and GUI acceptance.
// --scenario chat|compaction runs one missing protocol group.
// --release DIR --stage5-checkpoint FILE --evidence-only reads past CLI
// observations without launching a core, replaying calls or starting a gateway.
const { values } = parseArgs({ options: {
  release: { type: 'string' },
  core: { type: 'string' },
  'core-arg': { type: 'string', multiple: true },
  report: { type: 'string' },
  scenario: { type: 'string' },
  'stage5-checkpoint': { type: 'string' },
  'evidence-only': { type: 'boolean' },
} });
if ((values.release && values.core) || (values['core-arg'] && !values.core)) {
  throw new Error('选择 --release 或 --core；--core-arg 只能搭配 --core');
}
const scenarios = { chat: runChatCompatibility, compaction: runCompactionCompatibility };
const checkpoint = values['stage5-checkpoint'];
const readOnly = values['evidence-only'];
if (values.scenario !== undefined && !Object.hasOwn(scenarios, values.scenario)) {
  throw new Error('--scenario 只接受 chat 或 compaction');
}
if ((checkpoint !== undefined && !checkpoint.trim()) ||
    (readOnly && (!checkpoint || values.scenario)) ||
    (checkpoint && (!values.release || (!readOnly && !values.scenario)))) {
  throw new Error('--stage5-checkpoint 须搭配 --release，并选 --evidence-only 或 --scenario');
}

function digest(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

function target() {
  if (values.release) {
    const programRoot = fs.realpathSync.native(path.resolve(values.release));
    const manifestPath = path.join(programRoot, 'release-manifest.json');
    const raw = fs.readFileSync(manifestPath);
    const manifest = JSON.parse(raw.toString('utf8'));
    if (Object.hasOwn(manifest, 'nativeRust') || Object.hasOwn(manifest, 'worker')) {
      return nativeTarget(programRoot, manifest, createHash('sha256').update(raw).digest('hex'));
    }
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
const native = selected.identity.kind === 'native-release';
if (checkpoint && !native) throw new Error('阶段五 CLI 记录需要原生发布清单');
if (native && values.report) {
  const parent = fs.realpathSync.native(path.dirname(path.resolve(values.report)));
  const relative = path.relative(selected.identity.programRoot, parent);
  if (fs.existsSync(values.report) || (!path.isAbsolute(relative) &&
      relative !== '..' && !relative.startsWith('..' + path.sep))) {
    throw new Error('原生候选报告必须使用包外的新文件，避免覆盖已有证据');
  }
}
const report = { target: selected.identity, startedAt: new Date().toISOString(), scenarios: {} };
if (native) report.protocolLaunches = [];
if (checkpoint) report.cliEvidence = readCliEvidence(checkpoint, selected.identity);
const startCore = options => native
  ? startNative(options, selected, report.protocolLaunches, values.report)
  : startRealCore({ ...options, coreCommand: selected.command });
try {
  for (const [name, run] of Object.entries(scenarios)) {
    if (readOnly || (values.scenario && name !== values.scenario)) continue;
    try {
      report.scenarios[name] = { passed: true, observations: await run({ startCore }) };
    } catch (error) {
      report.scenarios[name] = { passed: false, error: error.message };
      console.error(error);
      process.exitCode = 1;
      if (report.protocolLaunches?.some(entry => !entry.cleaned)) break;
    }
  }
  report.pendingProtocol = Object.keys(scenarios).filter(name => !Object.hasOwn(report.scenarios, name));
  const failed = Object.values(report.scenarios).some(scenario => !scenario.passed);
  report.passed = failed ? false : report.pendingProtocol.length ? null : true;
} finally {
  report.finishedAt = new Date().toISOString();
  const json = JSON.stringify(report, null, 2) + '\n';
  if (values.report) fs.writeFileSync(values.report, json, { flag: native ? 'wx' : 'w' });
  process.stdout.write(json);
}
