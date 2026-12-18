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

it.each(['cancelled', 'expired', 'failed'])('重新登录结束为 %s 时保留实际账号和退出入口', async state => {
  const request=vi.fn().mockResolvedValueOnce({state:'pending',operationId:'new'})
    .mockResolvedValueOnce({state}).mockResolvedValueOnce({state:'signedIn',accountHint:'a***'});
  render(<CodexAccount client={{request} as unknown as CoreClient}/>);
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

it('刷新失败时仍有直接重新登录入口', async () => {
  const request=vi.fn().mockRejectedValueOnce(new Error('refresh failed')).mockResolvedValueOnce({state:'pending',operationId:'new'});
  render(<CodexAccount client={{request} as unknown as CoreClient}/>);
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
