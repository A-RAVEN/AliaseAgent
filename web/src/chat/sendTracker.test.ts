// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { RequestFn } from './paging';
import { SendTracker } from './sendTracker';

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
        if (!online) throw new Error('WebSocket 已断开');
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
    expect(localStorage.length).toBe(0);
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
