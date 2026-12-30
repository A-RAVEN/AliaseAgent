// @vitest-environment jsdom
// 群聊过程行实时进度与本机跳过出口（change `improve-member-retry-visibility-and-skip` 阶段 O2）。
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient, RunningStep } from '../protocol';
import type { ProcessRow } from './activity';
import { mergeRunningSteps, orphanRunningSteps, readRunningStep, reconcileRunningSteps, runningStepsOfSend } from './activity';
import { GroupProcessRow, GroupRunningStepsBar } from './GroupProcessRow';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

function rowOf(clientSendId = 'send-1', calls: ProcessRow['calls'] = []): ProcessRow {
  return { kind: 'process', key: 'process:' + clientSendId, clientSendId, position: 1, calls, events: [] };
}

function executingCall(memberId: string): ProcessRow['calls'][number] {
  return {
    id: 'call-1', clientSendId: 'send-1', memberId, runId: 'run-1',
    toolName: 'read_file', afterSeq: 1, order: 1, status: 'executing',
  };
}

function stepOf(overrides: Partial<RunningStep> = {}): RunningStep {
  return {
    groupId: 'g-1', clientSendId: 'send-1', stepId: 's-1', attemptId: 'a-1',
    memberId: 'm-1', memberName: '甲', startedAt: 1_000_000,
    correctionsUsed: 0, gatewayAttempts: 0, lastCorrectionReason: null, canSkip: true,
    ...overrides,
  };
}

function renderRow(options: {
  runningSteps?: RunningStep[];
  remote?: boolean;
  client?: CoreClient;
  calls?: ProcessRow['calls'];
} = {}) {
  const client = options.client ?? ({ request: vi.fn(async () => ({})) } as unknown as CoreClient);
  const view = render(<ul>
    <GroupProcessRow row={rowOf('send-1', options.calls ?? [])} groupId="g-1" client={client} reading={{}}
      memberName={(id) => ({ 'm-1': '甲', 'm-2': '乙' }[id] ?? id)} runningSteps={options.runningSteps} remote={options.remote} />
  </ul>);
  return { client, view };
}

it('无工具调用时过程行照常挂载，主行显示纠正次数与耗时，点击只发一次 group.step.skip 且按钮禁用', async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_020_000);
  const request = vi.fn(async () => ({ ok: true, skipped: true, stepId: 's-1', attemptId: 'a-1', memberId: 'm-1' }));
  const { client } = renderRow({
    client: { request } as unknown as CoreClient,
    runningSteps: [stepOf({ startedAt: 1_000_000, correctionsUsed: 2, gatewayAttempts: 3, lastCorrectionReason: '成员未按约定提交本轮回复' })],
  });
  expect(screen.getByTestId('group-process')).toBeTruthy();
  const progress = screen.getByTestId('group-process-progress').textContent ?? '';
  expect(progress).toContain('自动纠正第 2 次');
  expect(progress).toContain('已耗时 20s');
  expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理');

  const skip = screen.getByTestId('group-skip-step') as HTMLButtonElement;
  expect(skip.textContent).toBe('跳过该成员');
  await act(async () => {
    fireEvent.click(skip);
    await Promise.resolve();
    await Promise.resolve();
  });
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-1', attemptId: 'a-1' });
  expect(client).toBeTruthy();
  expect(skip.disabled).toBe(true);
  await act(async () => { fireEvent.click(skip); });
  expect(request).toHaveBeenCalledTimes(1);
});

it('展开按钮与跳过按钮是外层容器的兄弟按钮，绝不嵌套 button', () => {
  const { view } = renderRow({ runningSteps: [stepOf()] });
  expect(view.container.querySelectorAll('button button')).toHaveLength(0);
  const skip = screen.getByTestId('group-skip-step');
  const toggle = screen.getByRole('button', { name: /查看过程/ });
  expect(skip.parentElement).toBe(toggle.parentElement);
  expect(skip.parentElement?.tagName).toBe('DIV');
});

it('配对移动端不渲染跳过按钮（canSkip 为 false 或 remote 视图都不给死按钮）', () => {
  renderRow({ runningSteps: [stepOf()], remote: true });
  expect(screen.queryByTestId('group-skip-step')).toBeNull();
  expect(screen.queryByRole('button', { name: '跳过该成员' })).toBeNull();
  cleanup();
  renderRow({ runningSteps: [stepOf({ canSkip: false })] });
  expect(screen.queryByTestId('group-skip-step')).toBeNull();
});

it('仅活跃期间启一秒计时器，空闲与卸载立即清理', () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_005_000);
  expect(vi.getTimerCount()).toBe(0);
  const { view } = renderRow({ runningSteps: [stepOf({ startedAt: 1_000_000, correctionsUsed: 1 })] });
  expect(vi.getTimerCount()).toBe(1);
  act(() => { vi.advanceTimersByTime(1000); });
  expect(screen.getByTestId('group-process-progress').textContent).toContain('已耗时 6s');
  view.rerender(<ul>
    <GroupProcessRow row={rowOf()} groupId="g-1" client={{ request: vi.fn(async () => ({})) } as unknown as CoreClient}
      reading={{}} memberName={(id) => id} runningSteps={[]} />
  </ul>);
  expect(vi.getTimerCount()).toBe(0);
  view.unmount();
  expect(vi.getTimerCount()).toBe(0);
});

it('时钟回拨时耗时钳到 0 秒，不显示负数', () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000_000);
  renderRow({ runningSteps: [stepOf({ startedAt: 1_009_000, correctionsUsed: 1 })] });
  const progress = screen.getByTestId('group-process-progress').textContent ?? '';
  expect(progress).toContain('已耗时 0s');
  expect(progress).not.toContain('-');
});

it('展开详情按并发成员逐行展示请求数、纠正数、耗时、脱敏原因与各自跳过入口', async () => {
  const start = Date.now();
  const request = vi.fn(async (method: string) => method === 'group.task.get'
    ? { groupId: 'g-1', clientSendId: 'send-1', nextCursor: null, workEvents: [], toolSummaries: [], steps: [], publicMessages: [], routingDecisions: [] }
    : { ok: true });
  renderRow({
    client: { request } as unknown as CoreClient,
    runningSteps: [
      stepOf({ stepId: 's-1', attemptId: 'a-1', memberId: 'm-1', memberName: '甲', startedAt: start - 15_000, correctionsUsed: 2, gatewayAttempts: 3, lastCorrectionReason: '成员未按约定提交本轮回复' }),
      stepOf({ stepId: 's-2', attemptId: 'a-2', memberId: 'm-2', memberName: '乙', startedAt: start, correctionsUsed: 0, gatewayAttempts: 1 }),
    ],
  });
  fireEvent.click(screen.getByRole('button', { name: /查看过程/ }));
  const rows = await screen.findAllByTestId(/^group-skip-step-s-/);
  expect(rows).toHaveLength(2);
  const list = screen.getByTestId('group-running-steps');
  expect(list.textContent).toContain('甲 · 请求 3 次 · 纠正 2 次 · 已耗时');
  expect(list.textContent).toContain('成员未按约定提交本轮回复');
  expect(list.textContent).toContain('乙 · 请求 1 次 · 纠正 0 次 · 已耗时 0s');
});

it('展开详情的终态步骤把 user_skipped 清晰显示为「已由用户跳过」', async () => {
  const request = vi.fn(async (method: string) => method === 'group.task.get'
    ? {
      groupId: 'g-1', clientSendId: 'send-1', nextCursor: null, workEvents: [], toolSummaries: [], publicMessages: [], routingDecisions: [],
      steps: [{
        memberId: 'm-1', source: 'reaction', status: 'cancelled', triggerSeq: 1, publicSeq: null,
        stepId: 's-1', attemptId: 'a-1', reasonCode: 'user_skipped', correctionsUsed: 2,
      }],
    }
    : { ok: true });
  renderRow({ client: { request } as unknown as CoreClient });
  fireEvent.click(screen.getByRole('button', { name: /查看过程/ }));
  expect((await screen.findByText(/已由用户跳过/)).textContent).toContain('甲 · 已由用户跳过');
});

it('无 clientSendId 的活跃步由兜底状态条展示，本机可跳过、移动端隐藏按钮', async () => {
  const request = vi.fn(async () => ({ ok: true }));
  const step = stepOf({ clientSendId: null, correctionsUsed: 1, startedAt: Date.now() - 3000 });
  const view = render(<GroupRunningStepsBar steps={[step]} groupId="g-1"
    client={{ request } as unknown as CoreClient} memberName={(id) => id} />);
  expect(screen.getByTestId('group-running-steps-bar').textContent).toContain('自动纠正第 1 次');
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '跳过该成员' })); });
  expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-1', attemptId: 'a-1' });
  view.rerender(<GroupRunningStepsBar steps={[step]} groupId="g-1"
    client={{ request } as unknown as CoreClient} memberName={(id) => id} remote />);
  expect(screen.queryByRole('button', { name: '跳过该成员' })).toBeNull();
});

it('主行显示正在执行工具的成员及其自身进度，点击跳过的是同一成员（A 排首也不串）', async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_020_000);
  const request = vi.fn(async () => ({ ok: true, skipped: true, stepId: 's-b', attemptId: 'a-b', memberId: 'm-2' }));
  // A 排首位、已耗时 15 秒且纠正 2 次；B 运行 1 秒、无纠正、正在执行工具。
  renderRow({
    client: { request } as unknown as CoreClient,
    calls: [executingCall('m-2')],
    runningSteps: [
      stepOf({ stepId: 's-a', attemptId: 'a-a', memberId: 'm-1', memberName: '甲', startedAt: 1_005_000, correctionsUsed: 2, gatewayAttempts: 3 }),
      stepOf({ stepId: 's-b', attemptId: 'a-b', memberId: 'm-2', memberName: '乙', startedAt: 1_019_000, correctionsUsed: 0, gatewayAttempts: 1 }),
    ],
  });
  const process = screen.getByTestId('group-process').textContent ?? '';
  expect(process).toContain('乙 正在处理');
  // 主行计数取 B 自己的（0 次纠正、1 秒），不借用 A 的 2 次/15 秒。
  expect(process).not.toContain('自动纠正第 2 次');
  expect(process).not.toContain('已耗时 15s');
  const skip = screen.getByTestId('group-skip-step');
  expect(skip.getAttribute('title')).toContain('乙');
  await act(async () => { fireEvent.click(skip); await Promise.resolve(); await Promise.resolve(); });
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-b', attemptId: 'a-b' });
});

it('A/B 顺序互换时仍然主行与跳过目标指向正在执行工具的同一成员', async () => {
  const request = vi.fn(async () => ({}));
  renderRow({
    client: { request } as unknown as CoreClient,
    calls: [executingCall('m-2')],
    runningSteps: [
      stepOf({ stepId: 's-b', attemptId: 'a-b', memberId: 'm-2', memberName: '乙', startedAt: Date.now() - 1000, correctionsUsed: 0 }),
      stepOf({ stepId: 's-a', attemptId: 'a-a', memberId: 'm-1', memberName: '甲', startedAt: Date.now() - 15_000, correctionsUsed: 2 }),
    ],
  });
  expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理');
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); await Promise.resolve(); await Promise.resolve(); });
  expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-b', attemptId: 'a-b' });
});

it('后台工具无对应活跃步时不借用其他成员的跳过按钮与计数', () => {
  renderRow({
    calls: [executingCall('m-2')],
    runningSteps: [
      stepOf({ stepId: 's-a', attemptId: 'a-a', memberId: 'm-1', memberName: '甲', startedAt: Date.now() - 15_000, correctionsUsed: 2 }),
    ],
  });
  const process = screen.getByTestId('group-process').textContent ?? '';
  expect(process).toContain('乙 正在处理');
  expect(process).not.toContain('自动纠正第 2 次');
  expect(screen.queryByTestId('group-skip-step')).toBeNull();
});

it('主行与展开详情的跳过入口指向同一步', async () => {
  const request = vi.fn(async () => ({}));
  renderRow({
    client: { request } as unknown as CoreClient,
    calls: [executingCall('m-2')],
    runningSteps: [
      stepOf({ stepId: 's-a', attemptId: 'a-a', memberId: 'm-1', memberName: '甲' }),
      stepOf({ stepId: 's-b', attemptId: 'a-b', memberId: 'm-2', memberName: '乙' }),
    ],
  });
  fireEvent.click(screen.getByRole('button', { name: /查看过程/ }));
  const detail = await screen.findByTestId('group-skip-step-s-b');
  expect(screen.getByTestId('group-skip-step').getAttribute('title')).toContain('乙');
  await act(async () => { fireEvent.click(detail); await Promise.resolve(); await Promise.resolve(); });
  expect(request).toHaveBeenCalledWith('group.step.skip', { groupId: 'g-1', stepId: 's-b', attemptId: 'a-b' });
});

it('runningSteps 解析丢弃缺字段记录，乱序旧事件不回退计数与开始时间', () => {
  expect(readRunningStep(null)).toBeNull();
  expect(readRunningStep({ memberId: 'm' })).toBeNull();
  expect(readRunningStep({ stepId: 's', memberId: 'm', startedAt: 10, canSkip: 'yes' })?.canSkip).toBe(false);
  const fresh = stepOf({ startedAt: 2000, correctionsUsed: 2, gatewayAttempts: 3, lastCorrectionReason: '成员未按约定提交本轮回复' });
  const stale = stepOf({ startedAt: 1000, correctionsUsed: 1, gatewayAttempts: 2, lastCorrectionReason: null });
  const merged = mergeRunningSteps([fresh], [stale]);
  expect(merged).toHaveLength(1);
  expect(merged[0].correctionsUsed).toBe(2);
  expect(merged[0].gatewayAttempts).toBe(3);
  expect(merged[0].startedAt).toBe(1000);
  expect(merged[0].lastCorrectionReason).toBe('成员未按约定提交本轮回复');
  expect(runningStepsOfSend(merged, 'send-1')).toHaveLength(1);
  expect(runningStepsOfSend(merged, 'send-2')).toHaveLength(0);
  expect(orphanRunningSteps(merged, new Set(['send-1']))).toHaveLength(0);
  expect(orphanRunningSteps(merged, new Set())).toHaveLength(1);
});

it('旧原因不覆盖新原因，旧尝试不覆盖同 step 的新尝试', () => {
  const newer = stepOf({ stepId: 's', attemptId: 'a-2', startedAt: 5000, correctionsUsed: 0, gatewayAttempts: 1, lastCorrectionReason: '成员未按约定提交本轮回复' });
  const olderSameAttempt = stepOf({ stepId: 's', attemptId: 'a-2', startedAt: 4000, correctionsUsed: 0, gatewayAttempts: 1, lastCorrectionReason: '旧原因' });
  // 计数相同以较新的观测（后到）为准；但本用例先放新再放旧，旧原因不得覆盖新原因。
  const merged = mergeRunningSteps([newer], [olderSameAttempt]);
  expect(merged[0].lastCorrectionReason).toBe('成员未按约定提交本轮回复');
  const oldAttempt = stepOf({ stepId: 's', attemptId: 'a-1', startedAt: 1000, correctionsUsed: 3, gatewayAttempts: 4 });
  const afterRetry = mergeRunningSteps([newer], [oldAttempt]);
  expect(afterRetry[0].attemptId).toBe('a-2');
  expect(afterRetry[0].correctionsUsed).toBe(0);
  // 新尝试（startedAt 更新）可以替换旧尝试。
  const retried = mergeRunningSteps([olderSameAttempt], [newer]);
  expect(retried[0].attemptId).toBe('a-2');
});

it('快照协调只移除已确认结束的步，旧/空快照不抹掉请求期间的新进度', () => {
  const a = stepOf({ stepId: 's-a', attemptId: 'a-a', memberId: 'm-1', memberName: '甲', correctionsUsed: 1 });
  const bOld = stepOf({ stepId: 's-b', attemptId: 'a-b', memberId: 'm-2', memberName: '乙', correctionsUsed: 1 });
  const bNew = stepOf({ stepId: 's-b', attemptId: 'a-b', memberId: 'm-2', memberName: '乙', correctionsUsed: 2 });
  // 快照（B=1）迟于 B=2 到达：计数不回退，A 已不在快照且未被新事件更新 → 移除。
  const reconciled = reconcileRunningSteps([bOld], [a, bNew], new Set(['s-b']));
  expect(reconciled.map((s) => s.stepId)).toEqual(['s-b']);
  expect(reconciled[0].correctionsUsed).toBe(2);
  // 空快照但 B 在请求期间更新过：保留 B。
  expect(reconcileRunningSteps([], [bNew], new Set(['s-b']))).toHaveLength(1);
  // 空快照且 B 未在请求期间更新：确认结束，清除。
  expect(reconcileRunningSteps([], [bNew], new Set())).toHaveLength(0);
});
