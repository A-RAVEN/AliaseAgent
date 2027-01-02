import { sendIsTerminal, type SendTracker, type TrackedSend } from './sendTracker';
import {
  isKnownProviderOrGatewayReasonCode,
  knownProviderOrGatewayError,
  userErrorMessage,
} from './userError';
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

function progressText(send: TrackedSend) {
  if (send.phase === 'failed') {
    if (send.method === 'group.send') {
      if (send.reasonCode === 'tool_recovery_blocked') return '操作受阻，成员未能答复。可查看过程后重新提问。';
      if (send.reasonCode === 'job_notice_failed') return '后台命令结果回报失败';
      const known = knownProviderOrGatewayError({
        error: send.error,
        reasonCode: send.reasonCode,
        provider: send.provider,
        model: send.model,
      });
      if (known) return known;
      return '群聊执行失败，请查看本次群聊的执行状态';
    }
    const known = knownProviderOrGatewayError({
      error: send.error,
      reasonCode: send.reasonCode,
      provider: send.provider,
      model: send.model,
    });
    if (known) return `失败：${known}`;
  }
  return labels[send.phase] + (send.error ? '：' + userErrorMessage(send.error) : '');
}

export function SendProgress({ tracker, sends, online, messageSeqs, chain, failedWorkSends }: {
  tracker: SendTracker;
  sends: TrackedSend[];
  online: boolean;
  messageSeqs: ReadonlySet<number>;
  chain?: GroupChainResult | null;
  failedWorkSends?: ReadonlySet<string>;
}) {
  // Older receipts have no typed cause. Match their accepted user message to
  // the failed step, and remember that attribution across a retry of the step.
  const knownPauses = useRef(new Set<string>());
  const failures = chain?.steps.filter(step => step.status === 'failed') ?? [];
  const visible = sends.filter(send => {
    if (send.method !== 'group.send') return true;
    if (send.phase === 'completed' || (send.phase === 'accepted' &&
        send.userSeq != null && messageSeqs.has(send.userSeq))) return false;
    if (send.phase !== 'failed') return true;
    if (send.reasonCode === 'tool_recovery_blocked') return !(chain?.groupId === send.sessionId &&
      failures.some(step => step.clientSendId === send.clientSendId && step.reasonCode === send.reasonCode));
    if (send.reasonCode === 'group_execution_failed' && failedWorkSends?.has(send.clientSendId)) return false;
    if (send.reasonCode === 'job_notice_failed') return !(chain?.groupId === send.sessionId &&
      failures.some(step => step.clientSendId === send.clientSendId && step.source === 'job-settled'));
    if (isKnownProviderOrGatewayReasonCode(send.reasonCode) && chain?.groupId === send.sessionId &&
      failures.some(step => step.clientSendId === send.clientSendId && step.reasonCode === send.reasonCode)) return false;
    if (chain?.groupId === send.sessionId && Boolean(send.error) && failures.some(step =>
      step.clientSendId === send.clientSendId &&
      step.error === send.error)) return false;
    if (send.reasonCode) return send.reasonCode !== 'protocol_corrections_exhausted';
    if (knownPauses.current.has(send.clientSendId)) return false;
    return !(chain?.groupId === send.sessionId && chain.status === 'failed' &&
      send.userSeq != null && !!send.error && chain.error === send.error &&
      failures.some(step => step.triggerSeq === send.userSeq) &&
      failures.every(step => step.reasonCode === 'protocol_corrections_exhausted'));
  });
  useEffect(() => {
    knownPauses.current = new Set(sends.filter(send => send.phase === 'failed' && !visible.includes(send)).map(send => send.clientSendId));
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
          <span>{progressText(send)}</span>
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
