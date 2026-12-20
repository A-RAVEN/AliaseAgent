// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { CodexAccount } from './CodexAccount';

afterEach(cleanup);

it('用公开操作标识取消，旧核心提示升级', async () => {
  const request=vi.fn().mockResolvedValueOnce({state:'pending',operationId:'public-id'})
    .mockResolvedValueOnce({state:'cancelled'}).mockResolvedValueOnce({state:'signedOut'}).mockRejectedValueOnce(new Error('[-32601]'));
  render(<CodexAccount client={{request} as unknown as CoreClient}/>);
  fireEvent.click(await screen.findByText('取消登录'));
  await screen.findByText('登录已取消');
  await screen.findByText(/尚未登录/);
  expect(screen.queryByText('退出本环境')).toBeNull();
  expect(request.mock.calls[1]).toEqual(['codex.auth.cancel',{operationId:'public-id'}]);
  fireEvent.click(screen.getByText('登录 Codex'));
  await waitFor(()=>expect(screen.getByText(/更新电脑端/)).toBeTruthy());
});

it.each(['cancelled', 'expired', 'failed'])('管理页重新登录结束为 %s 时保留实际账号和退出入口', async state => {
  const request=vi.fn().mockResolvedValueOnce({state:'pending',operationId:'new'})
    .mockResolvedValueOnce({state}).mockResolvedValueOnce({state:'signedIn',accountHint: 'a***', accountRef: 'ref-a'});
  render(<CodexAccount client={{request} as unknown as CoreClient} mode="manage" />);
  fireEvent.click(await screen.findByText('取消登录'));
  await screen.findByText('退出本环境');
  expect(request.mock.calls[2]).toEqual(['codex.auth.status',{}]);
  expect(screen.getByRole('status').textContent).toContain('已登录 a***');
  expect(screen.getByText('重新登录')).toBeTruthy();
});

it('手机端不请求本机账号', () => {
  const marker=document.createElement('meta');
  marker.name='aliasagent-mobile-access';
  document.head.appendChild(marker);
  const request=vi.fn();
  try {
    render(<CodexAccount client={{request} as unknown as CoreClient}/>);
    expect(request).not.toHaveBeenCalled();
  } finally { marker.remove(); }
});

it('模板初始查询失败只允许重查', async () => {
  const request = vi.fn().mockRejectedValueOnce(new Error('offline'));
  render(<CodexAccount client={{request} as unknown as CoreClient}/>);
  await screen.findByText('重新检查');
  expect(screen.queryByText('重新登录')).toBeNull();
});

it('管理页刷新失败时仍有直接重新登录入口', async () => {
  const request=vi.fn().mockRejectedValueOnce(new Error('refresh failed')).mockResolvedValueOnce({state:'pending',operationId:'new'});
  render(<CodexAccount mode="manage" client={{request} as unknown as CoreClient}/>);
  fireEvent.click(await screen.findByText('重新登录'));
  expect(request.mock.calls[1]).toEqual(['codex.auth.start',{}]);
  await screen.findByText('取消登录');
});

it('设置页跟随本机 CLI 登录，通知只触发查询，不直接改变授权', async () => {
  let refresh: (() => void) | undefined;
  const request = vi.fn().mockResolvedValueOnce({state:'signedOut'})
    .mockResolvedValueOnce({state:'pending', operationId:'external'})
    .mockResolvedValueOnce({state:'signedOut'});
  const client = { request, onCodexAccountChanged: (f: () => void) => {
    refresh = f;
    return () => { refresh = undefined; };
  }} as unknown as CoreClient;
  const view = render(<CodexAccount client={client} />);
  await screen.findByText('登录 Codex');
  await act(async () => { refresh?.(); });
  await screen.findByText('取消登录');
  await act(async () => { refresh?.(); });
  await screen.findByText('登录 Codex');
  expect(request.mock.calls).toEqual(Array(3).fill(['codex.auth.status', {}]));
  view.unmount();
  expect(refresh).toBeUndefined();
});

it('管理页打开失败后可重试，不改变登录状态', async () => {
  const request = vi.fn().mockResolvedValue({state:'signedIn', accountHint: 'a***', accountRef: 'ref-a'});
  const onManage = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(undefined);
  render(<CodexAccount client={{ request } as unknown as CoreClient} onManage={onManage} />);
  fireEvent.click(await screen.findByText('管理账号'));
  await screen.findByText(/未能打开账号管理/);
  fireEvent.click(screen.getByText('管理账号'));
  expect(screen.queryByText(/未能打开账号管理/)).toBeNull();
  expect(request).toHaveBeenCalledTimes(1);
  expect(onManage).toHaveBeenCalledTimes(2);
});

it('模板页 inline 已登录只给状态与管理入口，不给直接重新登录或退出', async () => {
  const request = vi.fn().mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' });
  const onManage = vi.fn();
  const first = render(<CodexAccount client={{ request } as unknown as CoreClient} onManage={onManage} />);
  await screen.findByText('管理账号');
  expect(screen.getByRole('status').textContent).toContain('已登录 a***');
  expect(screen.queryByText('重新登录')).toBeNull();
  expect(screen.queryByText('退出本环境')).toBeNull();
  fireEvent.click(screen.getByText('管理账号'));
  expect(onManage).toHaveBeenCalledOnce();
  expect(request).toHaveBeenCalledTimes(1);
  first.unmount();

  const secondRequest = vi.fn().mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' });
  render(<CodexAccount client={{ request: secondRequest } as unknown as CoreClient} />);
  await screen.findByText(/服务管理页/);
  expect(screen.queryByText('管理账号')).toBeNull();
  expect(screen.queryByText('重新登录')).toBeNull();
  expect(screen.queryByText('退出本环境')).toBeNull();
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
});

it('管理页退出先就地确认目标与后果，查看与取消不发退出请求', async () => {
  const request = vi.fn().mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' });
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" />);
  await screen.findByText('退出本环境');
  expect(screen.getByText('重新登录')).toBeTruthy();
  expect(request.mock.calls.map(([method]) => method)).toEqual(['codex.auth.status']);

  fireEvent.click(screen.getByText('退出本环境'));
  const confirm = screen.getByLabelText('确认退出账号');
  expect(confirm.textContent).toContain('a***');
  expect(confirm.textContent).toContain('失去该账号的登录');
  expect(confirm.textContent).toContain('需要重新登录');
  expect(confirm.textContent).toContain('模板与设置不会被删除');
  expect(request.mock.calls.map(([method]) => method)).toEqual(['codex.auth.status']);

  fireEvent.click(screen.getByText('取消'));
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual(['codex.auth.status']);
});

it('确认退出前重新核对目标，状态已变化时只取消确认不发退出', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'b***', accountRef: 'ref-b' });
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));
  await screen.findByText(/账号状态已变化，已取消退出/);
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual(['codex.auth.status', 'codex.auth.status']);
  expect(screen.getByRole('status').textContent).toContain('b***');
});

it('同样的掩码不能确认另一个账号', async () => {
  const request = vi.fn().mockResolvedValueOnce({state:'signedIn',accountHint:'a***',accountRef:'one'})
    .mockResolvedValueOnce({state:'signedIn',accountHint:'a***',accountRef:'two'});
  render(<CodexAccount client={{request} as unknown as CoreClient} mode="manage"/>);
  fireEvent.click(await screen.findByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));
  await screen.findByText(/账号状态已变化/);
  expect(request).toHaveBeenCalledTimes(2);
});

it('确认期间账号变化通知使目标变化时自动取消确认，不发退出', async () => {
  let refresh: (() => void) | undefined;
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedOut' });
  const client = { request, onCodexAccountChanged: (f: () => void) => { refresh = f; return () => { refresh = undefined; }; } } as unknown as CoreClient;
  render(<CodexAccount client={client} mode="manage" />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  expect(screen.getByLabelText('确认退出账号')).toBeTruthy();

  await act(async () => { refresh?.(); });
  await screen.findByText(/账号状态已变化，已取消退出/);
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual(['codex.auth.status', 'codex.auth.status']);
});

it('确认退出提交中禁用按钮，双击只发一次退出请求', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a', operationId: 'just-completed' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedOut' });
  const onChanged = vi.fn();
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" onChanged={onChanged} />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  const submit = screen.getByRole('button', { name: '确认退出' });
  fireEvent.click(submit);
  expect((screen.getByRole('button', { name: '确认退出' }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole('button', { name: '确认退出' }));
  fireEvent.click(submit);

  await screen.findByText('登录 Codex');
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout',
  ]);
  expect(request.mock.calls[2]).toEqual(['codex.auth.logout', {accountRef:'ref-a'}]);
  expect(onChanged).toHaveBeenCalledOnce();
});

it('退出失败先读状态核对，读回仍已登录才允许重试', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockRejectedValueOnce(new Error('网络中断'))
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedOut' });
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));

  await screen.findByText(/退出未完成/);
  expect(screen.getByRole('alert').textContent).toContain('网络中断');
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout', 'codex.auth.status',
  ]);
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  const again = screen.getByRole('button', { name: '退出本环境' }) as HTMLButtonElement;
  expect(again.disabled).toBe(false);

  fireEvent.click(again);
  fireEvent.click(screen.getByText('确认退出'));
  await screen.findByText('登录 Codex');
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout', 'codex.auth.status',
    'codex.auth.status', 'codex.auth.logout',
  ]);
});

it('退出失败且核对读回也失败时禁用退出，重新检查状态后才允许重试', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockRejectedValueOnce(new Error('offline'))
    .mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' });
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));

  await screen.findByText(/退出结果尚未确认/);
  const again = screen.getByRole('button', { name: '退出本环境' }) as HTMLButtonElement;
  expect(again.disabled).toBe(true);
  fireEvent.click(again);
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout', 'codex.auth.status',
  ]);

  fireEvent.click(screen.getByRole('button', { name: '重新检查状态' }));
  await waitFor(() => expect((screen.getByRole('button', { name: '退出本环境' }) as HTMLButtonElement).disabled).toBe(false));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout', 'codex.auth.status', 'codex.auth.status',
  ]);
});

it('退出结果不明但读回已退出时按已退出处理', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockResolvedValueOnce({ state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' })
    .mockRejectedValueOnce(new Error('timeout'))
    .mockResolvedValueOnce({ state: 'signedOut' });
  const onChanged = vi.fn();
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" onChanged={onChanged} />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));

  await screen.findByText('登录 Codex');
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(onChanged).toHaveBeenCalledOnce();
  expect(request.mock.calls.map(([method]) => method)).toEqual([
    'codex.auth.status', 'codex.auth.status', 'codex.auth.logout', 'codex.auth.status',
  ]);
});

it('管理页未登录保留登录入口', async () => {
  const request = vi.fn()
    .mockResolvedValueOnce({ state: 'signedOut' })
    .mockResolvedValueOnce({ state: 'pending', operationId: 'op' });
  render(<CodexAccount client={{ request } as unknown as CoreClient} mode="manage" />);
  fireEvent.click(await screen.findByText('登录 Codex'));
  expect(request.mock.calls[1]).toEqual(['codex.auth.start', {}]);
  await screen.findByText('取消登录');
  expect(screen.queryByText('退出本环境')).toBeNull();
});
