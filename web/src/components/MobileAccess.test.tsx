// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MobileAccess } from './MobileAccess';
import { usePhoneNavigation } from '../layout/phoneNavigation';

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
  it('状态读取超时取消请求，保留一次手动重试入口', async () => {
    vi.useFakeTimers();
    try {
      const request = vi.fn((_url, init) => new Promise<Response>((_, reject) => {
        init.signal.addEventListener('abort', () => reject(new Error('cancel')));
      }));
      vi.stubGlobal('fetch', request);
      render(<MobileAccess onClose={vi.fn()} />);
      await act(() => vi.advanceTimersByTimeAsync(7999));
      expect(request).toHaveBeenCalledTimes(1);
      expect(request.mock.calls[0][1].signal.aborted).toBe(false);
      await act(() => vi.advanceTimersByTimeAsync(2));
      expect(request.mock.calls[0][1].signal.aborted).toBe(true);
      // The next scheduled poll may run on the same tick as the timeout.
      expect(request.mock.calls.every(([url]) => url === '/mobile-control/status')).toBe(true);
      expect(request.mock.calls.filter(([, init]) => !init.signal.aborted).length).toBeLessThanOrEqual(1);
      expect(screen.getByRole('button', {name:'重新读取状态'})).toBeTruthy();
      expect(screen.queryByText('开启远程访问')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('加载中不显示空设备，连接就绪时按配对、设备、入口管理排序',async()=>{
    let finish!: (response:Response)=>void;
    vi.stubGlobal('fetch',vi.fn(()=>new Promise<Response>(resolve=>{finish=resolve;})));
    render(<MobileAccess onClose={vi.fn()} />);
    expect(screen.queryByText('暂无已配对设备')).toBeNull();
    expect(screen.queryByText('开启远程访问')).toBeNull();
    finish(json(ready));
    const connect=await screen.findByText(/连接手机 · 生成二维码/);
    const devices=screen.getByText('已配对设备');
    const advanced=screen.getByText('入口管理');
    expect(connect.compareDocumentPosition(devices) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(devices.compareDocumentPosition(advanced) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(advanced.closest('details')?.open).toBe(false);
    expect(screen.getByText('暂无已配对设备')).toBeTruthy();
  });

  it.each(['到期','换址','已使用','离线'])('邀请%s后收起旧码，旧地址再次出现也不复活',async reason=>{
    const at=Date.now();
    const url=ready.origin+'/pair#'+'a'.repeat(43);
    const refresh=reason==='换址'?{...ready,origin:'https://new.invalid'}:
      reason==='已使用'?{...ready,invitationExpiresAt:null}:ready;
    const clock=vi.spyOn(Date,'now').mockReturnValue(at);
    const mock=vi.fn().mockResolvedValueOnce(json(ready)).mockResolvedValueOnce(json({url,expiresAt:at+120000}));
    if(reason==='离线')mock.mockRejectedValueOnce(new TypeError('offline'));
    else mock.mockResolvedValueOnce(json(refresh));
    mock.mockResolvedValueOnce(json(ready));
    vi.stubGlobal('fetch',mock);
    render(<MobileAccess onClose={vi.fn()}/>);
    fireEvent.click(await screen.findByText('连接手机 · 生成二维码'));
    await screen.findByText('打开配对链接');
    if(reason==='到期')clock.mockReturnValue(at+120001);
    fireEvent(window,new Event('focus'));
    await waitFor(()=>expect(screen.queryByText('打开配对链接')).toBeNull());
    fireEvent(window,new Event('pageshow'));
    await screen.findByText('重新生成二维码');
    expect(screen.queryByText('打开配对链接')).toBeNull();
    expect(mock.mock.calls.filter(c=>c[0]==='/mobile-control/pair')).toHaveLength(1);
  });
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
  it('复核中暂停配对，同址恢复显示耗时，只有已验证换址才提醒扫码', async () => {
    const diagnostics={lastFault:{at:Date.now(),kind:'timeoutWarning'},recoveryMs:166,restartCount:0};
    const read=vi.fn().mockResolvedValueOnce(json({...ready,phase:'recovering',state:'正在复核'}))
      .mockResolvedValueOnce(json({...ready,phase:'ready',diagnostics}))
      .mockResolvedValueOnce(json({...ready,phase:'ready',addressChanged:true,diagnostics}));
    vi.stubGlobal('fetch',read);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText('正在复核');
    expect(screen.queryByText(/生成二维码/)).toBeNull();
    fireEvent(window,new Event('focus'));
    await screen.findByText(/恢复耗时 166 毫秒/);
    expect(screen.queryByText(/公网地址已改变/)).toBeNull();
    expect(screen.getByText(/生成二维码/)).toBeTruthy();
    fireEvent(window,new Event('focus'));
    await screen.findByText(/公网地址已改变/);
    expect(read.mock.calls.every(c => c[0] === '/mobile-control/status')).toBe(true);
  });
  it('换机交给原生层后仍在原聊天，系统返回和关闭面板不丢草稿', async () => {
    vi.stubGlobal('matchMedia', () => ({matches:true,addEventListener:vi.fn(),removeEventListener:vi.fn()}));
    vi.spyOn(navigator,'userAgent','get').mockReturnValue('AliasAgentAndroid/1 AliasAgentSwitch/1');
    const requests = vi.fn(async (_url: string) => json(ready));
    vi.stubGlobal('fetch', requests);
    function Chat() {
      const nav = usePhoneNavigation();
      return <>
        <button onClick={() => nav.open({name:'chat'})}>进入原群</button>
        <output data-testid="active-page">{nav.top}</output>
        {nav.main === 'chat' && <input aria-label="草稿" />}
        <button onClick={() => nav.open({name:'mobile-access'})}>查看连接</button>
        {nav.top === 'mobile-access' && <MobileAccess remote onClose={() => nav.back('mobile-access')} />}
      </>;
    }
    render(<Chat/>);
    fireEvent.click(screen.getByText('进入原群'));
    fireEvent.change(screen.getByLabelText('草稿'),{target:{value:'未发送'}});
    for (const exit of ['关闭面板','系统返回','换电脑']) {
      fireEvent.click(screen.getByText('查看连接'));
      await screen.findByText(ready.state);
      if (exit === '系统返回') window.dispatchEvent(new Event('aliasagent:back',{cancelable:true}));
      else {
        const action=screen.getByText(exit);
        if (exit === '换电脑') action.addEventListener('click', e=>e.preventDefault());
        fireEvent.click(action);
      }
      await waitFor(()=>expect(screen.getByTestId('active-page').textContent).toBe('chat'));
      expect((screen.getByLabelText('草稿') as HTMLInputElement).value).toBe('未发送');
    }
    expect(requests.mock.calls.every(([url]) => url === '/mobile-control/status')).toBe(true);
  });

  it('入口差异、取消和结果未知只经状态读回核对，不重复写', async () => {
    const fetchMock = vi.fn().mockResolvedValueOnce(json(ready))
      .mockRejectedValueOnce(new TypeError('offline'))
      .mockResolvedValueOnce(json({...ready,options:{...ready.options,region:'cn',reservedSubdomain:'sample'}}));
    vi.stubGlobal('fetch',fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    const host = screen.getByLabelText('预留二级子域名');
    const apply = () => screen.queryByText('应用入口设置并重连') as HTMLButtonElement | null;
    expect(apply()).toBeNull();
    fireEvent.change(host,{target:{value:'bad address'}});
    expect(apply()?.disabled).toBe(true);
    fireEvent.change(host,{target:{value:' '}});
    expect(apply()).toBeNull();
    fireEvent.change(host,{target:{value:' SAMPLE '}});
    fireEvent.change(screen.getByLabelText('预留地区'),{target:{value:'cn'}});
    fireEvent.click(apply()!);
    expect(screen.getByText(/中断已连接设备/).textContent).toContain(ready.origin);
    fireEvent.click(screen.getByText('取消'));
    expect(fetchMock).toHaveBeenCalledTimes(1);
    fireEvent.click(apply()!);
    const submit=screen.getByText('确认重连');
    fireEvent.click(submit);
    fireEvent.click(submit);
    fireEvent.click(await screen.findByText('重新读取状态'));
    await waitFor(()=>expect(apply()).toBeNull());
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual(['/mobile-control/status','/mobile-control/enable','/mobile-control/status']);
    expect(JSON.parse(fetchMock.mock.calls[1][1].body).reservedSubdomain).toBe('sample');
  });

  it('手机的当前电脑提供换机入口，打开扫描前退出面板，不改写原连接', async () => {
    vi.spyOn(window.navigator,'userAgent','get').mockReturnValue('AliasAgentAndroid/1 AliasAgentSwitch/1');
    const read = vi.fn().mockResolvedValueOnce(json(ready));
    vi.stubGlobal('fetch',read);
    const close=vi.fn();
    render(<MobileAccess remote onClose={close}/>);
    await screen.findByText(ready.state);
    const link=screen.getByRole('link',{name:'换电脑'});
    expect(link.getAttribute('href')).toBe('/.aliasagent/switch-computer');
    link.addEventListener('click', event=>event.preventDefault());
    fireEvent.click(link);
    expect(close).toHaveBeenCalledOnce();
    expect(read).toHaveBeenCalledTimes(1);
  });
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
    expect(screen.getByRole('alert').textContent).toContain('状态暂未刷新');
    expect(screen.getByRole('alert').textContent).toContain('上次读取');

    fireEvent(window, new Event('pageshow'));
    await screen.findByText(ready.state);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(path.value).toBe('my-draft.exe');
    expect(screen.getByText(/其他设备已更改/)).toBeTruthy();
    expect((screen.getByText('应用入口设置并重连') as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByText('使用最新设置'));
    expect(path.value).toBe('from-server.exe');
  });

  it('后台状态读回不会抹掉操作错误或重置表单', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(ready))
      .mockResolvedValueOnce(json({ error: 'cpolar 配置不匹配' }, 409))
      .mockResolvedValueOnce(json({ ...ready, state: '重连状态已刷新' }));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={() => {}} />);
    await screen.findByText(ready.state);
    fireEvent.change(screen.getByLabelText('可执行文件路径（留空自动查找）'),{target:{value:'new.exe'}});
    fireEvent.click(screen.getByRole('button', { name: '应用入口设置并重连' }));
    fireEvent.click(screen.getByText('确认重连'));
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
    fireEvent.click(screen.getByText('确认关闭'));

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
    fireEvent.click(screen.getByText('确认关闭'));

    await screen.findByText(/状态暂未刷新/);
    expect(screen.queryByText(/请在电脑上重新开启/)).toBeNull();
    for (const name of ['关闭远程访问', '撤销', '连接手机 · 生成二维码']) {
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
    fireEvent.click(screen.getByText('确认关闭'));
    const enable = await screen.findByRole('button', { name: '开启远程访问' }) as HTMLButtonElement;
    expect(enable.disabled).toBe(false);
    expect(screen.queryByText(/请在电脑上重新开启/)).toBeNull();
  });
});

describe('MobileAccess 撤销设备确认', () => {
  const alpha = { id: 'device-alpha-1234', label: '小林手机', origin: ready.origin, created: 1, lastSeen: 1 };
  const beta = { id: 'device-beta-5678', origin: ready.origin, created: 2, lastSeen: 2 };
  const twoDevices = { ...ready, devices: [alpha, beta] };
  const oneDevice = { ...ready, devices: [alpha] };
  const noDevice = { ...ready, devices: [] };

  it('查看、取消和关闭面板都不发撤销请求，确认区写明目标与后果', async () => {
    const fetchMock = vi.fn(async (_path: string) => json(twoDevices));
    vi.stubGlobal('fetch', fetchMock);
    const onClose = vi.fn();
    render(<MobileAccess onClose={onClose} />);
    await screen.findByText(ready.state);
    expect(screen.getByRole('button', { name: '连接手机 · 生成二维码' })).toBeTruthy();

    fireEvent.click(screen.getAllByRole('button', { name: '撤销' })[0]);
    const confirm = screen.getByLabelText('确认撤销设备');
    expect(confirm.textContent).toContain('小林手机');
    expect(confirm.textContent).toContain('失去对当前电脑的访问');
    expect(confirm.textContent).toContain('重新扫码配对');
    expect(screen.getByRole('button', { name: '连接手机 · 生成二维码' })).toBeTruthy();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status']);

    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();

    fireEvent.click(screen.getAllByRole('button', { name: '撤销' })[1]);
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('devi…5678');

    fireEvent.click(screen.getByRole('button', { name: '关闭面板' }));
    expect(onClose).toHaveBeenCalledOnce();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status']);
  });

  it('确认期间换设备会取消原确认，需再次点击才为目标设备打开确认', async () => {
    const fetchMock = vi.fn(async (_path: string) => json(twoDevices));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getAllByRole('button', { name: '撤销' })[0]);
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('小林手机');

    fireEvent.click(screen.getAllByRole('button', { name: '撤销' })[1]);
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();

    fireEvent.click(screen.getAllByRole('button', { name: '撤销' })[1]);
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('devi…5678');
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status']);
  });

  it('确认期间列表刷新后目标消失，自动取消确认且不发撤销', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(noDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('小林手机');

    fireEvent(window, new Event('focus'));
    await waitFor(() => expect(screen.queryByLabelText('确认撤销设备')).toBeNull());
    expect(screen.getByText('暂无已配对设备')).toBeTruthy();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status', '/mobile-control/status']);
  });

  it('确认期间列表刷新后目标设备信息变化，自动取消确认且不发撤销', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json({ ...ready, devices: [{ ...alpha, label: '换了一部手机' }] }));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('小林手机');

    fireEvent(window, new Event('focus'));
    await waitFor(() => expect(screen.queryByLabelText('确认撤销设备')).toBeNull());
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('换了一部手机');
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status', '/mobile-control/status']);
  });

  it('确认前重新核对目标，过期的目标只取消确认不发撤销请求', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(noDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    fireEvent.click(screen.getByRole('button', { name: '确认撤销' }));

    await screen.findByText(/设备列表已变化，已取消撤销/);
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();
    expect(screen.getByText('暂无已配对设备')).toBeTruthy();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status', '/mobile-control/status']);
  });

  it('确认撤销提交中禁用按钮，双击同一意图只发一次撤销请求', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json({ ...oneDevice, devices: [{ ...alpha, lastSeen: 9999 }] }))
      .mockResolvedValueOnce(json(noDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    const submit = screen.getByRole('button', { name: '确认撤销' });
    fireEvent.click(submit);

    expect((screen.getByRole('button', { name: '确认撤销' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: '确认撤销' }));
    fireEvent.click(submit);

    await screen.findByText('暂无已配对设备');
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke',
    ]);
  });

  it('撤销结果不明确时先读状态核对，核对前禁用撤销，读回后才允许重试', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(oneDevice))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(noDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    fireEvent.click(screen.getByRole('button', { name: '确认撤销' }));

    await screen.findByText(/操作结果未确认，请先核对连接状态/);
    const revoke = screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement;
    expect(revoke.disabled).toBe(true);
    fireEvent.click(revoke);
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke',
    ]);

    fireEvent(window, new Event('focus'));
    await waitFor(() => expect((screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByText(/操作结果未确认/)).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    fireEvent.click(screen.getByRole('button', { name: '确认撤销' }));
    await screen.findByText('暂无已配对设备');
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke',
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke',
    ]);
  });

  it.each([{}, oneDevice])('撤销结果缺字段或仍含目标时保留可见状态并禁止重复操作 %#', async result => {
    const fetchMock = vi.fn().mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(oneDevice)).mockResolvedValueOnce(json(result));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', {name:'撤销'}));
    fireEvent.click(screen.getByRole('button', {name:'确认撤销'}));
    await screen.findByText(/上次撤销结果尚未核对/);
    expect((screen.getByRole('button', {name:'撤销'}) as HTMLButtonElement).disabled).toBe(true);
    expect(fetchMock).toHaveBeenCalledTimes(3);
  });

  it('同名设备列表与确认使用同一配对标识', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(json({...ready, devices:[
      {...alpha, label:'Android 手机',id:'abc1234'}, {...beta,label:'Android 手机',id:'def1234'}
    ]})));
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(/Android 手机 · c1234/);
    expect(screen.getByText(/Android 手机 · f1234/)).toBeTruthy();
    fireEvent.click(screen.getAllByRole('button', {name:'撤销'})[0]);
    expect(screen.getByLabelText('确认撤销设备').textContent).toContain('Android 手机 · c1234');
  });

  it('撤销请求失败后先重新读取状态才允许再次撤销', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json(oneDevice))
      .mockResolvedValueOnce(json({ error: '设备记录已变化' }, 409))
      .mockResolvedValueOnce(json(oneDevice));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    await screen.findByText(ready.state);
    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    fireEvent.click(screen.getByRole('button', { name: '确认撤销' }));

    await screen.findByText(/设备记录已变化/);
    expect(screen.getByText(/上次撤销结果尚未核对/)).toBeTruthy();
    const revoke = screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement;
    expect(revoke.disabled).toBe(true);
    fireEvent.click(revoke);
    expect(screen.queryByLabelText('确认撤销设备')).toBeNull();
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke',
    ]);

    fireEvent.click(screen.getByRole('button', { name: '重新读取状态' }));
    await waitFor(() => expect(screen.queryByText(/上次撤销结果尚未核对/)).toBeNull());
    expect((screen.getByRole('button', { name: '撤销' }) as HTMLButtonElement).disabled).toBe(false);
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
      '/mobile-control/status', '/mobile-control/status', '/mobile-control/revoke', '/mobile-control/status',
    ]);
  });

  it('未配对时保留正常连接入口，可直接生成配对二维码', async () => {
    const url = `${ready.origin}/pair#${'a'.repeat(43)}`;
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json(noDevice))
      .mockResolvedValueOnce(json({ url, expiresAt: Date.now() + 120_000 }));
    vi.stubGlobal('fetch', fetchMock);
    render(<MobileAccess onClose={vi.fn()} />);
    const pair = await screen.findByRole('button', { name: '连接手机 · 生成二维码' });
    expect(screen.getByText('暂无已配对设备')).toBeTruthy();
    expect(screen.queryByRole('button', { name: '撤销' })).toBeNull();
    fireEvent.click(pair);
    await screen.findByText('打开配对链接');
    expect(fetchMock.mock.calls.map(([path]) => path)).toEqual(['/mobile-control/status', '/mobile-control/pair']);
  });
});
