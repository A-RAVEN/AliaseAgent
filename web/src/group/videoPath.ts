export type VideoPathMatch = { path: string; start: number; end: number };

const maxLength = 4096;

// 允许路径前有短说明（旧语义：分隔符/引号前的中文说明），也允许中文紧邻盘符。
// 盘符或 `./` `../` 开头的路径允许内部空格；裸文件名不带空白。
const plainPath = /^(?:(?![A-Za-z]:[\\/]|["“']|\.{1,2}[\\/])(.{1,120}?(?:[：:，,？?！!\s]|(?=["“'])|(?=[A-Za-z]:[\\/]))))?((?:[A-Za-z]:[\\/][^"“”'：:?？!！，,。、；;\r\n]+?|\.{1,2}[\\/][^"“”'：:?？!！，,。、；;\r\n]+?|[^"“”'：:?？!！，,。、；;\s]+?)\.mp4)(.*)$/iu;

const quotedPath = /^(?:(?![A-Za-z]:[\\/]|["“']|\.{1,2}[\\/])(.{1,120}?(?:[：:，,？?！!\s]|(?=["“'])|(?=[A-Za-z]:[\\/]))))?(["“'])((?:[A-Za-z]:[\\/][^"“”'：:?？!！\r\n]+?|\.{1,2}[\\/][^"“”'：:?？!！\r\n]+?|[^"“”'：:?？!！\r\n]+?)\.mp4)(["”'])(.*)$/iu;

const trailing = /^[\s，。！？?!,.、；;…~]*$/u;
const command = /(?:^|[\s:：，,;；]|[\u4e00-\u9fff])(?:ffmpeg|ffplay|ffprobe|cat|type|dir|copy|echo|start|python|cmd|powershell|pwsh|bash|sh|ls|grep|sed|awk|curl|wget|git|node|npm|del|move|rename|mkdir|rmdir|rm|cp|mv|find|findstr|where|tasklist|certutil|Get-\w+)\s/i;
const logLine = /^(?:INFO|TRACE|DEBUG|WARN|ERROR|LOG|PS\b|[>$#\[])/i;
const leading = /^(?:代码|示例|日志|错误|命令|路径示例|输出|\d{4}-\d\d-\d\d|\d+:\d+|\[)/;

function validPrefix(prefix: string, end: string): boolean {
  if (/["“”']/.test(prefix)) return false;
  if (/[\\/]/.test(prefix)) return false;
  if (/\.[a-z0-9]{1,12}(?=$|[，,、;；\s])|^\s*[-+]|[{}()[\]]/i.test(prefix)) return false;
  if (!/[\u4e00-\u9fff]/u.test(prefix) && /[:：]/.test(prefix) && !/[?？]/.test(prefix+end)) return false;
  if (logLine.test(prefix)) return false;
  if (command.test(prefix)) return false;
  if (/(?:日志|命令|代码|输出|示例|错误|INFO|TRACE|DEBUG|WARN|ERROR|LOG)\s*[:：]/i.test(prefix)) return false;
  if (prefix && !/[：:，,？?！!]/.test(prefix) && !/[\u4e00-\u9fff]/.test(prefix) && !/[?？]/.test(end)) return false;
  return true;
}

function accept(
  base: number,
  prefix: string,
  open: string,
  path: string,
  close: string,
  end: string,
): VideoPathMatch | undefined {
  if (!path || (open === '“' ? '”' : open) !== close) return undefined;
  if (/^[\\/]/.test(path)) return undefined;
  if (/^[A-Za-z]:[\\/]/.test(path)) {
    // 盘符后不允许再出现多余冒号或重复分隔符。
    if (path.slice(2).includes(':')) return undefined;
    if (/^[\\/]/.test(path.slice(3))) return undefined;
  } else if (path.includes(':')) {
    return undefined;
  }
  if (prefix && !open && /^[a-z]:/i.test(path) && /[a-z0-9_./\\-]$/i.test(prefix)) return undefined;
  if (/\s\.{1,2}[\\/]|[\\/]{2}|(?:^|[\\/])(?:con|prn|aux|nul|com\d|lpt\d)(?:\.|[\\/]|$)/iu.test(path)) return undefined;
  if (path.trim() !== path) return undefined;
  if (end && !trailing.test(end)) return undefined;
  if (!validPrefix(prefix, end)) return undefined;
  const start = base + prefix.length;
  return { path, start, end: start + path.length + (open ? 2 : 0) };
}

export function mp4(text: string): VideoPathMatch | undefined {
  if (!text || text.length > maxLength) return undefined;
  if (/[\p{Cc}\u2028\u2029]/u.test(text)) return undefined;
  if (/[`<>|*=]/.test(text)) return undefined;
  if (/[A-Za-z][A-Za-z0-9+.-]*:\/\//i.test(text)) return undefined;
  if ((text.match(/[a-z]:[\\/]/gi)?.length ?? 0) > 1 || /[;&$]/.test(text.replace(/[;]+$/,''))) return undefined;
  if (text.includes('\\\\')) return undefined;
  const lower = text.toLowerCase();
  const at = lower.indexOf('.mp4');
  if (at < 0 || lower.indexOf('.mp4', at + 4) !== -1) return undefined;
  const line = text.trim();
  if (!line || leading.test(line)) return undefined;
  const base = text.length - text.trimStart().length;

  // 先按成对引号解析（旧语义：范围含引号），再按裸路径解析；两种都要求整句校验通过。
  const quoted = quotedPath.exec(line);
  if (quoted) {
    const result = accept(base, quoted[1] ?? '', quoted[2] ?? '', quoted[3] ?? '', quoted[4] ?? '', quoted[5] ?? '');
    if (result) return result;
  }
  const plain = plainPath.exec(line);
  if (plain) {
    const result = accept(base, plain[1] ?? '', '', plain[2] ?? '', '', plain[3] ?? '');
    if (result) return result;
  }
  return undefined;
}
