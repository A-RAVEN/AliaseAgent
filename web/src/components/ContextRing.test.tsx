// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { ContextRing, UsageDetails } from './ContextRing';
import { formatCompactionLastError, snapshotStateFromView } from '../group/model';

afterEach(cleanup);
it('图片只计入对话一次，预留和网关回报不挤占环', () => {
  render(<ContextRing breakdown={{ rawTokens:1624, level1Tokens:0, level2Tokens:0,
    conversationTokens:1624, fixedOverheadTokens:300, usedTokens:1924, windowTokens:8192,
    estimatedInputTokens:2024, calibrationTokens:100, calibrationSource:"messages.tool.v1", reservedOutputTokens:4096,
    actualInputTokens:2120, source:'messages.split.v1' }} />);
  expect(screen.getByText('100（工具续轮）')).toBeTruthy();
  expect(screen.getByTestId('ring-total').textContent).toContain('1624 / 窗口 8192');
  expect(screen.getByTestId('ring-slice').getAttribute('data-tokens')).toBe('1624');
  for (const number of ['1924','2024','2120','4096']) expect(screen.getByText(new RegExp(number))).toBeTruthy();
});
it('缺测或重启时不借用旧回报或拼造上下文', () => {
  const { rerender } = render(<UsageDetails detail={{usedTokens:16}} />);
  expect(screen.getByText('未知（旧版快照）')).toBeTruthy();
  rerender(<UsageDetails detail={{usedTokens:20, reason:'unverified_split', actualInputTokens:null}} />);
  expect(screen.getByText('未知（缓存口径未验证）')).toBeTruthy();
  const lastUsage = { usedTokens:40, attemptId:'a', uploadedAt:1, reason:'interrupted' };
  rerender(<UsageDetails detail={lastUsage} />);
  expect(screen.getByText('未知（请求中断）')).toBeTruthy();
  expect(snapshotStateFromView({snapshot:null,lastUsage})).toMatchObject({ status:'empty', snapshot:null,lastUsage });
  expect(snapshotStateFromView({snapshot:null,lastUsage,external:true}).status).toBe('external');
});
it('识别 messages.exclusive_proven.v1 为含缓存分项并展示缓存命中率、缓存异常与压缩失败状态', () => {
  render(
    <UsageDetails
      detail={{
        usedTokens: 12000,
        actualInputTokens: 222392,
        source: 'messages.exclusive_proven.v1',
        reason: 'confirmed',
        cacheMetrics: {
          uncachedInputTokens: 184,
          cacheReadInputTokens: 222208,
          cacheCreationInputTokens: 0,
          cacheHitRatio: 222208 / 222392,
        },
        cacheAnomaly: {
          kind: 'low_cache_hit_streak',
          consecutiveLowHit: 3,
          stopped: false,
        },
      }}
    />,
  );
  expect(screen.getByText('222392（含缓存分项）')).toBeTruthy();
  expect(screen.getByTestId('usage-cache-hit').textContent).toContain('99.9%');
  expect(screen.getByTestId('usage-cache-anomaly').textContent).toContain('连续低命中（3 次）');

  const viewState = snapshotStateFromView({
    snapshot: null,
    compactionLastError: {
      attemptId: 'att-1',
      purpose: 'l1',
      outcome: 'unsafe_tag',
      reason: 'invalid_summary_speaker',
      firstMarkerKind: 'empty_action',
      finishedAt: 12345,
    },
  });
  expect(viewState.compactionLastError?.outcome).toBe('unsafe_tag');
  expect(viewState.compactionLastError?.firstMarkerKind).toBe('empty_action');
  expect(formatCompactionLastError(viewState.compactionLastError!)).toContain('unsafe_tag（invalid_summary_speaker） · empty_action');
  // publishError after outcome='validated' MUST display the publish failure reason, NOT 'validated'!
  const pubErr = formatCompactionLastError({
    attemptId: 'att-2',
    purpose: 'l1',
    status: 'completed',
    outcome: 'validated',
    reason: '摘要覆盖范围已变更',
  });
  expect(pubErr).toContain('摘要覆盖范围已变更');
  expect(pubErr).not.toContain('validated');
});
