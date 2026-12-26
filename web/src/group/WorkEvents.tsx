export type WorkEvent = {
  seq: number;
  workId: string;
  action: string;
  state: string;
  title: string;
  actor: string | null;
};

const actionText: Record<string, string> = {
  publish: '发布任务',
  propose: '提议任务',
  approve: '采纳提议',
  reject: '驳回提议',
  claim: '认领任务',
  submit: '交付任务',
  confirm: '确认验收',
  cancel: '停止执行',
  complete: '标记完成',
  withdraw: '撤回任务',
  release: '放弃认领',
  resolve: '已核实停止',
  reopen: '重新开放',
  fail: '标记失败',
  delete: '删除任务',
};

function actionLabel(action: string) {
  return Object.hasOwn(actionText, action) ? actionText[action] : '工作更新';
}

function actorName(actor: string | null, memberName: (id: string) => string) {
  if (actor === null) return '系统';
  const name = typeof memberName === 'function' ? memberName(actor) : '';
  return (typeof name === 'string' && name.trim()) || '未知成员';
}

export function WorkEvents({ events, memberName }: {
  events: readonly WorkEvent[];
  memberName: (id: string) => string;
}) {
  if (!events.length) return null;
  const ordered = [...events].sort((left, right) => left.seq - right.seq);
  return <ol aria-label="工作记录" className="space-y-1 text-xs">
    {ordered.map((event, index) => <li key={`${event.seq}-${index}`} className="break-words">
      <span className="font-semibold">{actorName(event.actor, memberName)}</span> · <span className="text-muted">{actionLabel(event.action)}</span> · <span>{event.title}</span>
    </li>)}
  </ol>;
}
