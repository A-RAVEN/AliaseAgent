// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { coreChatStorageScope } from './coreStorage';
import { DraftStore } from './drafts';
import type { RequestFn } from './paging';
import { SendTracker } from './sendTracker';

it('keeps drafts and pending receipt queries with the verified profile and data root at the same address', async () => {
  const url = 'ws://127.0.0.1:17005/ws';
  const live = { profile: 'prod', dataRoot: 'C:/AliasAgent/live', pid: 1 };
  const test1 = { profile: 'test', dataRoot: 'C:/AliasAgent/test-1' };
  const test2 = { ...test1, dataRoot: 'C:/AliasAgent/test-2' };
  const requests: string[] = [];
  const request: RequestFn = async <T,>(method: string, params?: Record<string, unknown>) => {
    requests.push(String(params?.clientSendId));
    if (method === 'send.status') return { status: 'accepted', userSeq: 21 } as T;
    return new Promise<T>(() => {});
  };
  const connect = (identity?: typeof test1) => {
    const namespace = coreChatStorageScope(url, 'production', identity);
    return {
      sends: new SendTracker(request, namespace && 'sends:' + namespace),
      drafts: new DraftStore<string>(namespace ? { key: 'drafts:' + namespace, snapshot: value => value } : undefined),
    };
  };
  const original = connect(live);
  original.drafts.update('same-session', () => 'live draft');
  void original.sends.submit('agent.send', 'same-session', { text: 'live text' });
  const sentId = requests[0];
  requests.length = 0;

  const isolated = connect(test1);
  expect(isolated.drafts.getSnapshot().has('same-session')).toBe(false);
  expect(isolated.sends.getSnapshot()).toEqual([]);
  await isolated.sends.reconcile();
  await connect(test2).sends.reconcile();
  await connect().sends.reconcile();
  expect(requests).toEqual([]);
  expect(coreChatStorageScope(url, 'production', test1)).not.toBe(coreChatStorageScope(url, 'production', test2));

  const restartedIdentity = { ...live, pid: 2 };
  const restarted = connect(restartedIdentity);
  expect(restarted.drafts.getSnapshot().get('same-session')).toBe('live draft');
  await restarted.sends.reconcile();
  expect(requests).toEqual([sentId]);
  expect(restarted.sends.getSnapshot()[0].phase).toBe('accepted');
});
