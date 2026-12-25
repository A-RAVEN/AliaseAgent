import { spawnSync } from 'node:child_process';
import { artifact, selection } from './group_run.mjs';

selection(process.env, 'dist', true);
const stages = [
  'node --test e2e/group_run.test.mjs',
  'vitest run',
  'npm run test:native-harness',
  'npm run build:harness',
  'node e2e/layout.mjs',
  'node e2e/tool_results.mjs',
  'node e2e/tool_command_status.mjs',
  'npm run build',
  'node e2e/group.mjs --full',
  'node e2e/chat_ops.mjs',
 ];
const results = [];
const env = { ...process.env };
for (const command of stages) {
  const result = spawnSync(command, { env, shell: true, stdio: 'inherit' });
  results.push({ command, status: result.status, signal: result.signal, error: result.error?.message });
  if (result.status !== 0) {
    process.exitCode = result.status ?? 1;
    break;
  }
  if (command === 'npm run build') {
    const built = artifact('dist');
    results.at(-1).artifact = built;
    env.GROUP_BUILT_SHA256 = built.sha256;
  }
}
console.log(JSON.stringify({ source: 'web-checks', productAcceptance: false,
  results, skipped: stages.slice(results.length) }));
