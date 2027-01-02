// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient, GroupSendStep } from '../protocol';
import { GroupCorrectionNotice } from './GroupCorrectionNotice';

afterEach(cleanup);

function notice(error: string, request = vi.fn()) {
  const step: GroupSendStep = {
    memberId: 'm', source: 'reaction', status: 'failed', triggerSeq: 1, publicSeq: null,
    stepId: 's', attemptId: 'a', correctionsUsed: 4, canRetry: true, error,
  };
  render(<GroupCorrectionNotice step={step} groupId="g" offline={false}
    client={{ request } as unknown as CoreClient} refresh={() => {}} />);
  return screen.getByRole('region', { name: '成员交卷状态' });
}

it.each([
  ['missing_group_route', '群主没有提交路由决定'],
  ['missing_group_react', '成员没有提交发言或沉默的决定'],
  ['本轮未调用交卷工具。', '本轮没有调用交卷工具'],
  ['本轮必须使用 group_route 交卷', '群主使用了错误的交卷工具'],
  ['本轮是反应轮：请用 group_react 交卷（group_route 只用于群主合并轮）。', '成员使用了错误的交卷工具'],
  ['invalid_group_route：本轮调用了 3 次，必须恰好一次', '群主在同一次回复中重复提交了路由决定'],
  ['invalid_group_route：未知成员名「PRIVATE_VALUE」（不在本群未移除成员名单里）', '群主点名的成员不在当前名单中'],
  ['未知成员名「错误名字」（不在本群未移除成员名单里）；名单：PRIVATE_VALUE。修正后重新调用 group_route。', '群主点名的成员不在当前名单中'],
  ['members 里出现了非字符串项；名单：PRIVATE_VALUE。修正后重新调用 group_route。', '群主提交的成员名单格式无效'],
  ['pass=false 时 message 必须是字符串；修正后重新调用 group_react。', '提交的发言正文格式无效'],
  ['invalid_group_react：图片引用无效或不属于本成员', '提交的图片引用无效或不属于该成员'],
  ['PRIVATE_VALUE 含有 未知成员名「PRIVATE_VALUE」', '成员未提交有效的回复或决定'],
])('只展示公开的纠正原因 %#', (error, expected) => {
  const view = notice(error);
  expect(view.textContent).toContain(expected);
  expect(view.textContent).not.toContain('PRIVATE_VALUE');
  expect(view.textContent).not.toContain('修正后重新调用');
});

it('操作失败时也不展示 RPC 原始错误', async () => {
  const view = notice('missing_group_react', vi.fn().mockRejectedValue(new Error('PRIVATE_VALUE')));
  fireEvent.click(screen.getByRole('button', { name: '重试此步骤' }));
  expect((await screen.findByRole('alert')).textContent).toContain('操作未能确认');
  expect(view.textContent).not.toContain('PRIVATE_VALUE');
});

it('已由用户跳过即使带 correctionsUsed 也中性展示，不误报故障或纠正暂停', () => {
  const step: GroupSendStep = {
    memberId: 'm', source: 'reaction', status: 'cancelled', triggerSeq: 1, publicSeq: null,
    stepId: 's', attemptId: 'a', reasonCode: 'user_skipped', correctionsUsed: 2, error: null,
  };
  const view = render(<GroupCorrectionNotice step={step} groupId="g" offline={false}
    member={{ id: 'm', name: '甲', template: 'general', removedAt: null, overrides: null, effective: { tools: [] } }}
    client={{ request: vi.fn() } as unknown as CoreClient} refresh={() => {}} />);
  const region = screen.getByRole('region', { name: '成员交卷状态' });
  expect(region.textContent).toBe('甲 · 已由用户跳过');
  expect(region.textContent).not.toContain('自动纠正已暂停');
  expect(region.textContent).not.toContain('纠正 2 次');
  expect(region.textContent).not.toContain('user_skipped');
  expect(screen.queryByRole('button', { name: '重试此步骤' })).toBeNull();
  expect(screen.queryByRole('button', { name: '结束此步骤' })).toBeNull();
  expect(region.querySelector('details')).toBeNull();
  expect(region.getAttribute('data-step-status')).toBe('cancelled');
  expect(view.container.querySelector('.group-step-action')).toBeNull();
});

it('keeps gateway categories in member diagnostics only', () => {
  const step: GroupSendStep = { memberId:'m', source:'job-settled', status:'failed', triggerSeq:1,
    publicSeq:null, error:'HTTP 400 — media: 请核对媒体格式和模型输入能力' };
  const props = {step, groupId:'g', offline:false, client:{} as CoreClient, refresh:() => {}};
  const view = render(<GroupCorrectionNotice {...props}/>);
  expect(view.container.textContent).not.toMatch(/HTTP 400|媒体格式/);
  view.rerender(<GroupCorrectionNotice {...props} memberView/>);
  fireEvent.click(screen.getByText('查看诊断'));
  expect(view.container.querySelector('details')?.textContent).toContain(step.error);
});

it('已知供应商封闭故障在桌面与移动端均展示清晰中文与归属，移动端绝不渲染原始诊断 details', () => {
  const step: GroupSendStep = {
    memberId: 'm', source: 'reaction', status: 'failed', triggerSeq: 1, publicSeq: null,
    reasonCode: 'provider_billing_exhausted', provider: 'magpie', model: 'deepseek/deepseek-flash',
    error: 'RAW_SECRET_GATEWAY_TRACE HTTP 402',
  };
  const props = {
    step, groupId: 'g', offline: false, client: {} as CoreClient, refresh: () => {},
    member: { id: 'm', name: '编码员', template: 'general', removedAt: null, overrides: null, effective: null },
  };
  // 共享群聊视图：展示清晰中文供应商与模型原因，不含原始诊断与 details
  const view = render(<GroupCorrectionNotice {...props} />);
  expect(view.container.textContent).toContain('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402）');
  expect(view.container.textContent).not.toContain('RAW_SECRET_GATEWAY_TRACE');
  expect(view.container.querySelector('details')).toBeNull();

  // 配对移动端即使传 memberView=true 也禁止渲染 <details> 原始诊断
  view.rerender(<GroupCorrectionNotice {...props} memberView remote />);
  expect(view.container.textContent).toContain('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402）');
  expect(view.container.textContent).not.toContain('RAW_SECRET_GATEWAY_TRACE');
  expect(view.container.querySelector('details')).toBeNull();

  // 移动端 step.error 已被核心剥离为 null 时，仅凭封闭 reasonCode + provider/model 仍准确展示
  view.rerender(<GroupCorrectionNotice {...props} step={{ ...step, error: null }} memberView remote />);
  expect(view.container.textContent).toContain('供应商「magpie」（deepseek/deepseek-flash）余额或额度不足（HTTP 402）');
  expect(view.container.querySelector('details')).toBeNull();

  // 桌面端非远程成员视图仍可展开查看原始诊断
  view.rerender(<GroupCorrectionNotice {...props} memberView remote={false} />);
  fireEvent.click(screen.getByText('查看诊断'));
  expect(view.container.querySelector('details')?.textContent).toContain('RAW_SECRET_GATEWAY_TRACE');
});
