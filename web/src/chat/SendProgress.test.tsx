// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import type { GroupChainResult, GroupSendStep } from '../protocol';
import { SendProgress } from './SendProgress';
import { SendTracker, type TrackedSend } from './sendTracker';

afterEach(cleanup);

const tracker = new SendTracker(async () => { throw new Error('unexpected request'); });
const reason = 'protocol_corrections_exhausted';
const error = '全部参与成员都失败了';
const receipt: TrackedSend = { method: 'group.send', sessionId: 'g', clientSendId: 'send',
  params: {}, phase: 'failed', userSeq: 8, error };
const paused: GroupSendStep = { source: 'speaker', status: 'failed', triggerSeq: 8,
  publicSeq: null, memberId: 'a', stepId: 'step', reasonCode: reason };
const chain: GroupChainResult = { sessionId: 'g', groupId: 'g', status: 'failed',
  rounds: 1, stopReason: 'failed', triggerSeq: 8, steps: [paused], error };
const progress = (send: TrackedSend, state?: GroupChainResult) =>
  <SendProgress tracker={tracker} sends={[send]} online messageSeqs={new Set()} chain={state} />;

it('keeps an identified protocol pause out of delivery errors across end and retry', () => {
  const view = render(progress(receipt, chain));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress(receipt, { ...chain, steps: [{ ...paused, resolution: 'ended' }] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress(receipt, { ...chain, status: 'completed',
    steps: [{ ...paused, reasonCode: undefined, status: 'replied' }] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
});

it('recognizes a typed speaker-only receipt even before loading group.chain', () => {
  render(progress({ ...receipt, reasonCode: reason, userSeq: undefined }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
});

it.each([
  ['other group', { ...receipt, sessionId: 'other' }, chain],
  ['old user trigger', { ...receipt, userSeq: 6 }, chain],
  ['missing trigger', { ...receipt, userSeq: undefined }, chain],
  ['single chat', { ...receipt, method: 'agent.send' }, chain],
  ['different failure', { ...receipt, error: '上传失败' }, chain],
  ['mixed failures', receipt, { ...chain, steps: [paused, { ...paused, memberId: 'b', reasonCode: undefined }] }],
  ['explicit execution failure', { ...receipt, reasonCode: 'group_execution_failed' }, chain],
] as const)('preserves the delivery failure for %s', (_, send, state) => {
  render(progress(send, { ...state, steps: [...state.steps] }));
  expect(screen.getByTestId('send-progress').textContent).toContain(send.error);
});
