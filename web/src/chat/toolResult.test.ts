// 工具结果纯解析：命令三态、MCP 解包、安全链接、差异行号
// （change `improve-chat-tool-experience` 3.3）。
import { describe, expect, it } from 'vitest';

import type { ToolCardModel } from './model';
import {
  commandBackendMeta,
  commandResultView,
  commandStatus,
  commandStatusDetail,
  commandStatusLabel,
  effectiveToolStatus,
  extractCommandDir,
  hunkLines,
  hunkStats,
  hunkSummary,
  isCommandTool,
  isMcpTool,
  safeHttpUrl,
  toolStatusText,
  unwrapMcpResult,
} from './toolResult';

function command(overrides: Partial<ToolCardModel> = {}): ToolCardModel {
  return {
    id: 'c1',
    toolName: 'run_command',
    input: { command: 'exit 7' },
    inputAvailable: true,
    status: 'done',
    result: '',
    resultPreview: null,
    resultSections: [],
    hunks: [],
    hunksOmitted: null,
    imagePath: null,
    ...overrides,
  };
}

describe('命令状态：调度完成 / 非零退出 / 超时三态可区分', () => {
  it('非零退出从结果正文的标记读出退出码', () => {
    const status = commandStatus(command({ result: '输出\n[exit code: 7]' }));
    expect(status).toEqual({ kind: 'exit', exitCode: 7, durationMs: null });
    expect(commandStatusLabel(status)).toBe('退出码 7');
    expect(commandStatusDetail(command({ result: '[exit code: 7]' }))).toContain('非零退出（退出码 7）');
  });

  it('超时优先于退出码，并带实际毫秒数', () => {
    const status = commandStatus(
      command({ result: '超时前输出\n[timed out after 1500ms]\n[exit code: 124]' }),
    );
    expect(status.kind).toBe('timeout');
    expect(status.durationMs).toBe(1500);
    expect(commandStatusLabel(status)).toBe('超时 1500ms');
    expect(commandStatusDetail(command({ result: '[timed out after 1500ms]' }))).toContain(
      '超时（1500ms 后终止）',
    );
  });

  it('普通完成 = 调度完成（退出码 0）；失败但无标记是可归因的失败', () => {
    expect(commandStatus(command({ result: 'ok' }))).toEqual({
      kind: 'done',
      exitCode: 0,
      durationMs: null,
    });
    expect(commandStatusLabel(commandStatus(command({ result: 'ok' })))).toBeNull();
    expect(commandStatus(command({ status: 'error', result: '启动失败' })).kind).toBe('failed');
    expect(commandStatusLabel(commandStatus(command({ status: 'error' })))).toBe('命令失败');
    expect(commandStatus(command({ status: 'error' })).kind).toBe('failed');
  });

  it('执行中不提前报终态', () => {
    expect(commandStatus(command({ status: 'executing', result: null })).kind).toBe('running');
  });

  it('应用桥别名命令先解包 MCP 包装再读标记', () => {
    expect(isCommandTool('mcp:aliasagent/run_command')).toBe(true);
    const status = commandStatus(
      command({
        toolName: 'mcp:aliasagent/run_command',
        result: JSON.stringify({
          content: [{ type: 'text', text: '输出\n[exit code: 9]' }],
          isError: false,
        }),
      }),
    );
    expect(status).toEqual({ kind: 'exit', exitCode: 9, durationMs: null });
  });

  it('effectiveToolStatus：非零退出 / 超时 / MCP isError 计入失败，执行中不提前计', () => {
    expect(
      effectiveToolStatus(command({ status: 'done', result: '\n[exit code: 7]' })),
    ).toBe('error');
    expect(
      effectiveToolStatus(command({ status: 'done', result: '\n[timed out after 10ms]' })),
    ).toBe('error');
    expect(effectiveToolStatus(command({ status: 'done', result: 'ok' }))).toBe('done');
    expect(effectiveToolStatus(command({ status: 'executing' }))).toBe('executing');
    expect(
      effectiveToolStatus(
        command({
          toolName: 'mcp__other__search',
          status: 'done',
          result: JSON.stringify({ isError: true, content: [{ type: 'text', text: '失败' }] }),
        }),
      ),
    ).toBe('error');
  });

  it('commandResultView：去掉 0 字节输出流引用，但原文完整保留', () => {
    const raw =
      '输出\n[spill refs: stdout=ref-empty (0 bytes, 0 omitted); '
      + 'stderr=ref-err (12 bytes, 0 omitted)] — read any byte range back with '
      + 'read_spill(ref, offset, limit)]\n[exit code: 7]';
    const view = commandResultView(command({ status: 'done', result: raw }));
    expect(view.text).not.toContain('ref-empty');
    expect(view.text).toContain('ref-err');
    expect(view.text).toContain('[exit code: 7]');
    expect(view.raw).toBe(raw);
  });
});

describe('MCP 结果：默认解包，原文可查', () => {
  it('mcp content 数组 → text 块拼接；原文保留', () => {
    const raw = JSON.stringify({
      content: [
        { type: 'text', text: '第一段' },
        { type: 'text', text: '第二段' },
      ],
      isError: false,
    });
    const view = unwrapMcpResult(raw);
    expect(view.text).toBe('第一段\n\n第二段');
    expect(view.raw).toBe(raw);
    expect(view.hasRawToggle).toBe(true);
    expect(view.isError).toBe(false);
  });

  it('嵌套 result / structuredContent / error 都能解包；非文本块可见占位', () => {
    expect(
      unwrapMcpResult(JSON.stringify({ result: { content: [{ type: 'text', text: '嵌套' }] } })).text,
    ).toBe('嵌套');
    expect(unwrapMcpResult(JSON.stringify({ structuredContent: { a: 1 } })).text).toBe('{"a":1}');
    expect(unwrapMcpResult(JSON.stringify({ error: '失败原因' })).text).toBe('失败原因');
    expect(
      unwrapMcpResult(JSON.stringify({ content: [{ type: 'text', text: 'a' }, { type: 'image' }] })).text,
    ).toContain('image 内容，原始响应里可查');
  });

  it('纯文本 / 坏 JSON 原样返回；MCP 名识别内置与外部两种前缀', () => {
    const plain = unwrapMcpResult('not json');
    expect(plain).toEqual({ text: 'not json', raw: 'not json', hasRawToggle: false, isError: false });
    expect(isMcpTool('mcp__github__search')).toBe(true);
    expect(isMcpTool('mcp:aliasagent/browser_navigate')).toBe(true);
    expect(isMcpTool('read_file')).toBe(false);
  });
});

describe('安全来源链接：只放行 HTTP(S)', () => {
  it('https/http 可点；javascript/data/file/带凭据/坏 URL 一律拒绝', () => {
    expect(safeHttpUrl('https://example.test/a?b=1')).toBe('https://example.test/a?b=1');
    expect(safeHttpUrl('http://example.test/')).toBe('http://example.test/');
    expect(safeHttpUrl('javascript:alert(1)')).toBeNull();
    expect(safeHttpUrl('data:text/html,<script>alert(1)</script>')).toBeNull();
    expect(safeHttpUrl('file:///C:/secret.txt')).toBeNull();
    expect(safeHttpUrl('https://user:pass@example.test/')).toBeNull();
    expect(safeHttpUrl('not a url')).toBeNull();
    expect(safeHttpUrl(null)).toBeNull();
  });
});

describe('差异：行号 / 增删统计 / 逐行展示', () => {
  const hunks = [
    { startLine: 12, oldText: 'old-12\nold-13', newText: 'new-12' },
    { startLine: 40, oldText: '', newText: 'inserted' },
  ];

  it('统计与标题摘要', () => {
    expect(hunkStats(hunks)).toEqual({ additions: 2, deletions: 2, hunks: 2 });
    expect(hunkSummary(hunks)).toBe('+2 −2');
    expect(hunkSummary([])).toBeNull();
  });

  it('逐行展示：删除与新增都从 startLine 起编号，空文本不伪造行', () => {
    const first = hunkLines(hunks[0]);
    expect(first.map((line) => `${line.kind}:${line.lineNumber}:${line.text}`)).toEqual([
      'old:12:old-12',
      'old:13:old-13',
      'new:12:new-12',
    ]);
    expect(hunkLines(hunks[1])).toEqual([{ kind: 'new', lineNumber: 40, text: 'inserted' }]);
  });

  it('状态文案是单一来源', () => {
    expect(toolStatusText).toEqual({ executing: '执行中', done: '完成', error: '失败' });
  });
});

describe('命令工具卡：后端归属与执行目录（真实 input 形状）', () => {
  it('内置 run_command：顶层 workdir（去首尾空白）与无 workdir 两种形状', () => {
    const withDir = commandBackendMeta('run_command', {
      command: 'git status',
      workdir: '  rust/core-host  ',
    });
    expect(withDir).toEqual({
      backendLabel: '内置命令 · 工作区范围',
      isExternalNative: false,
      directory: 'rust/core-host',
    });
    const withoutDir = commandBackendMeta('run_command', { command: 'git status' });
    expect(withoutDir).toEqual({
      backendLabel: '内置命令 · 工作区范围',
      isExternalNative: false,
      directory: null,
    });
    // 空串 / 纯空白 / 非字符串视为无目录。
    expect(extractCommandDir({ workdir: '   ' })).toBeNull();
    expect(extractCommandDir({ workdir: '' })).toBeNull();
    expect(extractCommandDir({ workdir: 7 })).toBeNull();
  });

  it('应用桥 mcp:aliasagent/run_command：嵌套 arguments.workdir', () => {
    const meta = commandBackendMeta('mcp:aliasagent/run_command', {
      arguments: { command: 'dir', workdir: ' web ' },
    });
    expect(meta).toEqual({
      backendLabel: '应用桥命令 · 工作区范围',
      isExternalNative: false,
      directory: 'web',
    });
    expect(
      extractCommandDir({ arguments: { cwd: ' C:/repo ' } }),
    ).toBe('C:/repo');
    expect(extractCommandDir({ arguments: 'not-an-object' })).toBeNull();
  });

  it('Codex 原生 command：顶层 cwd，不受工作区范围限制', () => {
    const meta = commandBackendMeta('command', { command: 'ls', cwd: ' C:/repo ' });
    expect(meta).toEqual({
      backendLabel: 'Codex 原生命令 · 不受工作区限制',
      isExternalNative: true,
      directory: 'C:/repo',
    });
    expect(commandBackendMeta('command', { command: 'ls' })?.directory).toBeNull();
  });

  it('目录优先级：顶层 cwd → 顶层 workdir → 嵌套 cwd → 嵌套 workdir', () => {
    expect(extractCommandDir({
      cwd: 'top-cwd',
      workdir: 'top-workdir',
      arguments: { cwd: 'nested-cwd', workdir: 'nested-workdir' },
    })).toBe('top-cwd');
    expect(extractCommandDir({
      workdir: 'top-workdir',
      arguments: { workdir: 'nested-workdir' },
    })).toBe('top-workdir');
    expect(extractCommandDir({ cwd: '  ', arguments: { workdir: 'nested-workdir' } })).toBe(
      'nested-workdir',
    );
  });

  it('历史旧记录与非命令工具兼容', () => {
    // 旧的 run_command 记录没有 workdir / 连 input 都缺失：仍能标注后端，只是无目录。
    expect(commandBackendMeta('run_command', { command: 'echo hi' })).toMatchObject({
      backendLabel: '内置命令 · 工作区范围',
      directory: null,
    });
    expect(commandBackendMeta('run_command', null)).toMatchObject({
      backendLabel: '内置命令 · 工作区范围',
      directory: null,
    });
    expect(commandBackendMeta('run_command', undefined)?.directory).toBeNull();
    expect(commandBackendMeta('mcp:aliasagent/run_command', {})).toMatchObject({
      backendLabel: '应用桥命令 · 工作区范围',
      directory: null,
    });
    expect(extractCommandDir(null)).toBeNull();
    expect(extractCommandDir([])).toBeNull();
    // 非命令工具不改展示。
    expect(commandBackendMeta('read_file', { path: 'a.txt' })).toBeNull();
    expect(commandBackendMeta(null, {})).toBeNull();
    expect(commandBackendMeta('mcp__other__run_command', {})).toBeNull();
  });
});
