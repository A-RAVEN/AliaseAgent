export function suggestName(base: string, names: string[]) {
  const used = new Set(names.map(name => name.trim()));
  if (!used.has(base)) return base;
  let n = 2;
  while (used.has(base + n)) n++;
  return base + n;
}

export function permissionSummary(tools?: string[]) {
  if (!tools) return '权限待核对';
  const writes = tools.some(tool => ['write_file', 'edit_file', 'apply_patch', 'delete_file'].includes(tool));
  const command = tools.includes('run_command');
  return [command && '可执行命令', writes && '可改文件'].filter(Boolean).join(' · ') || '未选命令或文件写入工具';
}

export function requestId() {
  return crypto.randomUUID?.() ?? Array.from(crypto.getRandomValues(new Uint8Array(16)),
    b => b.toString(16).padStart(2, '0')).join('');
}
