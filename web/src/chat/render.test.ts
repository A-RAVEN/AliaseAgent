// 渲染层：按用户轮归组 + 正文在组上方 + live/history 一致 + 分页稳定
// （change `web-chat-screen` 任务 3.1 / change `improve-chat-tool-experience` 3.1）。
//
// 纯函数断言：这里只验"渲染出哪些 item、组里有哪些调用、顺序如何"，不量像素高度
// （折叠单行/展开态是 puppeteer 的活，见 e2e/layout.mjs 与 e2e/tool_results.mjs）。
import { describe, expect, it } from 'vitest';

import { applyAgentEvent } from './events';
import type { DisplayPart, RawMessage } from './model';
import { emptyChatView, renderMessages, retainToolGroupKeys, type ChatItem, type ChatView } from './render';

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

  it('旧中间记录按消息顺序显示，最终聚合工具不重复', () => {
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
      'group:read_file:done,grep_file:done',
      'assistant:结论：有两个工具在干活。',
    ]);
    const bodyIndex = items.findIndex((item) => item.kind === 'assistant');
    const groupIndex = items.findIndex((item) => item.kind === 'tool-group');
    expect(bodyIndex).toBeGreaterThan(groupIndex);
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
    expect(items[items.length - 2].kind).toBe('tool-group');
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
    expect(project(historyItems).at(-2)).toBe('group:read_file:done,grep_file:done');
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

describe('持久展示段落', () => {
  it('only attaches each saved picture to its own completed text segment', () => {
    const view = { ...emptyChatView, messages: [{
      id: 'final', role: 'assistant' as const, content: '正文', sessionId: 'session',
      attachment_ids: ['img_a', 'img_b'],
      displayParts: [
        { kind: 'text' as const, turnId: 'u', id: 'a', order: 0, text: '![A](attachment:img_a)' },
        { kind: 'text' as const, turnId: 'u', id: 'b', order: 1, text: '![B](attachment:img_b)' },
      ],
    }] };
    expect(renderMessages(view).map(item => item.savedImages?.ids)).toEqual([['img_a'], ['img_b']]);
  });
  const u: RawMessage = { id: 'ordered-user', role: 'user', content: '开始' };
  const part = (order: number, body: Omit<Extract<DisplayPart, { kind: 'text' }>, 'turnId' | 'order' | 'id'>
    | Omit<Extract<DisplayPart, { kind: 'tool' }>, 'turnId' | 'order' | 'id'>
    | Omit<Extract<DisplayPart, { kind: 'thinking' }>, 'turnId' | 'order' | 'id'>): DisplayPart =>
    ({ turnId: u.id, id: String(order), order, ...body });
  const a = part(0, { kind: 'text', text: '重复文本' });
  const t1 = part(1, { kind: 'tool', toolId: 't1' });
  const t2 = part(2, { kind: 'tool', toolId: 't2' });
  const b = part(3, { kind: 'text', text: '重复文本' });
  const t3 = part(4, { kind: 'tool', toolId: 't3' });
  const thinking = part(5, { kind: 'thinking', text: '思考', index: 0 });
  const t4 = part(6, { kind: 'tool', toolId: 't4' });

  it('用完整段落更新增量，逆序结果和最终聚合保持首次出现顺序', () => {
    let view: ChatView = { ...emptyChatView, messages: [u] };
    const emit = (type: string, data: Record<string, unknown>) => {
      view = applyAgentEvent(view, { type, data });
    };
    const call = (displayPart: DisplayPart, id: string, name: string, status: string) =>
      emit(status === 'executing' ? 'tool.call' : 'tool.result', { ...enrichedTool(id, name, {}, status, ''), displayPart });

    emit('agent.streaming', { streaming: true });
    emit('assistant.chunk', { displayPart: { ...a, text: '重复' }, text: '重复' });
    call(t1, 't1', 'first', 'executing');
    emit('assistant.chunk', { displayPart: a, text: '' });
    call(t2, 't2', 'second', 'executing');
    emit('turn.completed', {});
    emit('assistant.chunk', { displayPart: { ...b, text: ' ' }, text: ' ' });
    call(t2, 't2', 'second', 'error');
    call(t1, 't1', 'first', 'done');
    expect(project(renderMessages(view))).toEqual([
      'user:开始', 'streaming:重复文本', 'group:first:done,second:error',
    ]);

    emit('assistant.chunk', { displayPart: b, text: b.kind === 'text' ? b.text : '' });
    const middle: RawMessage = {
      id: 'middle', role: 'assistant', content: '重复文本', displayParts: [a, t1, t2],
      toolCalls: [rawTool('t1', 'first'), rawTool('t2', 'second')], isFinal: false,
    };
    const before = renderMessages(view);
    emit('assistant.message', { ...middle });
    const after = renderMessages(view);
    expect(after.map((item) => item.key)).toEqual(before.map((item) => item.key));
    expect(project(after)).toEqual([
      'user:开始', 'assistant:重复文本', 'group:first:done,second:error', 'streaming:重复文本',
    ]);

    call(t3, 't3', 'third', 'done');
    emit('thinking.block', { displayPart: thinking });
    call(t4, 't4', 'fourth', 'done');
    const final: RawMessage = {
      id: 'final', role: 'assistant', content: '重复文本', displayParts: [b, t3, thinking, t4],
      toolCalls: [
        enrichedTool('t2', 'second', {}, 'error', ''),
        enrichedTool('t1', 'first', {}, 'done', ''),
        enrichedTool('t3', 'third', {}, 'done', ''),
        enrichedTool('t4', 'fourth', {}, 'done', ''),
      ],
    };
    emit('assistant.message', { ...final });
    emit('agent.streaming', { streaming: false });
    const expected = [
      'user:开始', 'assistant:重复文本', 'group:first:done,second:error',
      'assistant:重复文本', 'group:third:done', 'thinking:思考', 'group:fourth:done',
    ];
    expect(project(renderMessages(view))).toEqual(expected);
    expect(project(renderMessages({ ...emptyChatView, messages: [u, middle, final] }))).toEqual(expected);
  });

  it('部分历史页只显示有位置的工具，补页保留现有工具组的行标识', () => {
    const last: RawMessage = {
      id: 'last', role: 'assistant', content: '重复文本',
      displayParts: [t2, b], toolCalls: [rawTool('t1', 'first'), rawTool('t2', 'second')],
    };
    const first: RawMessage = {
      id: 'first', role: 'assistant', content: '重复文本', displayParts: [a, t1],
      toolCalls: [rawTool('t1', 'first')],
    };
    const partial = renderMessages({ ...emptyChatView, messages: [last] });
    expect(project(partial)).toEqual(['group:second:executing', 'assistant:重复文本']);
    const full = renderMessages({ ...emptyChatView, messages: [u, first, last] });
    expect(project(full)).toEqual([
      'user:开始', 'assistant:重复文本', 'group:first:executing,second:executing', 'assistant:重复文本',
    ]);
    expect(groupOf(retainToolGroupKeys(full, partial)).key).toBe(groupOf(partial).key);
  });

  it('工具活动 id 跨轮复用时，各轮结果仍独立更新', () => {
    const nextUser: RawMessage = { id: 'next-user', role: 'user', content: '再来一次' };
    const first: RawMessage = {
      id: 'first', role: 'assistant', content: '', displayParts: [t1],
      toolCalls: [rawTool('t1', 'first')],
    };
    let view: ChatView = { ...emptyChatView, messages: [u, first, nextUser] };
    view = applyAgentEvent(view, {
      type: 'tool.call',
      data: { ...rawTool('t1', 'second'), displayPart: { ...t1, turnId: nextUser.id } },
    });
    view = applyAgentEvent(view, {
      type: 'tool.result',
      data: { ...enrichedTool('t1', 'first', {}, 'done', ''), displayPart: t1 },
    });
    expect(project(renderMessages(view))).toEqual([
      'user:开始', 'group:first:done', 'user:再来一次', 'group:second:executing',
    ]);
  });
});

describe('外部执行器 streamingPhase 指示行渲染', () => {
  it('空会话与已有用户轮两处 indicator 均透传 streamingPhase，缺省为 undefined', () => {
    // 1) 空列表分支（renderMessages 直接推 indicator）
    const emptyDefault = renderMessages({ ...emptyChatView, isStreaming: true });
    expect(emptyDefault).toEqual([{ key: 'streaming-indicator', kind: 'indicator' }]);

    const emptyPhase = renderMessages({
      ...emptyChatView,
      isStreaming: true,
      streamingPhase: '正在启动外部执行器…',
    });
    expect(emptyPhase).toEqual([
      { key: 'streaming-indicator', kind: 'indicator', label: '正在启动外部执行器…' },
    ]);

    // 2) 已有用户轮分支（orderedTurnItems 推 indicator）
    const userMsg: RawMessage = { id: 'u-phase', role: 'user', content: '查状态' };
    const turnPhase = renderMessages({
      ...emptyChatView,
      messages: [userMsg],
      isStreaming: true,
      streamingPhase: '正在建立外部会话…',
    });
    const indicator = turnPhase.find((item) => item.kind === 'indicator');
    expect(indicator).toEqual({
      key: 'streaming-indicator',
      kind: 'indicator',
      label: '正在建立外部会话…',
    });

    // 清空 phase 后回落无 label（MessageList 显示「正在生成…」）
    const turnDefault = renderMessages({
      ...emptyChatView,
      messages: [userMsg],
      isStreaming: true,
    });
    expect(turnDefault.find((item) => item.kind === 'indicator')).toEqual({
      key: 'streaming-indicator',
      kind: 'indicator',
    });
  });
});
