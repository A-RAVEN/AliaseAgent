// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { ProvidersPage } from './ProvidersPage';

afterEach(cleanup);

it('服务管理页退出账号先就地确认，取消不发退出，确认只发一次退出', async () => {
  const request = vi.fn(async (method: string) => {
    if (method === 'config.get') return { providers: {} };
    if (method === 'codex.auth.status') return { state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' };
    if (method === 'codex.auth.logout') return { state: 'signedOut' };
    return {};
  });
  const client = { request } as unknown as CoreClient;
  render(<ProvidersPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  await screen.findByText('退出本环境');
  expect(screen.getByText('重新登录')).toBeTruthy();

  fireEvent.click(screen.getByText('退出本环境'));
  const confirm = screen.getByLabelText('确认退出账号');
  expect(confirm.textContent).toContain('a***');
  expect(confirm.textContent).toContain('需要重新登录');
  fireEvent.click(screen.getByText('取消'));
  expect(screen.queryByLabelText('确认退出账号')).toBeNull();
  expect(request.mock.calls.filter(([method]) => method === 'codex.auth.logout')).toHaveLength(0);

  fireEvent.click(screen.getByText('退出本环境'));
  fireEvent.click(screen.getByText('确认退出'));
  await screen.findByText('登录 Codex');
  expect(request.mock.calls.filter(([method]) => method === 'codex.auth.logout')).toHaveLength(1);
  expect(request.mock.calls.filter(([method]) => method === 'codex.auth.start')).toHaveLength(0);
  expect(screen.queryByText('退出本环境')).toBeNull();
});

it('退出确认打开后关闭面板不触发退出请求', async () => {
  const request = vi.fn(async (method: string) => {
    if (method === 'config.get') return { providers: {} };
    if (method === 'codex.auth.status') return { state: 'signedIn', accountHint: 'a***', accountRef: 'ref-a' };
    return {};
  });
  const onClose = vi.fn();
  const view = render(<ProvidersPage client={{ request } as unknown as CoreClient} onClose={onClose} onChanged={vi.fn()} />);
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('退出本环境'));
  expect(screen.getByLabelText('确认退出账号')).toBeTruthy();
  fireEvent.click(screen.getByTestId('providers-close'));
  expect(onClose).toHaveBeenCalledOnce();
  view.unmount();
  expect(request.mock.calls.filter(([method]) => method === 'codex.auth.logout')).toHaveLength(0);
});

it('未检查和已缓存分别说明，命令与连接参数留在详情',async()=>{
  const client={request:vi.fn(async()=>({providers:{
    local:{kind:'codex',command:'sample command',startupTimeoutMs:2300,models:[]},
    gateway:{baseUrl:'https://example.test',hasApiKey:true,models:[{id:'test'}]},
  }}))} as unknown as CoreClient;
  render(<ProvidersPage client={client} remote onChanged={vi.fn()} onClose={vi.fn()}/>);
  expect(await screen.findByText(/尚未检查.*0 个目录模型/)).toBeTruthy();
  expect(screen.getByText(/已有缓存，检查时间未知.*1 个目录模型/)).toBeTruthy();
  expect(screen.getByText(/sample command/).closest('details')?.open).toBe(false);
  expect(screen.getByText(/2300ms/)).toBeTruthy();
  expect(screen.getByText(/https:\/\/example.test/).closest('details')?.open).toBe(false);
});
