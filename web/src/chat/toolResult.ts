// 工具结果的**纯解析**（change `improve-chat-tool-experience` 3.3）：
//   - 命令结果的退出码 / 超时标记（`composeCommandResultText` 写进正文的最后两行）；
//   - 空输出流的 spill 引用在正常阅读区隐藏，完整原文留给显式展开的排查区；
//   - MCP 原始响应 → 默认解包文本（原文仍保留给「查看原始响应」）；
//   - 可点击来源只认 HTTP(S)（`javascript:` / `data:` 等一律按纯文本）；
//   - 差异行号与增删行统计。
//
// 这里不渲染、不请求图片；渲染在 `ToolCard`，受控图片 RPC 在 `toolImage.ts`。
import type { EditHunkModel, ResultItemModel, ToolCardModel, ToolStatus } from './model';

export interface CommandStatus {
  /** `running` = 工具还在执行；`done` = 调度完成且退出码 0；`exit` = 非零退出； */
  kind: 'running' | 'done' | 'exit' | 'timeout' | 'failed';
  exitCode: number | null;
  durationMs: number | null;
}

const kTimeoutPattern = /\[timed out after (\d+)ms\]/i;
const kExitCodePattern = /\[exit code: (-?\d+)\]/i;

/** AliasAgent 应用桥暴露的内置命令工具：外部 Codex 记录为 `mcp:aliasagent/run_command`。 */
const kAppBridgeCommandPattern = /^mcp:aliasagent\/run_command$/;

/** `run_command` / 外部 Codex `command` / 应用桥别名都算命令工具。 */
export function isCommandTool(toolName: string | null | undefined): boolean {
  return (
    toolName === 'run_command' ||
    toolName === 'command' ||
    (typeof toolName === 'string' && kAppBridgeCommandPattern.test(toolName))
  );
}

export interface CommandBackendMeta {
  /** 面向用户的后端归属标签。 */
  backendLabel: string;
  /** true = 外部 Codex 原生命令：不受本应用工作区范围限制。 */
  isExternalNative: boolean;
  /** 实际执行目录；无目录（缺字段 / 非字符串 / 空串）时为 null。 */
  directory: string | null;
}

function commandDirValue(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

/**
 * 执行目录：依次看顶层 `cwd`、`workdir` 与嵌套 `arguments.cwd`、`arguments.workdir`
 * （内置 `run_command` 用顶层 `workdir`，应用桥 `mcp:aliasagent/run_command` 落库为
 * 嵌套 `arguments.workdir`，外部 Codex 原生 `command` 用顶层 `cwd`）。
 * 去首尾空白，空串视为无目录；解不出时返回 null。
 */
export function extractCommandDir(input: unknown): string | null {
  if (input === null || input === undefined || typeof input !== 'object' || Array.isArray(input)) {
    return null;
  }
  const record = input as Record<string, unknown>;
  const nested = record.arguments;
  const nestedRecord =
    nested !== null && typeof nested === 'object' && !Array.isArray(nested)
      ? (nested as Record<string, unknown>)
      : null;
  return (
    commandDirValue(record.cwd) ??
    commandDirValue(record.workdir) ??
    commandDirValue(nestedRecord?.cwd) ??
    commandDirValue(nestedRecord?.workdir)
  );
}

/**
 * 命令工具卡的后端归属与执行目录（只读解析）：
 *   - `run_command` → 内置命令 · 工作区范围；
 *   - `mcp:aliasagent/run_command` → 应用桥命令 · 工作区范围；
 *   - `command` → Codex 原生命令 · 不受工作区限制（`isExternalNative`）。
 * 非命令工具返回 null（普通工具卡不受影响）；历史旧记录缺字段时仅 directory 为 null。
 */
export function commandBackendMeta(
  toolName: string | null | undefined,
  input: Record<string, unknown> | null | undefined,
): CommandBackendMeta | null {
  const directory = extractCommandDir(input);
  if (toolName === 'run_command') {
    return { backendLabel: '内置命令 · 工作区范围', isExternalNative: false, directory };
  }
  if (typeof toolName === 'string' && kAppBridgeCommandPattern.test(toolName)) {
    return { backendLabel: '应用桥命令 · 工作区范围', isExternalNative: false, directory };
  }
  if (toolName === 'command') {
    return { backendLabel: 'Codex 原生命令 · 不受工作区限制', isExternalNative: true, directory };
  }
  return null;
}

/**
 * 命令状态标记所在的正文：应用桥把内置命令结果包在 MCP `{content:[...]}` 里，
 * 判定前先解包；内置工具与外部 `command` 的结果本来就是纯文本。
 */
function commandResultText(tool: ToolCardModel): string {
  const raw = tool.result ?? tool.resultPreview ?? '';
  return isCommandTool(tool.toolName) && isMcpTool(tool.toolName)
    ? unwrapMcpResult(raw).text
    : raw;
}

/**
 * 从工具状态与结果正文解析命令终态。
 *
 * 旧记录 / 外部 `command` 没有结构化字段，只能看正文里的标记；没有标记时按
 * `status` 判定（`error` = 失败，`done` = 调度完成、退出码按 0 呈现）。
 * 结果里的标记由 核心写出，两处文案必须保持一致（Web 侧有测试钉住）。
 */
export function commandStatus(tool: ToolCardModel): CommandStatus {
  // 执行中优先：迟到的结果正文（或正文里恰好出现标记文本）不能把还在跑的卡
  // 提前判成终态；摘要与卡头都以这个状态为准。
  if (tool.status === 'executing') {
    return { kind: 'running', exitCode: null, durationMs: null };
  }
  const text = commandResultText(tool);
  const timeout = kTimeoutPattern.exec(text);
  if (timeout) {
    return {
      kind: 'timeout',
      exitCode: null,
      durationMs: Number(timeout[1]) || 0,
    };
  }
  const exit = kExitCodePattern.exec(text);
  if (exit) {
    const code = Number(exit[1]);
    return {
      kind: code === 0 ? 'done' : 'exit',
      exitCode: code,
      durationMs: null,
    };
  }
  if (tool.status === 'error') {
    return { kind: 'failed', exitCode: null, durationMs: null };
  }
  return { kind: 'done', exitCode: 0, durationMs: null };
}

/** 卡头状态徽标：只在有状态依据时出现（非命令 / 普通完成不占位）。 */
export function commandStatusLabel(status: CommandStatus): string | null {
  switch (status.kind) {
    case 'timeout':
      return status.durationMs !== null && status.durationMs > 0
        ? `超时 ${status.durationMs}ms`
        : '超时';
    case 'exit':
      return status.exitCode !== null ? `退出码 ${status.exitCode}` : '命令失败';
    case 'failed':
      return '命令失败';
    default:
      return null;
  }
}

/** 详情里的完整命令状态（调度完成 / 非零退出 / 超时三态可区分）。 */
export function commandStatusDetail(tool: ToolCardModel): string | null {
  if (!isCommandTool(tool.toolName)) return null;
  const status = commandStatus(tool);
  switch (status.kind) {
    case 'running':
      return '命令状态：执行中（还没有退出码）';
    case 'done':
      return status.exitCode !== null ? `命令状态：调度完成（退出码 ${status.exitCode}）` : '命令状态：调度完成';
    case 'exit':
      return `命令状态：非零退出（退出码 ${status.exitCode}）`;
    case 'timeout':
      return status.durationMs !== null && status.durationMs > 0
        ? `命令状态：超时（${status.durationMs}ms 后终止）`
        : '命令状态：超时';
    case 'failed':
      return '命令状态：失败（结果里没有退出码 / 超时标记）';
  }
}

/**
 * 卡头与轮次摘要共用的终态（单一来源）：命令的非零退出 / 超时 / 无标记失败都算
 * `error`；MCP 结果自报 `isError` 也算失败；`executing` 永远原样保留 —— 迟到的
 * 结果不能把还在跑的卡改判成终态。
 */
export function effectiveToolStatus(tool: ToolCardModel): ToolStatus {
  if (tool.status === 'executing') return 'executing';
  if (isCommandTool(tool.toolName)) {
    const kind = commandStatus(tool).kind;
    if (kind === 'exit' || kind === 'timeout' || kind === 'failed') return 'error';
  }
  if (isMcpTool(tool.toolName)) {
    const raw = tool.result ?? tool.resultPreview ?? '';
    if (unwrapMcpResult(raw).isError) return 'error';
  }
  return tool.status === 'error' ? 'error' : 'done';
}

/** 核心写在结果正文里的 spill 引用行。 */
const kSpillRefsPrefix = '[spill refs:';
const kSpillRefsSuffix =
  ' — read any byte range back with read_spill(ref, offset, limit)]';

interface ParsedSpillRef {
  text: string;
  totalBytes: number;
}

/**
 * 一条引用行 → 去掉 0 字节流后的行；`null` = 整行只引用空流，正常阅读区不展示。
 * 认不出格式的行原样返回（不为藏空路径而丢内容）。
 */
function filterEmptySpillRefLine(line: string): string | null {
  if (!line.startsWith(kSpillRefsPrefix) || !line.endsWith(kSpillRefsSuffix)) {
    return line;
  }
  let body = line
    .slice(kSpillRefsPrefix.length, line.length - kSpillRefsSuffix.length)
    .trim();
  // 容忍行尾多写的一个右括号：多这一层时不把空流路径留在阅读区。
  if (body.endsWith(']')) body = body.slice(0, -1).trimEnd();
  const pattern = /(?:^|;\s*)(stdout|stderr)=(.+?) \((\d+) bytes, (\d+) omitted\)/g;
  const entries: ParsedSpillRef[] = [];
  let cursor = 0;
  for (const match of body.matchAll(pattern)) {
    const index = match.index ?? 0;
    // 中间夹了认不出的文本：整行原样保留，不冒险重建。
    if (body.slice(cursor, index).trim().length > 0) return line;
    entries.push({
      text: match[0].replace(/^;\s*/, ''),
      totalBytes: Number(match[3]),
    });
    cursor = index + match[0].length;
  }
  if (entries.length === 0 || body.slice(cursor).trim().length > 0) return line;
  const kept = entries.filter((entry) => entry.totalBytes > 0);
  if (kept.length === entries.length) return line;
  if (kept.length === 0) return null;
  return `${kSpillRefsPrefix} ${kept.map((entry) => entry.text).join('; ')}${kSpillRefsSuffix}`;
}

/**
 * 正常阅读区的命令结果：去掉空输出流的 spill 引用（0 字节文件的路径没有阅读
 * 价值，真实 GUI 验收里它把 `[exit code]` 挤到两条路径后面）。原文不丢——
 * [commandResultView] 的 `raw` 仍带着完整整段，只出现在显式展开的排查区。
 */
export function stripEmptyCommandSpillRefs(text: string): string {
  if (!text.includes(kSpillRefsPrefix)) return text;
  const kept: string[] = [];
  let changed = false;
  for (const line of text.split('\n')) {
    const next = filterEmptySpillRefLine(line);
    if (next === null) {
      changed = true;
      continue;
    }
    if (next !== line) changed = true;
    kept.push(next);
  }
  return changed ? kept.join('\n') : text;
}

export interface CommandResultView {
  /** 正常阅读区正文（空流引用已去掉）。 */
  text: string;
  /** 完整命令原文（含空流引用；应用桥命令先解包 MCP 外壳），只放在显式展开的排查区。 */
  raw: string;
}

/** 命令卡正文与原文的唯一出口：与 [commandStatus] 共用同一份正文解包。 */
export function commandResultView(tool: ToolCardModel): CommandResultView {
  const raw = commandResultText(tool);
  return {
    text: stripEmptyCommandSpillRefs(raw),
    raw,
  };
}

/** MCP 工具：`mcp__<server>__<tool>`（内置）或 `mcp:<server>/<tool>`（外部 Codex）。 */
export function isMcpTool(toolName: string | null | undefined): boolean {
  if (typeof toolName !== 'string') return false;
  return toolName.startsWith('mcp__') || toolName.startsWith('mcp:');
}

export interface McpResultView {
  /** 默认展示的解包文本。 */
  text: string;
  /** 原始响应（永远可查）。 */
  raw: string;
  /** true = 解包文本与原文不同，界面提供「查看原始响应」。 */
  hasRawToggle: boolean;
  /** 响应自身声明失败（`isError=true` / `error` 字段）。 */
  isError: boolean;
}

function textFromMcpContent(content: unknown): string {
  if (typeof content === 'string') return content;
  if (!Array.isArray(content)) return '';
  const parts: string[] = [];
  for (const block of content) {
    if (typeof block === 'string') {
      if (block.length > 0) parts.push(block);
      continue;
    }
    if (block === null || typeof block !== 'object' || Array.isArray(block)) continue;
    const record = block as Record<string, unknown>;
    const type = typeof record.type === 'string' ? record.type : '';
    if (type === 'text' && typeof record.text === 'string') {
      if (record.text.length > 0) parts.push(record.text);
      continue;
    }
    // 非文本块不静默丢：写出类型，原文里仍可核对完整内容。
    parts.push(`[${type.length > 0 ? type : 'unknown'} 内容，原始响应里可查]`);
  }
  return parts.join('\n\n');
}

function tryParseJson(raw: string): unknown {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return undefined;
  try {
    return JSON.parse(trimmed) as unknown;
  } catch {
    return undefined;
  }
}

/**
 * MCP 结果默认解包：兼容 `{content:[...]}`、`{result:{...}}`、直接文本与
 * `structuredContent`。解不出结构化内容时退回原文（不丢内容）。
 */
export function unwrapMcpResult(raw: string): McpResultView {
  const parsed = tryParseJson(raw);
  if (parsed === undefined || parsed === null || typeof parsed !== 'object') {
    return { text: raw, raw, hasRawToggle: false, isError: false };
  }
  if (Array.isArray(parsed)) {
    const text = textFromMcpContent(parsed);
    return {
      text: text.length > 0 ? text : raw,
      raw,
      hasRawToggle: text.length > 0 && text !== raw,
      isError: false,
    };
  }
  const record = parsed as Record<string, unknown>;
  let text = textFromMcpContent(record.content);
  if (text.length === 0 && record.result !== undefined) {
    const nested = record.result;
    if (typeof nested === 'string') text = nested;
    else if (nested !== null && typeof nested === 'object') {
      const nestedRecord = nested as Record<string, unknown>;
      text = textFromMcpContent(nestedRecord.content);
      if (text.length === 0 && nestedRecord.structuredContent !== undefined) {
        text = JSON.stringify(nestedRecord.structuredContent);
      }
      if (typeof nestedRecord.error === 'string' && nestedRecord.error.length > 0) {
        text = nestedRecord.error;
      }
    }
  }
  if (text.length === 0 && record.structuredContent !== undefined) {
    text = JSON.stringify(record.structuredContent);
  }
  if (text.length === 0 && typeof record.error === 'string') text = record.error;
  const isError = record.isError === true;
  return {
    text: text.length > 0 ? text : raw,
    raw,
    hasRawToggle: text.length > 0 && text !== raw,
    isError,
  };
}

/**
 * 只放行 HTTP(S) 的可点击来源。
 *
 * 拒绝 `javascript:` / `data:` / `file:`、带用户名密码的 URL 与解析失败的字符串；
 * 被拒绝的 URL 仍以纯文本显示（不静默丢来源）。
 */
export function safeHttpUrl(raw: string | null | undefined): string | null {
  if (typeof raw !== 'string') return null;
  const value = raw.trim();
  if (value.length === 0) return null;
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
  if (url.username.length > 0 || url.password.length > 0) return null;
  return value;
}

/** 来源项的展示文本（链接标题缺失时用 URL，二者都没有用占位）。 */
export function resultItemLabel(item: ResultItemModel): string {
  if (item.title !== null && item.title.trim().length > 0) return item.title;
  if (item.url !== null && item.url.trim().length > 0) return item.url;
  return '（没有标题的来源）';
}

export interface HunkStats {
  additions: number;
  deletions: number;
  hunks: number;
}

function splitLines(text: string): string[] {
  if (text.length === 0) return [];
  const lines = text.split('\n');
  if (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
  return lines;
}

export function hunkStats(hunks: EditHunkModel[]): HunkStats {
  let additions = 0;
  let deletions = 0;
  for (const hunk of hunks) {
    additions += splitLines(hunk.newText).length;
    deletions += splitLines(hunk.oldText).length;
  }
  return { additions, deletions, hunks: hunks.length };
}

/** hunk 的逐行展示（行号从 `startLine` 起，删除与新增分别编号）。 */
export interface HunkLine {
  kind: 'old' | 'new';
  lineNumber: number;
  text: string;
}

export function hunkLines(hunk: EditHunkModel): HunkLine[] {
  const lines: HunkLine[] = [];
  splitLines(hunk.oldText).forEach((text, index) => {
    lines.push({ kind: 'old', lineNumber: hunk.startLine + index, text });
  });
  splitLines(hunk.newText).forEach((text, index) => {
    lines.push({ kind: 'new', lineNumber: hunk.startLine + index, text });
  });
  return lines;
}

/** `+N −M`：有差异时给统计，空数组给 null。 */
export function hunkSummary(hunks: EditHunkModel[]): string | null {
  if (hunks.length === 0) return null;
  const stats = hunkStats(hunks);
  return `+${stats.additions} −${stats.deletions}`;
}

/** 工具状态 → 中文（卡头与详情共用同一份，避免两处文案漂移）。 */
export const toolStatusText: Record<ToolStatus, string> = {
  executing: '执行中',
  done: '完成',
  error: '失败',
};
