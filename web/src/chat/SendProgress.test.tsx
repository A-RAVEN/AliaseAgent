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
  const text = screen.getByTestId('send-progress').textContent;
  expect(text).toContain('失败');
  if (send.method === 'group.send') expect(text).not.toContain(send.error);
  else expect(text).toContain(send.error);
});

it('matches the failed job notice by send identity even after the public trigger advanced', () => {
  const step: GroupSendStep = { ...paused, clientSendId:'send', source:'job-settled',
    triggerSeq: 433, reasonCode:undefined, error:'HTTP 400 PRIVATE' };
  const send = { ...receipt, error:step.error!, reasonCode:'group_execution_failed' };
  const view = render(progress(send, { ...chain, steps:[step] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress({ ...send, clientSendId:'different' }, { ...chain, steps:[step] }));
  expect(screen.getByTestId('send-progress').textContent).not.toContain('PRIVATE');
});

it('restores the safe tool blockage only when the matching member notice is absent', () => {
  const send = { ...receipt, reasonCode:'tool_recovery_blocked', error:'PRIVATE' };
  const step = { ...paused, clientSendId:send.clientSendId, reasonCode:send.reasonCode };
  const view = render(progress(send, { ...chain, steps:[step] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress(send, { ...chain, steps:[] }));
  const status = screen.getByTestId('send-progress');
  expect(status.textContent).toContain('操作受阻');
  expect(status.textContent).not.toMatch(/PRIVATE|纠正|群聊执行失败/);
});

it('preserves the specific notice receipt after the active chain changes', () => {
  const send = { ...receipt, reasonCode:'job_notice_failed', error:'PRIVATE' };
  const view = render(progress(send, { ...chain, steps:[{ ...paused, source:'job-settled',
    reasonCode:undefined, clientSendId:send.clientSendId }] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress(send, { ...chain, steps:[] }));
  expect(screen.getByTestId('send-progress').textContent).toBe('后台命令结果回报失败');
  view.unmount();
  render(progress(send));
  expect(screen.getByTestId('send-progress').textContent).toBe('后台命令结果回报失败');
});

it('does not repeat accepted or completed group messages already visible in chat', () => {
  for (const phase of ['accepted', 'completed'] as const) {
    const {container} = render(<SendProgress tracker={tracker} sends={[{...receipt, phase}]}
      online messageSeqs={new Set([8])} />);
    expect(container.textContent).toBe('');
  }
});

it('suppresses only the matching work failure when its process supplies the recovery entry', () => {
  const send = {...receipt,reasonCode:'group_execution_failed'};
  const {rerender,container} = render(<SendProgress tracker={tracker} sends={[send]} online
    messageSeqs={new Set([8])} failedWorkSends={new Set(['other'])} />);
  expect(container.textContent).toContain('群聊执行失败');
  rerender(<SendProgress tracker={tracker} sends={[send]} online
    messageSeqs={new Set([8])} failedWorkSends={new Set(['send'])} />);
  expect(container.textContent).toBe('');
});

it('renders clear Chinese provider failure on paired mobile single chat when raw error is stripped', () => {
  const mobileSingle: TrackedSend = {
    method: 'agent.send',
    sessionId: 's1',
    clientSendId: 'send-m1',
    params: {},
    phase: 'failed',
    error: undefined,
    reasonCode: 'provider_billing_exhausted',
    provider: 'deepseek',
    model: 'deepseek-chat',
    retryable: false,
  };
  render(<SendProgress tracker={tracker} sends={[mobileSingle]} online messageSeqs={new Set()} />);
  const text = screen.getByTestId('send-progress').textContent ?? '';
  expect(text).toContain('deepseek');
  expect(text).toContain('deepseek-chat');
  expect(text).toContain('402');
});

it('deduplicates paired mobile group provider failure against step card when raw error is stripped, and shows Chinese cause when step is absent', () => {
  const mobileGroup: TrackedSend = {
    method: 'group.send',
    sessionId: 'g',
    clientSendId: 'send-m2',
    params: {},
    phase: 'failed',
    error: undefined,
    reasonCode: 'provider_billing_exhausted',
    provider: 'deepseek',
    model: 'deepseek-chat',
    retryable: false,
  };
  const mobileStep: GroupSendStep = {
    ...paused,
    clientSendId: 'send-m2',
    error: null,
    reasonCode: 'provider_billing_exhausted',
    provider: 'deepseek',
    model: 'deepseek-chat',
  };
  const view = render(progress(mobileGroup, { ...chain, error: null, steps: [mobileStep] }));
  expect(screen.queryByTestId('send-progress')).toBeNull();
  view.rerender(progress(mobileGroup, { ...chain, error: null, steps: [] }));
  const text = screen.getByTestId('send-progress').textContent ?? '';
  expect(text).toContain('deepseek');
  expect(text).toContain('deepseek-chat');
  expect(text).toContain('402');
  expect(text).not.toContain('群聊执行失败，请查看本次群聊的执行状态');
});
