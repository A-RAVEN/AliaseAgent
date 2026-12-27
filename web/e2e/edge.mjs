import fs from 'node:fs';
import path from 'node:path';

/**
 * Locate the local Microsoft Edge executable (`EDGE_PATH` override first,
 * then standard Windows x86/x64 install locations). Returns `null` if absent.
 */
export function findEdgeExecutable() {
  const candidates = [
    process.env.EDGE_PATH,
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  return null;
}

/**
 * Locate Microsoft Edge or throw an actionable error when missing.
 */
export function findEdge() {
  const edge = findEdgeExecutable();
  if (!edge) {
    throw new Error('找不到 msedge.exe：设置 EDGE_PATH 环境变量');
  }
  return edge;
}

/**
 * Locate `pwsh.exe` on PATH, falling back to Windows `powershell.exe`.
 */
export function findPowerShell() {
  const dirs = (process.env.PATH || '').split(path.delimiter).filter(Boolean);
  for (const exe of ['pwsh.exe', 'powershell.exe']) {
    for (const dir of dirs) {
      const full = path.join(dir, exe);
      if (fs.existsSync(full)) return full;
    }
  }
  return 'powershell.exe';
}
