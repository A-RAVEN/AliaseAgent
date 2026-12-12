import { useEffect, useRef, useState } from 'react';
import { QRCodeSVG } from 'qrcode.react';
import { externalLinkTarget } from '../layout/externalLinkTarget';

type Options = { region: string; reservedSubdomain?: string; fixedHost?: string; executable: string };
const regions: Record<string,string> = {
  cn:'China', cn_vip:'China VIP', cn_top:'China Top', cn_vip_top:'China VIP Top', cn_nas:'China NAS',
  hk:'Hong Kong', tw:'Taiwan', us:'United States', eu:'Europe', au:'Australia', ap:'Asia/Pacific', zaf:'South Africa',
};
type Status = { enabled: boolean; state: string; origin: string | null; options: Options;
  devices: { id: string; label?: string; origin: string; created: number; lastSeen: number }[] };
class MobileConnectionError extends Error {}

async function control<T>(action: string, body: object = {}, signal?: AbortSignal): Promise<T> {
  let response: Response;
  try {
    response = await fetch('/mobile-control/' + action, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      signal,
      cache: 'no-store',
    });
  } catch {
    throw new MobileConnectionError('暂时无法连接电脑，请检查网络后重试');
  }
  const data = await response.json().catch(() => null);
  if (!response.ok) {
    const detail = typeof data?.error === 'string' ? data.error : null;
    throw new Error(detail || (response.status === 401 || response.status === 403
      ? '设备授权未通过，请重新连接或配对'
      : `电脑返回错误（HTTP ${response.status}）`));
  }
  if (!data || typeof data !== 'object') throw new Error('未收到有效的移动访问响应，请重试');
  return data as T;
}

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function MobileAccess({ onClose, remote = false }: { onClose: () => void; remote?: boolean }) {
  const [status, setStatus] = useState<Status>();
  const [options, setOptions] = useState<Options>({ region:'', reservedSubdomain:'', executable:'' });
  const name = options.reservedSubdomain ?? '';
  const [pair,setPair] = useState<{url:string; expiresAt:number}>();
  const [now,setNow] = useState(Date.now());
  const [readError, setReadError] = useState('');
  const [actionError, setActionError] = useState('');
  const [busy, setBusy] = useState(false);
  const [closedRemotely, setClosedRemotely] = useState(false);
  const remoteControlsUnavailable = remote && (closedRemotely || Boolean(readError));
  const controlsDisabled = busy || remoteControlsUnavailable;
  const readRequest = useRef<AbortController | null>(null);
  const actionPending = useRef(false);
  useEffect(() => {
    let initialized = false;
    async function poll(replacePending = false) {
      if (actionPending.current || (readRequest.current && !replacePending)) return;
      readRequest.current?.abort();
      const request = new AbortController();
      readRequest.current = request;
      try {
        const result = await control<Status>('status', {}, request.signal);
        if (request.signal.aborted) return;
        if (typeof result.state !== 'string' || !result.options || !Array.isArray(result.devices)) {
          throw new Error('未收到有效的移动访问状态，请重试');
        }
        setStatus(result);
        setReadError('');
        if (result.enabled && result.origin) setClosedRemotely(false);
        if (!initialized) {
          initialized = true;
          setOptions({ ...result.options, reservedSubdomain: result.options.reservedSubdomain ?? result.options.fixedHost ?? '' });
        }
      } catch (error) {
        if (!request.signal.aborted) setReadError(errorText(error));
      } finally {
        if (readRequest.current === request) readRequest.current = null;
      }
    }
    function resume() {
      if (document.visibilityState === 'hidden') return;
      setNow(Date.now());
      void poll(true);
    }
    resume();
    const timer = window.setInterval(() => {
      if (document.visibilityState === 'hidden') return;
      setNow(Date.now());
      void poll();
    }, 2000);
    window.addEventListener('focus', resume);
    window.addEventListener('pageshow', resume);
    document.addEventListener('visibilitychange', resume);
    return () => {
      readRequest.current?.abort();
      readRequest.current = null;
      window.clearInterval(timer);
      window.removeEventListener('focus', resume);
      window.removeEventListener('pageshow', resume);
      document.removeEventListener('visibilitychange', resume);
    };
  }, []);

  async function act(action: string, body: object = {}) {
    if (actionPending.current || remoteControlsUnavailable) return;
    actionPending.current = true;
    readRequest.current?.abort();
    readRequest.current = null;
    setBusy(true);
    setActionError('');
    try {
      if (action === 'pair') {
        setPair(await control('pair'));
        setNow(Date.now());
      } else {
        const result = await control<Status>(action, body);
        setStatus(result);
        setReadError('');
        if (remote && action === 'disable' && result.enabled === false) setClosedRemotely(true);
        setPair(undefined);
      }
    } catch (error) {
      setActionError(errorText(error));
      if (remote && error instanceof MobileConnectionError) setReadError(error.message);
    } finally {
      actionPending.current = false;
      setBusy(false);
    }
  }
  const cls='rounded-card border border-line px-3 py-2';
  const field = cls + ' block w-full min-w-0';
  return <section role="dialog" aria-label="移动访问" className="absolute inset-0 z-30 overflow-auto bg-bg p-4 text-fg">
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <header className="flex items-center justify-between"><h2>移动访问</h2><button className={cls} onClick={onClose}>关闭面板</button></header>
      {remote && <p className="text-sm text-muted">应用入口设置或关闭远程访问会断开当前连接。如果入口地址改变，请在电脑上查看新地址。撤销当前设备后，需要重新配对。</p>}
      <p role="status">{closedRemotely
        ? '远程访问已关闭。请在电脑上重新开启，同一入口恢复后会自动重连。'
        : readError
          ? (status ? '状态暂未刷新，正在重试…' : '正在重试读取状态…')
          : (status?.state ?? '正在读取状态…')}</p>
      {readError && !closedRemotely && <p role="alert" className="text-danger">读取移动访问状态失败。{readError}</p>}
      {actionError && <p role="alert" className="text-danger">移动访问操作失败。{actionError}</p>}
      <label>预留二级子域名 <input className={field} disabled={!status || busy} value={name} placeholder="留空使用动态地址"
        onChange={e=>setOptions({...options,reservedSubdomain:e.target.value})}/></label>
      {name.trim() && <label>预留地区 <select className={field} disabled={!status || busy} value={options.region}
        onChange={e=>setOptions({...options,region:e.target.value})}>
        <option value="">请选择 cpolar 预留时的地区</option>
        {options.region && !regions[options.region] && <option value={options.region}>{options.region}</option>}
        {Object.entries(regions).map(([value,label])=><option key={value} value={value}>{label}</option>)}
      </select></label>}
      <details>
        <summary>cpolar 客户端</summary>
        <div className="mt-2 space-y-2">
          <label className="block">可执行文件路径（留空自动查找）
            <input className={field} disabled={!status || busy} value={options.executable}
              onChange={e => setOptions({ ...options, executable: e.target.value })} />
          </label>
          <a className="block text-accent underline" href="https://dashboard.cpolar.com/reserved"
            target={externalLinkTarget()} rel="noreferrer">管理 cpolar 预留域名</a>
        </div>
      </details>
      {!closedRemotely && <button className={cls}
        disabled={!status || controlsDisabled || (Boolean(name.trim()) && !options.region)}
        onClick={() => void act('enable', { reservedSubdomain: name.trim(), region: name.trim() ? options.region : '', executable: options.executable })}>
        {status?.enabled ? '应用入口设置并重连' : '开启远程访问'}
      </button>}
      {status?.enabled && <button className={cls} disabled={controlsDisabled} onClick={() => void act('disable')}>关闭远程访问</button>}
      {status?.origin && <><p className="break-all">{status.origin}</p><button className={cls} disabled={controlsDisabled} onClick={()=>void act('pair')}>连接手机 · 生成二维码</button></>}
      {!remoteControlsUnavailable && pair && status?.origin===new URL(pair.url).origin && pair.expiresAt>now && <figure>
        <QRCodeSVG value={pair.url} size={208} marginSize={4} title="手机配对二维码"/>
        <figcaption>使用手机相机扫描，{Math.ceil((pair.expiresAt-now)/1000)} 秒后过期</figcaption>
        <a href={pair.url} rel="noreferrer noopener" target={externalLinkTarget()}>打开配对链接</a></figure>}
      <h3>已配对设备</h3>{!status?.devices.length && <p>暂无已配对设备</p>}
      {status?.devices.map(d=><div key={d.id}><span>{d.label ?? '手机浏览器'} {d.id.slice(0,6)} · 最近使用 {new Date(d.lastSeen).toLocaleString()}</span>
        <button className={cls} disabled={controlsDisabled} onClick={()=>void act('revoke',{id:d.id})}>撤销</button></div>)}
    </div></section>;
}
