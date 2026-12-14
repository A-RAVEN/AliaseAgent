// 组视图的纯逻辑测试（change `agent-group-chat` 任务 8.2）。
import { describe, expect, it } from 'vitest';

import type {
  GroupMemberSummary,
  GroupRoutingDecision,
  GroupSendStep,
  Message,
} from '../protocol';
import {
  chainIsRunning,
  externalEffortOptions,
  failedMemberNames,
  kDefaultMaxReactionRounds,
  kMaxMaxReactionRounds,
  kMinMaxReactionRounds,
  kOwnerBadgeText,
  kOwnerMeaningText,
  kOwnerUnsetLabel,
  memberCardOwnerBadge,
  memberEditorMode,
  memberIsExternal,
  ownerControls,
  ownerLabel,
  ownerUpdateParams,
  parseMaxRoundsInput,
  partialFailureNotice,
  ringDenominator,
  routingNotice,
  snapshotStateFromView,
  splitGroupMessages,
  validateSpeaker,
} from './model';

function message(
  seq: number,
  overrides: Partial<Message> = {},
): Message {
  return {
    id: `m${seq}`,
    seq,
    sessionId: 'g1',
    role: 'user',
    content: `第 ${seq} 条`,
    toolCalls: null,
    thinking: null,
    tokenCount: null,
    outputTokenCount: null,
    createdAt: seq,
    attachments: [],
    author: null,
    visibility: 'public',
    ...overrides,
  };
}

const members: GroupMemberSummary[] = [
  {
    id: 'a',
    name: '甲',
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['read_file'] },
  },
  {
    id: 'b',
    name: '乙',
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['list_dir'] },
  },
  {
    id: 'c',
    name: '丙',
    template: 'general',
    removedAt: 100,
    overrides: null,
    effective: null,
  },
];

describe('splitGroupMessages', () => {
  it('公开行走时间线；私有行走各自分栏；已移除成员仍有栏', () => {
    const split = splitGroupMessages(
      [
        message(1, { content: '用户说的' }),
        message(2, {
          role: 'assistant',
          author: 'a',
          content: '甲的公开回复',
        }),
        message(3, {
          role: 'assistant',
          author: 'a',
          visibility: 'private-to-author',
          content: '',
        }),
        message(4, {
          role: 'assistant',
          author: 'c',
          visibility: 'private-to-author',
          content: '',
        }),
      ],
      members,
    );

    expect(split.timeline.map((item) => item.content)).toEqual([
      '用户说的',
      '甲的公开回复',
    ]);
    expect(split.timeline[0].authorName).toBeNull();
    expect(split.timeline[1].authorName).toBe('甲');

    const laneA = split.lanes.find((lane) => lane.memberId === 'a')!;
    const laneB = split.lanes.find((lane) => lane.memberId === 'b')!;
    const laneC = split.lanes.find((lane) => lane.memberId === 'c')!;
    expect(laneA.messages.length).toBe(1);
    expect(laneB.messages.length).toBe(0);
    expect(laneC.removed).toBe(true);
    expect(laneC.messages.length).toBe(1);
    expect(laneC.name).toBe('丙');
  });

  it('不丢行、不重复：时间线条目 + 各分栏条目 = 原文条数', () => {
    const messages = [
      message(1),
      message(2, { role: 'assistant', author: 'a' }),
      message(3, { author: 'b', visibility: 'private-to-author' }),
      message(4, { role: 'assistant', author: 'b' }),
    ];
    const split = splitGroupMessages(messages, members);
    const laneTotal = split.lanes.reduce((sum, lane) => sum + lane.messages.length, 0);
    expect(split.timeline.length + laneTotal).toBe(messages.length);
  });
});

describe('validateSpeaker', () => {
  it('没选发言人 ⇒ no_speaker', () => {
    expect(
      validateSpeaker({ speaker: null, text: '说话', viewMessages: [] })?.code,
    ).toBe('no_speaker');
  });

  it('不带文本且视图为空 ⇒ empty_view', () => {
    expect(
      validateSpeaker({ speaker: 'a', text: '', viewMessages: [] })?.code,
    ).toBe('empty_view');
  });

  it('不带文本且最后是本人 assistant ⇒ prefill', () => {
    const view = [message(1), message(2, { role: 'assistant', author: 'a' })];
    expect(
      validateSpeaker({ speaker: 'a', text: '  ', viewMessages: view })?.code,
    ).toBe('prefill');
  });

  it('不带文本且最后是用户消息 ⇒ 允许', () => {
    const view = [message(1, { role: 'assistant', author: 'a' }), message(2)];
    expect(validateSpeaker({ speaker: 'a', text: '', viewMessages: view })).toBeNull();
  });

  it('带文本总是允许（由核心决定后续）', () => {
    expect(
      validateSpeaker({ speaker: 'a', text: '说一句', viewMessages: [] }),
    ).toBeNull();
  });

  // -------------------------------------------------------------------------
  // 自发反应开关（change `group-reactive-mode` 任务 5.1 / design D10）
  // -------------------------------------------------------------------------

  it('开启时空 speaker + 有文本 ⇒ 放行（纯触发反应链）', () => {
    expect(
      validateSpeaker({
        speaker: null,
        text: '讲个笑话',
        viewMessages: [],
        reactionsEnabled: true,
      }),
    ).toBeNull();
  });

  it('开启时空 speaker + 空文本 ⇒ no_trigger（本地拒绝，不发请求）', () => {
    const error = validateSpeaker({
      speaker: null,
      text: '   ',
      viewMessages: [],
      reactionsEnabled: true,
    });
    expect(error?.code).toBe('no_trigger');
    expect(error?.message).toContain('触发');
  });

  it('关闭态无 @ 的空 speaker ⇒ no_speaker（旧本地校验）', () => {
    expect(
      validateSpeaker({
        speaker: null,
        text: '谁来说',
        viewMessages: [],
        reactionsEnabled: false,
      })?.code,
    ).toBe('no_speaker');
  });

  it('关闭态含 @ 的空 speaker ⇒ 放行（有效性由核心裁决，前端不复制解析规则）', () => {
    expect(
      validateSpeaker({
        speaker: null,
        text: '@乙 你怎么看',
        viewMessages: [],
        reactionsEnabled: false,
      }),
    ).toBeNull();
  });

  it('缺省 reactionsEnabled 时保持旧口径（不传 = 关闭）', () => {
    expect(
      validateSpeaker({ speaker: null, text: '谁来说', viewMessages: [] })?.code,
    ).toBe('no_speaker');
  });
});

describe('ringDenominator', () => {
  it('分母是该成员自己实例的窗口，不是共享分母', () => {
    const a = {
      windowTokens: 1_000_000,
      breakdown: {
        level2Tokens: 1,
        level1Tokens: 2,
        rawTokens: 3,
        fixedOverheadTokens: 4,
        windowTokens: 1_000_000,
        usedTokens: 10,
        conversationTokens: 6,
      },
    };
    const b = {
      windowTokens: 200_000,
      breakdown: {
        level2Tokens: 0,
        level1Tokens: 0,
        rawTokens: 5,
        fixedOverheadTokens: 1,
        windowTokens: 200_000,
        usedTokens: 6,
        conversationTokens: 5,
      },
    };
    expect(ringDenominator(a)).toBe(1_000_000);
    expect(ringDenominator(b)).toBe(200_000);
    expect(ringDenominator(a)).not.toBe(ringDenominator(b));
  });

  it('没有 breakdown 时退回快照窗口（不借用别人的窗口）', () => {
    expect(ringDenominator({ windowTokens: 32000, breakdown: null })).toBe(32000);
  });
});

// ---------------------------------------------------------------------------
// 每组反应轮数上限（change `group-reactive-mode` R.4 / design D13）
// ---------------------------------------------------------------------------

describe('parseMaxRoundsInput（组视图的上限输入框）', () => {
  it('上限常量与核心一致（默认 100、范围 1..100，2026-12-01 用户拍板）', () => {
    expect(kDefaultMaxReactionRounds).toBe(100);
    expect(kMinMaxReactionRounds).toBe(1);
    expect(kMaxMaxReactionRounds).toBe(100);
  });

  it('留空 ⇒ maxRounds: null（恢复默认）', () => {
    expect(parseMaxRoundsInput('')).toEqual({ value: null });
    expect(parseMaxRoundsInput('   ')).toEqual({ value: null });
  });

  it('1..100 的整数 ⇒ 该整数', () => {
    expect(parseMaxRoundsInput('1')).toEqual({ value: 1 });
    expect(parseMaxRoundsInput('6')).toEqual({ value: 6 });
    expect(parseMaxRoundsInput('50')).toEqual({ value: 50 });
    expect(parseMaxRoundsInput('100')).toEqual({ value: 100 });
  });

  it('越界 / 非整数 ⇒ 可归因错误（不静默改正）', () => {
    for (const bad of ['0', '101', '-1', '2.5', 'abc']) {
      const result = parseMaxRoundsInput(bad);
      expect('error' in result, `${bad} 必须被拒绝`).toBe(true);
      if ('error' in result) {
        expect(result.error).toContain('反应轮数上限');
      }
    }
  });
});

describe('chainIsRunning（链活动指示与取消按钮的可用性）', () => {
  it('busy / running / 有流式成员 / 正在发送 任一成立即算在跑', () => {
    expect(
      chainIsRunning({ busy: true, chainStatus: null, streamingMembers: 0 }),
    ).toBe(true);
    expect(
      chainIsRunning({ busy: false, chainStatus: 'running', streamingMembers: 0 }),
    ).toBe(true);
    expect(
      chainIsRunning({ busy: false, chainStatus: null, streamingMembers: 1 }),
    ).toBe(true);
    expect(
      chainIsRunning({
        busy: false,
        chainStatus: null,
        streamingMembers: 0,
        sending: true,
      }),
    ).toBe(true);
  });

  it('终态 + 无流式 + 不 busy ⇒ 空闲（取消按钮禁用）', () => {
    expect(
      chainIsRunning({ busy: false, chainStatus: 'completed', streamingMembers: 0 }),
    ).toBe(false);
    expect(
      chainIsRunning({ busy: false, chainStatus: 'idle', streamingMembers: 0 }),
    ).toBe(false);
  });
});

// ---------------------------------------------------------------------------
// 并行反应（change `group-parallel-reactions` D5 / D7 / 任务 4.2）
// ---------------------------------------------------------------------------

function step(overrides: Partial<GroupSendStep>): GroupSendStep {
  return {
    memberId: 'a',
    source: 'reaction',
    status: 'replied',
    triggerSeq: 1,
    publicSeq: 2,
    finalText: '回复',
    error: null,
    ...overrides,
  };
}

describe('部分失败可辨（D5：completed 链里点名失败成员）', () => {
  it('all_passed + 有 failed 成员 ⇒ 点名（计数与名字都在）', () => {
    const notice = partialFailureNotice({
      status: 'completed',
      stopReason: 'all_passed',
      steps: [
        step({ memberId: 'a' }),
        step({ memberId: 'b', status: 'failed', publicSeq: null, error: 'provider boom' }),
      ],
      members,
    });
    expect(notice).toContain('1 名成员失败');
    expect(notice).toContain('乙');
    expect(notice).not.toContain('甲');
  });

  it('round_cap + 有 failed 成员 ⇒ 同样点名（不能只有 round_cap 提示）', () => {
    const notice = partialFailureNotice({
      status: 'completed',
      stopReason: 'round_cap',
      steps: [step({ memberId: 'b', status: 'failed', publicSeq: null })],
      members,
    });
    expect(notice).toContain('乙');
  });

  it('全员成功（没有 failed 步骤）⇒ 不出现提示', () => {
    expect(
      partialFailureNotice({
        status: 'completed',
        stopReason: 'all_passed',
        steps: [step({ memberId: 'a', status: 'passed' }), step({ memberId: 'b' })],
        members,
      }),
    ).toBeNull();
  });

  it('failed 链有自己的真因横幅 ⇒ 这里不重复告警', () => {
    expect(
      partialFailureNotice({
        status: 'failed',
        stopReason: 'failed',
        steps: [step({ memberId: 'b', status: 'failed' })],
        members,
      }),
    ).toBeNull();
  });

  it('失败成员名去重、按 steps 顺序；成员表找不到时退回 id', () => {
    const names = failedMemberNames(
      [
        step({ memberId: 'b', status: 'failed' }),
        step({ memberId: 'b', status: 'failed' }),
        step({ memberId: 'ghost', status: 'failed' }),
      ],
      members,
    );
    expect(names).toEqual(['乙', 'ghost']);
  });
});

// ---------------------------------------------------------------------------
// 群主与发言路由（change `group-smart-routing` 任务 4.3）
// ---------------------------------------------------------------------------

function decision(
  overrides: Partial<GroupRoutingDecision> = {},
): GroupRoutingDecision {
  return {
    triggerSeq: 7,
    ownerMemberId: 'a',
    selectedMemberIds: [],
    fallback: false,
    reason: null,
    model: 'test-model',
    inputTokens: 5,
    outputTokens: 2,
    ...overrides,
  };
}

describe('群主：组设置区显示与徽标', () => {
  it('ownerLabel：有群主显示名字，无群主显示「未设置」', () => {
    // ignore: avoid_print
    console.log('[量] ownerLabel', {
      withOwner: ownerLabel('b', members),
      withoutOwner: ownerLabel(null, members),
      undefinedOwner: ownerLabel(undefined, members),
    });
    expect(ownerLabel('b', members)).toBe(`群主：乙`);
    expect(ownerLabel(null, members)).toBe(`群主：${kOwnerUnsetLabel}`);
    expect(ownerLabel(undefined, members)).toBe(`群主：${kOwnerUnsetLabel}`);
  });

  it('含义说明是一句可显示的中文（发布与审批）', () => {
    expect(kOwnerMeaningText).toContain('只有群主');
    expect(kOwnerMeaningText).toContain('审批提议');
  });

  it('memberCardOwnerBadge：只有群主那张卡为真；文案是可读「群主」', () => {
    // ignore: avoid_print
    console.log('[量] badge', {
      a: memberCardOwnerBadge({ ownerMemberId: 'a', memberId: 'a' }),
      b: memberCardOwnerBadge({ ownerMemberId: 'a', memberId: 'b' }),
      none: memberCardOwnerBadge({ ownerMemberId: null, memberId: 'a' }),
    });
    expect(memberCardOwnerBadge({ ownerMemberId: 'a', memberId: 'a' })).toBe(true);
    expect(memberCardOwnerBadge({ ownerMemberId: 'a', memberId: 'b' })).toBe(false);
    expect(memberCardOwnerBadge({ ownerMemberId: null, memberId: 'a' })).toBe(false);
    expect(kOwnerBadgeText).toBe('群主');
  });
});

describe('群主：链活动指示（路由三态）', () => {
  it('无群主 ⇒ 不显示（即使链里有历史决策）', () => {
    expect(
      routingNotice({
        ownerMemberId: null,
        routingDecisions: [decision({ selectedMemberIds: ['b'] })],
        members,
      }),
    ).toBeNull();
  });

  it('有群主但本链还没有决策 ⇒ 不显示（不假装有结论）', () => {
    expect(
      routingNotice({ ownerMemberId: 'a', routingDecisions: [], members }),
    ).toBeNull();
    expect(
      routingNotice({ ownerMemberId: 'a', routingDecisions: undefined, members }),
    ).toBeNull();
  });

  it('选中子集 ⇒ 「群主路由：乙、丙」；降级 ⇒ 「群主路由：全员（降级）」', () => {
    const notice = routingNotice({
      ownerMemberId: 'a',
      routingDecisions: [decision({ selectedMemberIds: ['b', 'c'] })],
      members,
    });
    const fallback = routingNotice({
      ownerMemberId: 'a',
      routingDecisions: [
        decision({ selectedMemberIds: ['a', 'b', 'c'], fallback: true }),
      ],
      members,
    });
    // ignore: avoid_print
    console.log('[量] 路由指示', { notice, fallback });
    expect(notice).toBe('群主路由：乙、丙');
    expect(fallback).toBe('群主路由：全员（降级）');
  });

  it('选空如实显示「无人需要回应」；未知成员 id 不退化成空串', () => {
    expect(
      routingNotice({
        ownerMemberId: 'a',
        routingDecisions: [decision({ selectedMemberIds: [] })],
        members,
      }),
    ).toBe('群主路由：无人需要回应');
    expect(
      routingNotice({
        ownerMemberId: 'a',
        routingDecisions: [decision({ selectedMemberIds: ['ghost'] })],
        members,
      }),
    ).toBe('群主路由：ghost');
  });

  it('取最近一条决策（后一条覆盖前一条）', () => {
    expect(
      routingNotice({
        ownerMemberId: 'a',
        routingDecisions: [
          decision({ selectedMemberIds: ['b'] }),
          decision({ selectedMemberIds: [], fallback: true }),
        ],
        members,
      }),
    ).toBe('群主路由：全员（降级）');
  });
});

describe('群主：管理入口的禁用与 payload', () => {
  it('链运行中禁用并给可读原因；空闲时可用', () => {
    const running = ownerControls({ chainRunning: true });
    const idle = ownerControls({ chainRunning: false });
    // ignore: avoid_print
    console.log('[量] ownerControls', { running, idle });
    expect(running.setOwnerDisabled).toBe(true);
    expect(running.reason).toContain('链运行中');
    expect(idle.setOwnerDisabled).toBe(false);
    expect(idle.reason).toBeNull();
  });

  it('仅允许设置有效群主', () => {
    expect(ownerUpdateParams('g-1','b')).toEqual({groupId:'g-1',ownerMemberId:'b'});
    expect(() => ownerUpdateParams('g-1','')).toThrow();
  });
});

describe('外部成员（change 任务 9.3/9.4：不画环、外部占位、编辑面板）', () => {
  const externalMember = {
    id: 'm-ext',
    name: '外部',
    template: 'external',
    removedAt: null,
    overrides: null,
    effective: {
      providerKind: 'codex',
      model: 'gpt-6.2-sol',
      thinkingEffort: 'ultra',
    },
  } as unknown as GroupMemberSummary;
  const httpMember = {
    id: 'm-http',
    name: '内置',
    template: 'builtin',
    removedAt: null,
    overrides: null,
    effective: {
      tools: ['read_file'],
      thinkingMode: 'disabled',
      model: 'claude-x',
      maxContextTokens: 200000,
    },
  } as unknown as GroupMemberSummary;

  it('Antigravity members show their actual runtime and private context', () => {
    const member = { ...externalMember, effective: { ...externalMember.effective, providerKind: 'antigravity' } } as GroupMemberSummary;
    expect(memberIsExternal(member)).toBe(true);
    expect(memberEditorMode(member).effectiveText).toContain('provider=antigravity');
    expect(memberEditorMode(member).effectiveText).not.toContain('codex');
  });

  it('memberIsExternal 识别 Codex 并排除 HTTP', () => {
    console.log('[外部成员]', {
      external: memberIsExternal(externalMember),
      http: memberIsExternal(httpMember),
    });
    expect(memberIsExternal(externalMember)).toBe(true);
    expect(memberIsExternal(httpMember)).toBe(false);
  });

  it('group.view 外部占位 → external 状态（不是 empty / 假快照）', () => {
    const state = snapshotStateFromView({
      snapshot: null,
      external: true,
      note: '上下文由 Codex 原生 thread 管理',
    });
    console.log('[外部成员] 快照状态', JSON.stringify(state));
    expect(state.status).toBe('external');
    expect(state.status === 'external' && state.note).toContain('Codex');
    const empty = snapshotStateFromView({ snapshot: null });
    expect(empty.status).toBe('empty');
  });

  it('编辑面板：外部成员恢复工具子集控件，生效结果不声称本产品工具', () => {
    const external = memberEditorMode(externalMember);
    const http = memberEditorMode(httpMember);
    console.log('[外部成员] 编辑模式', { external, http });
    expect(external.showToolsSubset).toBe(true);
    expect(external.effectiveText).toContain('provider=codex');
    expect(external.effectiveText).toContain('模型=gpt-6.2-sol');
    expect(external.effectiveText).toContain('思考=/ultra');
    expect(external.effectiveText).toContain('工具经 MCP 桥暴露');
    expect(http.showToolsSubset).toBe(true);
    expect(http.effectiveText).toBe('');
  });

  it('外部成员的档位下拉含实际生效档位（不丢 ultra），去重保序', () => {
    expect(externalEffortOptions(externalMember, ['low', 'high'])).toEqual([
      'low',
      'high',
      'ultra',
    ]);
    expect(externalEffortOptions(httpMember, ['low'])).toEqual(['low']);
  });
});
