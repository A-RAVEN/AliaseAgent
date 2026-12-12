// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MobileAccess } from './MobileAccess';

const ready = {
  state: '公网入口已就绪',
  enabled: true,
  origin: 'https://fixture.invalid',
  devices: [],
  options: { region: '', executable: 'original.exe' },
};

const json = (payload: object, status = 200) =>
  new Response(JSON.stringify(payload), { status, headers: { 'Content-Type': 'application/json' } });

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('MobileAccess 配对链接', () => {
  it.each([
    ['Mozilla/5.0 (Linux; Android) AliasAgentAndroid/1', '_self'],
    ['Mozilla/5.0 (Linux; Android)', '_blank'],
    ['Mozilla/5.0 (Windows NT 10.0)', '_blank'],
  ])('为 %s 选择 %s', async (agent, target) => {
    vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(agent);
    const url = `${ready.origin}/pair#${'a'.repeat(43)}`;
    vi.stubGlobal('fetch', vi.fn()
      .mockResolvedValueOnce(json(ready))
      .mockResolvedValueOnce(json({ url, expiresAt: Date.now() + 120_000 })));
    render(<MobileAccess remote onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '连接手机 · 生成二维码' }));
    const link = await screen.findByRole('link', { name: '打开配对链接' });
    expect(link.getAttribute('href')).toBe(url);
    expect(link.getAttribute('target')).toBe(target);
    expect(link.getAttribute('rel')).toBe('noreferrer noopener');
  });
});

describe('MobileAccess 状态恢复', () => {
  it('前台返回时标记过期状态，读取成功清除错误并保留输入', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(ready))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce(json({
        ...ready, options: { ...ready.options, executable: 'from-server.exe' },
      }));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess remote onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByText('cpolar 客户端'));
    const path = screen.getByLabelText('可执行文件路径（留空自动查找）') as HTMLInputElement;
    fireEvent.change(path, { target: { value: 'my-draft.exe' } });

    fireEvent(window, new Event('focus'));
    expect((await screen.findByRole('alert')).textContent).toContain('暂时无法连接电脑');
    expect(screen.queryByText(ready.state)).toBeNull();
    expect(screen.getByRole('status').textContent).toContain('状态暂未刷新');

    fireEvent(window, new Event('pageshow'));
    await screen.findByText(ready.state);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(path.value).toBe('my-draft.exe');
  });

  it('后台状态读回不会抹掉操作错误或重置表单', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(ready))
      .mockResolvedValueOnce(json({ error: 'cpolar 配置不匹配' }, 409))
      .mockResolvedValueOnce(json({ ...ready, state: '重连状态已刷新' }));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '应用入口设置并重连' }));
    expect((await screen.findByRole('alert')).textContent).toContain('cpolar 配置不匹配');

    fireEvent(document, new Event('visibilitychange'));
    await screen.findByText('重连状态已刷新');
    expect(screen.getByRole('alert').textContent).toContain('cpolar 配置不匹配');
  });

  it('前台恢复的新读取优先，忽略已被取代的失败', async () => {
    let rejectOld!: (error: Error) => void;
    const fetchMock = vi.fn()
      .mockImplementationOnce(() => new Promise((_, reject) => { rejectOld = reject; }))
      .mockResolvedValueOnce(json(ready));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={() => {}} />);
    fireEvent(window, new Event('focus'));
    await screen.findByText(ready.state);
    rejectOld(new TypeError('Failed to fetch'));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(fetchMock.mock.calls[0][1].signal.aborted).toBe(true);
  });
});

describe('MobileAccess 远程关闭和离线操作', () => {
  const readyWithDevice = {
    ...ready,
    devices: [{ id: 'fixture-device', label: '测试设备', origin: ready.origin, created: 1, lastSeen: 1 }],
  };
  const disabled = { ...readyWithDevice, enabled: false, origin: null, state: '正在关闭远程访问' };

  it('远端收到关闭确认后引导从电脑重开，网络错误不盖掉关闭状态', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(readyWithDevice))
      .mockResolvedValueOnce(json(disabled, 202))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce(json(readyWithDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess remote onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '关闭远程访问' }));

    await screen.findByText(/请在电脑上重新开启/);
    expect(screen.queryByRole('button', { name: '开启远程访问' })).toBeNull();
    expect((screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent(window, new Event('focus'));
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(3));
    expect(screen.getByRole('status').textContent).toContain('远程访问已关闭');
    expect(screen.queryByRole('alert')).toBeNull();

    fireEvent(window, new Event('pageshow'));
    await screen.findByText(ready.state);
    expect((screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('关闭请求断网且没有确认时显示重试，读回成功后恢复按钮', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(readyWithDevice))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce(json(readyWithDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess remote onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '关闭远程访问' }));

    await screen.findByText(/状态暂未刷新/);
    expect(screen.queryByText(/请在电脑上重新开启/)).toBeNull();
    for (const name of ['关闭远程访问', '撤销', '应用入口设置并重连', '连接手机 · 生成二维码']) {
      expect((screen.getByRole('button', { name }) as HTMLButtonElement).disabled).toBe(true);
    }
    expect((screen.getByRole('button', { name: '关闭面板' }) as HTMLButtonElement).disabled).toBe(false);
    fireEvent(window, new Event('focus'));
    await screen.findByText(ready.state);
    expect((screen.getByRole('button', { name: '关闭远程访问' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('电脑关闭远程访问后仍能重新开启', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(readyWithDevice))
      .mockResolvedValueOnce(json(disabled));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '关闭远程访问' }));
    const enable = await screen.findByRole('button', { name: '开启远程访问' }) as HTMLButtonElement;
    expect(enable.disabled).toBe(false);
    expect(screen.queryByText(/请在电脑上重新开启/)).toBeNull();
  });
});
