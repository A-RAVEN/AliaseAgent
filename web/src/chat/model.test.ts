// 归一 / 合并 / 去重层（change `web-chat-screen` 任务 3.1 / design D7）。
//
// 这一层存在的理由：live 事件与 history 加载拿到的是**两种形状**——
//   - live 的 tool.call/tool.result 是 `ToolCallActivity.toJson()`（toolName/status/result）；
//   - 中间助手消息里持久化的 toolCalls 是原始 `{type,id,name,input}`（工具执行前落库），
//     工具结果回来后富化并写库但**不再发 assistant.message**；
//   - 最终助手消息聚合整轮 toolCalls（`allTurnToolCalls` 并集），与中间消息重叠；
//   - thinking 在 live 事件里带 index，在 history 的 thinkingJson 里没有 index。
// 不先归一，同一会话在 live 与 history 下会渲染成两种样子，且工具卡会重复。
import { describe, expect, it } from 'vitest';

import {
  mergeMessages,
  normalizeMessage,
  normalizeThinking,
  normalizeToolCalls,
  updateToolInMessages,
  type RawMessage,
} from './model';

function obs(label: string, value: unknown): void {
  console.log(`[归一] ${label}: ${JSON.stringify(value)}`);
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
) {
  return { id, toolName: name, input, status, result, resultPreview: result };
}

describe('normalizeToolCalls：原始形状与富化形状归一到同一份', () => {
  it('name → toolName，缺 status 补 executing（history 中间消息的原始形状）', () => {
    const tools = normalizeToolCalls([rawTool('t1', 'read_file', { path: 'a.txt' })]);
    obs('原始形状归一结果', tools);
    expect(tools).toHaveLength(1);
    expect(tools[0]).toMatchObject({
      id: 't1',
      toolName: 'read_file',
      status: 'executing',
      input: { path: 'a.txt' },
    });
  });

  it('富化形状原样保留 status/result/resultPreview', () => {
    const tools = normalizeToolCalls([
      enrichedTool('t1', 'read_file', { path: 'a.txt' }, 'done', '文件内容'),
    ]);
    obs('富化形状归一结果', tools);
    expect(tools[0]).toMatchObject({
      id: 't1',
      toolName: 'read_file',
      status: 'done',
      result: '文件内容',
      resultPreview: '文件内容',
    });
  });

  it('按 id 去重（同一工具只留一张卡）', () => {
    const tools = normalizeToolCalls([
      rawTool('t1', 'read_file'),
      enrichedTool('t1', 'read_file', {}, 'done', 'x'),
    ]);
    obs('去重后的工具卡', tools);
    expect(tools).toHaveLength(1);
    expect(tools[0].status).toBe('done');
  });

  it('非数组 / null 归一为空数组，不抛', () => {
    expect(normalizeToolCalls(null)).toEqual([]);
    expect(normalizeToolCalls(undefined)).toEqual([]);
    expect(normalizeToolCalls('oops')).toEqual([]);
  });

  it('结构化结果：resultSections / hunks / image / 参数可用性原样归一', () => {
    const tools = normalizeToolCalls([
      {
        id: 't-structured',
        toolName: 'edit_file',
        input: { path: 'a.txt' },
        status: 'done',
        result: 'Edited',
        resultSections: [
          {
            label: 'search-prime',
            error: null,
            items: [{ title: '结果 1', url: 'https://example.test/', content: '摘要' }],
          },
        ],
        hunks: [{ start_line: 12, old_text: 'old', new_text: 'new' }],
        image: { path: '/workspace/shot.png' },
      },
      {
        // 旧活动：没有 input 键 = 参数未知，不是确认无参。
        id: 't-old',
        toolName: 'read_file',
        status: 'done',
        result: '内容',
      },
    ]);
    obs('结构化归一结果', tools);
    const structured = tools[0];
    expect(structured.resultSections).toEqual([
      {
        label: 'search-prime',
        error: null,
        items: [{ title: '结果 1', url: 'https://example.test/', content: '摘要' }],
      },
    ]);
    expect(structured.hunks).toEqual([{ startLine: 12, oldText: 'old', newText: 'new' }]);
    expect(structured.imagePath).toBe('/workspace/shot.png');
    expect(structured.inputAvailable).toBe(true);
    expect(tools[1].inputAvailable).toBe(false);
  });

  it('旧记录缺 status：有结果/差异就不能再显示执行中', () => {
    const [withResult] = normalizeToolCalls([
      { id: 'old-result', name: 'read_file', result: '内容' },
    ]);
    const [withHunks] = normalizeToolCalls([
      { id: 'old-hunks', name: 'edit_file', input: { path: 'a' }, hunks: [{ start_line: 1, old_text: 'a', new_text: 'b' }] },
    ]);
    const [noResult] = normalizeToolCalls([{ id: 'old-running', name: 'read_file' }]);
    expect(withResult.status).toBe('done');
    expect(withHunks.status).toBe('done');
    expect(noResult.status).toBe('executing');
  });

  it('结构化字段的坏形状逐项丢弃，不抛也不静默伪造', () => {
    const [tool] = normalizeToolCalls([
      {
        id: 't-bad',
        toolName: 'edit_file',
        input: {},
        resultSections: [{ label: '', items: 'oops' }, { label: 'ok', items: [null, { title: 't' }] }],
        hunks: [
          { start_line: 0, old_text: 'x', new_text: 'y' },
          { start_line: 3, old_text: 7, new_text: 'y' },
          { start_line: 4, old_text: 'a', new_text: 'b' },
        ],
        image: { path: '' },
      },
    ]);
    obs('坏形状归一结果', tool);
    expect(tool.resultSections).toEqual([
      { label: 'ok', error: null, items: [{ title: 't', url: null, content: null }] },
    ]);
    const [unlabeled] = normalizeToolCalls([
      {
        id: 't-unlabeled',
        toolName: 'web_search',
        input: {},
        resultSections: [{ label: '', items: [{ title: '保留' }] }],
      },
    ]);
    expect(unlabeled.resultSections).toEqual([
      {
        label: '（未命名来源）',
        error: null,
        items: [{ title: '保留', url: null, content: null }],
      },
    ]);
    expect(tool.hunks).toEqual([{ startLine: 4, oldText: 'a', newText: 'b' }]);
    expect(tool.imagePath).toBeNull();
  });
});

describe('updateToolInMessages：同 id 的开始参数与结构化结束结果合并', () => {
  it('开始通知把 input 补进原始记录，结束通知带 hunks/image 时一起并入', () => {
    const messages: RawMessage[] = [
      {
        id: 'a1',
        role: 'assistant',
        content: '',
        sessionId: 's1',
        toolCalls: [{ type: 'tool_use', id: 't1', name: 'edit_file', input: { path: 'a.txt' } }],
      },
    ];
    const started = normalizeToolCalls(
      [{ id: 't1', toolName: 'edit_file', input: { path: 'a.txt' }, status: 'executing' }],
      { sessionId: 's1' },
    )[0];
    const afterStart = updateToolInMessages(messages, started);
    expect(afterStart).not.toBeNull();
    const afterResult = updateToolInMessages(
      afterStart!,
      normalizeToolCalls(
        [
          {
            id: 't1',
            toolName: 'edit_file',
            input: { path: 'a.txt' },
            status: 'done',
            result: 'Edited',
            hunks: [{ start_line: 2, old_text: 'a', new_text: 'b' }],
            image: { path: '/workspace/x.png' },
          },
        ],
        { sessionId: 's1' },
      )[0],
    );
    obs('合并后的消息 toolCalls', afterResult);
    const normalized = normalizeMessage(afterResult![0]);
    expect(normalized.toolCalls[0]).toMatchObject({
      id: 't1',
      status: 'done',
      input: { path: 'a.txt' },
      inputAvailable: true,
      imagePath: '/workspace/x.png',
    });
    expect(normalized.toolCalls[0].hunks).toEqual([
      { startLine: 2, oldText: 'a', newText: 'b' },
    ]);
  });
});

describe('normalizeThinking：index 归一（live 带 index、history 按位置派生）', () => {
  it('history 的 thinkingJson（无 index）按数组位置派生 index', () => {
    const blocks = normalizeThinking([
      { type: 'thinking', thinking: '第一段' },
      { type: 'thinking', thinking: '第二段' },
    ]);
    obs('history 思考块', blocks);
    expect(blocks.map((block) => block.index)).toEqual([0, 1]);
    expect(blocks.map((block) => block.text)).toEqual(['第一段', '第二段']);
  });

  it('live 形状（index + thinking）保留显式 index', () => {
    const blocks = normalizeThinking([{ index: 3, thinking: '带 index 的思考' }]);
    obs('live 思考块', blocks);
    expect(blocks[0].index).toBe(3);
    expect(normalizeThinking([{ index: 0, text: '用 text 字段' }])[0].text).toBe('用 text 字段');
  });
});

describe('normalizeMessage', () => {
  it('空正文工具轮消息归一出 toolCalls 与 thinking，正文保持空', () => {
    const message = normalizeMessage({
      id: 'm1',
      role: 'assistant',
      content: '',
      toolCalls: [rawTool('t1', 'read_file'), rawTool('t2', 'grep_file')],
      thinking: [{ type: 'thinking', thinking: '先看文件' }],
    });
    obs('归一后的消息', message);
    expect(message.content).toBe('');
    expect(message.toolCalls.map((tool) => tool.toolName)).toEqual(['read_file', 'grep_file']);
    expect(message.thinking.map((block) => block.text)).toEqual(['先看文件']);
  });
});

describe('mergeMessages：按 id 去重（分页/重连/直播共用）', () => {
  it('已存在的消息用新版本替换，顺序不变；新消息追加', () => {
    const existing: RawMessage[] = [
      { id: 'a', role: 'user', content: '问' },
      { id: 'b', role: 'assistant', content: '旧回复' },
    ];
    const merged = mergeMessages(existing, [
      { id: 'b', role: 'assistant', content: '新回复' },
      { id: 'c', role: 'assistant', content: '更新的回复' },
    ]);
    obs('合并结果', merged);
    expect(merged.map((message) => message.id)).toEqual(['a', 'b', 'c']);
    expect(merged[1].content).toBe('新回复');
  });

  it('完全重复的批次不改变数组内容', () => {
    const existing: RawMessage[] = [{ id: 'a', role: 'user', content: '问' }];
    const merged = mergeMessages(existing, [{ id: 'a', role: 'user', content: '问' }]);
    obs('重复批次后的条数', merged.length);
    expect(merged).toHaveLength(1);
  });
});
