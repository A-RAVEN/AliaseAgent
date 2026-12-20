import { useEffect, useRef, useState } from 'react';
import { QRCodeSVG } from 'qrcode.react';
import { externalLinkTarget } from '../layout/externalLinkTarget';

type Options = { region: string; reservedSubdomain?: string; fixedHost?: string; executable: string };
const regions: Record<string,string> = {
  cn:'China', cn_vip:'China VIP', cn_top:'China Top', cn_vip_top:'China VIP Top', cn_nas:'China NAS',
  hk:'Hong Kong', tw:'Taiwan', us:'United States', eu:'Europe', au:'Australia', ap:'Asia/Pacific', zaf:'South Africa',
};
type Status = {
  invitationExpiresAt?: number | null; phase?: string; addressChanged?: boolean;
  diagnostics?: {lastFault?: {at:number;kind:string} | null; recoveryMs?:number|null; restartCount:number;writeError:boolean};
  enabled: boolean; state: string; origin: string | null; options: Options;
  devices: { id: string; label?: string; origin: string; created: number; lastSeen: number }[] };
class MobileConnectionError extends Error {}

async function control<T>(action: string, body: object = {}, signal?: AbortSignal): Promise<T> {
  const controller = new AbortController();
  const abort = () => controller.abort();
  signal?.addEventListener('abort', abort, {once:true});
  const timeout = window.setTimeout(abort, action === 'status' ? 8000 : 20000);
  let response: Response;
  let data;
  try {
    response = await fetch('/mobile-control/' + action, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      signal: controller.signal,
      cache: 'no-store',
    });
    data = await response.json().catch(() => null);
    if (controller.signal.aborted) throw new MobileConnectionError('请求超时');
  } catch {
    throw new MobileConnectionError('暂时无法连接电脑，请检查网络后重试');
  } finally {
    window.clearTimeout(timeout);
    signal?.removeEventListener('abort', abort);
  }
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

function normalized(options: Options) {
  const reservedSubdomain = (options.reservedSubdomain ?? options.fixedHost ?? '').trim().toLowerCase()
    .replace(/^https:\/\//, '').replace(/\/+$/, '');
  return {reservedSubdomain, region: reservedSubdomain ? (options.region ?? '').trim() : '', executable: (options.executable ?? '').trim()};
}

function validHost(host: string) {
  const parts = host.split('.');
  return (!host || (parts.length === 1 || (parts.length >= 3 && parts.at(-2) === 'cpolar' &&
    /^(cn|top|net|io|com)$/.test(parts.at(-1)!))) &&
    parts.every(value => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(value)));
}

type Device = Status['devices'][number];
type RevokeTarget = { id: string; name: string; signature: string };

function deviceName(device: { id: string; label?: string }) {
  const label = (device.label ?? '').trim();
  if (label) return label;
  return device.id.length <= 8 ? device.id : `${device.id.slice(0, 4)}…${device.id.slice(-4)}`;
}

function validateStatus(result: Status) {
  if (typeof result.state !== 'string' || typeof result.enabled !== 'boolean' ||
      !result.options || typeof result.options !== 'object' || !Array.isArray(result.devices) ||
      result.devices.some(d => !d || typeof d.id !== 'string' || !d.id ||
        (d.label != null && typeof d.label !== 'string') || typeof d.origin !== 'string' ||
        !Number.isFinite(d.created) || !Number.isFinite(d.lastSeen))) {
    throw new Error('未收到有效的移动访问状态，请重试');
  }
}

function pairingName(device: Device, list: Device[]) {
  const name = deviceName(device);
  const same = list.filter(d => deviceName(d) === name);
  if (same.length < 2) return name;
  let size = 4;
  while (size < device.id.length && same.some(d => d.id !== device.id &&
    d.id.slice(-size) === device.id.slice(-size))) size++;
  return name + ' · ' + device.id.slice(-size);
}

function revokeTargetOf(device: Device, devices: Device[] = []): RevokeTarget {
  return {
    id: device.id,
    name: pairingName(device, devices),
    // A heartbeat updates lastSeen without changing the pairing.
    signature: JSON.stringify([device.id, device.label ?? '', device.origin, device.created]),
  };
}

export function MobileAccess({ onClose, remote = false }: { onClose: () => void; remote?: boolean }) {
  const [status, setStatus] = useState<Status>();
  const [draft, setDraft] = useState<{base:string; options:Options}>();
  const current = normalized(status?.options ?? {region:'', executable:''});
  const options = draft?.options ?? current;
  const name = options.reservedSubdomain ?? '';
  const nextOptions = normalized(options);
  const base = JSON.stringify(current);
  const changed = JSON.stringify(nextOptions) !== base;
  const obsolete = changed && draft?.base !== base;
  const invalid = (name.trim() && (!nextOptions.reservedSubdomain || !validHost(nextOptions.reservedSubdomain) ||
    !/^[a-z0-9_]{1,30}$/.test(nextOptions.region)));
  const [confirmation, setConfirmation] = useState<'enable'|'disable'>();
  const [revokeTarget, setRevokeTarget] = useState<RevokeTarget>();
  const [revokeNeedsCheck, setRevokeNeedsCheck] = useState(false);
  const [reload, setReload] = useState(0);
  const uncertain = useRef<'enable'|'disable'|'revoke'|undefined>(undefined);
  const setOptions = (value:Options) => {
    setConfirmation(undefined);
    setDraft({base: draft?.base ?? base, options:value});
  };
  useEffect(() => { setConfirmation(undefined); }, [base, status?.enabled, status?.origin]);
  useEffect(() => {
    if (!revokeTarget) return;
    const device = status?.devices.find(d => d.id === revokeTarget.id);
    if (!device || revokeTargetOf(device).signature !== revokeTarget.signature) setRevokeTarget(undefined);
  }, [status, revokeTarget]);
  const [pair,setPair] = useState<{url:string; expiresAt:number}>();
  const [lastRead,setLastRead] = useState<number>();
  const [unusable,setUnusable] = useState(false);
  const [now,setNow] = useState(Date.now());
  const [readError, setReadError] = useState('');
  const [actionError, setActionError] = useState('');
  const [busy, setBusy] = useState(false);
  const [closedRemotely, setClosedRemotely] = useState(false);
  const remoteControlsUnavailable = remote && (closedRemotely || status?.enabled === false);
  const verified = !!status?.origin && (!status.phase || status.phase === 'ready');
  const diagnostics = !remote && status?.enabled && !readError ? status.diagnostics : undefined;
  const reapply = status?.phase === 'blocked' && !changed && !remote;
  const controlsDisabled = busy || !!readError || remoteControlsUnavailable;
  const validPair = verified && !controlsDisabled && pair && pair.expiresAt > now &&
    (status?.invitationExpiresAt === undefined || status.invitationExpiresAt === pair.expiresAt) &&
    new URL(pair.url).origin === status?.origin ? pair : undefined;
  useEffect(() => {
    if (pair && (pair.expiresAt <= now || readError || !verified ||
      new URL(pair.url).origin !== status?.origin ||
      (status.invitationExpiresAt !== undefined && status.invitationExpiresAt !== pair.expiresAt))) {
      setUnusable(true);
      setPair(undefined);
    }
  },[pair,now,status,readError,verified]);
  const readRequest = useRef<AbortController | null>(null);
  const actionPending = useRef(false);
  const checkingRevoke = useRef<AbortController | null>(null);
  useEffect(() => () => checkingRevoke.current?.abort(), []);
  useEffect(() => {
    async function poll(replacePending = false) {
      if (actionPending.current || (readRequest.current && !replacePending)) return;
      readRequest.current?.abort();
      const request = new AbortController();
      readRequest.current = request;
      try {
        const result = await control<Status>('status', {}, request.signal);
        if (request.signal.aborted) return;
        validateStatus(result);
        setNow(Date.now());
        setLastRead(Date.now());
        setStatus(result);
        setReadError('');
        setRevokeNeedsCheck(false);
        if (result.enabled && result.origin) setClosedRemotely(false);
        const received = JSON.stringify(normalized(result.options));
        setDraft(previous => previous && JSON.stringify(normalized(previous.options)) !== received ? previous : undefined);
        if (uncertain.current) {
          setActionError('');
          uncertain.current = undefined;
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
  }, [reload]);

  async function act(action: string, body: object = {}) {
    if (actionPending.current || controlsDisabled) return;
    setConfirmation(undefined);
    actionPending.current = true;
    readRequest.current?.abort();
    readRequest.current = null;
    setBusy(true);
    setActionError('');
    try {
      if (action === 'pair') {
        const invitation = await control<{url:string;expiresAt:number}>('pair');
        const link = new URL(invitation.url);
        if (!verified || link.origin !== status?.origin || link.protocol !== 'https:' ||
            link.pathname !== '/pair' || !link.hash || !Number.isFinite(invitation.expiresAt))
          throw new Error('入口已发生变化，请重新读取状态。');
        setStatus(previous => previous && {...previous,invitationExpiresAt:invitation.expiresAt});
        setUnusable(false);
        setPair(invitation);
        setNow(Date.now());
      } else {
        const result = await control<Status>(action, body);
        validateStatus(result);
        setStatus(result);
        if (action === 'enable' && JSON.stringify(normalized(result.options)) === JSON.stringify(nextOptions)) setDraft(undefined);
        setReadError('');
        if (remote && action === 'disable' && result.enabled === false) setClosedRemotely(true);
        setPair(undefined);
      }
    } catch (error) {
      setActionError(errorText(error));
      if (error instanceof MobileConnectionError && (action === 'enable' || action === 'disable')) {
        uncertain.current = action;
        setReadError('操作结果未确认，请先核对连接状态。');
        setActionError('');
      } else if (remote && error instanceof MobileConnectionError) setReadError(error.message);
    } finally {
      actionPending.current = false;
      setBusy(false);
    }
  }
  function askRevoke(device: Device) {
    if (actionPending.current || controlsDisabled || revokeNeedsCheck) return;
    const next = revokeTargetOf(device, status?.devices);
    if (revokeTarget && revokeTarget.signature !== next.signature) {
      setRevokeTarget(undefined);
      return;
    }
    setActionError('');
    setConfirmation(undefined);
    setRevokeTarget(next);
  }
  async function confirmRevoke() {
    const target = revokeTarget;
    if (!target || actionPending.current || controlsDisabled || revokeNeedsCheck) return;
    setConfirmation(undefined);
    actionPending.current = true;
    readRequest.current?.abort();
    readRequest.current = null;
    setBusy(true);
    setActionError('');
    let sent = false;
    try {
      // 确认前重新核对目标：先读取最新状态，目标消失或变化就取消，不发撤销。
      const check = new AbortController();
      checkingRevoke.current = check;
      const fresh = await control<Status>('status', {}, check.signal);
      if (check.signal.aborted) return;
      validateStatus(fresh);
      setNow(Date.now());
      setLastRead(Date.now());
      setStatus(fresh);
      setReadError('');
      const device = fresh.devices.find(d => d.id === target.id);
      if (!device || revokeTargetOf(device).signature !== target.signature) {
        setActionError('设备列表已变化，已取消撤销。请重新核对设备后再操作。');
        return;
      }
      sent = true;
      const result = await control<Status>('revoke', { id: target.id });
      validateStatus(result);
      if (result.devices.some(d => d.id === target.id)) {
        throw new Error('该设备仍在配对列表中，请先核对状态。');
      }
      setNow(Date.now());
      setLastRead(Date.now());
      setStatus(result);
      setReadError('');
      setPair(undefined);
      setRevokeNeedsCheck(false);
    } catch (error) {
      setRevokeNeedsCheck(true);
      if (sent) {
        if (error instanceof MobileConnectionError) {
          uncertain.current = 'revoke';
          setReadError('操作结果未确认，请先核对连接状态。');
          setActionError('');
        } else setActionError(errorText(error));
      } else if (error instanceof MobileConnectionError) setReadError(errorText(error));
      else setActionError(errorText(error));
    } finally {
      checkingRevoke.current = null;
      setRevokeTarget(undefined);
      actionPending.current = false;
      setBusy(false);
    }
  }
  const cls='rounded-card border border-line px-3 py-2';
  const main = cls + ' min-h-11 w-full bg-accent text-bg disabled:opacity-50';
  const field = cls + ' block w-full min-w-0';
  return <section role="dialog" aria-label="移动访问" className="absolute inset-0 z-30 overflow-auto bg-bg p-4 text-fg">
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <header className="flex items-center justify-between"><h2>{remote ? '当前电脑' : '连接手机'}</h2><button className={cls} onClick={onClose}>关闭面板</button></header>
      {remote && navigator.userAgent.includes('AliasAgentSwitch/1') &&
        <div className="flex flex-wrap items-center gap-2"><span className="break-all">{location.host}</span>
          <a href="/.aliasagent/switch-computer" className={cls} onClick={onClose}>换电脑</a></div>}
      {closedRemotely ? <p role="status">远程访问已关闭。请在电脑上重新开启，同一入口恢复后会自动重连。</p>
        : readError ? <div role="alert" className="space-y-2">
          <p>{status ? '状态暂未刷新' : '暂时无法读取连接状态'}。{readError}</p>
          {lastRead !== undefined && <p className="text-muted">上次读取 {new Date(lastRead).toLocaleString()}，以下地址和设备可能已变化。</p>}
          {remote && <p>可在电脑的「连接手机」核对入口。若地址已变，请扫描新码。</p>}
          <button className={cls} disabled={busy} onClick={()=>setReload(n => n+1)}>重新读取状态</button>
        </div> : <p role="status">{status?.state ?? '正在读取状态…'}</p>}
      {!readError && actionError && <p role="alert" className="text-danger">移动访问操作失败。{actionError}</p>}
      {status && <>
      {!status.enabled && !remote && <button className={main} disabled={controlsDisabled || !!invalid || obsolete}
        onClick={()=>void act('enable', nextOptions)}>开启远程访问</button>}
      {verified && <section aria-label="配对邀请" className="space-y-2">
        {!remote && <p className="break-all text-sm text-muted">{status.origin}</p>}
        {unusable && !readError && <p>上次邀请已失效，请生成新码。</p>}
        {validPair ? <figure className="space-y-2">
          <QRCodeSVG value={validPair.url} size={208} marginSize={4} title="手机配对二维码"/>
          <figcaption>使用 AliasAgent 扫码，{Math.ceil((validPair.expiresAt-now)/1000)} 秒后过期</figcaption>
          <a href={validPair.url} rel="noreferrer noopener" target={externalLinkTarget()}>打开配对链接</a>
        </figure> : <button className={main} disabled={controlsDisabled} onClick={()=>void act('pair')}>
          {unusable ? '重新生成二维码' : '连接手机 · 生成二维码'}
        </button>}
      </section>}
      <h3>已配对设备</h3>{!status.devices.length && <p>暂无已配对设备</p>}
      {status.devices.map(d => {
        const confirming = revokeTarget?.id === d.id;
        return <div key={d.id} className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{pairingName(d, status.devices)} · 最近使用 {new Date(d.lastSeen).toLocaleString()}{status.origin && d.origin !== status.origin && ' · 旧地址，需重新扫码'}</span>
            <button className={cls} disabled={controlsDisabled || revokeNeedsCheck} onClick={()=>askRevoke(d)}>撤销</button>
          </div>
          {confirming && revokeTarget && <section aria-label="确认撤销设备" className="space-y-2 rounded-card border border-line p-3">
            <p>撤销「{revokeTarget.name}」的配对后，该设备会立即失去对当前电脑的访问，需要重新扫码配对才能再次连接。</p>
            <button className={cls} disabled={busy} onClick={()=>setRevokeTarget(undefined)}>取消</button>
            <button className={cls} disabled={controlsDisabled || revokeNeedsCheck} onClick={()=>void confirmRevoke()}>确认撤销</button>
          </section>}
        </div>;
      })}
      {revokeNeedsCheck && !readError && <p>上次撤销结果尚未核对，请先重新读取设备状态后再试。
        <button className={cls} disabled={busy} onClick={()=>setReload(n => n+1)}>重新读取状态</button></p>}

      {verified && !readError && status?.addressChanged && !remote &&
        <p className="text-warn">公网地址已改变。请让使用旧地址的手机重新扫码。已有预留域名可在入口设置中配置。</p>}
      {diagnostics?.lastFault && <details>
        <summary>最近一次连接异常{diagnostics.recoveryMs != null && verified ? ' · 已恢复' : ''}</summary>
        <p>{new Date(diagnostics.lastFault.at).toLocaleString()} · {({
          timeoutWarning:'隧道超时告警', heartbeatWarning:'隧道心跳告警', connectionWarning:'连接告警',
          unknownWarning:'隧道告警', outputClosed:'输出流已关闭', addressCandidate:'入口地址待验证',
          verificationUnavailable:'公网验证失败', challengeMismatch:'网关验证不匹配',
        } as Record<string,string>)[diagnostics.lastFault.kind] ?? diagnostics.lastFault.kind}</p>
        <p>自动重启 {diagnostics.restartCount} 次{diagnostics.recoveryMs != null && ' · 恢复耗时 ' + diagnostics.recoveryMs + ' 毫秒'}</p>
      </details>}
      {diagnostics?.writeError && <p role="alert">诊断记录未写入，请检查电脑日志目录的可用空间和写入权限。</p>}
      <details className="space-y-3 rounded-card border border-line p-3">
        <summary className="cursor-pointer">入口管理</summary>
        {remote && <p className="text-sm text-muted">更改地址或关闭入口会中断当前连接。撤销本机后需要重新扫码。</p>}
      <label className="block">预留二级子域名 <input className={field} disabled={busy} value={name} placeholder="留空使用动态地址"
        onChange={e=>setOptions({...options,reservedSubdomain:e.target.value})}/></label>
      {name.trim() && <label className="block">预留地区 <select className={field} disabled={busy} value={options.region}
        onChange={e=>setOptions({...options,region:e.target.value})}>
        <option value="">请选择 cpolar 预留时的地区</option>
        {options.region && !regions[options.region] && <option value={options.region}>{options.region}</option>}
        {Object.entries(regions).map(([value,label])=><option key={value} value={value}>{label}</option>)}
      </select></label>}
      <details>
        <summary>cpolar 客户端</summary>
        <div className="mt-2 space-y-2">
          <label className="block">可执行文件路径（留空自动查找）
            <input className={field} disabled={busy} value={options.executable}
              onChange={e => setOptions({ ...options, executable: e.target.value })} />
          </label>
          <a className="block text-accent underline" href="https://dashboard.cpolar.com/reserved"
            target={externalLinkTarget()} rel="noreferrer">管理 cpolar 预留域名</a>
        </div>
      </details>
      {invalid && <p className="text-warn">请填写有效的 cpolar 预留名称及对应地区。</p>}
      {obsolete && <div>其他设备已更改入口设置，草稿已保留。
        <button className={cls} onClick={()=>setDraft(undefined)}>使用最新设置</button>
        <button className={cls} onClick={()=>setDraft({base,options})}>保留我的改动</button></div>}
      {status.enabled && (changed || reapply) && <button className={cls}
        disabled={!status || controlsDisabled || !!invalid || obsolete}
        onClick={() => setConfirmation('enable')}>
        {reapply ? '重新启动入口' : '应用入口设置并重连'}
      </button>}
      {status?.enabled && <button className={cls} disabled={controlsDisabled} onClick={() => setConfirmation('disable')}>关闭远程访问</button>}
      {confirmation && status?.enabled && <section aria-label="确认连接变化" className="space-y-2 rounded-card border border-line p-3">
        <p>当前入口 {status.origin ?? '尚未就绪'}。{confirmation === 'enable' ? '重连' : '关闭'}会中断已连接设备，现有邀请可能失效。</p>
        <button className={cls} onClick={()=>setConfirmation(undefined)}>取消</button>
        <button className={cls} disabled={controlsDisabled || (confirmation === 'enable' && ((!changed && !reapply) || !!invalid || obsolete))}
          onClick={()=>void act(confirmation,confirmation === 'enable' ? nextOptions : {})}>
          {confirmation === 'enable' ? '确认重连' : '确认关闭'}</button>
      </section>}
      </details>
      </>}
    </div></section>;
}
