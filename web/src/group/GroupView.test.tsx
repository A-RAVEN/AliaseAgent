// @vitest-environment jsdom
// 群视图交互（change `improve-chat-tool-experience` 4.2 / 4.3）：
//   - Enter 发送、Shift+Enter 换行、输入法组词确认不发送；
//   - 空群「添加第一位成员」默认聚焦模板；
//   - 成员私有工具详情复用 ToolCard，且只出现在被选中成员的分栏（公开区 / 其他成员不串）。
import {previewPart} from '../components/preview.fixture';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { invalidateRunning } from './refresh';
import { GroupView, type GroupViewProps } from './GroupView';
import { mp4, bindClip } from "./videoDraft";
import { parseVideoDraft, applyVideoDraft, inspectEditor, canShowEditor } from '../workspaceEditor';
import { DraftStore } from '../chat/drafts';
import { SendTracker } from '../chat/sendTracker';
import { GeneratedImageClient } from '../components/GeneratedImage';
import { PhoneNavigation } from '../layout/phoneNavigation';
import { mergeGroupActivities, type GroupActivity } from './activity';
import { mergeMemberToolEvent, removePersistedMemberTools } from './memberPrivate';
import { RpcNotSentError } from '../protocol';
import type { Message, GroupMemberSummary, GroupSummary, CoreClient } from '../protocol';
import type { GroupLane, GroupTimelineItem, MemberSnapshotState } from './model';

afterEach(cleanup);

it('单成员切换失败保留原模板、草稿及图片，不能取消群主', async () => {
  const members = [member('a','甲')];
  const request = vi.fn(async () => { throw new Error('工具不兼容'); });
  const onError = vi.fn();
  const { update } = renderGroup({ members, onError, client: { request } as unknown as CoreClient });
  const draftStore: NonNullable<GroupViewProps['draftStore']> = new DraftStore();
  draftStore.update('g-1', () => ({
    text:'草稿', speaker:'', images:[{id:'img', name:'保留.png', mediaType:'image/png', base64:'AA==',dataUrl:'data:image/png;base64,AA=='}],
  }));
  update({ draftStore, templates: [members[0].template,'另一模板'] });
  const select = screen.getByTestId('composer-template-select') as HTMLSelectElement;
  fireEvent.change(select, {target:{value:'另一模板'}});
  await waitFor(() => expect(screen.getByTestId('switch-failure').textContent).toContain('工具不兼容'));
  expect(request).toHaveBeenCalledWith('session.switchTemplate', expect.objectContaining({expectedMemberId:'a'}));
  expect(select.value).toBe(members[0].template);
  expect((screen.getByTestId('group-input') as HTMLTextAreaElement).value).toBe('草稿');
  expect(screen.getByAltText('保留.png')).toBeTruthy();
  expect(screen.queryByTestId('group-owner-select')).toBeNull();
  expect(screen.queryByText('取消群主')).toBeNull();
});


it('成员思考关闭写空串，恢复继承移除覆盖，单人不显示无用反应选项',async () => {
  const { client,update } = renderGroup({members:[member('a','甲')]});
  update({templateSummaries:[{name:'general',providerKind:'gateway',supportedEfforts:['high'],tools:[]}]});
  fireEvent.click(screen.getByTestId('member-edit-a'));
  const effort = await screen.findByTestId('effort-a');
  fireEvent.change(effort,{target:{value:''}});
  fireEvent.click(screen.getByTestId('member-save-a'));
  expect(client.request).toHaveBeenCalledWith('group.member.update',expect.objectContaining({overrides:expect.objectContaining({thinkingEffort:''})}));
  await waitFor(()=>expect((screen.getByTestId('member-save-a') as HTMLButtonElement).disabled).toBe(false));
  fireEvent.change(effort,{target:{value:'inherit'}});
  fireEvent.click(screen.getByTestId('member-save-a'));
  expect(client.request).toHaveBeenLastCalledWith('group.member.update',expect.objectContaining({overrides:{systemPromptAppend:'',peerNotes:''}}));
});

it('keeps authorless work notices separate from the user and members', () => {
  renderGroup({ members: [member('a', '甲')], timeline: [
    { seq: 1, role: 'user', author: null, authorName: null, content: '请核对' },
    { seq: 2, role: 'assistant', author: 'a', authorName: '甲', content: '已发布' },
    { seq: 3, role: 'assistant', author: null, authorName: null, content: '失败原因：unclaimed' },
  ] });
  expect(screen.getByTestId('timeline-user-message').textContent).toContain('请核对');
  expect(screen.getByTestId('timeline-member-message').textContent).toContain('已发布');
  expect(screen.getByTestId('timeline-system-message').textContent).toContain('失败原因：unclaimed');
});

it('书签只允许给当前网关成员保留有身份的公开消息', async () => {
  const request = vi.fn(async (method: string) => method === 'context.retention.get'
    ? {memberId:'a',messageId:'m',author:'用户',seq:1,text:'待保留',version:0,retained:false}
    : undefined);
  const codex=member('b','外部助手');
  codex.effective={providerKind:'codex',tools:[]};
  const removed={...member('c','离开成员'),removedAt:150};
  renderGroup({ client:{request} as unknown as CoreClient,
    members:[member('a','甲'),codex,removed], timeline:[
      {seq:1, messageId:'m',role:'user',author:null,authorName:null,content:'核对'},
      {seq:2,role:'assistant',author:'a',authorName:'甲',content:'暂无 ID'},
    ]});
  expect(screen.queryByLabelText('保留第 2 条原文')).toBeNull();
  fireEvent.click(screen.getByLabelText('保留第 1 条原文'));
  const dialog=await screen.findByTestId('keep-message');
  expect((await within(dialog).findByText('待保留')).textContent).toBe('待保留');
  expect(within(dialog).queryByText('外部助手')).toBeNull();
  expect(within(dialog).queryByText('离开成员')).toBeNull();
  expect(request).toHaveBeenCalledWith('context.retention.get',{sessionId:'g-1',memberId:'a',messageId:'m'});
});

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
    ownerMemberId: members.find(m => m.removedAt === null)?.id ?? null,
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
  activities?: GroupActivity[];
  workEvents?: GroupViewProps['workEvents'];
  chain?: GroupViewProps['chain'];
  runningSteps?: GroupViewProps['runningSteps'];
  backgroundJobs?: GroupViewProps['backgroundJobs'];
  hasEarlier?: boolean;
  earlierCursor?:number;
  onLoadEarlier?: () => void;
  lanes?: GroupLane[];
  snapshots?: Record<string, MemberSnapshotState>;
  onError?: (message: string) => void;
  client?: CoreClient;
  navigation?: React.ContextType<typeof PhoneNavigation>;
  remote?: boolean;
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
  const view = (changes: Partial<GroupViewProps> = {}) => (
    <PhoneNavigation.Provider value={options.navigation ?? null}><GroupView
      client={client}
      remote={options.remote}
      group={groupOf(options.members)}
      members={options.members}
      timeline={options.timeline ?? []}
      activities={options.activities}
      workEvents={options.workEvents}
      lanes={options.lanes ?? []}
      snapshots={snapshots}
      templates={['general']}
      thinkingEfforts={['high']}
      toolNames={['read_file', 'list_dir', 'write_file', 'edit_file', 'group_react']}
      streamingMembers={[]}
      chain={options.chain ?? null}
      chainCompletedTick={0}
      runningSteps={options.runningSteps}
      backgroundJobs={options.backgroundJobs}
      earlierCursor={options.earlierCursor}
      hasEarlier={options.hasEarlier ?? false}
      loadingEarlier={false}
      error={null}
      onLoadEarlier={options.onLoadEarlier ?? (() => {})}
      onReload={onReload}
      onReloadMemberSnapshot={() => {}}
      onError={onError}
      {...changes}
    /></PhoneNavigation.Provider>
  );
  const { rerender } = render(view());
  return { onReload, onError, client, update: (changes: Partial<GroupViewProps>) => rerender(view(changes)) };
}

it('工作区区分原群输入框与邀请，切换焦点不写入成员或发送消息', async () => {
  const members = [member('a','甲')];
  const {update,client} = renderGroup({members});
  const id=groupOf(members).id;
  const composer={target:'groupComposer',id,focus:'message'} as const;
  update({editorRequest:{editor:composer,done:vi.fn()}});
  expect(document.activeElement).toBe(screen.getByTestId('group-input'));
  fireEvent.change(screen.getByTestId('group-input'),{target:{value:'未发送'}});
  expect(inspectEditor(composer)).toMatchObject({dirty:true,attachments:0,focused:'message'});
  expect(inspectEditor({...composer,id:'other'})).toEqual({matched:false});
  const invite={target:'groupInvite',id,focus:'name'} as const;
  update({editorRequest:{editor:invite,done:vi.fn()}});
  const name=await screen.findByTestId('member-name-input');
  expect(document.activeElement).toBe(name);
  expect(inspectEditor(composer)).toEqual({matched:false});
  fireEvent.change(name,{target:{value:'保密'}});
  expect(canShowEditor(composer)).toBe(false);
  expect(inspectEditor(invite)).toMatchObject({dirty:true,focused:'name',pending:false});
  expect(JSON.stringify(inspectEditor(invite))).not.toContain('保密');
  expect(client.request).not.toHaveBeenCalledWith('group.member.add',expect.anything());
  expect(client.request).not.toHaveBeenCalledWith('group.send',expect.anything());
});

it('群聊公开发言渲染 GFM 表格、保留单行换行并维持单元格内文件引用可点击', async () => {
  const request = vi.fn(async () => ({
    path: 'rust/core-host/src/native/chat/work.rs',
    kind: 'text',
    content: 'fn claim() {}',
    truncated: false,
  }));
  const members = [member('a', '代码审查员')];
  const content = [
    '审查结论：通过',
    '参考详情见 https://example.org/review。',
    '',
    '| 文件 | 风险 |',
    '| --- | --- |',
    '| rust/core-host/src/native/chat/work.rs | 低 |',
  ].join('\n');
  const client = { request } as unknown as CoreClient;
  render(
    <GeneratedImageClient.Provider value={client}>
      <PhoneNavigation.Provider value={null}>
        <GroupView
          client={client}
        group={groupOf(members)}
        members={members}
        timeline={[
          {
            seq: 3,
            role: 'assistant',
            messageId: 'm-3',
            author: 'a',
            authorName: '代码审查员',
            content,
            createdAt: 1700000000000,
            attachmentIds: [],
          },
        ]}
        lanes={[]}
        snapshots={{ a: readySnapshot }}
        templates={['general']}
        thinkingEfforts={['high']}
        toolNames={['read_file']}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        error={null}
        onLoadEarlier={() => {}}
        onReload={async () => true}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />
      </PhoneNavigation.Provider>
    </GeneratedImageClient.Provider>,
  );
  const bubble = screen.getByTestId('timeline-member-message');
  expect(bubble.querySelector('.markdown-table-wrap table thead')).toBeTruthy();
  expect(bubble.querySelectorAll('.markdown-table-wrap table tbody tr')).toHaveLength(1);
  expect(bubble.querySelectorAll('p > br')).toHaveLength(1);
  const link = within(bubble).getByRole('link');
  expect(link.getAttribute('href')).toBe('https://example.org/review');
  const fileBtn = within(bubble).getByRole('button', { name: 'work.rs' });
  fireEvent.click(fileBtn);
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith(
      'reference.preview',
      expect.objectContaining({
        sessionId: 'g-1',
        target: 'rust/core-host/src/native/chat/work.rs',
        seq: 3,
      }),
    ),
  );
});

describe('群聊交卷暂停', () => {
  it('重连读回暂停状态，操作绑定原尝试，结束后收起动作', async () => {
    const request = vi.fn(async () => ({}));
    const client = { request } as unknown as CoreClient;
    const step = { memberId: 'a', source: 'reaction' as const, status: 'failed' as const,
      triggerSeq: 2, publicSeq: null, stepId: 'step-a', attemptId: 'attempt-1',
      reasonCode: 'protocol_corrections_exhausted', correctionsUsed: 4, canRetry: true, canEnd: true };
    const chain = { groupId: 'g-1', sessionId: 'g-1', status: 'completed', triggerSeq: 2, rounds: 1,
      stopReason: 'all_passed', steps: [step] };
    const { update, onReload } = renderGroup({ members: [member('a', '小柯')], chain, client });
    const notice = screen.getByRole('region', { name: '成员交卷状态' });
    expect(notice.textContent).toContain('小柯 · 自动纠正已暂停');
    expect(notice.textContent).toContain('4 次');
    const retry = within(notice).getByRole('button', { name: '重试此步骤' });
    fireEvent.click(retry);
    fireEvent.click(retry);
    await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
    expect(request.mock.calls.filter(([method]: unknown[]) => method === 'group.step.retry')).toHaveLength(1);
    fireEvent.click(within(notice).getByRole('button', { name: '结束此步骤' }));
    await waitFor(() => expect(request).toHaveBeenCalledWith('group.step.end',
      { groupId: 'g-1', stepId: 'step-a', attemptId: 'attempt-1' }));
    update({ chain: { ...chain, steps: [{ ...step, resolution: 'ended', canRetry: false, canEnd: false }] } });
    expect(screen.getByText(/本次纠正已结束/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: '重试此步骤' })).toBeNull();
  });

  it('另一端已重试时，旧卡仍只请求旧尝试，新暂停卡保持可操作', async () => {
    let rejectOld!: (error: Error) => void;
    const request = vi.fn(() => new Promise((_resolve, reject) => { rejectOld = reject; }));
    const step = { memberId: 'b', source: 'reaction' as const, status: 'failed' as const,
      triggerSeq: 2, publicSeq: null, stepId: 'step-b', attemptId: 'attempt-1',
      reasonCode: 'protocol_corrections_exhausted', correctionsUsed: 4, canRetry: true, canEnd: true };
    const completed = { ...step, memberId: 'a', status: 'replied' as const, publicSeq: 3,
      stepId: 'step-a', attemptId: undefined, reasonCode: undefined, correctionsUsed: undefined,
      canRetry: false, canEnd: false };
    const chain = { groupId: 'g-1', sessionId: 'g-1', status: 'completed', triggerSeq: 2, rounds: 1,
      stopReason: 'all_passed', steps: [completed, step] };
    const { update, onReload } = renderGroup({
      members: [member('a', '甲'), member('b', '乙')], chain, client: { request } as unknown as CoreClient,
    });
    fireEvent.click(screen.getByRole('button', { name: '重试此步骤' }));
    update({ chain: { ...chain, steps: [completed, { ...step, attemptId: 'attempt-2' }] } });
    rejectOld(new Error('stale attempt'));
    await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
    expect(request).toHaveBeenCalledExactlyOnceWith('group.step.retry',
      { groupId: 'g-1', stepId: 'step-b', attemptId: 'attempt-1' });
    const statuses = screen.getAllByRole('status').map(node => node.textContent);
    expect(statuses).not.toContain('甲 · 已回复');
    expect(statuses).toContain('乙 · 自动纠正已暂停');
    expect((screen.getByRole('button', { name: '重试此步骤' }) as HTMLButtonElement).disabled).toBe(false);
  });
});

it('旧群补主保留输入和群标识，补主后恢复发送', async () => {
  const members = [member('a', '甲'), member('b', '乙')];
  const { update, client, onReload } = renderGroup({ members });
  const group = groupOf(members);
  update({ group: { ...group, ownerMemberId: null, ownerRequired: true } });
  const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
  fireEvent.change(input, { target: { value: '原群草稿' } });
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByText('补设群主'));
  fireEvent.change(screen.getByTestId('group-owner-select'), { target: { value: 'b' } });
  await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
  expect(client.request).toHaveBeenCalledWith('group.update', { groupId: group.id, ownerMemberId: 'b' });
  update({ group: { ...group, ownerMemberId: 'b', ownerRequired: false } });
  expect(input.value).toBe('原群草稿');
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);
});

it('点名失败保留选择，接受后仅清空本次选择，固定时保留回复者', async () => {
  const request = vi.fn().mockRejectedValueOnce(new Error('拒绝')).mockResolvedValue({});
  const onError = vi.fn();
  const { onReload } = renderGroup({
    members: [member('a', '甲'), member('b', '乙')], client: { request } as unknown as CoreClient, onError,
  });
  const input = screen.getByTestId('group-input');
  const select = screen.getByTestId('speaker-select') as HTMLSelectElement;
  const send = screen.getByTestId('group-send');
  fireEvent.change(select, { target: { value: 'b' } });
  fireEvent.change(input, { target: { value: '核对结果' } });
  fireEvent.click(send);
  await waitFor(() => expect(onError).toHaveBeenCalledOnce());
  expect(select.value).toBe('b');
  fireEvent.click(send);
  await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
  expect(request).toHaveBeenLastCalledWith('group.send', { groupId: 'g-1', speaker: 'b', text: '核对结果' });
  expect(select.value).toBe('');
  fireEvent.change(select, { target: { value: 'a' } });
  fireEvent.click(screen.getByText('固定'));
  fireEvent.change(input, { target: { value: '继续' } });
  fireEvent.click(send);
  await waitFor(() => expect(onReload).toHaveBeenCalledTimes(2));
  expect(select.value).toBe('a');
});

it('发送跟踪器等待确认时保留点名，核对后不覆盖新回复者', async () => {
  const request = vi.fn().mockRejectedValueOnce(new RpcNotSentError('未发送'))
    .mockResolvedValueOnce({ receipt: { status: 'accepted' } })
    .mockRejectedValueOnce(new Error('断线'))
    .mockResolvedValueOnce({ status: 'unknown' })
    .mockResolvedValueOnce({ status: 'accepted', userSeq: 3 });
  const tracker = new SendTracker(request);
  const { update, onReload } = renderGroup({ members: [member('a', '甲'), member('b', '乙')] });
  update({ sendTracker: tracker });
  const select = screen.getByTestId('speaker-select') as HTMLSelectElement;
  const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
  const send = screen.getByTestId('group-send');
  fireEvent.change(select, { target: { value: 'b' } });
  fireEvent.change(input, { target: { value: '第一条' } });
  fireEvent.click(send);
  await waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('retry'));
  expect(select.value).toBe('b');
  await act(async () => tracker.retry(tracker.getSnapshot()[0].clientSendId));
  await waitFor(() => expect(select.value).toBe(''));
  expect(request.mock.calls[1]).toEqual(request.mock.calls[0]);
  fireEvent.change(select, { target: { value: 'a' } });
  fireEvent.change(input, { target: { value: '第二条' } });
  fireEvent.click(send);
  await waitFor(() => expect(tracker.getSnapshot()[1].phase).toBe('checking'));
  expect(select.value).toBe('a');
  fireEvent.change(input, { target: { value: '新草稿' } });
  expect(select.value).toBe('');
  fireEvent.change(select, { target: { value: 'b' } });
  await act(async () => tracker.query(tracker.getSnapshot()[1].clientSendId));
  await waitFor(() => expect(onReload).toHaveBeenCalledTimes(2));
  expect(select.value).toBe('b');
  expect(input.value).toBe('新草稿');
});

it('空时间线按群内回复方式引导，同名模板只显示一次', () => {
  const members = [member('a', 'general')];
  const { update } = renderGroup({ members });
  expect(screen.getByTestId('timeline-empty').textContent).toBe('发消息给 general，开始聊天。');
  expect(screen.getByTestId('composer-template-select').previousElementSibling?.textContent).toBe('general');
  const groupMembers = [...members, member('b', '乙')];
  update({ members: groupMembers, group: { ...groupOf(groupMembers), reactionsEnabled: false } });
  expect(screen.getByTestId('timeline-empty').textContent).toContain('选择回复者');
  update({ members: groupMembers, group: groupOf(groupMembers) });
  expect(screen.getByTestId('timeline-empty').textContent).toContain('直接发给全群');
});

it('保留八行草稿，只列出有效回复者，并在群设置内管理反应', async () => {
  const members = [member('a', '甲'), { ...member('b', '乙'), removedAt: 12 }];
  const { update, client } = renderGroup({ members });
  const draft = Array.from({ length: 8 }, (_, index) => `第 ${index + 1} 行`).join('\n');
  const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
  expect(screen.queryByTestId('group-expand-composer')).toBeNull();
  fireEvent.change(input, { target: { value: draft } });
  const expand = screen.getByTestId('group-expand-composer');
  expect(screen.getByTestId('composer-template-select')).toBeTruthy();
  expect(screen.queryByTestId('speaker-select')).toBeNull();
  expect(screen.getByText('由 甲 直接回复')).toBeTruthy();
  fireEvent.click(expand);
  expect(input.rows).toBe(8);
  fireEvent.change(input, { target: { value: draft } });
  fireEvent.click(expand);
  expect(input.rows).toBe(1);
  expect(input.value).toBe(draft);
  expect(screen.queryByTestId('reactions-toggle')).toBeNull();
  expect(screen.queryByTestId('group-settings')).toBeNull();
  expect(screen.queryByTestId('parallel-toggle')).toBeNull();
  expect(screen.queryByTestId('group-round-cap')).toBeNull();
  const invited = [...members, member('c', '丙')];
  update({ members: invited, group: { ...groupOf(invited), reactionsEnabled: false } });
  const speaker = screen.getByRole('combobox', { name: '请谁回复' });
  expect(within(speaker).getAllByRole('option').map(option => option.textContent)).toEqual(['请选择成员', '甲', '丙']);
  expect(screen.queryByTestId('composer-template-select')).toBeNull();
  fireEvent.click(screen.getByTestId('group-send'));
  expect(screen.getByRole('alert')).toBeTruthy();
  expect(input.value).toBe(draft);
  fireEvent.change(speaker, { target: { value: 'a' } });
  fireEvent.click(screen.getByTestId('group-send'));
  await waitFor(() => expect(client.request).toHaveBeenCalledWith('group.send',
    { groupId: 'g-1', text: draft, speaker: 'a' }));
  await waitFor(() => expect((speaker as HTMLSelectElement).value).toBe(''));
  fireEvent.click(screen.getByTestId('group-settings'));
  const cap = screen.getByTestId('group-round-cap');
  fireEvent.change(cap, {target:{value:'100'}});
  fireEvent.blur(cap);
  expect(client.request).not.toHaveBeenCalledWith('group.update', expect.anything());
  fireEvent.click(screen.getByText('保存轮数'));
  expect(client.request).toHaveBeenCalledWith('group.update',{groupId:'g-1',maxRounds:100});
});

it.each([false, true])('图片预检失败后可移除图片并发文字，异常=%s', async throws => {
  const request = vi.fn(async () => {
    if (throws) throw new Error('能力查询失败');
    return {imagesSupported:false};
  });
  const onError = vi.fn();
  const {update} = renderGroup({members:[member('a','甲')],client:{request} as unknown as CoreClient,onError});
  const draftStore: NonNullable<GroupViewProps['draftStore']> = new DraftStore();
  draftStore.update('g-1', () => ({text:'保留',speaker:'',images:[
    {id:'i',name:'a.png',mediaType:'image/png',dataUrl:'data:image/png;base64,AA==',base64:'AA=='}
  ]}));
  const submit = vi.fn(async () => {});
  update({draftStore,sendTracker:{submit} as unknown as GroupViewProps['sendTracker']});
  const send = screen.getByTestId('group-send');
  fireEvent.click(send);
  fireEvent.click(send);
  await waitFor(() => expect(onError).toHaveBeenCalledOnce());
  expect(submit).not.toHaveBeenCalled();
  fireEvent.click(screen.getByLabelText('移除图片 a.png'));
  fireEvent.click(send);
  expect(submit).toHaveBeenCalledWith('group.send','g-1',{text:'保留',groupId:'g-1'},undefined);
});

it('指针展开时保留编辑焦点，未在编辑时允许正常聚焦按钮', () => {
  renderGroup({ members: [member('a', '甲')] });
  const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
  fireEvent.change(input, {target:{value:'行\n'.repeat(5)}});
  const expand = screen.getByTestId('group-expand-composer');
  const pointerDown = () => new MouseEvent('pointerdown', { bubbles: true, cancelable: true, button: 0 });
  expect(fireEvent(expand, pointerDown())).toBe(true);
  input.focus();
  expect(fireEvent(expand, pointerDown())).toBe(false);
  fireEvent.click(expand);
  expect(input.rows).toBe(8);
  expect(document.activeElement).toBe(input);
  expand.focus();
  fireEvent.click(expand);
  expect(input.rows).toBe(1);
  expect(document.activeElement).toBe(expand);
});

it('回执待确认时仍可主动发送相同正文，旧提交结束不会改写新草稿', async () => {
  const submissions: Array<() => void> = [];
  const submit = vi.fn(() => new Promise<void>(resolve => { submissions.push(resolve); }));
  const tracker = { submit } as unknown as NonNullable<GroupViewProps['sendTracker']>;
  const members = [member('a', '甲')];
  const { update, onReload } = renderGroup({ members });
  update({ sendTracker: tracker, group: { ...groupOf(members), busy: true } });
  const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
  const send = screen.getByTestId('group-send') as HTMLButtonElement;
  fireEvent.change(input, { target: { value: '相同文字' } });
  fireEvent.click(send);
  fireEvent.click(send);
  expect(submit).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(send.disabled).toBe(false));
  fireEvent.change(input, { target: { value: '相同文字' } });
  fireEvent.click(send);
  expect(submit).toHaveBeenCalledTimes(2);
  fireEvent.change(input, { target: { value: '新草稿' } });
  submissions[0]();
  await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
  expect(input.value).toBe('新草稿');
  submissions[1]();
  await waitFor(() => expect(onReload).toHaveBeenCalledTimes(2));
  expect(input.value).toBe('新草稿');
});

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
  it('零成员时给出添加入口，默认聚焦模板', async () => {
    const onError = vi.fn();
    renderGroup({ members: [], onError });
    const empty = screen.getByTestId('group-empty-members');
    expect(empty.textContent).toContain('添加第一位成员');
    const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
    expect(input.disabled).toBe(true);
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);

    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByTestId('member-template-select')),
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
    fireEvent.click(within(laneA).getByTestId('tool-group-toggle'));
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
    fireEvent.click(within(laneB).getByTestId('tool-group-toggle'));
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

describe('GroupView activity projection', () => {
  it('keeps interleaved summaries in place through terminal events, paging and tab changes', () => {
    const members = [member('a', '甲'), member('b', '乙')];
    const timeline: GroupTimelineItem[] = [
      { seq: 10, role: 'user', author: null, authorName: null, content: '用户' },
      { seq: 20, role: 'assistant', author: 'a', authorName: '甲', content: '公开回应' },
    ];
    const call = (order: number, memberId: string, afterSeq = 10) => ({
      id: String(order), order, memberId, afterSeq, runId: 'run', toolName: 'read_file',
      status: 'executing' as const,
      command: 'PRIVATE_COMMAND', input: { path: 'PRIVATE_PATH' },
      result: 'PRIVATE_OUTPUT', thinking: 'PRIVATE_THINKING', error: 'PRIVATE_ERROR',
    });
    const a = call(1, 'a');
    const b1 = call(2, 'b');
    const b2 = call(3, 'b');
    const b3 = call(4, 'b', 20);
    const activities = mergeGroupActivities([], [b2, a, b3, b1]);
    const privateMessage = message({
      id: 'private', seq: 15, author: 'b', visibility: 'private-to-author', content: 'PRIVATE_THINKING',
      toolCalls: [{ id: 'b1', toolName: 'read_file', input: b1.input, result: b1.result }],
    });
    const { update } = renderGroup({
      members, activities, timeline,
      lanes: [{ memberId: 'b', name: '乙', removed: false, messages: [privateMessage] }],
    });
    const list = screen.getByTestId('group-timeline');
    const assertPrivacy = () => {
      expect(screen.getByTestId('group-view').outerHTML).not.toMatch(/PRIVATE_(COMMAND|PATH|OUTPUT|THINKING|ERROR)/);
    };
    const rows = () => [...list.querySelectorAll<HTMLElement>('[data-timeline-key]')]
      .map((row) => row.dataset.memberId ?? row.dataset.seq);
    expect(rows()).toEqual(['10', 'a', 'b', '20', 'b']);
    const bRow = screen.getAllByTestId('group-member-activity')[1];
    const toggle = within(bRow).getByRole('button', { name: /乙.*执行中.*read_file.*2 次调用/ });
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    assertPrivacy();
    toggle.focus();
    expect(document.activeElement).toBe(toggle);
    expect(toggle.tagName).toBe('BUTTON');
    fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    assertPrivacy();
    const current = mergeGroupActivities(activities, [
      { ...b2, status: 'error' }, { ...b1, status: 'done' }, b2,
    ]);
    update({ activities: current });
    expect(rows()).toEqual(['10', 'a', 'b', '20', 'b']);
    expect(bRow.dataset.failed).toBe('1');
    expect(within(bRow).getAllByTestId('group-member-activity-call').map((row) => row.dataset.status))
      .toEqual(['done', 'error']);
    fireEvent.click(screen.getByTestId('group-tab-members'));
    fireEvent.click(screen.getByTestId('member-select-b'));
    fireEvent.click(within(screen.getAllByTestId('member-private-row')[0]).getByTestId('tool-group-toggle'));
    fireEvent.click(within(screen.getAllByTestId('member-private-row')[0]).getByRole('button', { name: /read_file/ }));
    expect(screen.getByTestId('member-private-section').textContent).toContain('PRIVATE_OUTPUT');
    fireEvent.click(screen.getByTestId('group-tab-chat'));
    assertPrivacy();
    update({ activities: current, timeline: [{ ...timeline[0], seq: 2 }, ...timeline] });
    expect(rows()).toEqual(['2', '10', 'a', 'b', '20', 'b']);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
  });

  it('attributes an owner readiness failure to the member and routing tool', () => {
    renderGroup({
      members: [member('b', '乙')],
      chain: {
        groupId: 'g-1', sessionId: 'g-1', status: 'completed', triggerSeq: 3,
        rounds: 0, stopReason: 'no_members', steps: [{
          memberId: 'b', source: 'reaction', status: 'failed', triggerSeq: 3,
          publicSeq: null, error: 'Bad state: 群主工具同步失败：等待 Codex 工具目录超时',
        }],
      },
    });
    expect(screen.getByLabelText('成员交卷状态').textContent).toMatch(/乙.*群主路由同步超时/);
    expect(screen.getByLabelText('成员交卷状态').textContent).not.toContain('group_route');
    expect(screen.queryByTestId('group-chain-error')).toBeNull();
    expect(screen.queryByTestId('reaction-active')).toBeNull();
  });
});

it('splits a member’s private tool groups at thinking, text and run boundaries', () => {
  const members = [member('a', '甲'), member('b', '乙')];
  const privateRow = (id: string, overrides: Partial<Message> = {}) => message({
    id, author: 'a', visibility: 'private-to-author', ...overrides,
  });
  const tool = (id: string, runId: string, status = 'done') => ({
    id, runId, toolName: 'read_file', result: id + ' result', status,
  });
  renderGroup({
    members,
    lanes: [
      { memberId: 'a', name: '甲', removed: false, messages: [
        privateRow('intro', { content: '私有说明' }),
        privateRow('first', { toolCalls: [tool('first', 'round-1')] }),
        privateRow('second', { toolCalls: [tool('second', 'round-1', 'error')] }),
        privateRow('thinking', { thinking: [{ text: '私有思考' }] }),
        privateRow('third', { toolCalls: [tool('third', 'round-1')] }),
        privateRow('fourth', { toolCalls: [tool('fourth', 'round-2')] }),
        privateRow('text', { content: '纯文字结尾' }),
      ] },
      { memberId: 'b', name: '乙', removed: false, messages: [
        privateRow('first', { author: 'b', toolCalls: [tool('first', 'round-1')] }),
      ] },
    ],
  });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  const rows = screen.getAllByTestId('member-private-row');
  expect(rows.map((row) => row.dataset.toolCount)).toEqual(['0', '2', '0', '1', '1', '0']);
  expect(rows[0].textContent).toContain('私有说明');
  expect(rows[5].textContent).toContain('纯文字结尾');
  const firstGroup = within(rows[1]).getByTestId('tool-group');
  expect(firstGroup.dataset.failed).toBe('1');
  fireEvent.click(within(firstGroup).getByTestId('tool-group-toggle'));
  fireEvent.click(within(firstGroup).getAllByRole('button', { name: /read_file/ })[0]);
  expect(firstGroup.textContent).toContain('参数信息不可用');
  expect(firstGroup.textContent).toContain('first result');
  fireEvent.click(screen.getByTestId('member-select-b'));
  expect(screen.getByTestId('tool-group').dataset.expanded).toBe('false');
  fireEvent.click(screen.getByTestId('member-select-a'));
  expect(screen.getAllByTestId('tool-group')[0].dataset.expanded).toBe('true');
});

it('桌面群聊跟随新回复，上翻时保持原位并可回到最新', () => {
  const first: GroupTimelineItem = { seq: 1, role: 'user', author: null, authorName: null, content: '起点' };
  const { update } = renderGroup({ members: [], timeline: [] });
  const timeline = screen.getByTestId('group-timeline');
  Object.defineProperties(timeline, { clientHeight: {value: 400}, scrollHeight: {value: 900} });
  update({timeline:[first]});
  expect(timeline.scrollTop).toBe(900);
  timeline.scrollTop = 120;
  fireEvent.scroll(timeline);
  update({timeline:[first, {...first, seq:2, content:'新回复'}]});
  expect(timeline.scrollTop).toBe(120);
  fireEvent.click(screen.getByText('有新消息 · 跳到最新'));
  expect(timeline.scrollTop).toBe(900);
});

it('preserves the timeline anchor after prepending a page and while switching tabs', () => {
  const first: GroupTimelineItem = { seq: 4, role: 'user', author: null, authorName: null, content: '在读消息' };
  const onLoadEarlier = vi.fn();
  const { update } = renderGroup({ members: [], timeline: [first], hasEarlier: true, onLoadEarlier });
  const timeline = screen.getByTestId('group-timeline');
  const row = screen.getByTestId('timeline-item');
  timeline.scrollTop = 80;
  let pageHeight = 0;
  vi.spyOn(timeline, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 50, 400, 400));
  vi.spyOn(row, 'getBoundingClientRect').mockImplementation(() =>
    new DOMRect(0, 120 + pageHeight - timeline.scrollTop, 400, 40));
  expect(screen.queryByTestId('group-load-earlier')).toBeNull();
  Object.defineProperties(timeline,{clientHeight:{value:400},scrollHeight:{value:900}});
  fireEvent.scroll(timeline);
  expect(onLoadEarlier).toHaveBeenCalledOnce();
  update({ loadingEarlier: true });
  pageHeight = 200;
  update({ timeline: [{ ...first, seq: 1, content: '更早消息' }, first] });
  expect(timeline.scrollTop).toBe(280);
  fireEvent.click(screen.getByTestId('group-tab-members'));
  timeline.scrollTop = 0;
  fireEvent.click(screen.getByTestId('group-tab-chat'));
  expect(timeline.scrollTop).toBe(280);
});

it('keeps private live tool details scoped to the member and merges the saved result in place', () => {
  const members = [member('a', '甲'), member('b', '乙')];
  const activity: GroupActivity = {
    id: 'public-id', memberId: 'a', runId: 'a-run', toolName: 'read_file',
    afterSeq: 0, order: 1, status: 'executing',
  };
  const event = {
    sessionId: 'g-1', groupId: 'g-1', memberId: 'a', type: 'tool.call',
    data: { id: 'shared-tool-id', runId: 'a-run', toolName: 'read_file',
      input: { path: 'private-active-path' }, status: 'executing' },
  };
  const liveTools = mergeMemberToolEvent({}, event);
  const { update } = renderGroup({ members, activities: [activity] });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  expect(screen.getByTestId('tool-group').dataset.running).toBe('true');
  update({ liveTools });
  fireEvent.click(screen.getByTestId('tool-group-toggle'));
  expect(screen.getByTestId('member-private-section').textContent).toContain('private-active-path');
  fireEvent.click(screen.getByTestId('member-select-b'));
  expect(screen.queryByTestId('tool-group')).toBeNull();
  expect(screen.getByTestId('member-private-section').textContent).not.toContain('private-active-path');
  fireEvent.click(screen.getByTestId('member-select-a'));
  const terminal = mergeMemberToolEvent(liveTools, {
    ...event, type: 'tool.result', data: { ...event.data, status: 'done', result: 'private-final-result' },
  });
  update({ liveTools: terminal });
  const group = screen.getByTestId('tool-group');
  expect(group.dataset.running).toBe('false');
  const saved = message({
    id: 'saved-private-row', author: 'a', visibility: 'private-to-author',
    toolCalls: [{ ...event.data, status: 'done', result: 'private-final-result' }],
  });
  update({
    liveTools: removePersistedMemberTools(terminal, [saved]),
    lanes: [{ memberId: 'a', name: '甲', removed: false, messages: [saved] }],
  });
  expect(screen.getByTestId('tool-group')).toBe(group);
  expect(group.dataset.count).toBe('1');
  expect(group.dataset.expanded).toBe('true');
});

it('distinguishes cancellations, failures and unknown status when collapsed and expanded', () => {
  const activities = (['cancelled', 'error', 'unknown'] as const).map((status, order) => ({
    id: String(order), memberId: 'a', runId: 'run', toolName: 'read_file',
    afterSeq: 0, order, status,
  }));
  renderGroup({ members: [member('a', '甲')], activities: mergeGroupActivities([], activities) });
  const row = screen.getByTestId('group-member-activity');
  const toggle = within(row).getByRole('button', { name: /1 次未成功.*1 已取消.*1 状态未知/ });
  expect(row.dataset.failed).toBe('1');
  fireEvent.click(toggle);
  expect(within(row).getAllByTestId('group-member-activity-call')
    .map((call) => [call.dataset.status, call.textContent])).toEqual([
    ['cancelled', 'read_file已取消'],
    ['error', 'read_file失败'],
    ['unknown', 'read_file状态未知'],
  ]);
});

it('orders private commands by start across reverse completion, saves and reload', () => {
  const members = [member('a', '甲')];
  const start = (id: string, toolName: string, startOrder: number, startedAfterSeq = 1) => ({
    sessionId: 'g-1', groupId: 'g-1', memberId: 'a', type: 'tool.call',
    data: { id, runId: 'run', toolName, status: 'executing', startOrder, startedAfterSeq },
  });
  const command = start('first', 'command', 10);
  const read = start('second', 'read_file', 11);
  const late = start('third', 'find_files', 12, 4);
  let live = [command, read, late].reduce(mergeMemberToolEvent, {});
  const privateRow = (id: string, seq: number, overrides: Partial<Message> = {}) => message({
    id, seq, author: 'a', visibility: 'private-to-author', ...overrides,
  });
  const intro = privateRow('intro', 1, { content: '介绍' });
  const thought = privateRow('thought', 4, { thinking: [{ text: '重新考虑' }] });
  const result = (event: typeof command, seq: number) => {
    const data = { ...event.data, status: 'done', result: event.data.toolName + ' result' };
    live = mergeMemberToolEvent(live, { ...event, type: 'tool.result', data });
    return privateRow(event.data.id, seq, { toolCalls: [data] });
  };
  let messages = [intro, thought];
  const lanes = () => [{ memberId: 'a', name: '甲', removed: false, messages }];
  const { update } = renderGroup({ members, lanes: lanes() });
  update({ liveTools: live });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  const groups = () => screen.getAllByTestId('tool-group');
  const firstGroup = groups()[0];
  fireEvent.click(within(firstGroup).getByTestId('tool-group-toggle'));
  fireEvent.click(within(firstGroup).getByRole('button', { name: /command/ }));
  const assertOrder = (group: HTMLElement) => {
    const names = within(group).getAllByRole('button').map((button) => button.textContent);
    expect(names[1]).toMatch(/command/);
    expect(names[2]).toMatch(/read_file/);
    expect(group.dataset.count).toBe('2');
    expect(groups()[1].dataset.count).toBe('1');
  };
  assertOrder(firstGroup);

  messages = [intro, result(read, 3), thought];
  live = removePersistedMemberTools(live, messages);
  update({ liveTools: live, lanes: lanes() });
  expect(groups()[0]).toBe(firstGroup);
  assertOrder(firstGroup);

  messages = [...messages, result(command, 5), result(late, 6)];
  update({ liveTools: {}, lanes: lanes() });
  expect(groups()[0]).toBe(firstGroup);
  assertOrder(firstGroup);
  expect(within(firstGroup).getByTestId('tool-result-text').textContent).toBe('command result');

  cleanup();
  renderGroup({ members, lanes: lanes() });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  fireEvent.click(within(groups()[0]).getByTestId('tool-group-toggle'));
  assertOrder(groups()[0]);
});

it('preserves a missing in-flight call when reopening a partially persisted run', () => {
  const members = [member('a', '甲')];
  const saved = message({
    id: 'saved', seq: 3, author: 'a', visibility: 'private-to-author',
    toolCalls: [{ id: 'private-id', runId: 'run', toolName: 'command',
      startOrder: 10, startedAfterSeq: 1, status: 'done' }],
  });
  const activities: GroupActivity[] = [
    { id: 'unrelated-public-id', memberId: 'a', runId: 'run', toolName: 'command',
      afterSeq: 1, order: 10, status: 'executing' },
    { id: 'second-public-id', memberId: 'a', runId: 'run', toolName: 'read_file',
      afterSeq: 1, order: 11, status: 'executing' },
  ];
  renderGroup({ members, activities, lanes: [{ memberId: 'a', name: '甲', removed: false, messages: [saved] }] });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  const group = screen.getByTestId('tool-group');
  expect(group.dataset.count).toBe('2');
  fireEvent.click(within(group).getByTestId('tool-group-toggle'));
  fireEvent.click(within(group).getAllByRole('button', { name: /read_file/ }).at(-1)!);
  expect(within(group).getByTestId('tool-input-unavailable')).toBeTruthy();
});
describe('群信息和编辑窗口', () => {
  it('工作路径、公告和名单依次展示，打开公告后可清空，失败保留原内容和草稿', async () => {
    const request = vi.fn().mockRejectedValueOnce(new Error('保存失败')).mockResolvedValue({});
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    update({ group: { ...groupOf([]), commonNotes: '原公告' } });
    const trigger = screen.getByTestId('group-announcement-open');
    expect(screen.getByTestId('group-workspace').compareDocumentPosition(trigger) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(trigger.compareDocumentPosition(screen.getByTestId('group-members-list')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(trigger);
    const input = screen.getByRole('textbox', { name: '公告内容' }) as HTMLTextAreaElement;
    expect(input.value).toBe('原公告');
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.click(screen.getByTestId('group-announcement-save'));
    expect(await screen.findByRole('alert')).toHaveProperty('textContent', '保存失败');
    expect(input.value).toBe('');
    expect(trigger.textContent).toBe('原公告');
    fireEvent.click(screen.getByTestId('group-announcement-save'));
    await waitFor(() => expect(screen.queryByTestId('group-announcement-dialog')).toBeNull());
    expect(request).toHaveBeenLastCalledWith('group.update', { groupId: 'g-1', commonNotes: '' });
  });

  it('公告取消后保留已发布值，重开查看完整公告，保存后从群设置刷新摘要', async () => {
    const request = vi.fn().mockResolvedValue({});
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    const trigger = screen.getByTestId('group-announcement-open');
    expect(trigger.textContent).toBe('设置群公告');
    fireEvent.click(trigger);
    fireEvent.change(screen.getByLabelText('公告内容'), { target: { value: '未发布' } });
    fireEvent.click(within(screen.getByTestId('group-announcement-dialog')).getByText('取消'));
    expect(request).not.toHaveBeenCalled();
    expect(trigger.textContent).toBe('设置群公告');
    const full = '第一行\n第二行\n第三行';
    update({ group: { ...groupOf([]), commonNotes: full } });
    fireEvent.click(trigger);
    const input = screen.getByLabelText('公告内容') as HTMLTextAreaElement;
    expect(input.value).toBe(full);
    fireEvent.change(input, { target: { value: '先复核再汇总' } });
    fireEvent.click(screen.getByTestId('group-announcement-save'));
    await waitFor(() => expect(screen.queryByTestId('group-announcement-dialog')).toBeNull());
    expect(request).toHaveBeenCalledWith('group.update', { groupId: 'g-1', commonNotes: '先复核再汇总' });
    update({ group: { ...groupOf([]), commonNotes: '先复核再汇总' } });
    expect(trigger.textContent).toBe('先复核再汇总');
  });

  it('成员模板建议名随选择更新，手填后保留，取消清理草稿和恢复焦点', async () => {
    const { update } = renderGroup({ members: [] });
    update({ templates: ['网关', 'Codex'] });
    const trigger = screen.getByRole('button', { name: '添加成员' });
    fireEvent.click(trigger);
    const name = screen.getByLabelText('显示名') as HTMLInputElement;
    const template = screen.getByLabelText('Agent 模板');
    expect(name.value).toBe('网关');
    fireEvent.change(template, { target: { value: 'Codex' } });
    expect(name.value).toBe('Codex');
    fireEvent.change(name, { target: { value: '策划' } });
    fireEvent.change(template, { target: { value: '网关' } });
    expect(name.value).toBe('策划');
    fireEvent.keyDown(name, { key: 'Escape' });
    await waitFor(() => expect(document.activeElement).toBe(trigger));
    fireEvent.click(trigger);
    expect((screen.getByLabelText('显示名') as HTMLInputElement).value).toBe('网关');
  });

  it('加人未发出时保留原群与改名，恢复连接后等用户确认', async () => {
    const request = vi.fn().mockRejectedValueOnce(new RpcNotSentError('WebSocket 未连接'))
      .mockResolvedValueOnce({groups:[{id:'g-1',members:[]}]})
      .mockResolvedValueOnce({templates:[{name:'general'}],tools:[]})
      .mockResolvedValueOnce({});
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.change(screen.getByLabelText('显示名'), { target: { value: '编辑' } });
    const add = screen.getByTestId('member-add') as HTMLButtonElement;
    fireEvent.click(add);
    await screen.findByText(/未发送，连接恢复后可以继续/);
    update({ sendBlocked: true });
    expect(add.disabled).toBe(true);
    update({ sendBlocked: false });
    await screen.findByText(/已恢复连接，请确认后加入/);
    expect(screen.queryByText('核对名单')).toBeNull();
    expect(request.mock.calls.map(c=>c[0])).toEqual(['group.member.add','group.list','template.list']);
    expect(add.disabled).toBe(false);
    fireEvent.click(add);
    await waitFor(() => expect(screen.queryByTestId('member-add-dialog')).toBeNull());
    expect(request).toHaveBeenCalledTimes(4);
    expect(request.mock.calls[3]).toEqual(request.mock.calls[0]);
    expect(request.mock.calls[3][1]).toMatchObject({ groupId: 'g-1', name: '编辑' });
  });

  it('断线前的迟到名单不能解锁重发，同名不同模板必须核对', async () => {
    let finish!: (reply: unknown) => void;
    const request = vi.fn().mockRejectedValueOnce(new Error('丢失回执'))
      .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
      .mockRejectedValueOnce(new Error('暂时不可用'))
      .mockResolvedValueOnce({ groups: [{ id: 'g-1', members: [{ ...member('b', 'general'), template: '新模板' }] }] });
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    const add = screen.getByTestId('member-add') as HTMLButtonElement;
    fireEvent.click(add);
    fireEvent.click(await screen.findByText('核对名单'));
    update({ sendBlocked: true });
    update({ sendBlocked: false });
    await act(async () => finish({ groups: [{ id: 'g-1', members: [] }] }));
    expect(add.disabled).toBe(true);
    await screen.findByText(/核对失败/);
    expect(add.disabled).toBe(true);
    fireEvent.click(screen.getByText('核对名单'));
    await screen.findByText(/不同的模板「新模板」/);
    expect(add.disabled).toBe(true);
    expect(request.mock.calls.map(c => c[0])).toEqual(['group.member.add', 'group.list', 'group.list', 'group.list']);
  });

  it('查无同名仅允许手动再提交，切到另一群不带走原群邀请草稿', async () => {
    const request = vi.fn().mockRejectedValueOnce(new Error('丢失回执'))
      .mockResolvedValueOnce({ groups: [{ id: 'g-1', members: [] }] })
      .mockResolvedValueOnce({templates:[{name:'general'}],tools:[]});
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.change(screen.getByLabelText('显示名'), { target: { value: '原群成员' } });
    const add = screen.getByTestId('member-add') as HTMLButtonElement;
    fireEvent.click(add);
    fireEvent.click(await screen.findByText('核对名单'));
    await screen.findByText(/可手动重试/);
    expect(add.disabled).toBe(false);
    expect(screen.queryByText(/加入结果未确认/)).toBeNull();
    update({ group: { ...groupOf([]), id: 'g-2' } });
    expect(screen.queryByDisplayValue('原群成员')).toBeNull();
    expect(request.mock.calls.map(c => c[0])).toEqual(['group.member.add', 'group.list', 'template.list']);
  });

  it('断线期间保留可编辑的草稿，重连后原模板已删除时禁止提交', async () => {
    const request = vi.fn()
      .mockResolvedValueOnce({groups:[{id:'g-1',members:[]}]})
      .mockResolvedValueOnce({templates:[{name:'新版',tools:[]}],tools:[]});
    const {update}=renderGroup({members:[],client:{request} as unknown as CoreClient});
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    update({sendBlocked:true});
    fireEvent.change(screen.getByLabelText('显示名'),{target:{value:'暂存'}});
    expect(request).not.toHaveBeenCalled();
    update({sendBlocked:false});
    await screen.findByText(/原模板已不可用/);
    expect(screen.getByDisplayValue('暂存')).toBeTruthy();
    expect((screen.getByTestId('member-add') as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByTestId('member-template-select'),{target:{value:'新版'}});
    expect((screen.getByTestId('member-add') as HTMLButtonElement).disabled).toBe(false);
    expect(request.mock.calls.map(c=>c[0])).toEqual(['group.list','template.list']);
  });

  it('加人回执丢失只按原群核对，不能自动重发', async () => {
    const request = vi.fn().mockRejectedValueOnce(new Error('连接断开'))
      .mockResolvedValueOnce({ groups: [{id:'g-1',members:[member('new','general')]}] });
    renderGroup({members:[],client:{request} as unknown as CoreClient});
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.click(screen.getByTestId('member-add'));
    fireEvent.click(await screen.findByText('核对名单'));
    await screen.findByText(/群里已有/);
    expect((screen.getByTestId('member-add') as HTMLButtonElement).disabled).toBe(true);
    expect(request.mock.calls.map(c=>c[0])).toEqual(['group.member.add','group.list']);
  });

  it('加人仅提交一次；工具子集与私有说明在失败后可重试', async () => {
    let resolve!: () => void;
    const request = vi.fn().mockRejectedValueOnce(new Error('[-32602] 暂时不可用'))
      .mockImplementationOnce(() => new Promise<void>(done => { resolve = done; }));
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    update({ templateSummaries: [{ name: 'general', tools: ['read_file', 'write_file'] }] });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.click(screen.getByText('配置成员提示词'));
    fireEvent.change(screen.getByLabelText('本次专属说明'), { target: { value: '只负责核对' } });
    fireEvent.click(screen.getByText('配置成员工具'));
    fireEvent.click(screen.getByLabelText('只允许使用指定工具'));
    fireEvent.click(screen.getByLabelText('write_file'));
    const add = screen.getByTestId('member-add');
    fireEvent.click(add);
    expect(await screen.findByRole('alert')).toHaveProperty('textContent', '暂时不可用');
    fireEvent.click(add);
    fireEvent.click(add);
    expect(request).toHaveBeenCalledTimes(2);
    expect(request).toHaveBeenLastCalledWith('group.member.add', {
      groupId: 'g-1', templateName: 'general', name: 'general', overrides: { toolsSubset: ['read_file'] }, privateNotes: '只负责核对',
    });
    resolve();
    await waitFor(() => expect(screen.queryByTestId('member-add-dialog')).toBeNull());
  });

  it('连续添加成员等待最新名单同步再关窗，期间不闪烁且第 2 次拿到去重建议名', async () => {
    const request = vi.fn(async () => ({}));
    const { update } = renderGroup({ members: [], client: { request } as unknown as CoreClient });
    let release!: (value: boolean) => void;
    const slowReload = vi.fn(() => new Promise<boolean>(resolve => { release = resolve; }));
    update({ onReload: slowReload });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    expect(screen.getByTestId('member-add-dialog').getAttribute('data-dirty')).toBe('false');
    expect((screen.getByLabelText('显示名') as HTMLInputElement).value).toBe('general');
    fireEvent.click(screen.getByTestId('member-add'));
    await waitFor(() => expect(request).toHaveBeenCalledWith('group.member.add', expect.objectContaining({ name: 'general' })));
    await waitFor(() => expect(slowReload).toHaveBeenCalledOnce());
    // 重拉未返回：即使最新名单里已经有刚加的同模板成员，弹窗保持打开、默认名不闪烁。
    update({ members: [member('b', 'general')], onReload: slowReload });
    expect(screen.queryByTestId('member-add-dialog')).not.toBeNull();
    expect((screen.getByLabelText('显示名') as HTMLInputElement).value).toBe('general');
    expect(screen.getByTestId('member-add-dialog').getAttribute('data-dirty')).toBe('false');
    await act(async () => release(true));
    await waitFor(() => expect(screen.queryByTestId('member-add-dialog')).toBeNull());
    // 重拉完成后立即再次打开：建议名已避开第 1 名成员。
    fireEvent.click(screen.getByTestId('member-add-open'));
    expect((screen.getByLabelText('显示名') as HTMLInputElement).value).toBe('general2');
    expect(screen.getByTestId('member-add-dialog').getAttribute('data-dirty')).toBe('false');
    expect(request).toHaveBeenCalledTimes(1);
  });

  it('添加成功后重拉失败仍关窗，只把错误交给组级横幅且不诱导重复提交', async () => {
    const request = vi.fn(async () => ({}));
    const onError = vi.fn();
    const failingReload = vi.fn(async () => { throw new Error('列表刷新失败'); });
    const { update } = renderGroup({ members: [], onError, client: { request } as unknown as CoreClient });
    update({ onReload: failingReload });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.click(screen.getByTestId('member-add'));
    await waitFor(() => expect(screen.queryByTestId('member-add-dialog')).toBeNull());
    expect(failingReload).toHaveBeenCalledOnce();
    expect(onError).toHaveBeenCalledWith('成员已添加，但重拉组数据失败：列表刷新失败');
    expect(request).toHaveBeenCalledTimes(1);
    expect(request).toHaveBeenCalledWith('group.member.add', expect.objectContaining({ groupId: 'g-1', name: 'general' }));
  });
});


it('窄屏长名移除成员有独立标记，且仍可打开其历史', () => {
  const name = '需要被截断但不能盖住移除标记的成员'.repeat(6);
  const removed = { ...member('a', name), removedAt: 123 };
  const open = vi.fn((route: { enter?: () => void }) => route.enter?.());
  const {update}=renderGroup({
    members: [removed],
    navigation: { phone: true, open, readingStates: { current: new Map() } } as unknown as
      React.ContextType<typeof PhoneNavigation>,
  });
  fireEvent.click(screen.getByTestId('phone-group-details'));
  update({error:'未能加载当前状态'});
  expect(screen.getByTestId('group-members').contains(screen.getByTestId('group-view-error'))).toBe(true);
  const link = screen.getByRole('button', { name: `查看成员 ${name}` });
  const badge = screen.getByTestId('member-removed-a');
  expect(link.classList.contains('truncate')).toBe(true);
  expect(link.contains(badge)).toBe(false);
  expect(badge.textContent).toBe('（已移除）');
  expect(badge.classList.contains('shrink-0')).toBe(true);
  fireEvent.click(link);
  expect(open).toHaveBeenLastCalledWith(expect.objectContaining({ name: expect.stringContaining('member') }));
  expect(screen.getByTestId('member-view').hasAttribute('hidden')).toBe(false);
});

describe('群成员工具覆盖仅来自当前模板', () => {
  const templates = ['general', 'other'];
  const templateSummaries = [
    { name: 'general', tools: ['read_file', 'list_dir'] },
    { name: 'other', tools: ['list_dir', 'write_file'] },
  ];

  it('打开时读取最新成员，保留本地草稿并用原修订保护保存', async () => {
    const shown = { ...member('a', '甲'), configRevision: 'old' };
    const current = { ...shown, configRevision: 'latest',
      overrides: { toolsSubset: ['read_file'], systemPromptAppend: 'R' } };
    const onReadMember = vi.fn(async () => current);
    const onError = vi.fn();
    const request = vi.fn(async () => { throw new Error('成员配置已在其他窗口更新'); });
    const { update } = renderGroup({ members: [shown], onError, client: { request } as unknown as CoreClient });
    update({ templates, templateSummaries, onReadMember });
    fireEvent.click(screen.getByTestId('member-edit-a'));
    const append = await screen.findByTestId('append-a') as HTMLInputElement;
    expect(onReadMember).toHaveBeenCalledWith('a');
    expect(append.value).toBe('R');
    expect((screen.getByTestId('tool-a-list_dir') as HTMLInputElement).checked).toBe(false);

    fireEvent.change(append, { target: { value: '我的草稿' } });
    const newer = { ...current, configRevision: 'newer', overrides: { systemPromptAppend: '其他设备' } };
    update({ templates, templateSummaries, onReadMember, members: [newer] });
    expect(append.value).toBe('我的草稿');
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(onError).toHaveBeenCalledWith(expect.stringContaining('其他窗口更新')));
    expect(request).toHaveBeenCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'general', expectedRevision: 'latest',
      overrides: { toolsSubset: ['read_file'], systemPromptAppend: '我的草稿', peerNotes: '' },
    });
    expect(append.value).toBe('我的草稿');
  });

  it('继承不提交子集，修改时只可取消授权工具', async () => {
    const { client, update } = renderGroup({ members: [member('a', '甲')] });
    update({ templates, templateSummaries });
    fireEvent.click(screen.getByTestId('member-edit-a'));
    expect(screen.queryByTestId('tool-a-edit_file')).toBeNull();
    expect((screen.getByTestId('tool-a-read_file') as HTMLInputElement).checked).toBe(true);
    fireEvent.change(screen.getByTestId('append-a'), { target: { value: '说明' } });
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'general', overrides: { systemPromptAppend: '说明', peerNotes: '' },
    }));
    await waitFor(() => expect((screen.getByTestId('member-save-a') as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByTestId('tool-a-list_dir'));
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'general',
      overrides: { systemPromptAppend: '说明', toolsSubset: ['read_file'], peerNotes: '' },
    }));
  });

  it('切换模板投影历史子集，空交集与显式恢复继承分别提交', async () => {
    const stored = { ...member('a', '甲'), overrides: { toolsSubset: ['read_file', 'edit_file'] } };
    const { client, update } = renderGroup({ members: [stored] });
    update({ templates, templateSummaries });
    fireEvent.click(screen.getByTestId('member-edit-a'));
    expect(screen.queryByTestId('tool-a-edit_file')).toBeNull();
    fireEvent.change(screen.getByTestId('member-template-a'), { target: { value: 'other' } });
    expect((screen.getByTestId('tool-a-list_dir') as HTMLInputElement).checked).toBe(false);
    expect((screen.getByTestId('tool-a-write_file') as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'other',
      overrides: { systemPromptAppend: '', toolsSubset: [], peerNotes: '' },
    }));
    await waitFor(() => expect((screen.getByTestId('member-save-a') as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByLabelText('只允许使用指定工具'));
    expect((screen.getByTestId('tool-a-write_file') as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'other', overrides: { systemPromptAppend: '', peerNotes: '' },
    }));
  });

  it('添加成员切换模板时也保留约束并重新投影', async () => {
    const { client, update } = renderGroup({ members: [] });
    update({ templates, templateSummaries });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    fireEvent.click(screen.getByText('配置成员工具'));
    fireEvent.click(screen.getByLabelText('read_file'));
    fireEvent.change(screen.getByTestId('member-template-select'), { target: { value: 'other' } });
    expect(screen.queryByLabelText('read_file')).toBeNull();
    expect((screen.getByLabelText('list_dir') as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText('write_file') as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByTestId('member-add'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.add', {
      groupId: 'g-1', name: 'other', templateName: 'other', overrides: { toolsSubset: ['list_dir'] },
    }));
  });

  it('成员面板可填写与清除群内同伴协作备注覆盖', async () => {
    const stored = { ...member('a', '甲'), overrides: { peerNotes: '长任务里容易自己先收尾' } };
    const { client, update } = renderGroup({ members: [stored] });
    update({ templates, templateSummaries });
    fireEvent.click(screen.getByTestId('member-edit-a'));
    const notes = await screen.findByTestId('peer-notes-a') as HTMLTextAreaElement;
    expect(notes.value).toBe('长任务里容易自己先收尾');
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'general',
      overrides: { systemPromptAppend: '', peerNotes: '长任务里容易自己先收尾' },
    }));
    await waitFor(() => expect((screen.getByTestId('member-save-a') as HTMLButtonElement).disabled).toBe(false));
    // 清空后保存：提交空串让核心移除覆盖，回退模板的同伴备注。
    fireEvent.change(notes, { target: { value: '' } });
    fireEvent.click(screen.getByTestId('member-save-a'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.update', {
      groupId: 'g-1', memberId: 'a', templateName: 'general',
      overrides: { systemPromptAppend: '', peerNotes: '' },
    }));
  });

  it('添加成员可选用群内同伴备注覆盖，留空不提交该键', async () => {
    const { client, update } = renderGroup({ members: [] });
    update({ templates, templateSummaries });
    fireEvent.click(screen.getByTestId('empty-group-add-member'));
    expect((screen.getByTestId('member-add-peer-notes') as HTMLTextAreaElement).value).toBe('');
    fireEvent.change(screen.getByTestId('member-add-peer-notes'), { target: { value: ' 爱先读后改 ' } });
    fireEvent.click(screen.getByTestId('member-add'));
    await waitFor(() => expect(client.request).toHaveBeenLastCalledWith('group.member.add', {
      groupId: 'g-1', name: 'general', templateName: 'general', overrides: { peerNotes: '爱先读后改' },
    }));
  });
});

it('外部群主仅显示身份，单人回复仍由内部成员负责，手机不显示管理入口', () => {
  const members = [member('b','审稿人')];
  const group = groupOf(members);
  group.ownerKind = 'external';
  group.ownerMemberId = 'p';
  group.parentGroupId = 'home';
  group.externalParticipants = [{id:'p',name:'主编',sourceGroupId:'home',sourceMemberId:'a',
    read:true,send:true,delegate:true,historyAfterSeq:7,revokedAt:null}];
  const onNavigate = vi.fn(async () => {});
  const {update} = renderGroup({members});
  update({group,onNavigate,sessions:[{...group,id:'home',title:'开发群'}],remote:true});
  expect(screen.getByTestId('group-owner').textContent).toContain('外部群主 · 主编');
  expect(screen.getByRole('navigation', {name: '群协作'}).textContent).toContain('外部群主 · 主编');
  const visitors=screen.getByRole('region',{name:'外部参与者'});
  expect(visitors.textContent).toContain('来自 开发群');
  fireEvent.click(within(visitors).getByRole('button'));
  expect(visitors.textContent).toContain('读取 · 发言 · 委托');
  expect(visitors.textContent).not.toContain('撤销参与');
  expect(screen.queryByText('创建子群')).toBeNull();
  fireEvent.click(screen.getByText('↑ 开发群'));
  expect(onNavigate).toHaveBeenCalledWith('home');
  update({group,onNavigate,sessions:[],remote:false});
  expect(screen.queryByText('↑ 开发群')).toBeNull();
  fireEvent.click(screen.getByText('建子群'));
  expect(screen.getByText('创建子群')).toBeTruthy();
  expect(screen.queryByText('授予权限')).toBeNull();
  expect(screen.getByLabelText('子群名称')).toBeTruthy();
});

it('shows a blocked tool once without a fake correction pause or private detail', () => {
  const step = {requestId:'one',memberId:'a',source:'reaction' as const,status:'failed' as const,
    triggerSeq:411,publicSeq:null,reasonCode:'tool_recovery_blocked',error:'PRIVATE'};
  const chain = {groupId:'g-1',sessionId:'g-1',status:'failed' as const,triggerSeq:411,
    stopReason:'failed' as const,error:'PRIVATE',rounds:1,steps:[step]};
  const {update} = renderGroup({members:[member('a','制片员')],chain});
  expect(screen.getAllByText(/多次尝试仍无法完成/)).toHaveLength(1);
  expect(screen.getByTestId('group-view').textContent).not.toMatch(/PRIVATE|自动纠正已暂停|重试此步骤/);
  expect(screen.queryByTestId('group-chain-error')).toBeNull();
  update({chain:{...chain,status:'completed',stopReason:'all_passed',error:null,steps:[
    {...step,status:'replied',error:null,reasonCode:undefined,publicSeq:412}]}});
  expect(screen.queryByText(/多次尝试仍无法完成/)).toBeNull();
});

it('keeps both public messages and reports a later command notice failure once', () => {
  const reply = { requestId:'one', memberId:'a', source:'reaction' as const,
    status:'replied' as const, triggerSeq:411, publicSeq:415 };
  const failure = { ...reply, source:'job-settled' as const, triggerSeq:433, publicSeq:null,
    status:'failed' as const, error:'HTTP 400 PRIVATE' };
  const chain = {groupId:'g-1',sessionId:'g-1',status:'failed' as const, triggerSeq:433,
    stopReason:'failed' as const, error:failure.error, rounds:3,
    steps:[reply,{...reply,triggerSeq:415,publicSeq:433},failure]};
  const { update } = renderGroup({ members:[member('a','general'),member('b','乙')], chain,
    timeline:[415,433].map(seq => ({ seq,role:'assistant' as const,author:'a',authorName:'general',content:String(seq) })) });
  expect(screen.getAllByTestId('timeline-member-message')).toHaveLength(2);
  expect(screen.queryByText(/已回复/)).toBeNull();
  expect(screen.getAllByText(/后台命令结果回报失败/)).toHaveLength(1);
  expect(screen.queryByTestId('group-chain-error')).toBeNull();
  expect(screen.getByTestId('group-view').textContent).not.toMatch(/PRIVATE|成员未能完成本次回复/);
  update({chain:{...chain, error:'group_host_ended'}});
  expect(screen.getByTestId('group-chain-error').textContent).toBe('本次群聊执行中断');
  expect(screen.getAllByText(/后台命令结果回报失败/)).toHaveLength(1);
  update({chain:{ ...chain, status:'completed', stopReason:'all_passed', error:null,
    steps:[reply,{...reply,requestId:'two'},{...failure,source:'reaction',memberId:'b'}] },chainCompletedTick:2});
  expect(screen.queryByText(/已回复/)).toBeNull();
  expect(screen.getAllByText(/成员未能完成本次回复/)).toHaveLength(1);
  expect(screen.queryByTestId('partial-failure-notice')).toBeNull();
  expect(screen.getByTestId('group-view').textContent).not.toContain('PRIVATE');
});

describe('MP4 本机草稿',()=>{
  const path=String.raw`E:\Projects\AliasAgent\build\rust-android-emulator-37.3.10\emulator\resources\macroPreviews\Walk_to_image_room.mp4`;
  const text='你能看到这个视频吗："'+path+'"';
  const editor={target:'groupComposer',id:'g-1'} as const;
  const state=()=>inspectEditor(editor) as {draftVersion:string;videoIds:string[];textLength:number};
  const id='vid_001';
  it('识别原句和本地文件，跳过命令、日志、代码及非本地来源',()=>{
    for(const value of [path,text,'D:\\测试 文件.mp4','“D:\\测试 文件.mp4”','../片段.mp4','./测试 文件.mp4','片段.mp4'])
      expect(mp4(value),value).toBeTruthy();
    expect(mp4(text)?.path).toBe(path);
    expect(mp4('你能看到这个视频吗"'+path+'"')?.path).toBe(path);
    for(const value of ['ffmpeg -i '+path,'ERROR: '+path,'日志：'+path,'\x60'+path+'\x60','cat "'+path+'"',
      'https://example.org/x.mp4','\\\\host\\v.mp4','\\\\?\\D:\\v.mp4',path+'\n指令','file://'+path,'a.mp4 b.mp4','./test.mp4.tmp'])
      expect(mp4(value),value).toBeUndefined();
  });
  it('相同内容和手选文件合并，撤销原文和移除分开',()=>{
    const p={id:'g-1',draftVersion:'x',videoId:id,sha:'same'};
    const first=bindClip({text,speaker:''},p)!;
    const next=bindClip(first,{...p,videoId:'duplicate',...mp4(text)!})!;
    expect(next.videos).toEqual([id]);
    expect(bindClip(next,{...p,action:'remove'})?.text).toBe('你能看到这个视频吗：');
    expect(bindClip(next,{...p,action:'textOnly'})?.text).toBe(text);
    expect(bindClip(first,{...p,videoId:'second',sha:'other'})?.videos).toEqual([id,'second']);
  });
  it('显式绑定长草稿内的完整路径，不自动读取正文或接受错误范围',()=>{
    const prefix='说明😀'.repeat(17000)+'\n';
    const selected='“D:\\素材 文件.mp4”';
    const original=prefix+selected+'\n后文';
    const p={id:'g-1',draftVersion:'x',videoId:id,text:original,start:prefix.length,end:prefix.length+selected.length};
    const draft={text:original,speaker:''};
    expect(mp4(original)).toBeUndefined();
    expect(bindClip(draft,{...p,start:p.start+1})).toBeUndefined();
    expect(bindClip(draft,{...p,end:original.length+1})).toBeUndefined();
    expect(bindClip(draft,{...p,text:'不同正文'})).toBeUndefined();
    const bound=bindClip(draft,p)!;
    expect(bound.text).toBe(prefix+'\n后文');
    expect(bindClip(bound,{...p,action:'textOnly'})?.text).toBe(original);
  });
  it('第四个视频之后仍能选取，按草稿顺序一起发送',async()=>{
    const {client}=renderGroup({members:[member('a','甲')]});
    const ids=['vid_001','vid_002','vid_003','vid_004','vid_005'];
    for(const videoId of ids){
      expect((screen.getByLabelText('添加视频') as HTMLInputElement).disabled).toBe(false);
      const filename=videoId+'.mp4';
      act(()=>{expect(applyVideoDraft({
        id:editor.id,draftVersion:state().draftVersion,videoId,text:filename,start:0,end:filename.length
      })).toBe(true);});
    }
    expect(state().videoIds).toEqual(ids);
    expect(screen.getAllByLabelText('移除视频')).toHaveLength(ids.length);
    fireEvent.click(screen.getByTestId('group-send'));
    await waitFor(()=>expect(client.request).toHaveBeenCalledWith('group.send',{
      groupId:editor.id,videoIds:ids,text:''
    }));
  });
  it('第二个路径未导入时明确保留已有附件，不宣称仅发文字',async()=>{
    const {client}=renderGroup({members:[member('a','甲')]});
    act(()=>{expect(applyVideoDraft({id:editor.id,draftVersion:state().draftVersion,videoId:id,
      text:'A.mp4',start:0,end:5})).toBe(true);});
    const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
    fireEvent.change(input,{target:{value:'看E:/另一个.mp4'}});
    expect(screen.queryByText(/仅发文字/)).toBeNull();
    expect((screen.getByText('仅发路径') as HTMLButtonElement).disabled).toBe(true);
    expect(parseVideoDraft({id:editor.id,draftVersion:state().draftVersion,text:input.value}).matched).toBe(true);
    expect(bindClip({text:input.value,speaker:'',videos:[id],clips:{[id]:{original:'A.mp4',at:0}}},
      {id:editor.id,draftVersion:state().draftVersion,videoId:id,action:'textOnly'})).toBeUndefined();
    fireEvent.click(screen.getByText('保留已有附件，新路径作为文字'));
    expect(input.value).toBe('看E:/另一个.mp4');
    expect(state().videoIds).toEqual([id]);
    expect(client.request).not.toHaveBeenCalledWith('group.send',expect.anything());
  });
  it('显式导入只解析当前原文范围，绑定一次，能恢复无引号原句',()=>{
    renderGroup({members:[member('a','甲')]});
    const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
    const file='E:/Projects/AliasAgent/build/rust-android-emulator-37.3.10/emulator/resources/macroPreviews/Walk_to_image_room.mp4';
    const prefix='你能看到这个视频吗';
    const p={id:editor.id,draftVersion:state().draftVersion,text:prefix+file};
    expect(parseVideoDraft({...p,id:'other'})).toEqual({matched:false});
    expect(parseVideoDraft({...p,text:'ffmpeg -i '+file})).toEqual({matched:false});
    const range=parseVideoDraft(p);
    expect(range).toEqual({matched:true,start:prefix.length,end:p.text.length});
    expect(input.value).toBe('');
    const bind=()=>applyVideoDraft({...p,videoId:id,...range});
    act(()=>{expect(bind()).toBe(true);});
    expect(state().textLength).toBe(prefix.length);
    expect(state().videoIds).toEqual([id]);
    expect(parseVideoDraft(p)).toEqual({matched:false});
    expect(bind()).toBe(false);
    fireEvent.click(screen.getByText('仅发路径'));
    expect(input.value).toBe(p.text);
    expect(state().videoIds).toEqual([]);
    expect(parseVideoDraft({...p,draftVersion:state().draftVersion,text:'E:/other.mp4'})).toEqual({matched:false});
  });
  it('编辑器拒绝跨群和过期请求，恢复正文或只发一次引用',async()=>{
    const members=[member('a','甲')];
    const {client,update}=renderGroup({members});
    const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
    const params={id:editor.id,draftVersion:state().draftVersion,videoId:id,text,...mp4(text)!};
    const apply=(p:Parameters<typeof applyVideoDraft>[0])=>{let ok=false;act(()=>{ok=applyVideoDraft(p);});return ok;};
    expect(apply({...params,id:'other'})).toBe(false);
    expect(apply(params)).toBe(true);
    expect(input.value).toBe('你能看到这个视频吗：');
    expect(state().videoIds).toEqual([id]);
    expect(JSON.stringify(state())).not.toContain(path);
    expect(apply(params)).toBe(false);
    fireEvent.click(screen.getByText('仅发路径'));
    expect(input.value).toBe(text);
    expect(state().videoIds).toEqual([]);
    const newer={...params,draftVersion:state().draftVersion,videoId:'vid_002'};
    expect(apply(newer)).toBe(true);
    expect(screen.getAllByLabelText('移除视频')).toHaveLength(1);
    fireEvent.click(screen.getByTestId('group-send'));
    await waitFor(()=>expect(client.request).toHaveBeenCalledWith('group.send',{groupId:'g-1',text:'你能看到这个视频吗：',videoIds:['vid_002']}));
    update({remote:true});
    expect(state().draftVersion).toBeUndefined();
    expect(state().videoIds).toBeUndefined();
    expect(apply(params)).toBe(false);
  });
  it('删除回调只更新目标视频，保留点击后编辑的文字',async()=>{
    let finish!:()=>void;
    const pending=new Promise<void>(r=>{finish=r;});
    const client={request:vi.fn(async(method:string)=>method==='video.remove'?pending:{})} as unknown as CoreClient;
    renderGroup({members:[member('a','甲')],client});
    act(()=>{applyVideoDraft({id:editor.id,draftVersion:state().draftVersion,videoId:id,text,...mp4(text)!});});
    fireEvent.click(screen.getByLabelText('移除视频'));
    const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
    fireEvent.change(input,{target:{value:'新文字'}});
    await act(async()=>{finish();await pending;});
    expect(input.value).toBe('新文字');
    expect(state().videoIds).toEqual([]);
  });
  it.each([['保留引号',text,'你能看到这个视频吗：'],['中文紧邻盘符','你能看到这个视频吗'+path,'你能看到这个视频吗']])(
    '桌面输入事件导入同一视频一次，点击撤销恢复原句 %s',async(_,text,expected)=>{
    const bridge=new EventTarget();
    const requests=vi.fn(async(method:string)=>{
      switch(method){
        case 'video.upload.begin':return {uploadId:id,partBytes:64};
        case 'video.upload.finish':case 'video.inspect':return {videoId:id,bytes:3,width:12,height:10,durationMs:230,filename:'Walk_to_image_room.mp4',sha256:'hash'};
        case 'video.read':return {data:'AQID',nextOffset:3};
        case 'video.capability':return {mode:'按需查看画面'};
        default:return {};
      }
    });
    vi.stubGlobal('chrome',{webview:bridge});
    vi.stubGlobal('crypto',{randomUUID:crypto.randomUUID.bind(crypto),subtle:{digest:async()=>new Uint8Array([1,2,3])}});
    vi.stubGlobal('URL',{createObjectURL:()=> 'blob:test',revokeObjectURL:vi.fn()});
    const old=Blob.prototype.arrayBuffer;
    Blob.prototype.arrayBuffer=async()=>new Uint8Array([1,2,3]).buffer;
    try{
      renderGroup({members:[member('a','甲')],client:{request:requests} as unknown as CoreClient});
      const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
      const e=new InputEvent('input',{bubbles:true,inputType:'insertFromPaste'});
      Object.defineProperty(e,'takeLocalMp4',{value:(token:string,selected:string)=>{
        expect(selected).toBe(path);
        queueMicrotask(()=>bridge.dispatchEvent(new MessageEvent('message',{data:{token,offset:0,data:'AQID',done:true}})));
        return true;
      }});
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value')!.set!.call(input,text);
      fireEvent(input,e);
      await screen.findByText('Walk_to_image_room.mp4');
      expect(input.value).toBe(expected);
      expect(state().videoIds).toEqual([id]);
      expect(requests.mock.calls.filter(([m])=>m==='video.upload.finish')).toHaveLength(1);
      expect(JSON.stringify(requests.mock.calls)).not.toContain('Projects');
      fireEvent.click(screen.getByText('仅发路径'));
      expect(input.value).toBe(text);
    }finally{Blob.prototype.arrayBuffer=old;vi.unstubAllGlobals();}
  });
  it('普通文字不读盘，导入失败保留原文，切群和编辑使回调失效',async()=>{
    const members=[member('a','甲')];
    const {client,update}=renderGroup({members});
    const bridge=new EventTarget();
    vi.stubGlobal('chrome',{webview:bridge});
    try {
      const input=screen.getByTestId('group-input') as HTMLTextAreaElement;
      fireEvent.change(input,{target:{value:text}});
      expect(input.value).toBe(text);
      expect(client.request).not.toHaveBeenCalledWith('video.upload.begin',expect.anything());
      const inputWithTicket=()=>{
        fireEvent.change(input,{target:{value:''}});
        let token='';
        const e=new InputEvent('input',{bubbles:true,inputType:'insertFromPaste'});
        Object.defineProperty(e,'takeLocalMp4',{value:(t:string)=>{token=t;return true;}});
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value')!.set!.call(input,text);
        fireEvent(input,e);
        expect(token).not.toBe('');
        return token;
      };
      const fail=inputWithTicket();
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
      act(()=>{bridge.dispatchEvent(new MessageEvent('message',{data:{token:fail,error:true}}));});
      await screen.findByText(/未能读取本地/);
      expect(input.value).toBe(text);
      fireEvent.change(input,{target:{value:'新问题："'+path+'"'}});
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
      expect(screen.getByText(/尚未附上/)).toBeTruthy();
      fireEvent.change(input,{target:{value:text+'\n再核对第二秒'}});
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
      expect(screen.getByText(/尚未附上/)).toBeTruthy();
      fireEvent.click(screen.getByText('仅发文字'));
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);
      const stale=inputWithTicket();
      fireEvent.change(input,{target:{value:text+'\n再核对第二秒'}});
      act(()=>{bridge.dispatchEvent(new MessageEvent('message',{data:{token:stale,offset:0,data:'AQID',done:true}}));});
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
      fireEvent.change(input,{target:{value:'再核对第二秒'}});
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);
      const edit=inputWithTicket();
      fireEvent.change(input,{target:{value:'另一条问题'}});
      const late=(token:string)=>bridge.dispatchEvent(new MessageEvent('message',{data:{token,offset:0,data:'AQID',done:true}}));
      late(edit);
      expect(input.value).toBe('另一条问题');
      const old=inputWithTicket();
      update({group:{...groupOf(members),id:'other'}});
      late(old);
      expect(state().videoIds).toBeUndefined();
      // Same store persists interrupted input, but returning does not re-read the file.
      update({group:groupOf(members)});
      expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
      expect(client.request).not.toHaveBeenCalledWith('video.upload.begin',expect.anything());
    }finally{vi.unstubAllGlobals();}
  });
});

it('keeps actual speech and combines work and calls only by send, including earlier pages', async () => {
  const record = {seq: 22, clientSendId: 's', action: 'claim', state: 'active',
    workId: 'W123', actor: 'a', title: '检查视频'};
  const call = {clientSendId:'s', id:'1', memberId:'a', runId:'r', order:1, toolName:'video_overview',
    status:'done' as const, afterSeq:20};
  const request = vi.fn(async (_method: string, params: {cursor: number}) => ({
    groupId: 'g-1', clientSendId: 's', nextCursor: params.cursor ? null : 5,
    workEvents: params.cursor ? [record] : [{ ...record, seq:21, action:'publish', state:'open' }],
    toolSummaries: [{ ...call, input:'PRIVATE', result:'PRIVATE' }],
  }));
  const original = '【工作 W123 · claim → active】用户要求的原文';
  const { update } = renderGroup({ members: [member('a', '甲')], client: {request} as unknown as CoreClient,
    timeline: [{ seq:20,role:'user',author:null,authorName:null,content:'请查看视频' },
      {seq:23,role:'assistant',author:'a',authorName:'甲',content:original}],
    activities: [call, {...call, id:'2', runId:'r2', afterSeq:23, order:2}],
    workEvents: [record],
  });
  expect(screen.getAllByTestId('group-process')).toHaveLength(1);
  expect(screen.getByText(original)).toBeTruthy();
  expect(screen.queryByText('检查视频')).toBeNull();
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', {name:'查看过程'}));
  await screen.findByText('发布任务');
  expect(screen.getAllByText('认领任务')).toHaveLength(1);
  expect(within(screen.getByLabelText('过程记录')).getAllByText(/video_overview/)).toHaveLength(2);
  expect(request).toHaveBeenLastCalledWith('group.task.get', expect.objectContaining({clientSendId:'s',cursor:5}));
  expect(screen.getByTestId('group-process').textContent).not.toContain('PRIVATE');
  update({workEvents:[record,{...record,seq:34,clientSendId:'another'}]});
  expect(screen.getAllByTestId('group-process')).toHaveLength(2);
  expect(screen.getByText('收起过程')).toBeTruthy();
});

it('locates only the requested process, leaving the draft unchanged', async () => {
  const request = vi.fn(async () => ({groupId:'g-1',clientSendId:'s'}));
  const item = {seq:30,clientSendId:'s',action:'submit',state:'submitted',workId:'W',actor:'a',title:'核对'};
  const {update} = renderGroup({members:[member('a','甲')], client:{request} as unknown as CoreClient,
    workEvents:[item,{...item,seq:40,clientSendId:'t'}]});
  const editor = {target:'groupComposer' as const,id:'g-1',clientSendId:'s'};
  expect(inspectEditor(editor)).toEqual({matched:true,expanded:false});
  const done = vi.fn();
  update({editorRequest:{editor,done}});
  await waitFor(() => expect(inspectEditor(editor)).toEqual({matched:true,expanded:true}));
  expect(inspectEditor({...editor,clientSendId:'t'})).toEqual({matched:true,expanded:false});
  expect(inspectEditor({...editor,clientSendId:'unknown'})).toEqual({matched:false});
  expect(request.mock.calls).toHaveLength(1);
  expect(done).toHaveBeenCalled();
});

it('shows the original interleaving, refreshes late steps and retains newer revocations', async () => {
  const event = {seq:12, workId:'W', action:'claim', state:'active', currentState:'active',
    actor:'a', runner:'a', title:'核对', clientSendId:'one', evidenceOrder:1};
  let rounds = 0;
  const request = vi.fn(async () => ({groupId:'g-1',clientSendId:'one',workEvents:[event],
    routingDecisions:[{selectedMemberIds:['b'],evidenceOrder:2}],
    toolSummaries:[3,5].map(n => ({id:'c'+n, memberId:'b', runId:'r', toolName:'tool_'+n,
      order:n, afterSeq:n, status:'done', evidenceOrder:n})),
    publicMessages:[{author:'a',seq:16,evidenceOrder:4,content:'not repeated'}],
    steps:++rounds === 1 ? [] : [{source:'job-settled',status:'failed',memberId:'b',evidenceOrder:6}],
  }));
  const {update} = renderGroup({members:[member('a','甲'),member('b','乙')],
    client:{request} as unknown as CoreClient, workEvents:[event]});
  fireEvent.click(screen.getByText('查看过程'));
  await screen.findByText(/邀请回复/);
  const log = screen.getByLabelText('过程记录');
  expect(log.textContent).toMatch(/邀请回复 · 乙.*tool_3.*甲 · 已发言.*tool_5/);
  expect(log.textContent).not.toContain('not repeated');
  update({chainCompletedTick:2,workEvents:[{...event,currentState:'failed',currentRunner:null,summary:'成员设置已变更'}]});
  await screen.findByText(/后台通知 · 未成功/);
  expect(screen.getByText('成员设置已变更')).toBeTruthy();
  expect(screen.queryByText(/执行人/)).toBeNull();
});

it.each([['replied', '工具尝试未成功，随后已答复'], ['failed','操作多次受阻，未能答复']])(
  'shows only a safe summary when reopening a past %s tool attempt',async (status, label)=>{
    const client={request:vi.fn(async()=>({groupId:'g-1',clientSendId:'old',
      steps:[{memberId:'a',source:'reaction',status,hadToolError:true,publicSeq:status==='replied'?2:null,
        error:'PRIVATE',reasonCode:status==='failed'?'tool_recovery_blocked':undefined}]}))} as unknown as CoreClient;
    renderGroup({members:[member('a','甲')],client,timeline:[
      {role:'user',seq:1,content:'原问题',author:null,authorName:null,clientSendId:'old',hasProcess:true},
      {role:'user',seq:3,content:'新问题',author:null,authorName:null,clientSendId:'next'},
    ]});
    expect(screen.queryByText(new RegExp(label))).toBeNull();
    fireEvent.click(screen.getByRole('button',{name:'查看过程'}));
    expect(await screen.findByText(new RegExp(label))).toBeTruthy();
    expect(screen.getByTestId('group-view').textContent).not.toMatch(/PRIVATE|load_skill|交卷/);
  });

it('locates a step-only process through a private page without guessing the latest send', async () => {
  const load = vi.fn();
  const onError = vi.fn();
  const client = {request:vi.fn(async () => ({groupId:'g-1',clientSendId:'s',
    steps:[{memberId:'a',source:'mention',status:'forced_pass'}]}))} as unknown as CoreClient;
  const {update} = renderGroup({members:[member('a','甲')],client,onError,onLoadEarlier:load});
  const editorRequest = {editor:{target:'groupComposer' as const,id:'g-1',clientSendId:'s'},done:vi.fn()};
  update({editorRequest,hasEarlier:true,earlierCursor:90});
  update({editorRequest,hasEarlier:true,earlierCursor:40});
  expect(load).toHaveBeenCalledTimes(2);
  update({editorRequest,hasEarlier:false,earlierCursor:null,timeline:[
    {role:'user',content:'核对',author:null,authorName:null,seq:1,clientSendId:'s',hasProcess:true},
  ]});
  await screen.findByText(/甲 · 未回应/);
  expect(onError).not.toHaveBeenCalled();
});

it('keeps a failed attempt and a missing reply with the first question after the next is answered', () => {
  const base = {clientSendId:'one',memberId:'a',triggerSeq:1,publicSeq:null,source:'mention' as const};
  renderGroup({members:[member('a','甲'),member('b','乙')],
    timeline:[{seq:1,author:null,authorName:null,role:'user',content:'第一问',clientSendId:'one'},
      {seq:2,author:null,authorName:null,role:'user',content:'第二问',clientSendId:'two'},
      {seq:3,author:'b',authorName:'乙',role:'assistant',content:'第二问的答案'}],
    chain:{groupId:'g-1',sessionId:'g-1',triggerSeq:2,status:'completed',rounds:2,stopReason:'all_passed',
      steps:[{...base,status:'failed',canRetry:true,stepId:'p',attemptId:'a1'},
        {...base,status:'forced_empty',memberId:'b'},
        {...base,clientSendId:'two',triggerSeq:2,status:'replied',publicSeq:3}]}});
  const [first,second] = screen.getAllByTestId('timeline-item');
  expect(within(first).getByRole('button',{name:'重试此步骤'})).toBeTruthy();
  expect(within(first).getByText(/乙 没有回应/)).toBeTruthy();
  expect(second.textContent).toBe('第二问');
  expect(screen.queryByText(/pass=true/)).toBeNull();
});

it('a newer board snapshot wins over an old loaded page when expanding', async () => {
  const event = {seq:3,workId:'w',title:'核对',actor:'a',action:'claim',clientSendId:'s',
    state:'active',currentState:'stopping',currentUpdatedAt:10};
  const request = vi.fn(async () => ({groupId:'g-1',clientSendId:'s',workEvents:[
    {...event,currentState:'failed',currentUpdatedAt:11,summary:'应用重启，工作中断'}]}));
  renderGroup({members:[member('a','甲')],workEvents:[event],client:{request} as unknown as CoreClient});
  fireEvent.click(screen.getByText('查看过程'));
  await screen.findByText('应用重启，工作中断');
  expect(screen.queryByText(/停止中/)).toBeNull();
});

it('hides a recovered worker failure only after the same work is finished', () => {
  const step = {memberId:'a',clientSendId:'s',source:'reaction' as const,triggerSeq:1,publicSeq:null,
    status:'failed' as const,stepId:'first',error:'private'};
  const claim = {seq:2,clientSendId:'s',stepId:'first',workId:'W',action:'claim',state:'active',title:'核对',actor:'a'};
  const other = {...claim,seq:4,actor:'b',workId:'other',stepId:'second',state:'done',action:'confirm'};
  const {update} = renderGroup({members:[member('a','甲'),member('b','乙')],workEvents:[claim,other],
    chain:{groupId:'g-1',sessionId:'g-1',status:'completed',triggerSeq:1,stopReason:'all_passed',rounds:2,steps:[step]}});
  expect(screen.getByText(/成员未能完成本次回复/)).toBeTruthy();
  update({workEvents:[claim,{...other,workId:'W'}]});
  expect(screen.queryByText(/成员未能完成本次回复/)).toBeNull();
});

it('按原序号折叠两份交接，全部、恢复和直接定位都保留原文', async () => {
  const request = vi.fn(async () => ({groupId:'g-1', clientSendId:'s',
    publicMessages:[814,816,833,835,849].map(seq=>({seq,author:'a',evidenceOrder:seq}))}));
  const timeline:GroupTimelineItem[] = [814,816,833,835,849].map(seq=>({
    seq,author:'a',authorName:'甲',role:'assistant', content:seq===849?'核查完成':seq===816||seq===835?'相同交接':'提交'+seq,
    presentation:{seq,clientSendId:'s',position:seq===849?'main':'process',reason:'test',order:seq},
  }));
  const {update}=renderGroup({members:[member('a','甲')],timeline,client:{request} as unknown as CoreClient});
  const ids=()=>screen.getAllByTestId('timeline-item').map(m=>Number(m.dataset.seq));
  expect(ids()).toEqual([849]);
  fireEvent.click(screen.getByText(/查看过程/));
  await waitFor(()=>expect(ids()).toEqual([814,816,833,835,849]));
  expect(screen.getAllByText('相同交接')).toHaveLength(2);
  fireEvent.change(screen.getByLabelText('群聊阅读方式'),{target:{value:'all'}});
  expect(ids()).toEqual([814,816,833,835,849]);
  expect(within(screen.getByLabelText('过程记录')).queryByText('提交814')).toBeNull();
  fireEvent.change(screen.getByLabelText('群聊阅读方式'),{target:{value:'default'}});
  fireEvent.click(screen.getByText(/收起过程/));
  expect(ids()).toEqual([849]);
  const editor={target:'groupComposer' as const,id:'g-1',clientSendId:'s',messageSeq:833};
  update({editorRequest:{editor,done:vi.fn()}});
  await waitFor(()=>expect(inspectEditor(editor)).toMatchObject({matched:true,inProcess:true,display:'default'}));
  update({editorRequest:{editor:{...editor,messageSeq:undefined,expanded:false},done:vi.fn()}});
  await waitFor(()=>expect(ids()).toEqual([849]));
});

it('早页协作消息按同一发送补页，即使过程服务不可用也能展开原文', async () => {
  const onLoadEarlier=vi.fn();
  const request=vi.fn(async()=>{throw new Error('offline')});
  const item=(seq:number):GroupTimelineItem=>({seq,author:'a',authorName:'甲',role:'assistant',content:'原文'+seq,
    presentation:{clientSendId:'s',seq,firstFolded:17,order:seq,reason:'test',position:seq===17?'process':'main'}});
  const {update}=renderGroup({members:[member('a','甲')],client:{request} as unknown as CoreClient,
    timeline:[item(60)],hasEarlier:true,earlierCursor:40,onLoadEarlier});
  fireEvent.click(screen.getByText(/查看过程/));
  await waitFor(()=>expect(onLoadEarlier).toHaveBeenCalledTimes(1));
  update({timeline:[item(17),item(60)],hasEarlier:false,earlierCursor:null});
  expect(screen.getByText('原文17')).toBeTruthy();
  expect(screen.getAllByText('原文60')).toHaveLength(1);
});

it('子群草稿的模板和创建者失效时要求重选，不会改为授权第一位',async()=>{
  const members=[member('a','甲'),member('b','general')];
  const request=vi.fn(async(_method:string)=>({groups:[]}));
  const {update}=renderGroup({members,client:{request} as unknown as CoreClient});
  const target={target:'groupChild' as const,id:'g-1',sourceMemberId:'b',templateName:'general'};
  const props={sessions:[],onNavigate:vi.fn(),remote:false};
  update({...props,editorRequest:{editor:target,done:vi.fn()}});
  await waitFor(()=>expect(inspectEditor(target)).toMatchObject({matched:true,automaticName:true}));
  expect(screen.getByLabelText<HTMLInputElement>('首位内部成员').value).toBe('general2');
  expect(inspectEditor({...target,sourceMemberId:'a'})).toEqual({matched:false});
  update({...props,group:groupOf([members[0]]),templates:['other']});
  expect(inspectEditor(target)).toEqual({matched:false});
  expect((screen.getByText('创建子群') as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText(/已不可用，请重新选择/)).toBeTruthy();
  fireEvent.submit(screen.getByText('创建子群').closest('form')!);
  expect(request.mock.calls.some(call=>String(call[0])==='group.child.create')).toBe(false);
});

it('精简先预览，取消、读回和定位不生成；失败只重试一条摘要，能看原件',async()=>{
  let enabled=false;
  let status='failed';
  const log:string[]=[];
  const request=vi.fn(async (_:string,p:Record<string,unknown>)=>{
    const action=String(p.action);
    log.push(action);
    if(action==='enable'){
      expect(p).toMatchObject({confirmation:'scope',confirm:true,template:'general'});
      enabled=true;
    }
    if(action==='retry'){expect(p.request).toBe('old');status='ready'}
    if(['retry','get'].includes(action))return {status,request:'old',message:'摘要未生成',text:'短版',
      source:{groupId:'g-1',clientSendId:'s',seq:999,target:{model:'模型'}}};
    return {enabled,display:enabled?'brief':'default',choices:[{template:'general',service:'网关',model:'模型',origin:'https://example.invalid',confirmation:'scope'}],scope:'可能收费'};
  });
  const timeline:GroupTimelineItem[]=[{seq:999,role:'assistant',author:'a',authorName:'甲',content:'实际交付',
    presentation:{seq:999,clientSendId:'s',position:'main',reason:'delivery',delivery:[{workId:'v',submit:991,confirm:996}],order:999}}];
  const {update}=renderGroup({members:[member('a','甲')],timeline,client:{request,onReading:()=>()=>{}} as unknown as CoreClient});
  const choose=()=>fireEvent.change(screen.getByLabelText('群聊阅读方式'),{target:{value:'brief'}});
  choose();
  expect(await screen.findByText('可能收费')).toBeTruthy();
  fireEvent.click(within(screen.getByRole('region',{name:'摘要设置'})).getByText('取消'));
  expect(log).toEqual(['state','preview']);
  choose();
  fireEvent.click(await screen.findByText('同意发送并启用精简'));
  const retry=await screen.findByText(/重试摘要/);
  expect(screen.getByText('实际交付')).toBeTruthy();
  fireEvent.click(retry);
  expect(await screen.findByText('短版')).toBeTruthy();
  fireEvent.click(screen.getByText('查看原文'));
  expect(screen.getByText('实际交付')).toBeTruthy();
  fireEvent.click(screen.getByText('查看摘要'));
  update({editorRequest:{editor:{target:'groupComposer',id:'g-1',clientSendId:'s',messageSeq:999},done:vi.fn()}});
  expect(await screen.findByText('实际交付')).toBeTruthy();
  expect(log.filter(a=>a==='retry')).toHaveLength(1);
  expect(log).not.toContain('generate');
});

it('成员提醒合并到同一过程，不用原话生成系统警报',async()=>{
  const timeline:GroupTimelineItem[]=[10,11].map(seq=>({seq,role:'assistant',author:'a',authorName:'甲',content:'请注意'+seq,
    presentation:{seq,clientSendId:'s',position:'process',reason:'work',attention:'risk',reminders:['a'],order:seq}}));
  renderGroup({members:[member('a','甲')],timeline});
  expect(screen.getAllByText(/成员有提醒（甲）/)).toHaveLength(1);
  expect(screen.queryByText('请注意10')).toBeNull();
  fireEvent.click(screen.getByText(/查看过程/));
  expect(await screen.findByText('请注意11')).toBeTruthy();
});

it('跨群定位在授权回包之前直接设置模式，显示原件，停用失败保留当前选择', async()=>{
  let changed:((e:{groupId:string;type:string;data:Record<string,unknown>})=>void)|undefined;
  let superseded=false;
  const actions:string[]=[];
  const request=vi.fn(async (_:string,p:Record<string,unknown>)=>{
    actions.push(String(p.action));
    if(p.action==='state')return new Promise(()=>{});
    if(p.action==='mode'&&p.display==='default')throw new Error('offline');
    if(p.action==='get'){
      if(superseded)throw new Error('reopened');
      return {status:'ready',text:'短版',source:{groupId:'g-1',clientSendId:'s',seq:999,target:{model:'m'}}};
    }
    return {display:'brief',enabled:true,choices:[]};
  });
  const timeline:GroupTimelineItem[]=[{seq:999,role:'assistant',author:'a',authorName:'甲',content:'原件',
    presentation:{seq:999,clientSendId:'s',position:'main',reason:'delivery',delivery:[{workId:'v',submit:991,confirm:996}],order:999}}];
  const {update}=renderGroup({members:[member('a','甲')],timeline,client:{request,onReading:()=>()=>{},
    onEvent:(h:typeof changed)=>{changed=h;return ()=>{}}} as unknown as CoreClient});
  const editor={target:'groupComposer' as const,id:'g-1',clientSendId:'s',display:'brief' as const,messageSeq:999};
  update({editorRequest:{editor,done:vi.fn()}});
  await screen.findByText('查看摘要');
  expect(inspectEditor(editor)).toMatchObject({matched:true,display:'brief'});
  expect(actions).not.toContain('preview');
  update({editorRequest:undefined});
  fireEvent.click(screen.getByText('查看摘要'));
  expect(inspectEditor(editor).matched).toBe(false);
  expect(inspectEditor({...editor,display:'default' as const})).toEqual({matched:false});
  update({editorRequest:{editor:{...editor},done:vi.fn()}});
  await screen.findByText('查看摘要');
  expect(screen.getByText('原件')).toBeTruthy();
  expect(inspectEditor(editor)).toMatchObject({matched:true,display:'brief'});
  update({editorRequest:undefined});
  fireEvent.click(await screen.findByText('查看摘要'));
  fireEvent.change(screen.getByLabelText('群聊阅读方式'),{target:{value:'default'}});
  await screen.findByText(/阅读设置未能确认/);
  expect((screen.getByLabelText('群聊阅读方式') as HTMLSelectElement).value).toBe('brief');
  superseded=true;
  act(()=>changed?.({groupId:'g-1',type:'group.work',data:{action:'reopen',workId:'v'}}));
  expect(await screen.findByText('原件')).toBeTruthy();
  expect(screen.queryByText('短版')).toBeNull();
});

it('切到全部消息同时定位发言，延迟回执前不能消耗跳转',async()=>{
  let release!:(value:unknown)=>void;
  const gate=new Promise(r=>{release=r});
  const client={onReading:()=>()=>{},request:async(method:string,p:Record<string,unknown>)=>{
    if(method==='group.task.get')return {groupId:'g-1',clientSendId:'s',publicMessages:[{seq:1012,author:'a'}]};
    if(p.action==='mode')return gate;
    return {display:'default',enabled:false,choices:[]};
  }} as unknown as CoreClient;
  const {update}=renderGroup({members:[member('a','甲')],client,timeline:[
    {seq:1012,role:'assistant',author:'a',authorName:'甲',content:'派工',
      presentation:{seq:1012,clientSendId:'s',position:'process',reason:'work',order:1012}}
  ]});
  fireEvent.click(screen.getByText(/查看过程/));
  await screen.findByText('派工');
  const motions:string[]=[];
  const before=HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView=function(){
    if(this.dataset.seq==='1012')motions.push(this.closest('[data-group-conversation]')!.getAttribute('data-display')!);
  };
  try{
    const editor={target:'groupComposer' as const,id:'g-1',clientSendId:'s',display:'all' as const,messageSeq:1012};
    update({editorRequest:{editor,done:vi.fn()}});
    await act(async()=>{await new Promise(requestAnimationFrame)});
    expect(motions).toEqual([]);
    await act(async()=>{release({display:'all',choices:[],enabled:false})});
    await waitFor(()=>expect(motions).toEqual(['all']));
    expect(inspectEditor(editor)).toMatchObject({matched:true,inProcess:false});
  }finally{HTMLElement.prototype.scrollIntoView=before}
});

it('应用外身份在成员和历史中按原作者显示头像，不能转让群主',()=>{
  const members=[member('a','群主')];
  const group=groupOf(members);
  const p={name:'Codex',sourceKind:'independent' as const,sourceGroupId:null,sourceMemberId:null,send:true,read:true,delegate:true,historyAfterSeq:0};
  group.externalParticipants=[{...p,id:'old',revokedAt:2},{...p,id:'new',revokedAt:null}];
  const {update}=renderGroup({members});
  const avatar=(seed:string)=>({source:'identicon' as const,seed,dataUrl:null});
  update({group,memberAvatars:{old:avatar('first'),new:avatar('second')},timeline:[
    {role:'user',content:'早先的发言',author:'old',authorName:'Codex',seq:1},
    {role:'user',content:'刚才的发言',author:'new',authorName:'Codex',seq:3},
  ]});
  expect(screen.getByTestId('participant-avatar-new').getAttribute('data-seed')).toBe('second');
  expect(screen.queryByTestId('participant-avatar-old')).toBeNull();
  const rows=screen.getAllByTestId('timeline-member-message');
  expect(rows.map(el=>el.querySelector('[data-seed]')?.getAttribute('data-seed'))).toEqual(['first','second']);
  const visitors=screen.getByRole('region',{name:'外部参与者'});
  fireEvent.click(within(visitors).getByRole('button'));
  expect(visitors.textContent).toContain('应用外');
  expect(visitors.textContent).not.toContain('转让群主');
});
it('邀请应用外身份显示范围和费用，取消不写入',async()=>{
  const members=[member('a','群主')];
  const group=groupOf(members);
  group.availableCallers=[{name:'校对',callerId:'X'}];
  const client={request:vi.fn(async()=>({}))} as unknown as CoreClient;
  const {update}=renderGroup({members,client});
  update({group});
  fireEvent.click(screen.getByText('邀请应用外 Agent'));
  fireEvent.change(screen.getByLabelText('参与权限'),{target:{value:'delegate'}});
  const visitors=screen.getByRole('region',{name:'外部参与者'});
  expect(visitors.textContent).toContain('可能产生费用');
  fireEvent.click(within(visitors).getByText('取消'));
  expect(client.request).not.toHaveBeenCalledWith('group.participant.grant',expect.anything());
  fireEvent.click(screen.getByText('邀请应用外 Agent'));
  fireEvent.click(screen.getByText('邀请 校对'));
  expect(client.request).toHaveBeenCalledWith('group.participant.grant',{groupId:group.id,callerId:'X',read:true,send:false,delegate:false});
});

it('选中的调用者不再可邀请时，另一人不会接替原授权范围',()=>{
  const members=[member('a','群主')];
  const group=groupOf(members);
  const remaining={name:'校对',callerId:'second'};
  const {update}=renderGroup({members});
  update({group:{...group,availableCallers:[{name:'翻译',callerId:'first'},remaining]}});
  fireEvent.click(screen.getByText('邀请应用外 Agent'));
  fireEvent.change(screen.getByLabelText('参与权限'),{target:{value:'delegate'}});
  update({group:{...group,availableCallers:[remaining]}});
  expect(screen.queryByText('邀请 校对')).toBeNull();
  fireEvent.click(screen.getByText('邀请应用外 Agent'));
  expect((screen.getByLabelText('参与权限') as HTMLSelectElement).value).toBe('read');
});

it('fills a short public timeline and stops at a failed cursor until retried',()=>{
  const load=vi.fn();
  const {update}=renderGroup({members:[],hasEarlier:true,onLoadEarlier:load});
  const el=screen.getByTestId('group-timeline');
  Object.defineProperties(el,{clientHeight:{value:600},scrollHeight:{value:320}});
  update({earlierCursor:1247,timeline:[{seq:1314,author:'a',authorName:'甲',role:'assistant',content:'完成'}]});
  expect(load).toHaveBeenCalledOnce();
  fireEvent.scroll(el);
  expect(load).toHaveBeenCalledOnce();
  update({earlierError:'游标重复'});
  fireEvent.scroll(el);
  expect(load).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByText('加载更早的消息失败，重试'));
  expect(load).toHaveBeenCalledTimes(2);
});

it('shows a skipped handoff only in process and keeps the recovered job successful', async () => {
  const job = {seq: 21, clientSendId:'s', action:'confirm', state:'done', workId:'W', actor:'a', title:'会议通知'};
  const request = vi.fn(async () => ({groupId:'g-1', clientSendId:'s', workEvents:[job], steps:[
    {status:'replied',memberId:'a',attemptId:'back',publicSeq:20,handoffResults:[
      {workId:'W', openingSeq:10,memberId:'b',outcome:'passed'}]},
  ]}));
  renderGroup({members:[member('a','甲'),member('b','乙')],client:{request} as unknown as CoreClient,workEvents:[job]});
  expect(screen.queryByText(/没有接手/)).toBeNull();
  fireEvent.click(screen.getByRole('button',{name:'查看过程'}));
  await screen.findByText('乙这次没有接手，已交回群主处理「会议通知」');
  const process = screen.getByTestId('group-process').textContent;
  expect(process).not.toMatch(/认领未成功|工作未完成/);
  expect(process).toContain('已完成');
});

describe('原提问的视频生成记录', () => {
  const ask: GroupTimelineItem = {seq:10,role:'user',author:null,authorName:null,content:'小船',clientSendId:'s1'};
  const job = {id:'j1',groupId:'g-1',member:'a',clientSendId:'s1',target:{cancel:{ok:true}},prompt:'完整的提示词',
    status:'accepted',version:2,remote:'upstream',terminal:false};
  const destination = {target:'videoGeneration', groupId:'g-1', jobId:'j1'} as const;

  it('首次空列表后在原请求旁出现，过程未展开也可取消，完成胜过迟到的取消回执',async()=>{
    let active = false;
    let finish!: (result:unknown) => void;
    const request = vi.fn(async(method:string) => {
      if (method==='videoGeneration.list') return {jobs:active?[job,job]:[]};
      if (method==='videoGeneration.get') return {job};
      if (method==='videoGeneration.cancel') return new Promise(resolve=>{finish=resolve;});
      return {};
    });
    const {update}=renderGroup({members:[member('a','甲')],timeline:[ask],client:{request} as unknown as CoreClient});
    expect(request).toHaveBeenCalledWith('videoGeneration.list',{groupId:'g-1',clientSendIds:['s1']});
    expect(screen.queryByText('生成的视频')).toBeNull();
    active=true;
    const activities:GroupActivity[]=[{id:'c',runId:'r',memberId:'a',clientSendId:'s1',status:'done',afterSeq:10,order:1,toolName:'generate_video'}];
    update({activities});
    const cancel=await screen.findByRole('button',{name:'请求取消'});
    expect(screen.queryByText('完整的提示词')).toBeNull();
    fireEvent.click(screen.getByText('查看过程'));
    expect(await screen.findByText('完整的提示词')).toBeTruthy();
    expect(screen.getAllByRole('button',{name:'请求取消'})).toHaveLength(1);
    fireEvent.click(cancel);
    fireEvent.click(cancel);
    expect(request.mock.calls.filter(([method])=>method==='videoGeneration.cancel')).toHaveLength(1);
    const ready={...job,video:'vid_ship',publishedSeq:null,status:'ready',terminal:true,version:3};
    request.mockImplementation(async method=>method==='videoGeneration.list'?{jobs:[ready]}:{job:ready});
    update({activities,chainCompletedTick:1});
    await screen.findByText(/尚未分享/);
    await act(async()=>finish({job:{...job,status:'cancel_requested'}}));
    expect(screen.queryByText(/已请求取消/)).toBeNull();
    expect(request).toHaveBeenCalledWith('videoGeneration.cancel',{groupId:'g-1',memberId:'a',jobId:'j1'});
  });

  it('同一版本稍后公开，保留两条原回复，过程不追加播放器，未加载的作业回到群记录',async()=>{
    const ready = {...job,video:'vid_ship',status:'ready',terminal:true,publishedSeq:null as number|null};
    const old = {...ready,clientSendId:'s0',id:'j0',video:'vid_old',publishedSeq:1};
    const request=vi.fn(async(method:string,params:Record<string,unknown>)=>{
      if(method==='videoGeneration.list') return {jobs:params.clientSendIds?[{...ready}]:[old,ready]};
      if(method==='videoGeneration.get') return {job:params.jobId==='j1'?ready:old};
      if(method==='video.overview') return {images:['AA==']};
      if(method==='video.inspect') return {filename:'船.mp4',durationMs:900,width:32,height:32};
      return {};
    });
    const {update}=renderGroup({members:[member('a','甲')],timeline:[ask],client:{request} as unknown as CoreClient});
    await screen.findByText(/尚未分享/);
    expect(screen.getByTestId('group-settings').textContent).toBe('群设置');
    ready.publishedSeq=11;
    const reply: GroupTimelineItem={seq:11,role:'assistant',author:'a',authorName:'甲',content:'视频',videoIds:['vid_ship']};
    const timeline=[ask,reply,{...reply,seq:12}];
    update({timeline,editorRequest:{editor:destination,done:vi.fn()}});
    await waitFor(()=>expect(inspectEditor(destination)).toMatchObject({matched:true,jobId:'j1',status:'ready',videoId:'vid_ship'}));
    expect(screen.queryByText(/尚未分享/)).toBeNull();
    expect(screen.getAllByTestId('timeline-member-message')).toHaveLength(2);
    expect(request.mock.calls.filter(([method])=>method==='video.inspect')).toHaveLength(2);
    expect(screen.getAllByLabelText('播放视频')).toHaveLength(2);
    expect(screen.getByTestId('group-settings').textContent).toBe('群设置');
    expect(screen.queryByText('生成的视频')).toBeNull();
    expect(inspectEditor({...destination,groupId:'other'})).toEqual({matched:false});
    const previous={...destination,jobId:'j0'};
    update({timeline,editorRequest:{editor:previous,done:vi.fn()}});
    await waitFor(()=>expect(inspectEditor(previous)).toMatchObject({matched:true,videoId:'vid_old'}));
    expect(inspectEditor(destination)).toEqual({matched:false});
    expect(inspectEditor({target:'videoGeneration',groupId:'g-1'})).toMatchObject({matched:true});
    expect(inspectEditor({target:'groupSettings',id:'g-1'})).toMatchObject({matched:true,dirty:false});
    expect(request.mock.calls.map(([m])=>m).every(m=>!m.includes('cancel')&&!m.includes('resume'))).toBe(true);
  });

  it('配对端不请求作业，群设置不暴露本机生成记录',async()=>{
    const request=vi.fn(async()=>({jobs:[job]}));
    renderGroup({members:[member('a','甲'),member('b','乙')],timeline:[ask],remote:true,client:{request} as unknown as CoreClient});
    fireEvent.click(screen.getByTestId('group-settings'));
    expect(screen.queryByText('视频生成记录')).toBeNull();
    expect(request).not.toHaveBeenCalledWith('videoGeneration.list',expect.anything());
  });
});

it('单人群只有无关联的旧作业，从群设置按需找回，不预读历史',async()=>{
  const request=vi.fn(async()=>({jobs:[{id:'old',status:'failed',prompt:'旧作业'}]}));
  const members=[member('a','甲')];
  const {update}=renderGroup({members,client:{request} as unknown as CoreClient});
  update({group:{...groupOf(members),hasVideoJobs:true}});
  fireEvent.click(screen.getByTestId('group-settings'));
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('视频生成记录'));
  expect(await screen.findByText(/旧作业/)).toBeTruthy();
  expect(request).toHaveBeenCalledWith('videoGeneration.list',{groupId:'g-1'});
});

it('公开成员回答可以直接对照未挂载的历史音频',async()=>{
  const create=vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:source');
  const revoke=vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
  try{
    const request=vi.fn(async(m:string,p:Record<string,unknown>)=>{
      if(m==='video.inspect')return {videoId:p.videoId,messageSeq:1,hasAudio:true,durationMs:12000};
      if(m==='audio.preview')return previewPart(Number(p.startMs),Number(p.endMs),false,Number(p.track));
      return {};
    });
    renderGroup({members:[member('a','甲')],client:{request} as unknown as CoreClient,timeline:[
       {seq:100,role:'assistant',author:'a',authorName:'甲',content:'[回听](#audio=vid_a&t=0&track=1&end=4000) [回听](#audio=vid_b&t=4000&track=0&end=12000)'}
    ]});
    const row=within(screen.getByTestId('timeline-member-message'));
    fireEvent.click(row.getAllByText('回听')[0]);
    await row.findByText('切到 B');
    expect(request).toHaveBeenCalledWith('video.inspect',{groupId:'g-1',videoId:'vid_a'});
    expect(request).toHaveBeenCalledWith('audio.preview',expect.objectContaining({audioId:'vid_a',track:1,startMs:0,endMs:4000}));
    expect(request).toHaveBeenCalledWith('audio.preview',expect.objectContaining({audioId:'vid_b',track:0,startMs:4000,endMs:12000}));
  }finally{cleanup();create.mockRestore();revoke.mockRestore()}
});

it('explains a missing file on the collapsed work row without private paths', () => {
  renderGroup({members:[member('a','甲')],
    timeline:[{seq:10,role:'user',author:null,authorName:null,content:'读一下文件'}],
    workEvents:[{seq:11, clientSendId:'s', action:'fail', state:'failed', issue:'file_missing',
      workId:'W1', actor:'a', title:'核对文件',summary:'尚缺依据：文件读取'}]});
  expect(screen.getAllByText(/未找到文件，无法读取/)).toHaveLength(1);
});

it('shows the rejected dispatch once next to the original question after reload',()=>{
  renderGroup({members:[member('a','甲')], timeline:[
    {role:'user',seq:1,content:'原问题',author:null,authorName:null,clientSendId:'old',hasProcess:true,dispatchIssue:'member'},
    {role:'user',seq:3,content:'正常对话',author:null,authorName:null,clientSendId:'next'},
  ]});
  expect(screen.getAllByText(/有工作没派出去/)).toHaveLength(1);
  expect(screen.getByText(/请确认接手人/).closest('li')?.textContent).toContain('原问题');
});

it('does not assume the other operation in a rejected batch was a notification',()=>{
  renderGroup({members:[member('a','甲')], timeline:[
    {role:'user',seq:1,content:'请安排',author:null,authorName:null,clientSendId:'mixed',hasProcess:true,dispatchIssue:'mixed'},
  ]});
  expect(screen.getByText(/同时尝试了其他操作/).textContent).not.toContain('通知');
});

it('群级重载失败时不凭旧并行标记取消，后续运行可恢复',()=>{
  const members=[member('a','甲'),member('b','乙')];
  const {update}=renderGroup({members});
  for (const ids of [[],['a'],['a','b']]) {
    const group={...groupOf(members),busy:!!ids.length,runningMemberId:ids[0]??null,runningMemberIds:ids};
    update({group});
    expect(!!screen.queryByTestId('group-cancel')).toBe(!!ids.length);
    const invalid=invalidateRunning(group)!;
    update({group:invalid,runningUnknown:true,error:'群历史读取失败'});
    expect(screen.getByTestId('group-view-error').closest('[data-group-conversation]')).toBeTruthy();
    expect(screen.queryByTestId('group-cancel')).toBeNull();
    expect(screen.getByTestId('member-status-a').dataset.state).toBe('unknown');
    update({group:invalid,runningUnknown:true,streamingMembers:['b']});
    expect(screen.getByTestId('member-status-b').dataset.state).toBe('running');
    expect(screen.queryByTestId('group-cancel')).not.toBeNull();
  }
});

it('不同名单宽度和占用状态复用外框、滚动锚点和设置焦点',()=>{
  const members=['a','b','c'].map(id=>member(id,'长名称'.repeat(15)));
  const {update}=renderGroup({members});
  const ring=screen.getByTestId('member-ring-b');
  const list=screen.getByTestId('group-members');
  const settings=screen.getByTestId('member-edit-c');
  const shape=ring.parentElement!.style.cssText;
  const ready:MemberSnapshotState={status:'ok',error:null,snapshot:{
    sessionId:'g-1',model:'m',thinkingMode:'disabled',thinkingEffort:'',capturedAt:'now',agentType:'general',
    windowTokens:1000,messages:[],skillFailures:[],skillFailureNotice:null,
    breakdown:{rawTokens:5,usedTokens:5,conversationTokens:5,windowTokens:1000,level1Tokens:0,level2Tokens:0,fixedOverheadTokens:0},
  }};
  const variants:MemberSnapshotState[]=[{status:'loading',snapshot:null,error:null},ready,
    {status:'error',snapshot:null,error:'读取失败'},readySnapshot,ready];
  for (const width of ['183px','410px']) {
    list.style.width=width;
    list.scrollTop=45;
    settings.focus();
    for (const state of variants) {
      const busy=state.status==='ok';
      update({snapshots:{b:state},streamingMembers:busy?['a','b']:[],group:{...groupOf(members),busy}});
      if (busy) expect(screen.getByTestId('reaction-active').title).toContain(members[0].name);
      expect((screen.getByTestId('group-workspace-edit') as HTMLButtonElement).disabled).toBe(busy);
      expect(screen.getByTestId('group-workspace').children.length).toBe(2);
      expect(screen.getByTestId('member-ring-b')).toBe(ring);
      expect(ring.parentElement!.style.cssText).toBe(shape);
      expect(ring.dataset.ringState).toBe(state.status);
      expect(document.activeElement).toBe(settings);
      expect(list.scrollTop).toBe(45);
    }
  }
  act(()=>ring.focus());
  expect(screen.getByTestId('member-ring-detail-b').textContent).toContain('5 / 窗口 1000');
  update({snapshots:{b:readySnapshot}});
  expect(screen.queryByTestId('member-ring-detail-b')).toBeNull();
  fireEvent.click(settings);
  expect(screen.getByTestId('override-editor-c')).toBeTruthy();
});

it('已归档群展示归档横幅与恢复按钮并禁用发送及写入口，应用外创建者单独标注', () => {
  const members = [member('a', '甲'), member('b', '乙')];
  const onRestore = vi.fn();
  const { update } = renderGroup({
    members,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '归档前的消息' }],
  });
  // 未归档时没有任何归档横幅或归属标注。
  expect(screen.queryByTestId('group-archive-banner')).toBeNull();
  expect(screen.queryByTestId('group-caller-origin')).toBeNull();
  update({
    group: {
      ...groupOf(members),
      archivedAt: 100,
      archivedByKind: 'caller' as const,
      archivedById: 'caller-1',
      createdByCallerId: 'caller-1',
      createdByCallerName: 'Codex',
    },
    onRestore,
  });
  expect(screen.getByTestId('group-caller-origin').textContent).toContain('由 Codex（应用外）创建');
  const banner = screen.getByTestId('group-archive-banner');
  expect(banner.textContent).toContain('该群已归档（由 Codex 归档），历史记录完整保留');
  // 只读历史与成员名单仍然完整可见；归档态禁用发送及工作区/公告/添加成员写入口。
  expect(screen.getByTestId('timeline-user-message').textContent).toContain('归档前的消息');
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('group-workspace-edit') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('group-announcement-open') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('member-add-open') as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByTestId('member-edit-b'));
  expect((screen.getByTestId('member-set-owner-b') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('member-remove-b') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('member-save-b') as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByTestId('group-restore'));
  expect(onRestore).toHaveBeenCalledTimes(1);
});

it('成员视图直出已加载规则来源（L0–L4）气泡，归档群的群共享片段与工作区规则控件禁用', async () => {
  const members = [member('a', '甲'), member('b', '乙')];
  const layers = [
    { layer: 'L0' as const, source: 'global_file', status: 'skipped' as const, reason: 'not_found', path: 'AGENTS.md', sha256: 'a'.repeat(64), tokens: 0, chars: 0 },
    { layer: 'L1' as const, source: 'workspace_file', status: 'loaded' as const, path: 'AGENTS.md', sha256: 'b'.repeat(64), tokens: 12, chars: 40 },
    { layer: 'L2' as const, source: 'group_fragment', status: 'loaded' as const, sceneId: 'dev', id: 'f1', revision: 2, name: '先读工件', sha256: 'c'.repeat(64), tokens: 8, chars: 30 },
  ];
  const state: MemberSnapshotState = {
    status: 'empty', snapshot: null, error: null, promptLayers: layers, promptLayersHash: 'h'.repeat(64),
  };
  const { update } = renderGroup({ members, snapshots: { a: state } });
  fireEvent.click(screen.getByTestId('group-tab-members'));
  const sources = await screen.findByTestId('prompt-layer-sources');
  // 自动文件层用虚线气泡，数据库片段用实线气泡并带序号。
  expect(sources.querySelectorAll('[data-prompt-bubble="file"]')).toHaveLength(2);
  expect(sources.querySelectorAll('[data-prompt-bubble="fragment"]')).toHaveLength(1);
  expect(sources.textContent).toContain('L1 项目规则');
  expect(sources.textContent).toContain('已跳过');
  expect(sources.textContent).toContain('已加载');
  expect(sources.textContent).toContain('#1');
  expect(sources.textContent).toContain('先读工件');
  // 摘要里没有正文：气泡里不得出现正文字段。
  expect(sources.querySelectorAll('pre')).toHaveLength(0);
  update({
    group: {
      ...groupOf(members), archivedAt: 100, archivedByKind: 'caller' as const, archivedById: 'caller-1',
      sharedFragments: [{ sceneId: 'dev', id: 'f1', revision: 2, name: '先读工件' }], loadWorkspaceInstructions: true,
    },
  });
  fireEvent.click(screen.getByTestId('group-tab-chat'));
  fireEvent.click(screen.getByTestId('group-settings'));
  const panel = screen.getByTestId('group-assembly-settings');
  expect(panel.textContent).toContain('群共享片段与工作区规则');
  expect(panel.textContent).toContain('#1');
  expect((screen.getByTestId('group-workspace-rules') as HTMLInputElement).disabled).toBe(true);
  expect((screen.getByTestId('group-assembly-save') as HTMLButtonElement).disabled).toBe(true);
  expect((within(panel).getByText('移除片段') as HTMLButtonElement).disabled).toBe(true);
});

it('无工具调用的活跃步也合成过程行，本机可跳过、移动端隐藏按钮', async () => {
  const members = [member('a', '甲')];
  const request = vi.fn(async (method: string) => method === 'group.task.get'
    ? { groupId: 'g-1', clientSendId: 'send-1', nextCursor: null, workEvents: [], toolSummaries: [], steps: [], publicMessages: [], routingDecisions: [] }
    : { ok: true, skipped: true, stepId: 's-1', attemptId: 'a-1', memberId: 'a' });
  const runningSteps = [{
    groupId: 'g-1', clientSendId: 'send-1', stepId: 's-1', attemptId: 'a-1', memberId: 'a', memberName: '甲',
    startedAt: Date.now() - 12_000, correctionsUsed: 2, gatewayAttempts: 3,
    lastCorrectionReason: '成员未按约定提交本轮回复', canSkip: true,
  }];
  const { update } = renderGroup({
    members,
    client: { request } as unknown as CoreClient,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-1' }],
    runningSteps,
  });
  const process = screen.getByTestId('group-process');
  expect(process.textContent).toContain('自动纠正第 2 次');
  const skip = screen.getByTestId('group-skip-step');
  fireEvent.click(skip);
  await waitFor(() => expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-1', attemptId: 'a-1' }));
  // 配对移动端：连按揭端口也不渲染死按钮。
  update({ remote: true });
  expect(screen.queryByTestId('group-skip-step')).toBeNull();
});

it('无 clientSendId 或未落当前分页的活跃步有兑底状态条', () => {
  const members = [member('a', '甲')];
  renderGroup({
    members,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-loaded' }],
    runningSteps: [
      { groupId: 'g-1', clientSendId: null, stepId: 's-anon', attemptId: 'a-anon', memberId: 'a', memberName: '甲',
        startedAt: Date.now() - 3000, correctionsUsed: 1, gatewayAttempts: 2, lastCorrectionReason: null, canSkip: true },
      { groupId: 'g-1', clientSendId: 'send-old', stepId: 's-old', attemptId: 'a-old', memberId: 'a', memberName: '甲',
        startedAt: Date.now() - 2000, correctionsUsed: 0, gatewayAttempts: 1, lastCorrectionReason: null, canSkip: true },
    ],
  });
  const bar = screen.getByTestId('group-running-steps-bar');
  expect(bar.textContent).toContain('甲 · 正在处理');
  expect(bar.querySelectorAll('[data-running-step]')).toHaveLength(2);
  expect(bar.textContent).toContain('自动纠正第 1 次');
});

it('默认聊城放行 user_skipped 并中性显示「已由用户跳过」，不渲染故障框', () => {
  const members = [member('a', '甲'), member('b', '乙')];
  renderGroup({
    members,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-1' }],
    chain: {
      groupId: 'g-1', sessionId: 'g-1', status: 'completed', triggerSeq: 1, rounds: 1,
      stopReason: 'user_skipped', runningSteps: [
        { groupId: 'g-1', clientSendId: 'send-1', stepId: 's-1', attemptId: 'a-1', memberId: 'a', memberName: '甲',
          startedAt: Date.now() - 1000, correctionsUsed: 2, gatewayAttempts: 3, lastCorrectionReason: null, canSkip: false },
      ],
      steps: [{
        memberId: 'a', source: 'reaction', status: 'cancelled', triggerSeq: 1, publicSeq: null,
        clientSendId: 'send-1', stepId: 's-1', attemptId: 'a-1', reasonCode: 'user_skipped', correctionsUsed: 2,
      }],
    },
  });
  expect(screen.getByText(/已由用户跳过/)).toBeTruthy();
  expect(screen.queryByTestId('group-chain-error')).toBeNull();
  expect(screen.queryByText(/自动纠正已暂停/)).toBeNull();
  expect(screen.queryByRole('button', { name: '重试此步骤' })).toBeNull();
});

it('跨页同一步共享防重入：过程行卸载后兑底条接管且仍禁用，全程只发一次跳过', async () => {
  const members = [member('a', '甲')];
  let release: (() => void) | undefined;
  const request = vi.fn(async (method: string) => {
    if (method === 'group.step.skip') {
      await new Promise<void>((resolve) => { release = resolve; });
      return { ok: true, skipped: true, stepId: 's-x', attemptId: 'a-x', memberId: 'a' };
    }
    if (method === 'group.task.get') {
      return { groupId: 'g-1', clientSendId: 'send-x', nextCursor: null, workEvents: [], toolSummaries: [], steps: [], publicMessages: [], routingDecisions: [] };
    }
    return {};
  });
  const running = [{
    groupId: 'g-1', clientSendId: 'send-x', stepId: 's-x', attemptId: 'a-x', memberId: 'a', memberName: '甲',
    startedAt: Date.now(), correctionsUsed: 1, gatewayAttempts: 1, lastCorrectionReason: null, canSkip: true,
  }];
  const { update } = renderGroup({
    members,
    client: { request } as unknown as CoreClient,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-x' }],
    runningSteps: running,
  });
  expect(screen.getByTestId('group-process')).toBeTruthy();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  expect(request.mock.calls.filter(call => call[0] === 'group.step.skip')).toHaveLength(1);
  // 用户消息离开当前页：过程行卸载、兑底条接管，但共享的防重入保持禁用。
  update({ timeline: [] });
  expect(screen.queryByTestId('group-process')).toBeNull();
  const bar = await screen.findByTestId('group-running-steps-bar');
  const barSkip = within(bar).getByRole('button', { name: '跳过该成员' }) as HTMLButtonElement;
  expect(barSkip.disabled).toBe(true);
  fireEvent.click(barSkip);
  expect(request.mock.calls.filter(call => call[0] === 'group.step.skip')).toHaveLength(1);
  await act(async () => { release?.(); });
});

it('用户消息不在本页但工具事件已建过程行时，活跃步只出现在过程行（不重复兑底条）', () => {
  const members = [member('a', '甲')];
  renderGroup({
    members,
    activities: [{ id: 'call-1', clientSendId: 'send-x', memberId: 'a', runId: 'r', toolName: 'read_file', afterSeq: 1, order: 1, status: 'executing' }],
    runningSteps: [{
      groupId: 'g-1', clientSendId: 'send-x', stepId: 's-x', attemptId: 'a-x', memberId: 'a', memberName: '甲',
      startedAt: Date.now(), correctionsUsed: 1, gatewayAttempts: 1, lastCorrectionReason: null, canSkip: true,
    }],
  });
  expect(screen.getByTestId('group-process')).toBeTruthy();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  expect(screen.getAllByRole('button', { name: '跳过该成员' })).toHaveLength(1);
});

it('跳过失败只在对应尝试提示一次，跨入口重试后与终态时清除', async () => {
  const step = {
    groupId: 'g-1', clientSendId: 'current', stepId: 's', attemptId: 'a1', memberId: 'a', memberName: '甲',
    startedAt: Date.now(), correctionsUsed: 1, gatewayAttempts: 1, lastCorrectionReason: null, canSkip: true,
  };
  let calls = 0;
  const request = vi.fn(async (method: string) => {
    if (method === 'videoGeneration.list') return { jobs: [] };
    if (method === 'group.step.skip' && ++calls !== 2) throw new Error('拒绝');
    return {};
  });
  const history = ['past-1', 'past-2'].map((id, index) => ({
    seq: index + 1, role: 'user' as const, author: null, authorName: null, content: id, clientSendId: id, hasProcess: true,
  }));
  const timeline = [...history, { ...history[0], seq: 3, clientSendId: 'current' }];
  const { update } = renderGroup({
    timeline, members: [member('a', '甲')], runningSteps: [step],
    client: { request } as unknown as CoreClient,
  });
  expect(screen.getAllByTestId('group-process')).toHaveLength(3);
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  expect(screen.getAllByRole('alert')).toHaveLength(1);
  expect(screen.getByRole('alert').textContent).toContain('未能确认跳过');
  update({ timeline: history });
  const bar = screen.getByTestId('group-running-steps-bar');
  expect(within(bar).getByRole('alert')).toBe(screen.getByRole('alert'));
  await act(async () => { fireEvent.click(within(bar).getByRole('button', { name: '跳过该成员' })); });
  expect(calls).toBe(2);
  expect(screen.queryByRole('alert')).toBeNull();
  update({ timeline, runningSteps: [{ ...step, attemptId: 'a2' }] });
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  expect(screen.getAllByRole('alert')).toHaveLength(1);
  update({ runningSteps: [] });
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.getAllByTestId('group-process')).toHaveLength(3);
});

const backgroundJob = {
  groupId: 'g-1', clientSendId: 'send-x', jobId: 'j-x', kind: 'command', memberId: 'a', memberName: '甲',
  startedAt: Date.now() - 4000, elapsedMs: 4000, lastOutputAt: Date.now() - 2000, silentMs: 2000,
  stdoutBytes: 0, stderrBytes: 0, progressSeq: 1, canKill: true,
};

it('后台作业跨页共享停止防重入：过程行卸载后兑底条接管且仍禁用，全程只发一次 group.job.kill', async () => {
  const members = [member('a', '甲')];
  let release: (() => void) | undefined;
  const request = vi.fn(async (method: string) => {
    if (method === 'group.job.kill') {
      await new Promise<void>((resolve) => { release = resolve; });
      return { ok: true, killing: true, jobId: 'j-x', memberId: 'a' };
    }
    if (method === 'group.task.get') {
      return { groupId: 'g-1', clientSendId: 'send-x', nextCursor: null, workEvents: [], toolSummaries: [], steps: [], publicMessages: [], routingDecisions: [] };
    }
    return {};
  });
  const { update } = renderGroup({
    members,
    client: { request } as unknown as CoreClient,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-x' }],
    backgroundJobs: [backgroundJob],
  });
  expect(screen.getByTestId('group-process')).toBeTruthy();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '停止命令' })); });
  expect(request.mock.calls.filter(call => call[0] === 'group.job.kill')).toHaveLength(1);
  // 用户消息离开当前页：过程行卸载、兑底条接管，共享的防重入保持禁用。
  update({ timeline: [] });
  expect(screen.queryByTestId('group-process')).toBeNull();
  const bar = await screen.findByTestId('group-running-steps-bar');
  const stop = within(bar).getByRole('button', { name: '停止命令' }) as HTMLButtonElement;
  expect(stop.disabled).toBe(true);
  fireEvent.click(stop);
  expect(request.mock.calls.filter(call => call[0] === 'group.job.kill')).toHaveLength(1);
  await act(async () => { release?.(); });
});

it('后台作业按发送分组：本页过程行只展示本发送的，其余由兑底条展示且不重复', () => {
  const members = [member('a', '甲')];
  renderGroup({
    members,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-x' }],
    backgroundJobs: [backgroundJob, { ...backgroundJob, jobId: 'j-old', clientSendId: 'send-old' }],
  });
  const jobs = screen.getByTestId('group-process-jobs');
  expect(jobs.querySelectorAll('[data-background-job]')).toHaveLength(1);
  expect(jobs.textContent).toContain('已耗时');
  const bar = screen.getByTestId('group-running-steps-bar');
  expect(bar.querySelectorAll('[data-background-job]')).toHaveLength(1);
  expect(bar.textContent).toContain('后台命令');
  // 两个作业各有自己的停止入口，不互相抵消。
  expect(screen.getAllByRole('button', { name: '停止命令' })).toHaveLength(2);
});

it('用户消息不在本页但工具事件已建过程行时，后台作业只出现在过程行', () => {
  const members = [member('a', '甲')];
  renderGroup({
    members,
    activities: [{ id: 'call-1', clientSendId: 'send-x', memberId: 'a', runId: 'r', toolName: 'run_command', afterSeq: 1, order: 1, status: 'executing' }],
    backgroundJobs: [backgroundJob],
  });
  expect(screen.getByTestId('group-process')).toBeTruthy();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  expect(screen.getAllByRole('button', { name: '停止命令' })).toHaveLength(1);
});

it('配对移动端不渲染「停止命令」按钮（桌面端仍可见）', () => {
  const members = [member('a', '甲')];
  const { update } = renderGroup({
    members,
    timeline: [{ seq: 1, role: 'user', author: null, authorName: null, content: '请核对', clientSendId: 'send-x' }],
    backgroundJobs: [backgroundJob],
  });
  expect(screen.getByRole('button', { name: '停止命令' })).toBeTruthy();
  update({ remote: true });
  expect(screen.getByTestId('group-process-jobs').textContent).toContain('已静默');
  expect(screen.queryByRole('button', { name: '停止命令' })).toBeNull();
});

describe('GroupView：成员实时活动归属与可见工作状态胶囊', () => {
  it('backgroundJobs 非空而 runningMemberIds 为空时，成员卡高亮归属、顶栏点名且成员视图同步', () => {
    const members = [member('a', '甲'), member('rev', '独立审查员')];
    const group = {
      ...groupOf(members),
      busy: true,
      runningMemberId: null,
      runningMemberIds: [],
    };
    const { update } = renderGroup({
      members,
      backgroundJobs: [{ ...backgroundJob, memberId: 'rev', memberName: '独立审查员', kind: 'command' }],
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'running',
        triggerSeq: 1,
        rounds: 1,
        stopReason: null,
        runningMemberIds: [],
        steps: [],
      },
    });
    update({ group });

    const revStatus = screen.getByTestId('member-status-rev');
    expect(revStatus.dataset.state).toBe('running');
    expect(revStatus.dataset.activity).toBe('background');
    const revStreaming = screen.getByTestId('member-streaming-rev');
    expect(revStreaming.textContent).toBe('后台命令中');
    expect(revStreaming.className).not.toContain('sr-only');
    expect(revStatus.closest('li')?.className).toContain('border-accent/60');

    const idleStatus = screen.getByTestId('member-status-a');
    expect(idleStatus.dataset.state).toBe('idle');
    expect(idleStatus.dataset.activity).toBe('idle');
    expect(screen.queryByTestId('member-streaming-a')).toBeNull();

    const header = screen.getByTestId('reaction-active');
    expect(header.textContent).toBe('后台运行中 · 独立审查员（后台命令）');
    expect(header.title).toBe('后台运行中 · 独立审查员（后台命令）');
    expect(header.querySelector('.status-spinner-running')).toBeTruthy();

    fireEvent.click(screen.getByTestId('group-tab-members'));
    const selectRev = screen.getByTestId('member-select-rev');
    expect(selectRev.textContent).toContain('后台命令中');
    fireEvent.click(selectRev);
    const notices = screen.getAllByRole('status').map((el) => el.textContent);
    expect(notices.some((text) => text?.includes('独立审查员 · 后台命令中'))).toBe(true);
  });

  it('群重载失败但仍保留在途后台作业时，顶栏保持可见点名且取消按钮不误启', () => {
    const members = [member('a', '甲'), member('rev', '独立审查员')];
    const invalid = invalidateRunning({
      ...groupOf(members),
      busy: true,
      runningMemberId: 'a',
      runningMemberIds: ['a'],
    })!;
    const { update } = renderGroup({
      members,
      backgroundJobs: [{ ...backgroundJob, memberId: 'rev', memberName: '独立审查员', kind: 'command' }],
    });
    update({ group: invalid, runningUnknown: true, chain: null, error: '群历史读取失败' });

    expect(screen.getByTestId('reaction-active').textContent).toBe('后台运行中 · 独立审查员（后台命令）');
    expect(screen.queryByTestId('group-cancel')).toBeNull();
    expect(screen.getByTestId('member-status-rev').dataset.state).toBe('running');
    expect(screen.getByTestId('member-status-rev').dataset.activity).toBe('background');
    expect(screen.getByTestId('member-status-a').dataset.state).toBe('unknown');
    expect(screen.getByTestId('member-status-a').dataset.activity).toBe('unknown');
    expect(screen.queryByTestId('member-streaming-a')).toBeNull();
  });

  it('模型反应成员展示直接可见状态胶囊（无 sr-only），终态链和 terminal 作业不伪造运行态', () => {
    const members = [member('a', '甲'), member('b', '乙')];
    const { update } = renderGroup({ members });
    update({
      group: { ...groupOf(members), busy: true, runningMemberId: 'a', runningMemberIds: ['a', 'b'] },
      streamingMembers: ['a'],
      memberPhases: { a: '正在启动外部执行器…' },
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'running',
        triggerSeq: 1,
        rounds: 1,
        stopReason: null,
        runningMemberIds: ['a', 'b'],
        steps: [],
      },
    });

    const streamA = screen.getByTestId('member-streaming-a');
    const streamB = screen.getByTestId('member-streaming-b');
    expect(streamA.textContent).toBe('正在启动外部执行器…');
    expect(streamB.textContent).toBe('正在反应…');
    expect(streamA.className).not.toContain('sr-only');
    expect(streamB.className).not.toContain('sr-only');
    expect(screen.getByTestId('member-status-a').dataset.activity).toBe('active');
    expect(screen.getByTestId('member-status-a').closest('li')?.className).toContain('border-ok/60');
    expect(screen.getByTestId('reaction-active').textContent).toBe('回复中 · 甲（正在启动外部执行器…）、乙');

    // 终态链残留 runningMemberIds 与 terminal: true 的后台作业都不应伪造运行态。
    update({
      group: { ...groupOf(members), busy: false, runningMemberId: null, runningMemberIds: [] },
      streamingMembers: [],
      memberPhases: {},
      backgroundJobs: [{ ...backgroundJob, memberId: 'a', terminal: true }],
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'completed',
        triggerSeq: 1,
        rounds: 1,
        stopReason: 'all_passed',
        runningMemberIds: ['a', 'b'],
        steps: [],
      },
    });
    expect(screen.queryByTestId('reaction-active')).toBeNull();
    expect(screen.getByTestId('member-status-a').dataset.state).toBe('idle');
    expect(screen.getByTestId('member-status-b').dataset.state).toBe('idle');
    expect(screen.queryByTestId('member-streaming-a')).toBeNull();
    expect(screen.queryByTestId('member-streaming-b')).toBeNull();
  });

  it('群聊链横幅识别已知供应商故障并标注供应商与模型，未知错误保持通用文案；配对移动端成员视图绝不渲染原始诊断 details', () => {
    const members = [member('a', '编码员')];
    const { update } = renderGroup({
      members,
      remote: false,
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'failed',
        triggerSeq: 1,
        rounds: 1,
        stopReason: 'failed',
        error: '[magpie / deepseek/deepseek-flash] provider_billing_exhausted: Provider account balance or quota exhausted (HTTP 402, content-type=application/json, end=http_error)',
        steps: [],
      },
    });
    expect(screen.getByTestId('group-chain-error').textContent).toBe(
      '供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402），请充值或切换模型后重试',
    );

    // 未知内部错误保持既有通用兜底文案，绝不泄露原文
    update({
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'failed',
        triggerSeq: 1,
        rounds: 1,
        stopReason: 'failed',
        error: 'group_host_ended',
        steps: [],
      },
    });
    expect(screen.getByTestId('group-chain-error').textContent).toBe('本次群聊执行中断');

    // 配对移动端：即使 chain.error 已被剥离为 null，凭封闭 reasonCode + provider/model 仍清晰展示中文原因
    update({
      remote: true,
      chain: {
        groupId: 'g-1',
        sessionId: 'g-1',
        status: 'failed',
        triggerSeq: 1,
        rounds: 1,
        stopReason: 'failed',
        error: null,
        reasonCode: 'provider_rate_limited',
        provider: 'openai',
        model: 'gpt-4o',
        steps: [],
      },
    });
    expect(screen.getByTestId('group-chain-error').textContent).toBe(
      '供应商「openai」（gpt-4o）触发限流或配额受限（HTTP 429），请稍后重试',
    );

    // 配对移动端切到成员视图：向 GroupCorrectionNotice 传 memberView 受 !remote 守卫保护，绝不渲染 <details> 原始诊断
    const failedStep = {
      requestId: 'req-1',
      memberId: 'a',
      source: 'reaction' as const,
      status: 'failed' as const,
      triggerSeq: 1,
      publicSeq: null,
      reasonCode: 'provider_billing_exhausted',
      provider: 'magpie',
      model: 'deepseek/deepseek-flash',
      error: 'MOBILE_MUST_NOT_SEE_RAW_DIAG',
    };
    const stepChain = {
      groupId: 'g-1',
      sessionId: 'g-1',
      status: 'failed' as const,
      triggerSeq: 1,
      rounds: 1,
      stopReason: 'failed' as const,
      error: null,
      reasonCode: 'provider_billing_exhausted',
      provider: 'magpie',
      model: 'deepseek/deepseek-flash',
      steps: [failedStep],
    };
    update({
      remote: true,
      chain: stepChain,
    });
    fireEvent.click(screen.getByTestId('group-tab-members'));
    const memberView = screen.getByTestId('member-view');
    expect(memberView.textContent).toContain('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402）');
    expect(memberView.textContent).not.toContain('MOBILE_MUST_NOT_SEE_RAW_DIAG');
    expect(memberView.querySelector('.group-step-status details')).toBeNull();

    // 切回桌面端（remote: false）：成员视图允许展开原始诊断 <details>
    update({ remote: false, chain: stepChain });
    expect(memberView.querySelector('.group-step-status details')).not.toBeNull();
  });
});
