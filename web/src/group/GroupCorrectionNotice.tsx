import { useRef, useState } from 'react';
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

export function GroupCorrectionNotice({ step, member, groupId, client, offline, refresh }: {
  step: GroupSendStep;
  member?: GroupMemberSummary;
  groupId: string;
  client: CoreClient;
  offline: boolean;
  refresh: () => Promise<boolean> | void;
}) {
  const busy = useRef(false);
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState('');
  const resolved = step.resolution;
  const summary = resolved === 'ended' ? '本次纠正已结束'
    : resolved === 'expired' ? '本次已结束，可重新点名'
    : resolved === 'retrying' ? '正在重试此步骤'
    : '自动纠正已暂停';

  const reason = publicCorrectionReason(step.error);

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
        await refresh();
      } finally {
        busy.current = false;
        setPending(false);
      }
    }
  }

  return <section aria-label="成员交卷状态" className="my-2 rounded-card border border-line bg-surface px-3 py-2 text-sm">
    <p role="status"><strong>{member?.name ?? '群成员'}</strong> · {summary}</p>
    <p className="mt-1 text-xs text-muted">{reason}，已自动纠正 {step.correctionsUsed} 次。</p>
    {step.canRetry && <p className="mt-1 text-xs text-muted">重试只继续这一步。此前的工具可能已经执行。</p>}
    {!!(step.canRetry || step.canEnd) && <div className="mt-2 flex flex-wrap gap-2">
      {step.canRetry && <button type="button" disabled={offline || pending} onClick={() => void act('group.step.retry')}
        className="rounded-card border border-accent px-3 py-2 text-accent disabled:opacity-50">重试此步骤</button>}
      {step.canEnd && <button type="button" disabled={offline || pending} onClick={() => void act('group.step.end')}
        className="rounded-card border border-line px-3 py-2 disabled:opacity-50">结束此步骤</button>}
    </div>}
    {problem && <p role="alert" className="mt-1 text-xs text-danger">{problem}</p>}
  </section>;
}
