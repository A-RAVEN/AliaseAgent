import { ChevronDown, ChevronRight } from 'lucide-react';
import { useState } from 'react';
import { activityStatusText, type ActivityRow } from './activity';

export function GroupActivityRow({ row, memberName, reading }: {
  row: ActivityRow; memberName: string; reading?: Record<string, boolean>;
}) {
  const [expanded, setExpanded] = useState(reading?.[row.key] ?? false);
  const active = [...row.calls].reverse().find((call) => call.status === 'executing');
  const failed = row.calls.filter((call) => call.status === 'error').length;
  const cancelled = row.calls.filter((call) => call.status === 'cancelled').length;
  const unknown = row.calls.filter((call) => call.status === 'unknown').length;
  const Chevron = expanded ? ChevronDown : ChevronRight;
  return (
    <li
      data-testid="group-member-activity"
      data-timeline-key={row.key}
      data-member-id={row.memberId}
      data-count={row.calls.length}
      data-failed={failed}
      data-running={Boolean(active)}
      className="rounded-card border border-line bg-surface"
    >
      <button
        type="button"
        data-testid="group-member-activity-toggle"
        aria-expanded={expanded}
        onClick={() => {
          if (reading) reading[row.key] = !expanded;
          setExpanded(!expanded);
        }}
        className="flex min-h-7 w-full items-center gap-1 rounded-card px-2 py-1 text-left text-xs hover:bg-surface-2 focus-visible:outline focus-visible:outline-accent"
      >
        <Chevron size={12} aria-hidden="true" className="shrink-0" />
        <span className="min-w-0 truncate font-semibold" title={memberName}>{memberName}</span>
        {active && <span className="min-w-0 truncate text-accent" title={active.toolName}>执行中 · {active.toolName}</span>}
        <span className="shrink-0 text-muted">{row.calls.length} 次调用</span>
        {failed > 0 && <span className="shrink-0 text-muted">· {failed} 次未成功</span>}
        {cancelled > 0 && <span className="shrink-0 text-warn">{cancelled} 已取消</span>}
        {unknown > 0 && <span className="shrink-0 text-warn">{unknown} 状态未知</span>}
      </button>
      {expanded && (
        <ol className="space-y-1 border-t border-line px-3 py-2 text-xs">
          {row.calls.map((call) => (
            <li key={call.id} data-testid="group-member-activity-call" data-status={call.status}
              className="flex items-start justify-between gap-2">
              <span className="break-all">{call.toolName}</span>
              <span className={call.status === 'error' ? 'shrink-0 text-danger' : 'shrink-0 text-muted'}>
                {activityStatusText[call.status]}
              </span>
            </li>
          ))}
        </ol>
      )}
    </li>
  );
}
