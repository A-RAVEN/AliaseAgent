// 渲染层：按用户轮归组 + 正文在组上方 + live/history 一致 + 分页稳定
// （change `web-chat-screen` 任务 3.1 / change `improve-chat-tool-experience` 3.1）。
//
// 纯函数断言：这里只验"渲染出哪些 item、组里有哪些调用、顺序如何"，不量像素高度
// （折叠单行/展开态是 puppeteer 的活，见 e2e/layout.mjs 与 e2e/tool_results.mjs）。
import { describe, expect, it } from 'vitest';

import { applyAgentEvent } from './events';
import type { RawMessage } from './model';
import { emptyChatView, renderMessages, type ChatItem, type ChatView } from './render';

function obs(label: string, value: unknown): void {
  console.log(`[渲染] ${label}: ${JSON.stringify(value)}`);
}

function rawTool(id: string, name: string, input: Record<string, unknown> = {}) {
  return { type: 'tool_use', id, name, input };
}

function enrichedTool(
  id: string,
  name: string,
  input: Record<string, unknown>,
  status: string,
  result: string,
  extra: Record<string, unknown> = {},
) {
  return { id, toolName: name, input, status, result, resultPreview: result, ...extra };
}

/** 只比较"看得见的东西"：item 种类、正文、组的调用顺序与状态。 */
function project(items: ChatItem[]): string[] {
  return items.map((item) => {
    switch (item.kind) {
      case 'tool-group':
        return `group:${item.tools!.map((tool) => `${tool.toolName}:${tool.status}`).join(',')}`;
      case 'thinking':
        return `thinking:${item.thinking!.text}`;
      case 'assistant':
      case 'user':
      case 'streaming':
        return `${item.kind}:${item.text}`;
      case 'indicator':
        return 'indicator';
      default:
        return item.kind;
    }
  });
}

function groupOf(items: ChatItem[]): ChatItem {
  const groups = items.filter((item) => item.kind === 'tool-group');
  expect(groups).toHaveLength(1);
  return groups[0];
}

const historyToolTurn: RawMessage = {
  id: 'm-tool',
  role: 'assistant',
  content: '',
  toolCalls: [
    enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'),
    enrichedTool('t2', 'grep_file', { pattern: 'x' }, 'done', '命中 2 行'),
  ],
  thinking: [{ type: 'thinking', thinking: '先看文件' }],
};

const historyFinal: RawMessage = {
  id: 'm-final',
  role: 'assistant',
  content: '结论：有两个工具在干活。',
  // 最终消息聚合整轮 toolCalls（allTurnToolCalls 并集），与中间消息完全重叠。
  toolCalls: [
    enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'),
    enrichedTool('t2', 'grep_file', { pattern: 'x' }, 'done', '命中 2 行'),
  ],
  thinking: [],
};

describe('空气泡修复 + 单轮执行过程入口', () => {
  it('空正文工具轮：不产生助手气泡，只出一个带计数的执行过程 entry', () => {
    const items = renderMessages({
      ...emptyChatView,
      messages: [historyToolTurn],
    });
    obs('空正文工具轮的 items', project(items));
    expect(items.filter((item) => item.kind === 'assistant')).toHaveLength(0);
    expect(project(items)).toEqual(['thinking:先看文件', 'group:read_file:done,grep_file:done']);
    const group = groupOf(items);
    expect(group.tools).toHaveLength(2);
    expect(group.turnKey).toBe('turn:start');
  });

  it('最终正文到达并重复携带中间记录：正文在组上方，组内每个调用只出现一次', () => {
    const items = renderMessages({
      ...emptyChatView,
      messages: [
        { id: 'u-1', role: 'user', content: '读一下文件' },
        historyToolTurn,
        historyFinal,
      ],
    });
    obs('含最终回复的 items', project(items));
    expect(project(items)).toEqual([
      'user:读一下文件',
      'thinking:先看文件',
      'assistant:结论：有两个工具在干活。',
      'group:read_file:done,grep_file:done',
    ]);
    const bodyIndex = items.findIndex((item) => item.kind === 'assistant');
    const groupIndex = items.findIndex((item) => item.kind === 'tool-group');
    expect(bodyIndex).toBeLessThan(groupIndex);
    expect(groupOf(items).tools).toHaveLength(2);
  });

  it('九次调用：默认一个入口，组内保持九个不同 id（重复的最终聚合不复算）', () => {
    const calls = Array.from({ length: 9 }, (_, index) =>
      enrichedTool(`t-${index}`, 'read_file', { path: `f${index}.txt` }, 'done', `内容 ${index}`),
    );
    const items = renderMessages({
      ...emptyChatView,
      messages: [
        { id: 'u-9', role: 'user', content: '读九个文件' },
        { id: 'a-mid', role: 'assistant', content: '', toolCalls: calls },
        { id: 'a-final', role: 'assistant', content: '九份都读完了。', toolCalls: calls },
      ],
    });
    obs('九调用 items', project(items));
    expect(items.filter((item) => item.kind === 'tool-group')).toHaveLength(1);
    expect(groupOf(items).tools).toHaveLength(9);
    expect(items[items.length - 1].kind).toBe('tool-group');
  });

  it('两条 user 轮：各轮工具归各自组，不串轮', () => {
    const items = renderMessages({
      ...emptyChatView,
      messages: [
        { id: 'u-a', role: 'user', content: '第一问' },
        { id: 'a-a', role: 'assistant', content: '第一答', toolCalls: [enrichedTool('t1', 'read_file', {}, 'done', 'a')] },
        { id: 'u-b', role: 'user', content: '第二问' },
        { id: 'a-b', role: 'assistant', content: '第二答', toolCalls: [enrichedTool('t2', 'grep_file', {}, 'done', 'b')] },
      ],
    });
    obs('两轮 items', project(items));
    const groups = items.filter((item) => item.kind === 'tool-group');
    expect(groups.map((group) => group.tools!.map((tool) => tool.id))).toEqual([['t1'], ['t2']]);
    expect(project(items)).toEqual([
      'user:第一问',
      'assistant:第一答',
      'group:read_file:done',
      'user:第二问',
      'assistant:第二答',
      'group:grep_file:done',
    ]);
  });

  it('单消息轮（只有最终 assistant 消息）的工具仍进本轮执行过程', () => {
    const items = renderMessages({
      ...emptyChatView,
      messages: [
        { id: 'u-only', role: 'user', content: '看下文件' },
        {
          id: 'a-only',
          role: 'assistant',
          content: '直接给结论',
          toolCalls: [enrichedTool('t9', 'read_file', { path: 'only.txt' }, 'done', '内容')],
        },
      ],
    });
    obs('单消息轮 items', project(items));
    expect(project(items)).toEqual(['user:看下文件', 'assistant:直接给结论', 'group:read_file:done']);
  });
});

describe('上翻分页不改变已加载轮次的归属与展开身份', () => {
  const turnUser: RawMessage = { id: 'u-1', role: 'user', content: '读一下文件' };
  const turnIntermediate: RawMessage = {
    id: 'a-mid',
    role: 'assistant',
    content: '我在读文件',
    toolCalls: [
      enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'),
      enrichedTool('t2', 'grep_file', { pattern: 'x' }, 'done', '命中 2 行'),
    ],
    thinking: [],
  };
  const turnFinal: RawMessage = {
    id: 'a-final',
    role: 'assistant',
    content: '结论：有两个工具在干活。',
    toolCalls: [
      enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'),
      enrichedTool('t2', 'grep_file', { pattern: 'x' }, 'done', '命中 2 行'),
    ],
    thinking: [],
  };
  const earlierTurn: RawMessage[] = [
    { id: 'u-0', role: 'user', content: '更早的问题' },
    { id: 'a-0', role: 'assistant', content: '更早的回答' },
  ];

  it('prepend 更早轮次后，本轮正文与执行过程原样保留在末尾', () => {
    const before = renderMessages({
      ...emptyChatView,
      messages: [turnUser, turnIntermediate, turnFinal],
    });
    const after = renderMessages({
      ...emptyChatView,
      messages: [...earlierTurn, turnUser, turnIntermediate, turnFinal],
    });
    obs('prepend 前', project(before));
    obs('prepend 后', project(after));
    expect(project(after)).toEqual([
      'user:更早的问题',
      'assistant:更早的回答',
      ...project(before),
    ]);
    const beforeGroup = groupOf(before);
    const afterGroup = groupOf(after);
    expect(afterGroup.turnKey).toBe(beforeGroup.turnKey);
    expect(afterGroup.tools!.map((tool) => tool.id)).toEqual(['t1', 't2']);
  });
});

describe('live 与 history 归一后同形状', () => {
  it('live：tool.call → assistant.message → tool.result → 最终消息，与 history 同序', () => {
    let view = emptyChatView;
    const events = [
      { type: 'assistant.chunk', data: { text: '让我看看文件' } },
      {
        type: 'tool.call',
        data: { id: 't1', toolName: 'read_file', input: { path: 'a.txt' }, status: 'executing' },
      },
      {
        type: 'tool.call',
        data: { id: 't2', toolName: 'grep_file', input: { pattern: 'x' }, status: 'executing' },
      },
      {
        type: 'assistant.message',
        data: {
          id: 'm-tool',
          role: 'assistant',
          content: '',
          toolCalls: [rawTool('t1', 'read_file', { path: 'a.txt' }), rawTool('t2', 'grep_file', { pattern: 'x' })],
          thinking: [{ type: 'thinking', thinking: '先看文件' }],
          isFinal: false,
        },
      },
      {
        type: 'tool.result',
        data: {
          id: 't1',
          toolName: 'read_file',
          input: { path: 'a.txt' },
          status: 'done',
          result: '文件内容',
          resultPreview: '文件内容',
        },
      },
      {
        type: 'tool.result',
        data: {
          id: 't2',
          toolName: 'grep_file',
          input: { pattern: 'x' },
          status: 'done',
          result: '命中 2 行',
          resultPreview: '命中 2 行',
        },
      },
      { type: 'assistant.chunk', data: { text: '结论：有两个工具在干活。' } },
      {
        type: 'assistant.message',
        data: {
          id: 'm-final',
          role: 'assistant',
          content: '结论：有两个工具在干活。',
          toolCalls: [enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'), enrichedTool('t2', 'grep_file', { pattern: 'x' }, 'done', '命中 2 行')],
          thinking: [],
          isFinal: true,
        },
      },
    ];
    for (const event of events) view = applyAgentEvent(view, event);

    const liveItems = renderMessages({
      ...view,
      messages: [{ id: 'u-1', role: 'user', content: '读一下文件' }, ...view.messages],
    });
    const historyItems = renderMessages({
      ...emptyChatView,
      messages: [
        { id: 'u-1', role: 'user', content: '读一下文件' },
        historyToolTurn,
        historyFinal,
      ],
    });
    obs('live items', project(liveItems));
    obs('history items', project(historyItems));
    expect(project(liveItems)).toEqual(project(historyItems));
    expect(project(historyItems).at(-1)).toBe('group:read_file:done,grep_file:done');
  });

  it('同一 activity id：后到的 tool.result 覆盖执行中状态，不新增一项', () => {
    let view = applyAgentEvent(emptyChatView, { type: 'agent.streaming', data: { streaming: true } });
    view = applyAgentEvent(view, {
      type: 'tool.call',
      data: { id: 't1', toolName: 'run_command', input: { command: 'x' }, status: 'executing' },
    });
    view = applyAgentEvent(view, {
      type: 'tool.result',
      data: {
        id: 't1',
        toolName: 'run_command',
        input: { command: 'x' },
        status: 'done',
        result: 'done\n[exit code: 7]',
        resultPreview: 'done',
      },
    });
    const group = groupOf(renderMessages(view));
    obs('重复 id 合并后的组', group.tools);
    expect(group.tools).toHaveLength(1);
    expect(group.tools![0].status).toBe('done');
    expect(group.tools![0].result).toContain('[exit code: 7]');
  });
});

describe('运行中一行当前动作 + 流式正文位置', () => {
  it('流式正文在组入口之前；running 只在整轮生成中为 true', () => {
    let view = emptyChatView;
    view = applyAgentEvent(view, { type: 'agent.streaming', data: { streaming: true } });
    view = applyAgentEvent(view, { type: 'assistant.chunk', data: { text: '正在写结论' } });
    view = applyAgentEvent(view, {
      type: 'tool.call',
      data: { id: 't1', toolName: 'read_file', input: { path: 'a' }, status: 'done' },
    });
    let items = renderMessages(view);
    obs('运行中的 items', project(items));
    expect(items.map((item) => item.kind)).toEqual(['streaming', 'tool-group']);
    expect(groupOf(items).running).toBe(true);
    expect(project(items)).toEqual(['streaming:正在写结论', 'group:read_file:done']);

    view = applyAgentEvent(view, { type: 'agent.streaming', data: { streaming: false } });
    items = renderMessages(view);
    obs('完成后的 items', project(items));
    expect(groupOf(items).running).toBe(false);
  });

  it('已有工具组且无正文：抑制独立 generic indicator，运行态只由工具组报', () => {
    let view: ChatView = {
      ...emptyChatView,
      // 真实 GUI 现场：用户发一句后先出现工具动作，助手正文还没到。
      messages: [{ id: 'u-live-tool', role: 'user', content: '跑一下命令' }],
    };
    view = applyAgentEvent(view, { type: 'agent.streaming', data: { streaming: true } });
    view = applyAgentEvent(view, {
      type: 'tool.call',
      data: {
        id: 't-live-tool',
        toolName: 'run_command',
        input: { command: 'exit 7' },
        status: 'executing',
      },
    });
    const items = renderMessages(view);
    obs('工具组无正文时的 items', project(items));
    expect(items.map((item) => item.kind)).toEqual(['user', 'tool-group']);
    expect(items.filter((item) => item.kind === 'indicator')).toHaveLength(0);
    expect(groupOf(items).running).toBe(true);
  });

  it('纯文本轮继续显示 generic indicator（不被工具组规则波及）', () => {
    const view = applyAgentEvent(emptyChatView, {
      type: 'agent.streaming',
      data: { streaming: true },
    });
    const items = renderMessages(view);
    obs('纯文本流式轮 items', project(items));
    expect(items.map((item) => item.kind)).toEqual(['indicator']);
  });

  it('旧记录没有 input 键：渲染为参数不可用，不伪造空参数', () => {
    const items = renderMessages({
      ...emptyChatView,
      messages: [
        {
          id: 'u-old',
          role: 'user',
          content: '旧记录',
        },
        {
          id: 'a-old',
          role: 'assistant',
          content: '旧回答',
          toolCalls: [{ id: 't-old', name: 'read_file', status: 'done', result: '内容' }],
        },
      ],
    });
    const tool = groupOf(items).tools![0];
    obs('旧记录工具', tool);
    expect(tool.inputAvailable).toBe(false);
    expect(tool.input).toEqual({});
  });
});
