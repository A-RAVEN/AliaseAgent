// @vitest-environment jsdom
// 命令工具卡与执行过程摘要的一致性（针对 2026-12-05 真实 GUI 验收的两处问题）：
//   ① 内置 run_command(exit 7) 的正文按 `composeCommandResultText` 的真实形状造：
//      干净 stdout/stderr 也有两条 0 字节 spill 引用，末行才是 `[exit code: 7]`；
//   ② Codex 流：直接 `command` 项（`aggregatedOutput`）与应用桥
//      `mcp:aliasagent/run_command`（MCP `{content:[...]}` 包装）；
//   ③ 非零 / 超时 / 无标记失败 / MCP isError 都计入摘要失败；执行中不提前判失败；
//   ④ 空输出流的 spill 路径不进正常阅读区，原文仍可从显式展开的「原始结果」查。
//
// 这条文件只覆盖本次修复，不改既有 toolResult / render 测试的断言口径。
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import type { ToolCardModel } from '../chat/model';
import {
  commandResultView,
  commandStatus,
  effectiveToolStatus,
  stripEmptyCommandSpillRefs,
} from '../chat/toolResult';
import { ToolCard } from './ToolCard';
import { ToolTurnGroup } from './ToolTurnGroup';

afterEach(cleanup);

const OUT_REF = String.raw`C:\Users\tester\.aliasagent\spill\s-real\000001-stdout.txt`;
const ERR_REF = String.raw`C:\Users\tester\.aliasagent\spill\s-real\000002-stderr.txt`;

/** `composeCommandResultText` 对干净 stdout/stderr + exit 7 的真实逐字形状。 */
const kCleanExit7 = [
  '(no output)',
  `[spill refs: stdout=${OUT_REF} (0 bytes, 0 omitted); stderr=${ERR_REF} (0 bytes, 0 omitted) — read any byte range back with read_spill(ref, offset, limit)]`,
  '[exit code: 7]',
].join('\n');

/** 只有 stdout 有内容（截断）时，空 stderr 的引用必须单独隐藏。 */
const kTruncatedStdoutOnly = [
  'HEAD-MARKER',
  `[... 2000 bytes omitted of 12000; full output: ${OUT_REF} — read it back with read_spill (ref, offset=1000, limit=2000)]`,
  'TAIL-MARKER',
  `[spill refs: stdout=${OUT_REF} (12000 bytes, 2000 omitted); stderr=${ERR_REF} (0 bytes, 0 omitted) — read any byte range back with read_spill(ref, offset, limit)]`,
].join('\n');

function tool(overrides: Partial<ToolCardModel> = {}): ToolCardModel {
  return {
    id: 't1',
    toolName: 'run_command',
    input: { command: 'exit 7' },
    inputAvailable: true,
    status: 'done',
    result: kCleanExit7,
    resultPreview: kCleanExit7,
    resultSections: [],
    hunks: [],
    hunksOmitted: null,
    imagePath: null,
    ...overrides,
  };
}

function renderCard(card: ToolCardModel) {
  return render(<ToolCard tool={card} expanded onToggle={() => {}} />);
}

function statusOfCard(): string {
  return screen.getByTestId('tool-card-status').textContent ?? '';
}

describe('命令终态：复用同一份正文解析', () => {
  it('内置 exit 7：退出码 7 ⇒ error；空流引用只留在 raw', () => {
    const card = tool();
    const status = commandStatus(card);
    const view = commandResultView(card);
    const effective = effectiveToolStatus(card);
    // 可观察性：打印本次实际读到的值（TESTING.md 要求断言前有现场）。
    console.log(
      `[命令卡] 内置 exit7 status=${JSON.stringify(status)} effective=${effective} ` +
        `text=${JSON.stringify(view.text)}`,
    );
    expect(status).toEqual({ kind: 'exit', exitCode: 7, durationMs: null });
    expect(effective).toBe('error');
    expect(view.text).toBe('(no output)\n[exit code: 7]');
    expect(view.text).not.toContain('spill refs');
    expect(view.text).not.toContain(OUT_REF);
    expect(view.text).not.toContain(ERR_REF);
    // 原文不丢：两条空流路径都还在，供「原始结果（排查用）」展开。
    expect(view.raw).toBe(kCleanExit7);
  });

  it('一条流非空：只隐掉空 stderr 的引用，stdout 的引用保留', () => {
    const card = tool({ result: kTruncatedStdoutOnly, resultPreview: kTruncatedStdoutOnly });
    const view = commandResultView(card);
    console.log(`[命令卡] 单非空流 text=${JSON.stringify(view.text)}`);
    expect(view.text).toContain(`stdout=${OUT_REF} (12000 bytes, 2000 omitted)`);
    expect(view.text).not.toContain(ERR_REF);
    expect(view.text).toContain('HEAD-MARKER');
    expect(view.text).toContain('TAIL-MARKER');
    expect(view.text).toContain('read_spill');
  });

  it('执行中优先：迟到的 exit 标记不能把运行中的卡判成失败', () => {
    const card = tool({ status: 'executing' });
    console.log(
      `[命令卡] 执行中 status=${JSON.stringify(commandStatus(card))} ` +
        `effective=${effectiveToolStatus(card)}`,
    );
    expect(commandStatus(card).kind).toBe('running');
    expect(effectiveToolStatus(card)).toBe('executing');
    renderCard(card);
    expect(statusOfCard()).toBe('执行中');
    expect(screen.queryByTestId('tool-card-command-status')).toBeNull();
  });

  it('超时、无标记失败、MCP isError 都算失败', () => {
    const timeout = tool({ result: 'oops\n[timed out after 1500ms]' });
    const failed = tool({ status: 'error', result: '命令没能启动' });
    const mcpError = tool({
      id: 't-mcp-error',
      toolName: 'mcp__other__search',
      status: 'done',
      result: JSON.stringify({
        content: [{ type: 'text', text: 'MCP 工具失败' }],
        isError: true,
      }),
    });
    console.log(
      `[命令卡] 其他终态 timeout=${effectiveToolStatus(timeout)} ` +
        `failed=${effectiveToolStatus(failed)} mcpError=${effectiveToolStatus(mcpError)}`,
    );
    expect(effectiveToolStatus(timeout)).toBe('error');
    expect(commandStatus(timeout).kind).toBe('timeout');
    expect(effectiveToolStatus(failed)).toBe('error');
    expect(effectiveToolStatus(mcpError)).toBe('error');
  });
});

describe('命令卡：标题态与空流路径的阅读区', () => {
  it('内置 exit 7：卡头显示失败 + 退出码，正常结果无空路径，原文可显式展开', () => {
    renderCard(tool());
    expect(statusOfCard()).toBe('失败');
    expect(screen.getByTestId('tool-card-command-status').textContent).toBe('退出码 7');
    expect(screen.getByTestId('tool-card-command-detail').textContent).toContain(
      '非零退出（退出码 7）',
    );

    const normal = screen.getByTestId('tool-result-text').textContent ?? '';
    console.log(`[命令卡] 正常阅读区=${JSON.stringify(normal)}`);
    expect(normal).toBe('(no output)\n[exit code: 7]');
    expect(normal).not.toContain('spill refs');
    expect(normal).not.toContain(OUT_REF);
    expect(normal).not.toContain(ERR_REF);

    const raw = screen.getByTestId('tool-raw-result') as HTMLDetailsElement;
    expect(raw.open).toBe(false);
    expect(raw.dataset.rawKind).toBe('command');
    console.log(`[命令卡] 原文排查区（默认收起）含两条空路径=${raw.textContent?.includes(ERR_REF)}`);
    expect(raw.textContent).toContain(OUT_REF);
    expect(raw.textContent).toContain(ERR_REF);
  });

  it('Codex 应用桥 mcp:aliasagent/run_command：解包后同样显示失败与退出码', () => {
    const raw = JSON.stringify({
      content: [{ type: 'text', text: kCleanExit7 }],
      isError: false,
    });
    const card = tool({
      id: 't-codex-bridge',
      toolName: 'mcp:aliasagent/run_command',
      status: 'done',
      result: raw,
      resultPreview: raw,
    });
    expect(commandStatus(card)).toEqual({ kind: 'exit', exitCode: 7, durationMs: null });
    expect(effectiveToolStatus(card)).toBe('error');

    renderCard(card);
    expect(statusOfCard()).toBe('失败');
    expect(screen.getByTestId('tool-card-command-status').textContent).toBe('退出码 7');
    expect(screen.queryByText('MCP 结果（已解包）')).toBeNull();
    const normal = screen.getByTestId('tool-result-text').textContent ?? '';
    console.log(`[命令卡] Codex 应用桥正常阅读区=${JSON.stringify(normal)}`);
    expect(normal).toBe('(no output)\n[exit code: 7]');
    expect(normal).not.toContain('spill refs');
    const rawDetails = screen.getByTestId('tool-raw-result');
    expect(rawDetails.textContent).toContain(ERR_REF);
    expect(rawDetails.textContent).toContain('spill refs');
    expect(rawDetails.textContent).not.toContain('"content"');
    // 按命令展示不丢 MCP 协议原文：外壳响应仍可显式展开。
    const envelope = screen.getByTestId('tool-mcp-raw');
    expect(envelope.textContent).toContain('"content"');
    expect(envelope.textContent).toContain('000002-stderr.txt');
  });

  it('Codex 直接 command：非零退出（status=error）显示失败，成功仍显示完成', () => {
    const failed = tool({
      id: 't-codex-command',
      toolName: 'command',
      status: 'error',
      result: 'boom',
      resultPreview: 'boom',
    });
    const ok = tool({
      id: 't-codex-ok',
      toolName: 'command',
      status: 'done',
      result: 'hi',
      resultPreview: 'hi',
    });
    console.log(
      `[命令卡] Codex command failed=${effectiveToolStatus(failed)} ok=${effectiveToolStatus(ok)}`,
    );
    expect(effectiveToolStatus(failed)).toBe('error');
    expect(effectiveToolStatus(ok)).toBe('done');

    const { unmount } = renderCard(failed);
    expect(statusOfCard()).toBe('失败');
    unmount();
    renderCard(ok);
    expect(statusOfCard()).toBe('完成');
  });

  it('普通成功命令没有 raw 排查块（没有需要藏起来的空路径）', () => {
    const ok = tool({ result: 'hello\n[exit code: 0]', resultPreview: 'hello\n[exit code: 0]' });
    renderCard(ok);
    expect(statusOfCard()).toBe('完成');
    expect(screen.queryByTestId('tool-card-command-status')).toBeNull();
    expect(screen.queryByTestId('tool-raw-result')).toBeNull();
  });
});

describe('执行过程摘要：失败数与单卡终态同源', () => {
  it('连续 19 次调用默认折为一个摘要，展开后保留 5 项失败的顺序和详情', () => {
    const tools = Array.from({ length: 19 }, (_, index) => tool({
      id: `tool-${index}`,
      toolName: `read_file_${index}`,
      status: index % 4 === 0 ? 'error' : 'done',
      result: index % 4 === 0 ? `读取失败 ${index}` : `文件内容 ${index}`,
    }));
    const group = (expanded: boolean) => (
      <ToolTurnGroup
        turnKey="turn:many"
        tools={tools}
        running={false}
        expanded={expanded}
        onToggle={() => {}}
        expandedTools={{ 'turn:many:tool-0': true }}
        onToggleTool={() => {}}
      />
    );
    const { rerender } = render(group(false));
    expect(screen.getByTestId('tool-group-count').textContent).toBe('19 次调用');
    expect(screen.getByTestId('tool-group-failures').textContent).toBe('· 5 次未成功');
    expect(screen.queryByTestId('tool-card')).toBeNull();
    rerender(group(true));
    expect(screen.getAllByTestId('tool-card').map((card) => card.dataset.toolName))
      .toEqual(tools.map((entry) => entry.toolName));
    expect(screen.getAllByTestId('tool-card-status').filter((status) => status.textContent === '失败'))
      .toHaveLength(5);
    expect(screen.getByText('读取失败 0')).toBeTruthy();
  });

  it('真实验收的最小现场：一轮 1 次 run_command(exit 7) ⇒ 1 次调用 1 次未成功', () => {
    render(
      <ToolTurnGroup
        turnKey="turn:single"
        tools={[tool()]}
        running={false}
        expanded={false}
        onToggle={() => {}}
        expandedTools={{}}
        onToggleTool={() => {}}
      />,
    );
    const group = screen.getByTestId('tool-group');
    console.log(
      `[命令卡] 单命令摘要 count=${group.dataset.count} failed=${group.dataset.failed} ` +
        `text=${JSON.stringify(screen.getByTestId('tool-group-toggle').textContent)}`,
    );
    expect(group.dataset.count).toBe('1');
    expect(group.dataset.failed).toBe('1');
    expect(screen.getByTestId('tool-group-count').textContent).toContain('1 次调用');
    expect(screen.getByTestId('tool-group-failures').textContent).toContain('1 次未成功');
  });

  it('exit7 + 超时 + MCP isError 计入失败，执行中与成功不计', () => {
    const tools = [
      tool({ id: 't-exit' }),
      tool({ id: 't-timeout', result: 'oops\n[timed out after 1500ms]' }),
      tool({
        id: 't-mcp',
        toolName: 'mcp__other__search',
        status: 'done',
        result: JSON.stringify({
          content: [{ type: 'text', text: 'MCP 工具失败' }],
          isError: true,
        }),
      }),
      tool({ id: 't-running', status: 'executing' }),
      tool({ id: 't-ok', toolName: 'read_file', status: 'done', result: '文件内容' }),
    ];
    render(
      <ToolTurnGroup
        turnKey="turn:commands"
        tools={tools}
        running
        expanded
        onToggle={() => {}}
        expandedTools={{}}
        onToggleTool={() => {}}
      />,
    );
    const group = screen.getByTestId('tool-group');
    const statuses = screen.getAllByTestId('tool-card-status').map((node) => node.textContent);
    console.log(
      `[命令卡] 摘要 count=${group.dataset.count} failed=${group.dataset.failed} ` +
        `statuses=${JSON.stringify(statuses)}`,
    );
    expect(group.dataset.count).toBe('5');
    expect(group.dataset.failed).toBe('3');
    expect(screen.getByTestId('tool-group-failures').textContent).toContain('3 次未成功');
    expect(statuses).toEqual(['失败', '失败', '失败', '执行中', '完成']);
    // 运行中的那一条仍是当前动作，摘要不把它算进失败。
    expect(screen.getByTestId('tool-group-toggle').textContent).toContain(
      '正在执行：run_command',
    );
  });
});

describe('运行态只出现一处自然状态', () => {
  it('工具已结束等待答复：组行只报「正在生成答复 / N 次调用」', () => {
    render(
      <ToolTurnGroup
        turnKey="turn:waiting"
        tools={[tool()]}
        running
        expanded={false}
        onToggle={() => {}}
        expandedTools={{}}
        onToggleTool={() => {}}
      />,
    );
    const text = screen.getByTestId('tool-group-toggle').textContent ?? '';
    console.log(`[命令卡] 等待答复的组行=${JSON.stringify(text)}`);
    expect(text).toContain('正在生成答复');
    expect(text).toContain('1 次调用');
    expect(text).not.toContain('正在执行：');
    // 组行不允许再叠一个独立的「执行中」。
    expect(text.split('执行中').length - 1).toBe(0);
  });

  it('工具执行中：组行只报「正在执行：工具名 / N 次调用」', () => {
    render(
      <ToolTurnGroup
        turnKey="turn:exec"
        tools={[tool({ id: 't-exec', status: 'executing' })]}
        running
        expanded={false}
        onToggle={() => {}}
        expandedTools={{}}
        onToggleTool={() => {}}
      />,
    );
    const text = screen.getByTestId('tool-group-toggle').textContent ?? '';
    console.log(`[命令卡] 执行中的组行=${JSON.stringify(text)}`);
    expect(text).toContain('正在执行：run_command');
    expect(text).toContain('1 次调用');
    // 组行已经用「正在执行：…」表达运行态，不许再叠一个独立的「执行中」。
    expect(text.split('执行中').length - 1).toBe(0);
  });

  it('组行不重复状态；单卡展开后仍能显示执行中', () => {
    render(
      <ToolTurnGroup
        turnKey="turn:exec"
        tools={[tool({ id: 't-exec', status: 'executing' })]}
        running
        expanded
        onToggle={() => {}}
        expandedTools={{ 'turn:exec:t-exec': true }}
        onToggleTool={() => {}}
      />,
    );
    expect(screen.getByTestId('tool-card-status').textContent).toBe('执行中');
  });
});

describe('空流引用过滤：只动空流，不动正文', () => {
  it('两条都空 ⇒ 整行移除；没有引用行时原样返回', () => {
    expect(stripEmptyCommandSpillRefs(kCleanExit7)).toBe('(no output)\n[exit code: 7]');
    expect(stripEmptyCommandSpillRefs('普通输出\n[exit code: 7]')).toBe(
      '普通输出\n[exit code: 7]',
    );
  });
});

describe('命令卡：后端归属与执行目录标注', () => {
  it('内置 run_command 带 workdir：显示内置命令标注与目录行，input 折叠不变', () => {
    renderCard(tool({ input: { command: 'git status', workdir: 'rust/core-host' } }));
    const badge = screen.getByTestId('tool-card-command-backend');
    console.log(`[命令卡] 内置后端=${badge.textContent} 目录=${screen.getByTestId('tool-card-command-dir').textContent}`);
    expect(badge.textContent).toBe('内置命令 · 工作区范围');
    expect(badge.dataset.externalNative).toBe('false');
    expect(screen.getByTestId('tool-card-command-dir').textContent).toBe('目录：rust/core-host');
    // 原始 input 折叠区仍然完整保留参数。
    expect(screen.getByTestId('tool-card-details').textContent).toContain(
      '"workdir": "rust/core-host"',
    );
  });

  it('内置 run_command 不带 workdir：有后端标注、无目录行', () => {
    renderCard(tool());
    expect(screen.getByTestId('tool-card-command-backend').textContent).toBe('内置命令 · 工作区范围');
    expect(screen.queryByTestId('tool-card-command-dir')).toBeNull();
  });

  it('应用桥 mcp:aliasagent/run_command：嵌套 arguments.workdir 同样展示目录', () => {
    const raw = JSON.stringify({
      content: [{ type: 'text', text: 'ok\n[exit code: 0]' }],
      isError: false,
    });
    renderCard(
      tool({
        id: 't-bridge-dir',
        toolName: 'mcp:aliasagent/run_command',
        input: { arguments: { command: 'dir', workdir: 'web' } },
        result: raw,
        resultPreview: raw,
      }),
    );
    const badge = screen.getByTestId('tool-card-command-backend');
    console.log(`[命令卡] 应用桥后端=${badge.textContent} 目录=${screen.getByTestId('tool-card-command-dir').textContent}`);
    expect(badge.textContent).toBe('应用桥命令 · 工作区范围');
    expect(badge.dataset.externalNative).toBe('false');
    expect(screen.getByTestId('tool-card-command-dir').textContent).toBe('目录：web');
    expect(screen.getByTestId('tool-card-details').textContent).toContain('"arguments"');
  });

  it('Codex 原生命令 command：醒目样式标注并显示 cwd 目录', () => {
    renderCard(
      tool({
        id: 't-native-dir',
        toolName: 'command',
        input: { command: 'ls', cwd: 'C:/repo' },
        result: 'ok',
        resultPreview: 'ok',
      }),
    );
    const badge = screen.getByTestId('tool-card-command-backend');
    console.log(`[命令卡] 原生命令后端=${badge.textContent} class=${badge.className}`);
    expect(badge.textContent).toBe('Codex 原生命令 · 不受工作区限制');
    expect(badge.dataset.externalNative).toBe('true');
    expect(badge.className).toContain('text-warn');
    expect(screen.getByTestId('tool-card-command-dir').textContent).toBe('目录：C:/repo');
  });

  it('历史旧记录：input 不可用时仍标后端，不伪造目录', () => {
    renderCard(
      tool({
        id: 't-legacy-command',
        toolName: 'run_command',
        input: {},
        inputAvailable: false,
        result: '旧结果',
        resultPreview: '旧结果',
      }),
    );
    expect(screen.getByTestId('tool-card-command-backend').textContent).toBe('内置命令 · 工作区范围');
    expect(screen.queryByTestId('tool-card-command-dir')).toBeNull();
    expect(screen.getByTestId('tool-input-unavailable')).toBeTruthy();
  });

  it('非命令工具卡不出现命令后端标注', () => {
    renderCard(
      tool({
        id: 't-read-file',
        toolName: 'read_file',
        input: { path: 'a.txt' },
        result: '内容',
        resultPreview: '内容',
      }),
    );
    expect(screen.queryByTestId('tool-card-command-backend')).toBeNull();
    expect(screen.queryByTestId('tool-card-command-dir')).toBeNull();
  });
});
