// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { applyAgentEvent } from './events';
import { emptyChatView } from './model';
import { SendProgress } from './SendProgress';
import type { SendTracker, TrackedSend } from './sendTracker';
import {
  formatTurnFailedNotice,
  formatUserError,
  knownProviderOrGatewayError,
  userErrorMessage,
} from './userError';
import type { CoreClient, GroupChainResult, GroupSendStep } from '../protocol';
import { KeepMessage } from '../group/ContextSources';
import { GroupCorrectionNotice } from '../group/GroupCorrectionNotice';

afterEach(cleanup);

describe('userError 统一错误格式化', () => {
  it('剥离前导 JSON-RPC 错误码并保留原始 detail', () => {
    const out = formatUserError(new Error('[-32602] 参数缺失：groupId 必填'));
    expect(out.message).toBe('参数缺失：groupId 必填');
    expect(out.detail).toBe('[-32602] 参数缺失：groupId 必填');
    expect(userErrorMessage('[-32000] 暂时不可用')).toBe('暂时不可用');
  });

  it('映射全部 16 个已知内部错误码（无后缀时给清晰中文，有中文后缀时保留成员/token/路径细节）', () => {
    const codes = [
      'context_source_unavailable',
      'context_content_changed',
      'context_revision_conflict',
      'execution_permission_required',
      'execution_grant_expired',
      'protocol_corrections_exhausted',
      'tool_recovery_blocked',
      'cache_miss_storm_stopped',
      'group_work_runner_incompatible',
      'owner_required',
      'no_speaker',
      'no_trigger',
      'recipient_required',
      'member_busy',
      'work_still_running',
      'template_not_found',
      'busy',
    ];
    for (const code of codes) {
      const bare = formatUserError(`[-32000] ${code}`);
      expect(bare.message).not.toContain(code);
      expect(bare.message).not.toContain('[-32000]');
      expect(bare.message.length).toBeGreaterThan(3);
      expect(bare.detail).toBe(`[-32000] ${code}`);

      const withDetail = formatUserError(`[-32602] ${code}: 成员「开发编码员」超出 1200 tokens（path/a.ts）`);
      expect(withDetail.message).toBe('成员「开发编码员」超出 1200 tokens（path/a.ts）');
      expect(withDetail.message).not.toContain(code);
      expect(withDetail.message).not.toContain('[-32602]');
    }
  });

  it('将 Codex / Antigravity 外部执行器协议错误归口为清晰中文说明', () => {
    for (const raw of [
      '[-32000] Codex thread/resume rejected (code=-32602): missing thread',
      'Codex turn failed：remote transport reset',
      'Antigravity session/load (-32002): session not found',
    ]) {
      const formatted = formatUserError(raw);
      expect(formatted.message).toBe('外部执行器处理失败，请重试或在成员视图查看详情');
      expect(formatted.detail).toBe(raw);
    }
  });

  it('已是清晰中文的错误原样返回；空值回退默认文案', () => {
    expect(userErrorMessage('网络已断开，请稍后重试')).toBe('网络已断开，请稍后重试');
    expect(userErrorMessage('')).toBe('操作失败，请稍后重试');
    expect(userErrorMessage('[-32000]   ', '自定义兜底')).toBe('自定义兜底');
  });

  it('knownProviderOrGatewayError 识别全部 8 个封闭分类码、供应商/模型归属与历史 HTTP 状态', () => {
    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_billing_exhausted',
        provider: 'magpie',
        model: 'deepseek/deepseek-flash',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402），请充值或切换模型后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_billing_exhausted',
      }),
    ).toBe('模型供应商余额或额度不足（HTTP 402），请充值或切换模型后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_auth_failed',
        provider: 'anthropic',
      }),
    ).toBe('供应商「anthropic」鉴权失败（HTTP 401），请检查 API Key 或登录状态后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_permission_denied',
        model: 'claude-opus-4-6',
      }),
    ).toBe('模型「claude-opus-4-6」拒绝访问或无当前模型权限（HTTP 403），请检查账户权限或切换模型');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_rate_limited',
        provider: 'openai',
        model: 'gpt-4o',
      }),
    ).toBe('供应商「openai」（gpt-4o）触发限流或配额受限（HTTP 429），请稍后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_upstream_error',
        provider: 'magpie',
        model: 'deepseek/deepseek-flash',
        error: 'provider_upstream_error: Provider upstream service error (HTTP 503, end=http_error)',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）服务暂时不可用（HTTP 503），请稍后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'provider_upstream_error',
        provider: 'magpie',
        model: 'deepseek/deepseek-flash',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）服务暂时不可用（上游服务异常），请稍后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'gateway_timeout',
        provider: 'magpie',
        model: 'deepseek/deepseek-flash',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）响应超时，请稍后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'gateway_transport_error',
        provider: 'magpie',
      }),
    ).toBe('供应商「magpie」网络连接中断，请检查网络或代理设置后重试');

    expect(
      knownProviderOrGatewayError({
        reasonCode: 'context_length_exceeded',
        provider: 'magpie',
        model: 'deepseek/deepseek-flash',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）输入上下文超出模型长度限制，请精简内容或清理上下文后重试');

    // 从 error 中的 [provider / model] 前缀和历史 HTTP 401/402/403/429/500/502/503/504 提取
    expect(
      knownProviderOrGatewayError({
        error: '[-32000] [magpie / deepseek/deepseek-flash] gateway code=-1 stop=: provider_billing_exhausted: Provider account balance or quota exhausted (HTTP 402, content-type=application/json, end=http_error)',
      }),
    ).toBe('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402），请充值或切换模型后重试');

    expect(knownProviderOrGatewayError({ error: 'API returned HTTP 401' })).toContain('鉴权失败（HTTP 401）');
    expect(knownProviderOrGatewayError({ error: 'API returned HTTP 402' })).toContain('余额或额度不足（HTTP 402）');
    expect(knownProviderOrGatewayError({ error: 'API returned HTTP 403' })).toContain('拒绝访问或无当前模型权限（HTTP 403）');
    expect(knownProviderOrGatewayError({ error: 'API returned HTTP 429' })).toContain('触发限流或配额受限（HTTP 429）');
    for (const status of ['500', '502', '503', '504']) {
      expect(knownProviderOrGatewayError({ error: `API returned HTTP ${status}` })).toContain(`HTTP ${status}`);
    }

    // 未知错误与 HTTP 400 返回 null，绝不泄露原始诊断
    expect(knownProviderOrGatewayError({ error: 'group_host_ended' })).toBeNull();
    expect(knownProviderOrGatewayError({ error: 'HTTP 400 PRIVATE' })).toBeNull();
    expect(knownProviderOrGatewayError({ error: 'secret internal panic' })).toBeNull();
    expect(knownProviderOrGatewayError({ reasonCode: 'tool_recovery_blocked', error: 'HTTP 402' })).toBeNull();
  });

  it('formatUserError 自动将已知供应商/网关错误归口为中文并保留 detail', () => {
    const raw = '[-32000] [magpie / deepseek/deepseek-flash] provider_billing_exhausted: Provider account balance or quota exhausted (HTTP 402, content-type=application/json, end=http_error)';
    const formatted = formatUserError(raw);
    expect(formatted.message).toBe(
      '供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402），请充值或切换模型后重试',
    );
    expect(formatted.detail).toBe(raw);
  });
});

describe('展示层接入与原始串守卫', () => {
  it('SendProgress：保留原始 step.error === send.error 去重，同时展示层格式化错误码', () => {
    const tracker = { retry: vi.fn(), cancelUnsent: vi.fn(), query: vi.fn() } as unknown as SendTracker;
    const rawError = '[-32602] member_busy: 成员「编码员」正在回复';
    const send: TrackedSend = {
      clientSendId: 'cs-1',
      method: 'agent.send',
      sessionId: 's-1',
      params: { text: '你好' },
      phase: 'failed',
      error: rawError,
    };
    render(
      <SendProgress
        tracker={tracker}
        sends={[send]}
        online
        messageSeqs={new Set()}
      />,
    );
    const text = screen.getByTestId('send-progress').textContent ?? '';
    expect(text).toContain('成员「编码员」正在回复');
    expect(text).not.toContain('[-32602]');
    expect(text).not.toContain('member_busy');

    cleanup();
    // 群聊原始去重守卫：step.error 与 send.error 原始相等时仍正确隐藏重复发送条。
    const groupSend: TrackedSend = {
      clientSendId: 'cs-2',
      method: 'group.send',
      sessionId: 'g-1',
      params: { text: '测试' },
      phase: 'failed',
      error: rawError,
    };
    const chain: GroupChainResult = {
      groupId: 'g-1',
      sessionId: 'g-1',
      status: 'failed',
      triggerSeq: 1,
      rounds: 1,
      stopReason: null,
      steps: [
        {
          memberId: 'm-1',
          source: 'speaker',
          status: 'failed',
          triggerSeq: 1,
          publicSeq: null,
          clientSendId: 'cs-2',
          error: rawError,
        },
      ],
    };
    const { container } = render(
      <SendProgress
        tracker={tracker}
        sends={[groupSend]}
        online
        messageSeqs={new Set()}
        chain={chain}
      />,
    );
    expect(container.textContent).toBe('');
  });

  it('ContextSources：保留 context_retention_budget 原始分支，普通错误剥离 [-32602]', async () => {
    const budgetErr = Object.assign(new Error('[-32000] context_retention_budget: 超出预算'), {
      data: { excessTokens: 420, releasableMessageIds: ['m-old'] },
    });
    const request = vi
      .fn()
      .mockResolvedValueOnce({
        messageId: 'm-1',
        memberId: 'mem-1',
        seq: 3,
        author: '用户',
        text: '保留这条',
        retained: false,
        version: 1,
        contentVersion: 'v1',
        valid: true,
      })
      .mockRejectedValueOnce(budgetErr);
    render(
      <KeepMessage
        client={{ request } as unknown as CoreClient}
        sessionId="g-1"
        memberId="mem-1"
        messageId="m-1"
        members={[{ id: 'mem-1', name: '编码员', template: 'general', removedAt: null, overrides: null, effective: null }]}
        onClose={() => {}}
      />,
    );
    await screen.findByText('保留这条');
    fireEvent.click(screen.getByRole('button', { name: '保留' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('超出 420 tokens');
    expect(alert.textContent).not.toContain('[-32000]');
  });

  it('GroupCorrectionNotice：群主路由同步不暴露 group_route，且 <details> 保留原始 step.error', () => {
    const step: GroupSendStep = {
      memberId: 'm-owner',
      source: 'speaker',
      status: 'failed',
      triggerSeq: 1,
      publicSeq: null,
      error: '群主工具同步失败：[-32000] group_route schema mismatch',
    };
    render(
      <GroupCorrectionNotice
        step={step}
        member={{ id: 'm-owner', name: '群主', template: 'general', removedAt: null, overrides: null, effective: null }}
        groupId="g-1"
        offline={false}
        client={{} as CoreClient}
        refresh={() => {}}
        memberView
      />,
    );
    const statusText = screen.getByRole('status').textContent ?? '';
    expect(statusText).toContain('群主路由同步失败');
    expect(statusText).not.toContain('group_route');
    fireEvent.click(screen.getByText('查看诊断'));
    expect(document.querySelector('details')?.textContent).toContain(step.error);
  });

  it('external.phase="recovered" 瞬态恢复点展示并在首个文本/结束事件到达时自动清除', () => {
    const recoveredLabel = '原外部会话已失效，已新建会话并补喂近期可见记录';
    const v1 = applyAgentEvent(emptyChatView, {
      type: 'external.phase',
      data: { phase: 'recovered', label: recoveredLabel },
    });
    expect(v1.streamingPhase).toBe(recoveredLabel);

    const v2 = applyAgentEvent(v1, {
      type: 'assistant.chunk',
      data: { text: '已恢复衔接' },
    });
    expect(v2.streamingPhase).toBeUndefined();
    expect(v2.streamingText).toBe('已恢复衔接');
  });

  it('formatTurnFailedNotice 在配对移动端消费 reasonCode/provider/model 且不退化为空文本或泄露原始 error', () => {
    const mobileBilling = formatTurnFailedNotice(
      { reasonCode: 'provider_billing_exhausted', provider: 'deepseek', model: 'deepseek-chat', retryable: false },
      true,
    );
    expect(mobileBilling).toContain('整轮失败：');
    expect(mobileBilling).toContain('deepseek');
    expect(mobileBilling).toContain('deepseek-chat');
    expect(mobileBilling).toContain('402');

    const mobileUnknown = formatTurnFailedNotice(
      { error: 'PRIVATE RAW HOST TRACE', reasonCode: 'member_failed' },
      true,
    );
    expect(mobileUnknown).toBe('整轮失败：本次回复未完成，请稍后重试');
    expect(mobileUnknown).not.toContain('PRIVATE RAW HOST TRACE');

    const desktopUnknown = formatTurnFailedNotice(
      { error: '' },
      false,
    );
    expect(desktopUnknown).toBe('整轮失败：(没有错误文本)');
  });
});
