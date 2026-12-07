import { sendIsTerminal, type SendTracker, type TrackedSend } from './sendTracker';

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

export function SendProgress({ tracker, sends, online, messageSeqs }: {
  tracker: SendTracker;
  sends: TrackedSend[];
  online: boolean;
  messageSeqs: ReadonlySet<number>;
}) {
  const latest = sends.at(-1);
  if (!latest) return null;
  return <div aria-live="polite">
    {sends.filter((send) => send === latest || !sendIsTerminal(send))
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
          {send.phase === 'retry' && <button type="button" disabled={!online}
            className="underline" onClick={() => tracker.retry(send.clientSendId)}>重试原消息</button>}
        </div>;
      })}
  </div>;
}
