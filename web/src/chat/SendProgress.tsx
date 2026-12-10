import { sendIsTerminal, type SendTracker, type TrackedSend } from './sendTracker';
import type { GroupChainResult } from '../protocol';
import { useEffect, useRef } from 'react';

const labels = {
  uploading: '正在上传附件…',
  sending: '发送中…',
  checking: '送达待确认',
  retry: '核心尚未接收',
  accepted: '已接收，等待执行结果',
  completed: '已完成',
  failed: '失败',
  interrupted: '核心重启，执行已中断',
  cancelled: '已取消',
};

export function SendProgress({ tracker, sends, online, messageSeqs, chain }: {
  tracker: SendTracker;
  sends: TrackedSend[];
  online: boolean;
  messageSeqs: ReadonlySet<number>;
  chain?: GroupChainResult | null;
}) {
  // Older receipts have no typed cause. Match their accepted user message to
  // the failed step, and remember that attribution across a retry of the step.
  const knownPauses = useRef(new Set<string>());
  const failures = chain?.steps.filter(step => step.status === 'failed') ?? [];
  const visible = sends.filter(send => {
    if (send.method !== 'group.send' || send.phase !== 'failed') return true;
    if (send.reasonCode) return send.reasonCode !== 'protocol_corrections_exhausted';
    if (knownPauses.current.has(send.clientSendId)) return false;
    return !(chain?.groupId === send.sessionId && chain.status === 'failed' &&
      send.userSeq != null && !!send.error && chain.error === send.error &&
      failures.some(step => step.triggerSeq === send.userSeq) &&
      failures.every(step => step.reasonCode === 'protocol_corrections_exhausted'));
  });
  useEffect(() => {
    knownPauses.current = new Set(sends.filter(send => !visible.includes(send)).map(send => send.clientSendId));
  }, [sends, visible]);
  const latest = sends.at(-1);
  if (!visible.length) return null;
  return <div aria-live="polite">
    {visible.filter((send) => send === latest || !sendIsTerminal(send))
      .map((send) => {
        const optimistic = ['uploading', 'sending', 'checking', 'retry', 'accepted'].includes(send.phase) &&
          (send.userSeq === undefined || !messageSeqs.has(send.userSeq));
        const summary = optimistic && (typeof send.params.text === 'string' &&
          send.params.text.trim() ? send.params.text : typeof send.params.speaker === 'string' ?
          `@${send.params.speaker}` : '图片消息');
        return <div key={send.clientSendId} data-testid="send-progress" data-phase={send.phase}
          className="my-1 flex flex-wrap items-baseline gap-x-2 text-xs [overflow-wrap:anywhere]">
          {summary && <span className="line-clamp-2 whitespace-pre-wrap">{summary}</span>}
          <span>{labels[send.phase]}{send.error && `：${send.error}`}</span>
          {send.phase === 'retry' && <>
            <button type="button" disabled={!online}
              className="underline" onClick={() => tracker.retry(send.clientSendId)}>重试原消息</button>
            <button type="button" className="underline"
              onClick={() => tracker.cancelUnsent(send.clientSendId)}>放弃本次发送</button>
          </>}
          {send.phase === 'checking' && <button type="button" disabled={!online}
            className="underline" onClick={() => void tracker.query(send.clientSendId)}>查询回执</button>}
        </div>;
      })}
  </div>;
}
