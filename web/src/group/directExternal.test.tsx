// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: () => number }) => ({
    getTotalSize: () => count * estimateSize(),
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        index,
        key: index,
        start: index * estimateSize(),
      })),
    measureElement: () => {},
    scrollToIndex: () => {},
  }),
}));

import { DraftStore } from '../chat/drafts';
import type { RequestFn } from '../chat/paging';
import { SendTracker } from '../chat/sendTracker';
import { SessionList } from '../components/SessionList';
import type {
  CallerPresenceEvent,
  CoreClient,
  ExternalParticipant,
  GroupMemberSummary,
  GroupSummary,
  Session,
} from '../protocol';
import { RpcClient } from '../protocol';
import { GroupView, type GroupComposerDraft } from './GroupView';
import { Participants } from './Participants';

afterEach(cleanup);

function makeDirectGroup(overrides: Partial<GroupSummary> = {}): GroupSummary {
  const directParticipant: ExternalParticipant = {
    id: 'p-ext-1',
    name: 'ClaudeCode',
    sourceKind: 'independent',
    callerId: 'caller-1',
    online: true,
    sourceGroupId: null,
    sourceMemberId: null,
    read: true,
    send: true,
    delegate: false,
    historyAfterSeq: 0,
    revokedAt: null,
  };
  return {
    id: 'g-direct-1',
    title: 'ClaudeCode（直聊）',
    agentType: 'group',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 2,
    kind: 'group',
    overrides: null,
    reactionsEnabled: false,
    maxRounds: null,
    parallelEnabled: false,
    workspace: null,
    ownerKind: 'none',
    ownerRequired: false,
    ownerMemberId: null,
    directExternal: true,
    directParticipant,
    externalParticipants: [directParticipant],
    members: [],
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
    ...overrides,
  };
}

function makeNormalGroup(externalParticipants: ExternalParticipant[]): GroupSummary {
  const m1: GroupMemberSummary = {
    id: 'm-1',
    name: 'Alice',
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['read_file'] },
  };
  const m2: GroupMemberSummary = {
    id: 'm-2',
    name: 'Bob',
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['read_file'] },
  };
  return {
    id: 'g-norm-1',
    title: '开发群',
    agentType: 'group',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 2,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerKind: 'internal',
    ownerMemberId: 'm-1',
    externalParticipants,
    members: [m1, m2],
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
  };
}

describe('外部直聊房、在线态与普通群 @外部 弹层', () => {
  it('直聊房零成员渲染：隐藏成员视图/缺主警告/空成员占位/右栏，展示在线状态、附件缩略图与文件芯片并支持 allowAnyFile 发送', async () => {
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method === 'attachment.upload') {
        expect(params?.allowAnyFile).toBe(true);
        return { path: 'E:/dev/attachments/report.txt' };
      }
      if (method === 'group.send') {
        return { groupId: 'g-direct-1', sessionId: 'g-direct-1', status: 'delivered', triggerSeq: 3 };
      }
      if (method === 'group.reading') {
        return { display: 'default', enabled: false, choices: [] };
      }
      return {};
    });
    const client = { request } as unknown as CoreClient;
    const group = makeDirectGroup();
    const draftStore = new DraftStore<GroupComposerDraft>();
    draftStore.update(group.id, () => ({
      text: '请看这个日志',
      speaker: '',
      images: [
        {
          id: 'att-1',
          name: 'report.txt',
          mediaType: 'text/plain',
          base64: btoa('hello'),
          dataUrl: 'data:text/plain;base64,' + btoa('hello'),
          isImage: false,
        },
      ],
    }));
    const sendTracker = new SendTracker(request as unknown as RequestFn);

    render(
      <GroupView
        client={client}
        group={group}
        members={[]}
        timeline={[
          {
            seq: 1,
            role: 'user',
            author: null,
            authorName: null,
            content: '附上截图与报告',
            attachments: ['E:/dev/attachments/snap.png', 'E:/dev/attachments/notes.txt'],
          },
          {
            seq: 2,
            role: 'assistant',
            author: 'p-ext-1',
            authorName: 'ClaudeCode',
            content: '收到，马上排查。',
          },
        ]}
        attachments={{ 'E:/dev/attachments/snap.png': 'data:image/png;base64,AA==' }}
        lanes={[]}
        snapshots={{}}
        templates={[]}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
        draftStore={draftStore}
        sendTracker={sendTracker}
      />,
    );

    // Zero internal members UI checks
    expect(screen.getByTestId('direct-presence-badge').getAttribute('data-online')).toBe('true');
    expect(screen.getByTestId('direct-presence-badge').textContent).toContain('在线');
    expect(screen.queryByTestId('group-tab-members')).toBeNull();
    expect(screen.queryByTestId('group-members')).toBeNull();
    expect(screen.queryByTestId('group-empty-members')).toBeNull();
    expect(screen.queryByText(/请先在群设置中指定群主|请添加第一位成员作为群主/)).toBeNull();
    expect(screen.queryByTestId('speaker-select')).toBeNull();

    // User image thumbnail + general file chip rendered in timeline
    expect(screen.getByTestId('group-attachment-thumbnail')).toBeTruthy();
    expect(screen.getByTestId('group-attachment-chip').textContent).toContain('notes.txt');
    expect(screen.getByTestId('pending-file-chip').textContent).toContain('report.txt');
    expect(screen.getByTestId('direct-attach-file')).toBeTruthy();

    // Send bypasses session.imageCapability and uploads with allowAnyFile: true
    fireEvent.click(screen.getByTestId('group-send'));
    await waitFor(() =>
      expect(request).toHaveBeenCalledWith(
        'attachment.upload',
        expect.objectContaining({ filename: 'report.txt', allowAnyFile: true }),
      ),
    );
    await waitFor(() =>
      expect(request).toHaveBeenCalledWith(
        'group.send',
        expect.objectContaining({
          groupId: 'g-direct-1',
          text: '请看这个日志',
          attachments: ['E:/dev/attachments/report.txt'],
        }),
      ),
    );
    expect(request).not.toHaveBeenCalledWith('session.imageCapability', expect.anything());
  });

  it('直聊房离线展示轻量提示，撤销后转为只读并禁用发送', () => {
    const request = vi.fn(async () => ({ display: 'default', enabled: false, choices: [] }));
    const client = { request } as unknown as CoreClient;
    const offlineGroup = makeDirectGroup({
      directParticipant: { ...makeDirectGroup().directParticipant!, online: false },
    });
    const { rerender } = render(
      <GroupView
        client={client}
        group={offlineGroup}
        members={[]}
        timeline={[]}
        lanes={[]}
        snapshots={{}}
        templates={[]}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />,
    );
    expect(screen.getByTestId('direct-presence-badge').getAttribute('data-online')).toBe('false');
    expect(screen.getByTestId('direct-offline-hint').textContent).toContain('当前离线');
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);

    const revokedGroup = makeDirectGroup({
      directParticipant: { ...makeDirectGroup().directParticipant!, online: false, revokedAt: 999 },
    });
    rerender(
      <GroupView
        client={client}
        group={revokedGroup}
        members={[]}
        timeline={[]}
        lanes={[]}
        snapshots={{}}
        templates={[]}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />,
    );
    expect(screen.getByTestId('direct-revoked-banner').textContent).toContain('只读');
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByTestId('group-input') as HTMLTextAreaElement).disabled).toBe(true);
  });

  it('Participants 渲染外部参与者的实时在线/离线绿灰点', () => {
    const extOnline: ExternalParticipant = {
      id: 'p-1',
      name: 'CodexCLI',
      sourceKind: 'independent',
      online: true,
      sourceGroupId: null,
      sourceMemberId: null,
      read: true,
      send: true,
      delegate: false,
      historyAfterSeq: 0,
      revokedAt: null,
    };
    const extOffline: ExternalParticipant = {
      ...extOnline,
      id: 'p-2',
      name: 'ClaudeCLI',
      online: false,
    };
    const group = makeNormalGroup([extOnline, extOffline]);
    render(
      <Participants
        group={group}
        client={{ request: vi.fn() } as unknown as CoreClient}
        onReload={() => {}}
        onError={() => {}}
      />,
    );
    expect(screen.getByTestId('participant-presence-p-1').getAttribute('data-online')).toBe('true');
    expect(screen.getByTestId('participant-presence-p-1').textContent).toContain('在线');
    expect(screen.getByTestId('participant-presence-p-2').getAttribute('data-online')).toBe('false');
    expect(screen.getByTestId('participant-presence-p-2').textContent).toContain('离线');
  });

  it('普通群保留 speaker-select，输入 @ 时弹出包含 can_read 应用外参与者的候选列表，排除无 read 权限者与跨群成员', () => {
    const canReadExt: ExternalParticipant = {
      id: 'p-read',
      name: 'CodexHelper',
      sourceKind: 'independent',
      online: true,
      sourceGroupId: null,
      sourceMemberId: null,
      read: true,
      send: true,
      delegate: false,
      historyAfterSeq: 0,
      revokedAt: null,
    };
    const postOnlyExt: ExternalParticipant = {
      ...canReadExt,
      id: 'p-post-only',
      name: 'PostOnlyBot',
      read: false,
    };
    const crossGroupMember: ExternalParticipant = {
      ...canReadExt,
      id: 'p-cross-member',
      name: 'CodexCrossMember',
      sourceKind: 'member',
      sourceGroupId: 'g-origin',
      sourceMemberId: 'm-origin',
      read: true,
    };
    const group = makeNormalGroup([canReadExt, postOnlyExt, crossGroupMember]);
    render(
      <GroupView
        client={{ request: vi.fn(async () => ({ display: 'default', enabled: false, choices: [] })) } as unknown as CoreClient}
        group={group}
        members={group.members}
        timeline={[]}
        lanes={[]}
        snapshots={{}}
        templates={['general']}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />,
    );
    // speaker-select still exists in normal multi-agent group
    expect(screen.getByTestId('speaker-select')).toBeTruthy();

    const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: '请 @Cod' } });
    expect(screen.getByTestId('mention-popover')).toBeTruthy();
    expect(screen.getByTestId('mention-candidate-p-read')).toBeTruthy();
    expect(screen.queryByTestId('mention-candidate-p-post-only')).toBeNull();
    expect(screen.queryByTestId('mention-candidate-p-cross-member')).toBeNull();

    fireEvent.click(screen.getByTestId('mention-candidate-p-read'));
    expect(input.value).toBe('请 @CodexHelper ');
  });

  it('SessionList 展示外部直聊房在线点、外部 Agent 直聊快捷入口及未读红点', () => {
    const onOpenDirectCaller = vi.fn();
    const directSession: Session = {
      ...makeDirectGroup(),
      latestPublicSeq: 5,
    };
    render(
      <SessionList
        sessions={[directSession]}
        currentSessionId={null}
        onSelect={() => {}}
        onCreate={() => {}}
        onRename={() => {}}
        onDelete={() => {}}
        readState={{ baselineInitialized: true, readSeq: { [directSession.id]: 3 }, dismissedAttention: {} }}
        externalCallers={[
          { callerId: 'caller-1', name: 'ClaudeCode', online: true, directGroupId: directSession.id },
          { callerId: 'caller-2', name: 'CodexCLI', online: false, directGroupId: null },
        ]}
        onOpenDirectCaller={onOpenDirectCaller}
      />,
    );
    expect(screen.getByTestId('session-direct-presence-' + directSession.id).getAttribute('data-online')).toBe('true');
    expect(screen.getByTestId('session-status-indicator').getAttribute('data-status')).toBe('unread');
    expect(screen.getByTestId('direct-callers-section')).toBeTruthy();
    expect(screen.getByTestId('open-direct-caller-caller-1').getAttribute('data-online')).toBe('true');
    expect(screen.getByTestId('open-direct-caller-caller-2').getAttribute('data-online')).toBe('false');
    fireEvent.click(screen.getByTestId('open-direct-caller-caller-2'));
    expect(onOpenDirectCaller).toHaveBeenCalledWith('caller-2');
  });

  it('RpcClient 正确派发 agent.event(caller.presence) 通知（不吞 RPC 应答，移动端缺 callerId 仍可匹配）', () => {
    const client = new RpcClient();
    const seen: CallerPresenceEvent[] = [];
    const off = client.onCallerPresence((ev) => seen.push(ev));
    (client as unknown as { handleMessage: (raw: string) => void }).handleMessage(
      JSON.stringify({
        jsonrpc: '2.0',
        method: 'agent.event',
        params: {
          type: 'caller.presence',
          data: { name: 'ClaudeCode', online: true, participantIds: ['p-ext-1'] },
        },
      }),
    );
    off();
    expect(seen).toEqual([{ name: 'ClaudeCode', online: true, participantIds: ['p-ext-1'] }]);
  });
});
