// @vitest-environment jsdom
// 群视图交互（change `improve-chat-tool-experience` 4.2 / 4.3）：
//   - Enter 发送、Shift+Enter 换行、输入法组词确认不发送；
//   - 空群「添加第一位成员」直接聚焦显示名输入框；
//   - 成员私有工具详情复用 ToolCard，且只出现在被选中成员的分栏（公开区 / 其他成员不串）。
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { GroupView } from './GroupView';
import type { Message, GroupMemberSummary, GroupSummary, CoreClient } from '../protocol';
import type { GroupLane, GroupTimelineItem, MemberSnapshotState } from './model';

afterEach(cleanup);

function member(id: string, name: string): GroupMemberSummary {
  return {
    id,
    name,
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['read_file', 'group_react'] },
  };
}

function groupOf(members: GroupMemberSummary[]): GroupSummary {
  return {
    id: 'g-1',
    title: '测试群',
    agentType: 'general',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 1,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerMemberId: null,
    members,
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
  };
}

function message(overrides: Partial<Message> & Pick<Message, 'id'>): Message {
  return {
    id: overrides.id,
    seq: overrides.seq ?? null,
    sessionId: 'g-1',
    role: overrides.role ?? 'assistant',
    content: overrides.content ?? '',
    toolCalls: overrides.toolCalls ?? null,
    thinking: overrides.thinking ?? null,
    tokenCount: null,
    outputTokenCount: null,
    createdAt: 1,
    attachments: overrides.attachments ?? [],
    author: overrides.author ?? null,
    visibility: overrides.visibility ?? 'public',
  };
}

const readySnapshot: MemberSnapshotState = { status: 'empty', snapshot: null, error: null };

/** 明确带 `isComposing=true` 的 Enter（jsdom 的构造参数不一定落这个只读属性）。 */
function pressComposingEnter(element: Element) {
  const event = new KeyboardEvent('keydown', {
    key: 'Enter',
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(event, 'isComposing', { value: true });
  fireEvent(element, event);
}

function renderGroup(options: {
  members: GroupMemberSummary[];
  timeline?: GroupTimelineItem[];
  lanes?: GroupLane[];
  snapshots?: Record<string, MemberSnapshotState>;
  onError?: (message: string) => void;
  client?: CoreClient;
}) {
  const onReload = vi.fn(async () => true);
  const onError: (message: string) => void = options.onError ?? (() => {});
  const client: CoreClient =
    options.client ??
    ({
      request: vi.fn(async () => ({})),
    } as unknown as CoreClient);
  const snapshots: Record<string, MemberSnapshotState> =
    options.snapshots ??
    Object.fromEntries(options.members.map((entry) => [entry.id, readySnapshot]));
  render(
    <GroupView
      client={client}
      group={groupOf(options.members)}
      members={options.members}
      timeline={options.timeline ?? []}
      lanes={options.lanes ?? []}
      snapshots={snapshots}
      templates={['general']}
      thinkingEfforts={['high']}
      toolNames={['read_file', 'group_react']}
      streamingMembers={[]}
      chain={null}
      chainCompletedTick={0}
      hasEarlier={false}
      loadingEarlier={false}
      error={null}
      onLoadEarlier={() => {}}
      onReload={onReload}
      onReloadMemberSnapshot={() => {}}
      onError={onError}
    />,
  );
  return { onReload, onError, client };
}

describe('GroupView：群输入手势与输入法', () => {
  it('Shift+Enter 换行不发送；输入法组词确认不发送；Enter 只发送一次', async () => {
    const requests: { method: string; params?: Record<string, unknown> }[] = [];
    const client = {
      request: vi.fn(async (method: string, params?: Record<string, unknown>) => {
        requests.push({ method, params });
        return method === 'group.send'
          ? { groupId: 'g-1', sessionId: 'g-1', status: 'started', triggerSeq: 1 }
          : {};
      }),
    } as unknown as CoreClient;
    renderGroup({ members: [member('mem-a', '甲')], client });
    const input = screen.getByTestId('group-input') as HTMLTextAreaElement;

    fireEvent.change(input, { target: { value: '第一行' } });
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    expect(requests.filter((entry) => entry.method === 'group.send')).toHaveLength(0);
    expect(input.value).toBe('第一行');

    pressComposingEnter(input);
    await Promise.resolve();
    expect(requests.filter((entry) => entry.method === 'group.send')).toHaveLength(0);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(requests.filter((entry) => entry.method === 'group.send')).toHaveLength(1),
    );
    const payload = requests.find((entry) => entry.method === 'group.send')?.params;
    console.log('[量] 群 Enter 发送 payload', payload);
    expect(payload).toMatchObject({ groupId: 'g-1', text: '第一行' });
    await waitFor(() => expect(input.value).toBe(''));
  });
});

describe('GroupView：空群引导', () => {
  it('零成员时给出添加入口，点击直接聚焦显示名输入框', async () => {
    const onError = vi.fn();
    renderGroup({ members: [], onError });
    const empty = screen.getByTestId('group-empty-members');
    expect(empty.textContent).toContain('添加第一位成员');
    const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
    expect(input.disabled).toBe(true);
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);

    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByTestId('member-name-input')),
    );
    console.log('[量] 空群引导焦点', (document.activeElement as HTMLElement)?.dataset.testid);
  });
});

describe('GroupView：成员私有工具详情与隐私', () => {
  it('私有工具卡只显示在选中成员的分栏，公开区无私有工具名', async () => {
    const a = member('mem-a', '甲');
    const b = member('mem-b', '乙');
    const privateA = message({
      id: 'm-a-1',
      seq: 2,
      author: 'mem-a',
      visibility: 'private-to-author',
      content: '',
      toolCalls: [
        {
          type: 'tool_use',
          id: 'tool-read-a',
          name: 'read_file',
          input: { path: 'a.txt' },
          status: 'done',
          result: 'A 文件内容',
        },
      ],
    });
    const privateB = message({
      id: 'm-b-1',
      seq: 3,
      author: 'mem-b',
      visibility: 'private-to-author',
      content: '',
      toolCalls: [
        {
          type: 'tool_use',
          id: 'tool-react-b',
          name: 'group_react',
          input: { message: '乙交卷' },
          status: 'done',
          result: '已交卷',
        },
      ],
    });
    const publicMessage = message({
      id: 'm-pub-1',
      seq: 4,
      author: 'mem-a',
      content: '甲的公开结论：GREEN-271',
      visibility: 'public',
    });
    const timeline: GroupTimelineItem[] = [
      {
        seq: 1,
        author: null,
        authorName: null,
        content: '你们各自核对一下',
        role: 'user',
      },
      {
        seq: 4,
        author: 'mem-a',
        authorName: '甲',
        content: publicMessage.content,
        role: 'assistant',
      },
    ];
    const lanes: GroupLane[] = [
      { memberId: 'mem-a', name: '甲', removed: false, messages: [privateA] },
      { memberId: 'mem-b', name: '乙', removed: false, messages: [privateB] },
    ];
    renderGroup({ members: [a, b], timeline, lanes });

    await waitFor(() =>
      expect(
        screen.getByTestId('group-view').getAttribute('data-active-tab'),
      ).toBe('chat'),
    );
    const publicText = within(screen.getByTestId('group-timeline')).queryAllByText(/read_file|group_react/);
    expect(publicText).toHaveLength(0);

    fireEvent.click(screen.getByTestId('group-tab-members'));
    fireEvent.click(screen.getByTestId('member-select-mem-a'));
    const laneA = screen.getByTestId('member-private-section');
    expect(within(laneA).getByText('read_file')).toBeTruthy();
    expect(within(laneA).queryByText('group_react')).toBeNull();
    const rowsA = screen.getAllByTestId('member-private-row');
    expect(rowsA).toHaveLength(1);
    expect(rowsA[0].getAttribute('data-author')).toBe('mem-a');
    expect(rowsA[0].getAttribute('data-tool-count')).toBe('1');
    console.log('[量] 甲私有工具卡', {
      rows: rowsA.length,
      tools: rowsA[0].getAttribute('data-tool-count'),
      text: laneA.textContent,
    });

    fireEvent.click(screen.getByTestId('member-select-mem-b'));
    const laneB = screen.getByTestId('member-private-section');
    expect(within(laneB).getByText('group_react')).toBeTruthy();
    expect(within(laneB).queryByText('read_file')).toBeNull();
    const rowsB = screen.getAllByTestId('member-private-row');
    expect(rowsB[0].getAttribute('data-author')).toBe('mem-b');
    console.log('[量] 乙私有工具卡', {
      rows: rowsB.length,
      text: laneB.textContent,
    });

    // 公开区仍只有公开内容，不出现任一成员的私有工具记录。
    fireEvent.click(screen.getByTestId('group-tab-chat'));
    const timelineText = screen.getByTestId('group-timeline').textContent ?? '';
    expect(timelineText).toContain('甲的公开结论');
    expect(timelineText).not.toContain('read_file');
    expect(timelineText).not.toContain('group_react');
  });
});
