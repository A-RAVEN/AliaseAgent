// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { RequestFn } from './paging';
import { SendTracker } from './sendTracker';
import { RpcNotSentError } from '../protocol';
import { DraftStore } from './drafts';

beforeEach(() => localStorage.clear());

describe('weak-network send reconciliation', () => {
  it('retains the terminal cause for the accepted group send after polling', async () => {
    const request = async (method: string) => method === 'send.status'
      ? { status: 'failed', result: { status: 'failed', error: '步骤暂停', reasonCode: 'protocol_corrections_exhausted' } }
      : { receipt: { status: 'accepted' } };
    const tracker = new SendTracker(request as RequestFn);
    await tracker.submit('group.send', 'g', { speaker: 'member' });
    await tracker.reconcile();
    expect(tracker.getSnapshot()[0]).toMatchObject({
      sessionId: 'g', phase: 'failed', error: '步骤暂停', reasonCode: 'protocol_corrections_exhausted',
    });
  });

  it.each(['agent.send', 'group.send'] as const)(
    'retries %s with the original id and payload when the first request never arrived',
    async (method) => {
      let online = false;
      let accepted = false;
      let dispatches = 0;
      const payloads: Record<string, unknown>[] = [];
      const request = async (rpc: string, params: Record<string, unknown>) => {
        if (rpc === 'send.status') {
          return { status: accepted ? 'completed' : 'unknown', userSeq: 2 };
        }
        payloads.push(params);
        if (!online) throw new RpcNotSentError('WebSocket 未连接');
        accepted = true;
        dispatches++;
        return { receipt: { status: 'completed', userSeq: 2 } };
      };
      const tracker = new SendTracker(request as RequestFn, 'first');
      const acceptedPromise = tracker.submit(method, 'session-a', { text: 'message', speaker: 'agent' });
      await vi.waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('retry'));
      online = true;
      await tracker.reconcile();
      expect(dispatches).toBe(0);
      tracker.retry(tracker.getSnapshot()[0].clientSendId);
      await acceptedPromise;
      expect(dispatches).toBe(1);
      expect(payloads[1]).toEqual(payloads[0]);
      expect(tracker.getSnapshot()[0]).toMatchObject({ phase: 'completed', userSeq: 2 });
    },
  );

  it('recovers acceptance when the PC executed but the response was lost', async () => {
    let online = true;
    let status = 'unknown';
    let executions = 0;
    const request = async (rpc: string) => {
      if (!online) throw new Error('WebSocket 已断开');
      if (rpc === 'send.status') return { status, userSeq: 7 };
      executions++;
      status = 'accepted';
      online = false;
      throw new Error('WebSocket 已断开');
    };
    const tracker = new SendTracker(request as RequestFn, 'lost-response');
    const acceptedPromise = tracker.submit('agent.send', 'session-b', { text: 'message' });
    await vi.waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('checking'));
    const restored = new SendTracker(request as RequestFn, 'lost-response');
    online = true;
    await tracker.reconcile();
    await acceptedPromise;
    expect(tracker.getSnapshot()[0]).toMatchObject({ phase: 'accepted', userSeq: 7 });
    status = 'completed';
    await restored.reconcile();
    expect(restored.getSnapshot()[0]).toMatchObject({
      clientSendId: tracker.getSnapshot()[0].clientSendId, phase: 'completed', userSeq: 7,
    });
    expect(executions).toBe(1);
    expect(new SendTracker(request as RequestFn, 'lost-response').getSnapshot()[0])
      .toMatchObject({ phase: 'completed', userSeq: 7 });
  });

  it('queries across reopen before the original reaches the core and preserves the next draft', async () => {
    let finish!: (value: unknown) => void;
    let status = 'unknown';
    let dispatches = 0;
    const request = (method: string, params: Record<string, unknown>) => {
      if (method === 'send.status') return Promise.resolve({ status, clientSendId: params.clientSendId, userSeq: 8 });
      dispatches++;
      return new Promise((resolve) => { finish = resolve; });
    };
    const tracker = new SendTracker(request as RequestFn, 'race');
    const nextDraft = { text: 'next draft', images: ['next.png'] };
    const draftStorage = { key: 'race-draft', snapshot: (draft: typeof nextDraft) => draft };
    const drafts = new DraftStore(draftStorage);
    const original = tracker.submit('group.send', 'g', { text: 'original' });
    const id = tracker.getSnapshot()[0].clientSendId;
    drafts.update('g', () => nextDraft);
    await expect(tracker.submit('group.send', 'g', { text: 'original' })).rejects.toThrow();
    const reopened = new SendTracker(request as RequestFn, 'race');
    await reopened.reconcile();
    reopened.retry(id);
    expect(reopened.getSnapshot()[0].phase).toBe('checking');
    expect(dispatches).toBe(1);
    status = 'accepted';
    finish({ receipt: { status, clientSendId: id, userSeq: 8 } });
    await original;
    await reopened.reconcile();
    expect(reopened.getSnapshot()[0]).toMatchObject({ clientSendId: id, phase: 'accepted', userSeq: 8 });
    expect(new DraftStore(draftStorage).getSnapshot().get('g')).toEqual(nextDraft);
  });

  it('allows a deliberate second group send of the same text and independent sessions', async () => {
    const request = vi.fn().mockResolvedValue({ receipt: { status: 'accepted' } });
    const tracker = new SendTracker(request as RequestFn);
    const first = tracker.submit('group.send', 'g', { text: 'repeat' });
    const other = tracker.submit('group.send', 'other', { text: 'repeat' });
    await Promise.all([first, other]);
    await tracker.submit('group.send', 'g', { text: 'repeat' });
    expect(request).toHaveBeenCalledTimes(3);
    expect(new Set(tracker.getSnapshot().map((record) => record.clientSendId)).size).toBe(3);
  });

  it('does not trust a stored retry phase from older clients', async () => {
    localStorage.setItem('legacy:old', JSON.stringify({
      method: 'agent.send', sessionId: 'a', clientSendId: 'old', phase: 'retry', params: { text: 'old' },
    }));
    const request = vi.fn().mockResolvedValue({ status: 'unknown' });
    const tracker = new SendTracker(request as RequestFn, 'legacy');
    tracker.retry('old');
    await tracker.reconcile();
    expect(tracker.getSnapshot()[0].phase).toBe('checking');
    expect(request.mock.calls).toEqual([['send.status', { sessionId: 'a', clientSendId: 'old' }]]);
  });

  it('retries a proven busy response with the same attachment payload', async () => {
    const request = vi.fn()
      .mockResolvedValueOnce({ status: 'busy' })
      .mockResolvedValueOnce({ receipt: { status: 'completed', userSeq: 3 } });
    const tracker = new SendTracker(request as RequestFn);
    const accepted = tracker.submit('agent.send', 'a', { text: 'same', attachments: ['original.png'] });
    await vi.waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('retry'));
    tracker.retry(tracker.getSnapshot()[0].clientSendId);
    await accepted;
    expect(request.mock.calls[1]).toEqual(request.mock.calls[0]);
  });

  it('restores the input attachment when upload fails before the send RPC', async () => {
    const request = vi.fn().mockRejectedValueOnce(new Error('upload connection lost'))
      .mockResolvedValueOnce({ path: 'uploaded.png' })
      .mockResolvedValueOnce({ receipt: { status: 'accepted', userSeq: 4 } });
    const tracker = new SendTracker(request as RequestFn, 'upload');
    const upload = { filename: 'original.png', base64: 'fixture' };
    void tracker.submit('agent.send', 'a', { text: 'original' }, [upload]);
    await vi.waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('retry'));
    const reopened = new SendTracker(request as RequestFn, 'upload');
    const id = reopened.getSnapshot()[0].clientSendId;
    expect(request.mock.calls).toEqual([['attachment.upload', upload]]);
    reopened.retry(id);
    await vi.waitFor(() => expect(reopened.getSnapshot()[0].phase).toBe('accepted'));
    expect(request.mock.calls.slice(1)).toEqual([
      ['attachment.upload', upload],
      ['agent.send', { text: 'original', clientSendId: id, attachments: ['uploaded.png'] }],
    ]);
  });

  it('discards an explicitly unaccepted intent without dispatching it again', async () => {
    const request = vi.fn().mockResolvedValue({ status: 'busy' });
    const tracker = new SendTracker(request as RequestFn);
    const attempt = tracker.submit('agent.send', 'a', { text: 'discard' });
    await vi.waitFor(() => expect(tracker.getSnapshot()[0].phase).toBe('retry'));
    const id = tracker.getSnapshot()[0].clientSendId;
    tracker.cancelUnsent(id);
    tracker.retry(id);
    await attempt;
    expect(request).toHaveBeenCalledTimes(1);
    expect(tracker.getSnapshot()[0].phase).toBe('cancelled');
  });

  it('keeps an accepted stream active across disconnect and resolves from a terminal receipt', async () => {
    let resolveSend!: (value: unknown) => void;
    let rejectSend!: (error: Error) => void;
    let online = true;
    let status = 'accepted';
    const request = (rpc: string) => {
      if (rpc !== 'send.status') {
        return new Promise((resolve, reject) => { resolveSend = resolve; rejectSend = reject; });
      }
      if (!online) return Promise.reject(new Error('WebSocket 已断开'));
      return Promise.resolve({ status, userSeq: 9 });
    };
    const tracker = new SendTracker(request as RequestFn, 'stream');
    const accepted = tracker.submit('agent.send', 'session-c', { text: 'stream' });
    await tracker.reconcile();
    await accepted;
    online = false;
    rejectSend(new Error('WebSocket 已断开'));
    await tracker.reconcile();
    expect(tracker.getSnapshot()[0].phase).toBe('accepted');
    online = true;
    status = 'interrupted';
    await tracker.reconcile();
    expect(tracker.getSnapshot()[0]).toMatchObject({ phase: 'interrupted', userSeq: 9 });
    resolveSend({ status: 'completed' });
    expect(tracker.getSnapshot()[0].phase).toBe('interrupted');
  });
});
