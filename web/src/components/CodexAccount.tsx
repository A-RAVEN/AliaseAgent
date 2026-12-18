import { useCallback, useEffect, useRef, useState } from 'react';
import type { CoreClient } from '../protocol';

const states = {
  signedOut: '尚未登录', signedIn: '已登录', pending: '请在系统浏览器完成登录',
  cancelling: '正在取消', cancelled: '登录已取消', expired: '授权已过期', failed: '登录失败，请重试',
};
type Status = { state: keyof typeof states; operationId?: string; accountHint?: string };

type Props = { client: CoreClient; onChanged?: () => void };
export function CodexAccount(props: Props) {
  if (document.querySelector('meta[name="aliasagent-mobile-access"]')) return null;
  return <LocalAccount {...props} />;
}

function LocalAccount({ client, onChanged }: Props) {
  const [account, setAccount] = useState<Status>();
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const version = useRef(0);
  const changed = useRef(onChanged);
  changed.current = onChanged;
  const run = useCallback(async (action: 'start' | 'cancel' | 'logout' | 'status', operationId?: string, fromNotification = false) => {
    const seq = ++version.current;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      let status = await client.request<Status>('codex.auth.' + action, operationId ? { operationId } : {});
      if (version.current !== seq) return;
      if (!status || !Object.hasOwn(states, status.state)) throw new Error('请更新电脑端后再管理 Codex 登录');
      // Cancelling reauthentication does not sign out the existing account.
      if (operationId && ['cancelled', 'failed', 'expired'].includes(status.state)) {
        setNotice(states[status.state]);
        setAccount(undefined);
        status = await client.request<Status>('codex.auth.status', {});
        if (version.current !== seq) return;
        if (!status || !Object.hasOwn(states, status.state)) throw new Error('请更新电脑端后再管理 Codex 登录');
      }
      setAccount(status);
      if (action === 'logout' || (operationId && status.state === 'signedIn') ||
          (fromNotification && (status.state === 'signedOut' || status.state === 'signedIn'))) changed.current?.();
    } catch (e) {
      if (version.current === seq) setError(String(e).includes('-32601') ? '请更新电脑端后再管理 Codex 登录' : String(e));
    } finally {
      if (version.current === seq) setBusy(false);
    }
  }, [client]);
  useEffect(() => {
    void run('status');
    const unsubscribe = client.onCodexAccountChanged?.(() => { void run('status', undefined, true); });
    return () => { version.current++; unsubscribe?.(); };
  }, [run]);
  const waiting = account?.state === 'pending' || account?.state === 'cancelling';
  useEffect(() => {
    if (!waiting || error || busy) return;
    const timer = window.setTimeout(() => void run('status', account.operationId), 1500);
    return () => window.clearTimeout(timer);
  }, [waiting, account, busy, error, run]);
  return <section aria-label="本地 Codex" className="col-span-full flex flex-wrap items-center gap-2 border-b border-line px-4 py-2 text-sm text-fg">
    <strong>本地 Codex</strong>
    <span role="status" className="text-muted">{notice && <><span>{notice}</span> · </>}{error || (account ? states[account.state] : '正在检查账号…')} {account?.accountHint}</span>
    <button type="button" className="rounded-card border border-line px-3 py-1" disabled={busy || account?.state === 'cancelling'}
      onClick={() => void (error ? run('status') : waiting ? run('cancel', account.operationId) : run('start'))}>
      {error ? '重新检查' : waiting ? '取消登录' : account?.state === 'signedIn' ? '重新登录' : '登录 Codex'}
    </button>
    {error && !error.includes('请更新电脑端') && !waiting &&
      <button type="button" disabled={busy} onClick={() => void run('start')}>重新登录</button>}
    {account?.state === 'signedIn' && <button type="button" disabled={busy} onClick={() => void run('logout')}>退出本环境</button>}
  </section>;
}
