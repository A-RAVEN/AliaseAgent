import { describe, expect, it } from 'vitest';
import type { Session } from '../protocol';
import { sessionTree } from './sessionTree';
import {
  aggregateSessionVisualStates,
  computeOwnVisualState,
  emptySessionReadState,
  ensureReadBaseline,
  markSessionRead,
  statusDescription,
} from './sidebarStatus';

function mkSession(overrides: Partial<Session> & { id: string }): Session {
  return {
    title: overrides.id,
    agentType: 'general',
    parentSessionId: null,
    parentGroupId: null,
    createdAt: 1,
    updatedAt: 10,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerMemberId: 'm1',
    busy: false,
    runningCount: 0,
    latestPublicSeq: 0,
    needsAttention: false,
    attentionKey: null,
    ...overrides,
  };
}

describe('sidebarStatus', () => {
  it('首次升级基线同时基线化历史 readSeq 与历史 attentionKey，此后新建群与二次失败立即可见', () => {
    const oldRead = mkSession({ id: 'old-ok', latestPublicSeq: 120 });
    const oldFailed = mkSession({
      id: 'old-fail',
      latestPublicSeq: 50,
      needsAttention: true,
      attentionKey: 'send-old-1',
    });

    const baseline = ensureReadBaseline(emptySessionReadState(), [oldRead, oldFailed]);
    expect(baseline.baselineInitialized).toBe(true);
    expect(computeOwnVisualState(oldRead, baseline, null, true)).toBe('idle');
    expect(computeOwnVisualState(oldFailed, baseline, null, true)).toBe('idle');

    // 基线建立后新建群有回复即亮 unread
    const brandNew = mkSession({ id: 'new-g', latestPublicSeq: 5 });
    expect(computeOwnVisualState(brandNew, baseline, null, true)).toBe('unread');

    // 既有失败群产生新失败（新 attentionKey），即使没有新公开消息也立即重亮 attention
    const failedAgain = mkSession({
      ...oldFailed,
      latestPublicSeq: 50,
      needsAttention: true,
      attentionKey: 'send-new-2',
    });
    expect(computeOwnVisualState(failedAgain, baseline, null, true)).toBe('attention');

    // 打开该群后消退
    const readAfter = markSessionRead(baseline, failedAgain);
    expect(computeOwnVisualState(failedAgain, readAfter, null, true)).toBe('idle');
  });

  it('优先级严格遵循 working > attention > unread > idle，且后台标签页暂不消退当前群', () => {
    const busyAndFailed = mkSession({
      id: 'g1',
      busy: true,
      runningCount: 2,
      needsAttention: true,
      attentionKey: 'k1',
      latestPublicSeq: 20,
    });
    const st = emptySessionReadState();
    expect(computeOwnVisualState(busyAndFailed, st, 'g1', true)).toBe('working');

    const unreadOnly = mkSession({ id: 'g2', latestPublicSeq: 9 });
    // 当前群且可见时不显示未读；标签页隐藏时仍保留未读待回到前台再消退
    expect(computeOwnVisualState(unreadOnly, st, 'g2', true)).toBe('idle');
    expect(computeOwnVisualState(unreadOnly, st, 'g2', false)).toBe('unread');
  });

  it('折叠父群按 working > attention > unread > idle 上卷子群状态', () => {
    const parent = mkSession({ id: 'p', title: '父群', latestPublicSeq: 1 });
    const childUnread = mkSession({ id: 'c1', parentGroupId: 'p', latestPublicSeq: 10 });
    const childAttention = mkSession({
      id: 'c2',
      parentGroupId: 'p',
      needsAttention: true,
      attentionKey: 'att-1',
    });
    const childWorking = mkSession({
      id: 'c3',
      parentGroupId: 'p',
      busy: true,
      runningCount: 2,
    });

    const read = markSessionRead(emptySessionReadState(), parent);
    const tree1 = sessionTree([parent, childUnread, childAttention]);
    const agg1 = aggregateSessionVisualStates(tree1.nodes, new Set(['p']), read, null, true);
    expect(agg1.get('p')).toEqual({ state: 'attention', fromDescendant: true, runningCount: 0 });
    expect(statusDescription(agg1.get('p')!)).toBe('含子群需要关注');

    const tree2 = sessionTree([parent, childUnread, childAttention, childWorking]);
    const agg2 = aggregateSessionVisualStates(tree2.nodes, new Set(['p']), read, null, true);
    expect(agg2.get('p')).toEqual({ state: 'working', fromDescendant: true, runningCount: 2 });
    expect(statusDescription(agg2.get('p')!)).toBe('含子群正在工作');

    // 展开时父群保持自身状态（idle）
    const aggExpanded = aggregateSessionVisualStates(tree2.nodes, new Set(), read, null, true);
    expect(aggExpanded.get('p')?.state).toBe('idle');
  });
});
