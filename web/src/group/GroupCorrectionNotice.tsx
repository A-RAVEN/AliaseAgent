import { useRef, useState } from 'react';
import { isKnownProviderOrGatewayReasonCode, knownProviderOrGatewayError } from '../chat/userError';
import type { CoreClient, GroupMemberSummary, GroupSendStep } from '../protocol';

const correctionReasons = new Map<string, string>([
  ['missing_group_route', '群主没有提交路由决定'],
  ['missing_group_react', '成员没有提交发言或沉默的决定'],
  ['本轮未调用交卷工具。', '本轮没有调用交卷工具'],
  ['invalid_group_react', '成员提交的发言或沉默决定格式无效'],
  ['图片引用无效或不属于本成员', '提交的图片引用无效或不属于该成员'],
  ['本轮必须使用 group_route 交卷', '群主使用了错误的交卷工具'],
  ['本轮是群主合并轮：请用 group_route 交卷（group_react 不适用）。', '群主使用了错误的交卷工具'],
  ['本轮必须使用 group_react 交卷', '成员使用了错误的交卷工具'],
  ['本轮是反应轮：请用 group_react 交卷（group_route 只用于群主合并轮）。', '成员使用了错误的交卷工具'],
  ['只有群主可以调用 group_route：请用 group_react 交卷。', '成员使用了错误的交卷工具'],
  ['pass 必须是布尔（true = 本轮沉默，false = 本轮发言）', '提交的沉默标记格式无效'],
  ['pass 必须是布尔值', '提交的沉默标记格式无效'],
  ['message 必须是字符串（pass=false 时是唯一公开内容）', '提交的发言正文格式无效'],
  ['pass=false 时 message 必须是字符串', '提交的发言正文格式无效'],
  ['members 必须是字符串数组', '群主提交的成员名单格式无效'],
  ['members 里出现了非字符串项', '群主提交的成员名单格式无效'],
  ['members 里出现了空名字', '群主提交的成员名单里有空名字'],
  ['input 必须是对象 {"pass": boolean, "message": string, "members": [显示名, ...]}', '群主提交的路由决定格式无效'],
]);

function publicCorrectionReason(error: GroupSendStep['error']) {
  // The gateway includes a code prefix. MCP may append a private roster and
  // a retry instruction. Only fixed descriptions may reach the shared view.
  const reason = (error ?? '').replace(/^invalid_group_(?:route|react)：/, '')
    .split(/；名单：|；修正后重新调用 group_react。/, 1)[0];
  if (reason.startsWith('未知成员名「')) return '群主点名的成员不在当前名单中';
  if (/^本轮调用了 \d+ 次，必须恰好一次$/.test(reason)) return '群主在同一次回复中重复提交了路由决定';
  return correctionReasons.get(reason) ?? '成员未提交有效的回复或决定';
}

const stepStatus: Record<GroupSendStep['status'], string> = {
  replied: '已回复',
  passed: '已跳过',
  forced_pass: '已跳过',
  forced_empty: '已跳过',
  empty: '未回复',
  failed: '失败',
  cancelled: '已结束',
};

export function GroupCorrectionNotice({ step, member, groupId, client, offline, refresh, memberView = false, remote = false, openMember }: {
  step: GroupSendStep;
  member?: GroupMemberSummary;
  groupId: string;
  client: CoreClient;
  offline: boolean;
  refresh: () => Promise<boolean> | void;
  memberView?: boolean;
  remote?: boolean;
  openMember?: (trigger: HTMLElement) => void;
}) {
  const busy = useRef(false);
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState('');
  const resolved = step.resolution;
  // 终态「已由用户跳过」（change `improve-member-retry-visibility-and-skip` 阶段 O2）：
  // 优先判定并与 `correction` / `needsDetail` 彻底解耦 —— 即使带 `correctionsUsed`
  // （跳过前的重试次数）也不得误报为自动纠正故障暂停。
  const userSkipped = step.reasonCode === 'user_skipped';
  const providerFailureCode = isKnownProviderOrGatewayReasonCode(step.reasonCode);
  const correction = !userSkipped && !providerFailureCode && (step.reasonCode === 'protocol_corrections_exhausted' ||
    step.correctionsUsed !== undefined || step.canRetry || step.canEnd || resolved !== undefined);
  const blocked = step.reasonCode === 'tool_recovery_blocked' && step.status === 'failed';
  const noticeFailure = !blocked && !correction && step.status === 'failed' && step.source === 'job-settled';
  const ownerFailure = !correction && step.status === 'failed' && step.error?.includes('群主工具同步失败');
  const knownFailure = !userSkipped && !blocked && !correction && step.status === 'failed'
    ? knownProviderOrGatewayError({
      reasonCode: step.reasonCode,
      provider: step.provider,
      model: step.model,
      error: remote ? undefined : step.error,
    })
    : null;
  const summary = userSkipped ? '已由用户跳过'
    : blocked ? '操作受阻'
    : noticeFailure ? '后台命令结果回报失败'
    : ownerFailure ? '群主路由同步' + (step.error?.includes('超时') ? '超时' : '失败')
    : resolved === 'ended' ? '本次纠正已结束'
    : resolved === 'expired' ? '本次已结束，可重新点名'
    : resolved === 'retrying' ? '正在重试此步骤'
    : correction && step.status === 'failed' ? '自动纠正已暂停' : stepStatus[step.status];

  const actionable = !userSkipped && Boolean(step.stepId && step.attemptId && !resolved);
  const mayRetry = actionable && step.canRetry;
  const mayEnd = actionable && step.canEnd;
  const needsDetail = !userSkipped && (correction || step.status === 'failed');
  const reason = blocked ? '多次尝试仍无法完成，未能给出答复。可查看过程后重新提问。'
    : correction ? publicCorrectionReason(step.error)
    : noticeFailure ? (knownFailure ?? '命令已结束，未能补充汇报结果')
    : ownerFailure ? '群主暂时无法安排发言'
    : knownFailure ?? '成员未能完成本次回复';

  async function act(method: 'group.step.retry' | 'group.step.end') {
    if (busy.current || offline || !step.stepId || !step.attemptId) return;
    busy.current = true;
    setPending(true);
    setProblem('');
    try {
      await client.request(method, { groupId, stepId: step.stepId, attemptId: step.attemptId });
    } catch {
      setProblem('操作未能确认，请查看刷新后的步骤状态。');
    } finally {
      try {
        if (await refresh() === false) setProblem('无法刷新步骤状态，请稍后查看。');
      } catch {
        setProblem('无法刷新步骤状态，请稍后查看。');
      } finally {
        busy.current = false;
        setPending(false);
      }
    }
  }

  return <section aria-label="成员交卷状态" data-step-status={step.status}
    className={`group-step-status my-1 w-fit max-w-full text-xs ${needsDetail ? 'rounded-card border border-line bg-surface px-2 py-1' : ''}`}>
    <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1 [overflow-wrap:anywhere]">
      <p role="status">
        {openMember ? <button type="button" className="text-accent underline-offset-2 hover:underline focus-visible:underline"
          title="查看成员" onClick={event => openMember(event.currentTarget)}>{member?.name ?? '群成员'}</button>
          : <strong>{member?.name ?? '群成员'}</strong>}
        {' · '}{summary}{member?.removedAt != null && ' · 已移除'}
      </p>
      {needsDetail && <span className="text-muted">{reason}
        {step.correctionsUsed !== undefined && ` · 纠正 ${step.correctionsUsed} 次`}</span>}
    </div>
    {!remote && memberView && needsDetail && <details className="mt-1 text-muted">
      <summary className="cursor-pointer">查看诊断</summary>
      <p className="[overflow-wrap:anywhere]">{correction ? reason : step.error || reason}</p>
      {mayRetry && <p>重试只继续这一步。此前的工具可能已经执行。</p>}
      {!correction && <p>可重新点名发起新的回复。</p>}
    </details>}
    {(mayRetry || mayEnd) && <div className="mt-1 flex flex-wrap gap-1">
      {mayRetry && <button type="button" disabled={offline || pending} onClick={() => void act('group.step.retry')}
        title="重试只继续这一步。此前的工具可能已经执行。"
        className="group-step-action rounded-card border border-accent px-2 py-1 text-accent disabled:opacity-50">重试此步骤</button>}
      {mayEnd && <button type="button" disabled={offline || pending} onClick={() => void act('group.step.end')}
        className="group-step-action rounded-card border border-line px-2 py-1 disabled:opacity-50">结束此步骤</button>}
    </div>}
    {problem && <p role="alert" className="mt-1 text-xs text-danger">{problem}</p>}
  </section>;
}
