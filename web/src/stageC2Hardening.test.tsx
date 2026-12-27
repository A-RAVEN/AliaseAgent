// @vitest-environment jsdom
import { StrictMode, useMemo, useState } from 'react';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import App, { insertBoundedAttachment } from './App';
import { ChatMarkdown } from './components/ChatMarkdown';
import { ReferenceHtmlPreview } from './components/ReferenceHtmlPreview';
import { historyCapability } from './chat/history';
import { SendTracker, MAX_TERMINAL_RECORDS, sendIsTerminal, type TrackedSend } from './chat/sendTracker';
import { GroupView, VIRTUAL_TIMELINE_THRESHOLD } from './group/GroupView';
import { usePrivateHistory } from './group/usePrivateHistory';
import type { CoreClient, GroupMemberSummary, GroupSummary } from './protocol';
import type { GroupTimelineItem } from './group/model';
import { inspectEditor } from './workspaceEditor';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
  localStorage.clear();
});

function makeMember(id: string, name: string): GroupMemberSummary {
  return {
    id,
    name,
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: null,
  };
}

function makeGroup(members: GroupMemberSummary[]): GroupSummary {
  return {
    id: 'g-c2',
    title: 'Stage C2 Group',
    agentType: 'general',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 2,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: false,
    workspace: null,
    ownerMemberId: members[0]?.id ?? null,
    members,
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
  };
}

function makeClient(requestImpl?: CoreClient['request']): CoreClient {
  return {
    request: requestImpl ?? vi.fn(async () => ({}) as never),
    onEvent: () => () => {},
    onStatus: () => () => {},
  };
}

describe('Stage C2 Web hardening', () => {
  it('ReferenceHtmlPreview removes { once: true } and disposes worker under React.StrictMode', () => {
    const posted: unknown[] = [];
    const { container, rerender, unmount } = render(
      <StrictMode>
        <ReferenceHtmlPreview html="<p>report-1</p>" close={() => {}} />
      </StrictMode>,
    );
    const iframes = container.querySelectorAll('iframe');
    expect(iframes.length).toBe(2);
    const renderFrame = iframes[0];
    const workerFrame = iframes[1];
    expect(workerFrame.getAttribute('srcdoc')).not.toContain('once: true');
    expect(workerFrame.getAttribute('srcdoc')).not.toContain('once:true');
    expect(workerFrame.getAttribute('srcdoc')).toContain('dispose === true');

    const fakeDoc = document.implementation.createHTMLDocument('preview');
    Object.defineProperty(renderFrame, 'contentDocument', { value: fakeDoc, configurable: true });
    Object.defineProperty(workerFrame, 'contentWindow', {
      value: { postMessage: (msg: unknown) => posted.push(msg) },
      configurable: true,
    });

    fireEvent.load(workerFrame);
    fireEvent.load(renderFrame);

    // Updating html triggers effect cleanup (dispose) + new worker boot without { once: true }
    rerender(
      <StrictMode>
        <ReferenceHtmlPreview html="<p>report-2</p>" close={() => {}} />
      </StrictMode>,
    );
    expect(posted.some((msg) => typeof msg === 'object' && msg !== null && (msg as { dispose?: boolean }).dispose === true)).toBe(true);
    const beforeUnmount = posted.length;
    unmount();
    const afterUnmount = posted.slice(beforeUnmount);
    expect(afterUnmount.some((msg) => typeof msg === 'object' && msg !== null && (msg as { dispose?: boolean }).dispose === true)).toBe(true);
  });

  it('ChatMarkdown memoizes across parent re-renders with fresh inline scope objects', () => {
    let pRenders = 0;
    function Harness() {
      const [unrelated, setUnrelated] = useState(0);
      const [seq, setSeq] = useState(42);
      const components = useMemo(
        () => ({
          p: ({ children }: { children?: React.ReactNode }) => {
            pRenders += 1;
            return <p>{children}</p>;
          },
        }),
        [],
      );
      return (
        <div>
          <button type="button" data-testid="bump-unrelated" onClick={() => setUnrelated((n) => n + 1)}>
            {unrelated}
          </button>
          <button type="button" data-testid="bump-seq" onClick={() => setSeq((n) => n + 1)}>
            {seq}
          </button>
          <ChatMarkdown text="hello **markdown**" components={components} scope={{ seq, memberId: 'm-1' }} />
        </div>
      );
    }
    render(<Harness />);
    expect(pRenders).toBe(1);
    fireEvent.click(screen.getByTestId('bump-unrelated'));
    fireEvent.click(screen.getByTestId('bump-unrelated'));
    expect(pRenders).toBe(1);
    fireEvent.click(screen.getByTestId('bump-seq'));
    expect(pRenders).toBe(2);
  });

  it('GroupView isolates composer keystrokes from timeline renders', () => {
    const members = [makeMember('m-1', '甲')];
    const group = makeGroup(members);
    const timeline: GroupTimelineItem[] = [
      { seq: 1, role: 'user', author: null, authorName: null, content: '问题一' },
      { seq: 2, role: 'assistant', author: 'm-1', authorName: '甲', content: '回答一' },
    ];
    const sendProgressForMessage = vi.fn(() => null);
    render(
      <GroupView
        client={makeClient()}
        group={group}
        members={members}
        timeline={timeline}
        lanes={[]}
        snapshots={{}}
        templates={['general']}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
        sendProgressForMessage={sendProgressForMessage}
      />,
    );
    const initialCalls = sendProgressForMessage.mock.calls.length;
    expect(initialCalls).toBeGreaterThan(0);

    const input = screen.getByTestId('group-input') as HTMLTextAreaElement;
    for (const next of ['a', 'ab', 'abc', 'abcd', 'abcde']) {
      fireEvent.change(input, { target: { value: next } });
    }
    expect(input.value).toBe('abcde');
    expect(sendProgressForMessage.mock.calls.length).toBe(initialCalls);
  });

  it('GroupView virtualizes long timelines when clientHeight > 0, preserves workspaceEditor seq metadata, and scrolls via scrollToIndex', async () => {
    const total = VIRTUAL_TIMELINE_THRESHOLD + 20;
    const members = [makeMember('m-1', '甲')];
    const group = makeGroup(members);
    const timeline: GroupTimelineItem[] = Array.from({ length: total }, (_, idx) => ({
      seq: idx + 1,
      role: idx % 2 === 0 ? 'user' : 'assistant',
      author: idx % 2 === 0 ? null : 'm-1',
      authorName: idx % 2 === 0 ? null : '甲',
      content: `消息 #${idx + 1}`,
    }));

    const { rerender } = render(
      <GroupView
        client={makeClient()}
        group={group}
        members={members}
        timeline={timeline}
        lanes={[]}
        snapshots={{}}
        templates={['general']}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />,
    );

    const scroller = screen.getByTestId('group-timeline');
    Object.defineProperties(scroller, {
      clientHeight: { value: 400, configurable: true },
      scrollHeight: { value: total * 96, configurable: true },
    });
    vi.spyOn(scroller, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 600, 400));

    // Trigger re-render so measured clientHeight activates virtualization
    rerender(
      <GroupView
        client={makeClient()}
        group={{ ...group, updatedAt: 3 }}
        members={members}
        timeline={timeline}
        lanes={[]}
        snapshots={{}}
        templates={['general']}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
      />,
    );

    expect(screen.getByTestId('group-timeline-virtual')).toBeTruthy();
    const mountedRows = screen.queryAllByTestId('timeline-item');
    expect(mountedRows.length).toBeLessThan(total);
    expect(scroller.dataset.firstSeq).toBe('1');
    expect(scroller.dataset.lastSeq).toBe(String(total));
    expect(scroller.dataset.loadedCount).toBe(String(total));

    const inspected = inspectEditor({ target: 'groupComposer', id: group.id }) as Record<string, unknown>;
    expect(inspected.matched).toBe(true);
    expect(inspected.firstSeq).toBe(1);
    expect(inspected.lastSeq).toBe(total);
    expect(inspected.loadedCount).toBe(total);

    // Scroll away from top and pick a genuinely unmounted row to verify scrollToIndex jumps to it
    scroller.scrollTop = 3000;
    fireEvent.scroll(scroller);
    const unmounted = timeline.find((item) => !scroller.querySelector(`[data-seq="${item.seq}"]`));
    expect(unmounted).toBeDefined();
    const targetSeq = unmounted!.seq!;

    const timelineWithSend: GroupTimelineItem[] = timeline.map((item) =>
      item.seq === targetSeq
        ? { ...item, presentation: { clientSendId: 'send-jump', position: 'public', summary: '', details: '' } as never }
        : item,
    );
    const scrollToSpy = vi.fn((arg1?: ScrollToOptions | number, arg2?: number) => {
      if (typeof arg1 === 'number') scroller.scrollTop = arg2 ?? arg1;
      else if (arg1 && typeof arg1.top === 'number') scroller.scrollTop = arg1.top;
    });
    scroller.scrollTo = scrollToSpy as unknown as typeof scroller.scrollTo;

    rerender(
      <GroupView
        client={makeClient()}
        group={{ ...group, updatedAt: 4 }}
        members={members}
        timeline={timelineWithSend}
        lanes={[]}
        snapshots={{}}
        templates={['general']}
        thinkingEfforts={[]}
        toolNames={[]}
        streamingMembers={[]}
        chain={null}
        chainCompletedTick={0}
        hasEarlier={false}
        loadingEarlier={false}
        onLoadEarlier={() => {}}
        onReload={() => {}}
        onReloadMemberSnapshot={() => {}}
        onError={() => {}}
        editorRequest={{
          editor: { target: 'groupComposer', id: group.id, clientSendId: 'send-jump', messageSeq: targetSeq },
          done: () => {},
        }}
      />,
    );

    await waitFor(() => {
      expect(scrollToSpy).toHaveBeenCalled();
      expect(scroller.scrollTop).not.toBe(3000);
    });
  });

  it('SendTracker prunes oldest terminal records past MAX_TERMINAL_RECORDS while keeping active sends', () => {
    const storageKey = 'c2-prune-test';
    const totalTerminal = MAX_TERMINAL_RECORDS + 15;
    for (let i = 0; i < totalTerminal; i++) {
      const rec: TrackedSend = {
        sessionId: 's-1',
        clientSendId: `term-${String(i).padStart(3, '0')}`,
        method: 'group.send',
        params: {},
        phase: 'completed',
        updatedAt: 1000 + i,
      };
      localStorage.setItem(`${storageKey}:${rec.clientSendId}`, JSON.stringify(rec));
    }
    const activeRec: TrackedSend = {
      sessionId: 's-1',
      clientSendId: 'active-in-flight',
      method: 'group.send',
      params: {},
      phase: 'accepted',
      updatedAt: 500,
    };
    localStorage.setItem(`${storageKey}:${activeRec.clientSendId}`, JSON.stringify(activeRec));

    const tracker = new SendTracker(vi.fn(async () => ({}) as never), storageKey);
    const snap = tracker.getSnapshot();
    const terminals = snap.filter(sendIsTerminal);
    const actives = snap.filter((r) => !sendIsTerminal(r));

    expect(terminals.length).toBe(MAX_TERMINAL_RECORDS);
    expect(actives.map((r) => r.clientSendId)).toEqual(['active-in-flight']);
    // Oldest 15 terminal records (term-000..term-014) must be pruned from memory & localStorage
    expect(snap.some((r) => r.clientSendId === 'term-000')).toBe(false);
    expect(snap.some((r) => r.clientSendId === 'term-014')).toBe(false);
    expect(snap.some((r) => r.clientSendId === 'term-015')).toBe(true);
    expect(localStorage.getItem(`${storageKey}:term-000`)).toBeNull();
    expect(localStorage.getItem(`${storageKey}:active-in-flight`)).not.toBeNull();
  });

  it('usePrivateHistory keeps in-flight older pagination alive across revision ticks and preserves older rows', async () => {
    let resolveOlder!: (val: unknown) => void;
    let tailCalls = 0;
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method !== 'message.query') return {};
      if (params?.before !== undefined || params?.beforeSeq !== undefined) {
        return new Promise((resolve) => {
          resolveOlder = resolve;
        });
      }
      tailCalls += 1;
      if (tailCalls === 1) {
        return {
          messages: [
            { id: 'm-9', seq: 9, role: 'assistant', content: 'old-9', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
            { id: 'm-10', seq: 10, role: 'assistant', content: 'old-10', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
          ],
          prevCursor: 9,
        };
      }
      return {
        messages: [
          { id: 'm-10', seq: 10, role: 'assistant', content: 'old-10', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
          { id: 'm-11', seq: 11, role: 'assistant', content: 'new-11', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
        ],
        prevCursor: 10,
      };
    });
    const client = makeClient(request as CoreClient['request']);
    historyCapability(client, true);

    let latestHook!: ReturnType<typeof usePrivateHistory>;
    function Harness({ rev }: { rev: number }) {
      latestHook = usePrivateHistory(client, 'g-1', 'mem-1', undefined, rev);
      return <div data-testid="seqs">{latestHook.rows.map((r) => r.seq).join(',')}</div>;
    }

    const { rerender } = render(<Harness rev={1} />);
    await waitFor(() => expect(screen.getByTestId('seqs').textContent).toBe('9,10'));

    // Start loading an older page (held open on deferred promise)
    act(() => {
      latestHook.more();
    });
    expect(latestHook.busy).toBe(true);

    // Unrelated group revision arrives while older page is in flight
    rerender(<Harness rev={2} />);

    // Older page resolves with seq 7, 8 — must NOT be cancelled or clobbered by deferred tail refresh
    await act(async () => {
      resolveOlder({
        messages: [
          { id: 'm-7', seq: 7, role: 'assistant', content: 'old-7', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
          { id: 'm-8', seq: 8, role: 'assistant', content: 'old-8', author: 'mem-1', sessionId: 'g-1', visibility: 'private-to-author' },
        ],
        prevCursor: null,
      });
    });

    await waitFor(() => expect(screen.getByTestId('seqs').textContent).toBe('7,8,9,10,11'));
    expect(tailCalls).toBe(2);
  });

  it('insertBoundedAttachment enforces LRU eviction while exempting active avatar paths', () => {
    const protectedAvatars = new Set(['avatar-user', 'avatar-bot']);
    let cache: Record<string, string | null> = {};
    const evictedAll: string[] = [];

    const insert = (path: string, val: string) => {
      const res = insertBoundedAttachment(cache, path, val, protectedAvatars, 4);
      cache = res.next;
      evictedAll.push(...res.evicted);
    };

    insert('avatar-user', 'data:user');
    insert('img-1', 'data:1');
    insert('avatar-bot', 'data:bot');
    insert('img-2', 'data:2');
    // Refresh img-1 so img-2 becomes the oldest unprotected entry
    insert('img-1', 'data:1-fresh');
    // Exceed limit=4: img-2 must be evicted, avatars must survive
    insert('img-3', 'data:3');

    expect(evictedAll).toEqual(['img-2']);
    expect(cache['avatar-user']).toBe('data:user');
    expect(cache['avatar-bot']).toBe('data:bot');
    expect(cache['img-1']).toBe('data:1-fresh');
    expect(cache['img-3']).toBe('data:3');
    expect(cache['img-2']).toBeUndefined();
  });

  it('App retries transient desktop initialize() failure after 3000ms and recovers', async () => {
    vi.useFakeTimers();
    let pingCount = 0;
    const sockets: FakeSocket[] = [];

    class FakeSocket {
      static readonly OPEN = 1;
      readyState = 1;
      onopen: (() => void) | null = null;
      onerror: (() => void) | null = null;
      onclose: (() => void) | null = null;
      onmessage: ((event: { data: string }) => void) | null = null;
      constructor(public readonly url: string) {
        sockets.push(this);
        queueMicrotask(() => this.onopen?.());
      }
      send(raw: string) {
        const req = JSON.parse(raw) as { id: number; method: string };
        const reply = (payload: Record<string, unknown>) => {
          queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id: req.id, ...payload }) }));
        };
        if (req.method === 'core.ping') {
          pingCount += 1;
          if (pingCount === 1) {
            reply({ error: { code: -32000, message: 'transient startup error' } });
          } else {
            reply({ result: { ok: true, profile: 'dev', historyChunks: true } });
          }
          return;
        }
        if (req.method === 'template.list') {
          reply({ result: { templates: [], tools: [], thinkingEfforts: [] } });
          return;
        }
        if (req.method === 'config.get') {
          reply({ result: { missing: false, providers: {}, agentTypes: {}, tools: [], profile: { identitySeed: 'u', avatarPath: null } } });
          return;
        }
        if (req.method === 'session.list') {
          reply({ result: { sessions: [] } });
          return;
        }
        reply({ result: {} });
      }
      close() {
        this.readyState = 3;
      }
    }

    vi.stubGlobal('WebSocket', FakeSocket);
    render(<App />);

    // First attempt fails core.ping transiently
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(pingCount).toBe(1);
    expect(sockets.length).toBe(1);

    // After 3000ms retry window, desktop reconnects and succeeds initialize()
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3100);
    });
    expect(pingCount).toBeGreaterThanOrEqual(2);
    expect(sockets.length).toBeGreaterThanOrEqual(2);
  });
});
