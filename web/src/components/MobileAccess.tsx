import { useEffect, useState } from 'react';
import { QRCodeSVG } from 'qrcode.react';

type Options = { region: string; fixedHost: string; executable: string };
type Status = { enabled: boolean; state: string; origin: string | null; options: Options;
  devices: { id: string; label?: string; origin: string; created: number; lastSeen: number }[] };
async function control<T>(action: string, body: object = {}): Promise<T> {
  const response = await fetch('/mobile-control/' + action, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
  const data = await response.json();
  if (!response.ok) throw new Error(data.error ?? '移动访问操作失败');
  return data as T;
}
export function MobileAccess({ onClose }: { onClose: () => void }) {
  const [status, setStatus] = useState<Status>();
  const [options, setOptions] = useState<Options>({ region:'', fixedHost:'', executable:'' });
  const [fixed,setFixed] = useState(false);
  const [pair,setPair] = useState<{url:string; expiresAt:number}>();
  const [now,setNow] = useState(Date.now());
  const [error,setError] = useState('');
  const [busy,setBusy] = useState(false);
  useEffect(() => {
    let active=true, first=true;
    async function poll() {
      try {
        const result=await control<Status>('status');
        if(!active)return;
        setStatus(result);
        if(first){ first=false;setOptions(result.options);setFixed(Boolean(result.options.fixedHost)); }
      } catch(e){if(active)setError(String(e));}
    }
    void poll();
    const timer=window.setInterval(()=>{setNow(Date.now());void poll();},2000);
    return ()=>{active=false;window.clearInterval(timer);};
  },[]);
  async function act(action:string, body:object = {}) {
    setBusy(true);setError('');
    try {
      if(action==='pair') setPair(await control('pair'));
      else {setStatus(await control<Status>(action,body));setPair(undefined);}
    } catch(e){setError(String(e));} finally {setBusy(false);}
  }
  const cls='rounded-card border border-line px-3 py-2';
  return <section role="dialog" aria-label="移动访问" className="absolute inset-0 z-30 overflow-auto bg-bg p-4 text-fg">
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <header className="flex items-center justify-between"><h2>移动访问</h2><button className={cls} onClick={onClose}>关闭面板</button></header>
      <p role="status">{status?.state ?? '正在读取状态…'}</p>
      {error && <p role="alert" className="text-danger">{error}</p>}
      <label>公网地址 <select disabled={status?.enabled} value={fixed?'fixed':'temporary'} onChange={e=>setFixed(e.target.value==='fixed')}>
        <option value="temporary">临时地址</option><option value="fixed">已预留的固定域名</option></select></label>
      {fixed && <><label>完整预留域名 <input className={cls} disabled={status?.enabled} value={options.fixedHost} onChange={e=>setOptions({...options,fixedHost:e.target.value})}/></label>
        <label>预留地区代号 <input className={cls} disabled={status?.enabled} placeholder="例如 cn" value={options.region} onChange={e=>setOptions({...options,region:e.target.value})}/></label></>}
      <details><summary>cpolar 客户端</summary><label>可执行文件路径（留空自动查找）
        <input className={cls} disabled={status?.enabled} value={options.executable} onChange={e=>setOptions({...options,executable:e.target.value})}/></label>
        <a href="https://dashboard.cpolar.com" target="_blank" rel="noreferrer">打开 cpolar 控制台</a></details>
      <button className={cls} disabled={!status||busy||(!status.enabled&&fixed&&(!options.fixedHost.trim()||!options.region.trim()))} onClick={()=>void (status?.enabled ? act('disable') : act('enable',{...options,mode:fixed?'fixed':'temporary',...(!fixed && {fixedHost:'',region:''})}))}>
        {status?.enabled?'关闭远程访问':'开启远程访问'}</button>
      {status?.origin && <><p>{status.origin}</p><button className={cls} disabled={busy} onClick={()=>void act('pair')}>连接手机 · 生成二维码</button></>}
      {pair && status?.origin===new URL(pair.url).origin && pair.expiresAt>now && <figure>
        <QRCodeSVG value={pair.url} size={208} marginSize={4} title="手机配对二维码"/>
        <figcaption>使用手机相机扫描，{Math.ceil((pair.expiresAt-now)/1000)} 秒后过期</figcaption>
        <a href={pair.url} rel="noreferrer noopener" target="_blank">打开配对链接</a></figure>}
      <h3>已配对设备</h3>{!status?.devices.length && <p>暂无已配对设备</p>}
      {status?.devices.map(d=><div key={d.id}><span>{d.label ?? '手机浏览器'} {d.id.slice(0,6)} · 最近使用 {new Date(d.lastSeen).toLocaleString()}</span>
        <button className={cls} disabled={busy} onClick={()=>void act('revoke',{id:d.id})}>撤销</button></div>)}
    </div></section>;
}
