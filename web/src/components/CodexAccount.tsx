import { useCallback, useEffect, useRef, useState } from 'react';
import type { CoreClient } from '../protocol';

const states = {
  signedOut: '尚未登录', signedIn: '已登录', pending: '请在系统浏览器完成登录',
  cancelling: '正在取消', cancelled: '登录已取消', expired: '授权已过期', failed: '登录失败，请重试',
};
type Status = { state: keyof typeof states; operationId?: string; accountHint?: string; accountRef?: string | null };

type Props = {
  client: CoreClient;
  onChanged?: () => void;
  mode?: 'inline' | 'manage';
  onManage?: () => void | Promise<void>;
};

function validStatus(status: Status | null | undefined): status is Status {
  return !!status && Object.hasOwn(states, status.state);
}

function errorText(error: unknown) {
  return error instanceof Error && error.message ? error.message : String(error);
}

function targetKey(status?: Status) {
  return status?.accountRef ?? '';
}

export function CodexAccount(props: Props) {
  if (document.querySelector('meta[name="aliasagent-mobile-access"]')) return null;
  return <LocalAccount {...props} />;
}

function LocalAccount({ client, onChanged, mode = 'inline', onManage }: Props) {
  const [account, setAccount] = useState<Status>();
  const [navigationError, setNavigationError] = useState(false);
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [logoutTarget, setLogoutTarget] = useState<{ key: string; name: string }>();
  const [logoutError, setLogoutError] = useState('');
  const [logoutPending, setLogoutPending] = useState(false);
  const [logoutCheck, setLogoutCheck] = useState(false);
  const loggingOut = useRef(false);
  const version = useRef(0);
  const changed = useRef(onChanged);
  changed.current = onChanged;
  const run = useCallback(async (action: 'start' | 'cancel' | 'status', operationId?: string, fromNotification = false) => {
    const seq = ++version.current;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      let status = await client.request<Status>('codex.auth.' + action, operationId ? { operationId } : {});
      if (version.current !== seq) return;
      if (!validStatus(status)) throw new Error('请更新电脑端后再管理 Codex 登录');
      // Cancelling reauthentication does not sign out the existing account.
      if (operationId && ['cancelled', 'failed', 'expired'].includes(status.state)) {
        setNotice(states[status.state]);
        setAccount(undefined);
        status = await client.request<Status>('codex.auth.status', {});
        if (version.current !== seq) return;
        if (!validStatus(status)) throw new Error('请更新电脑端后再管理 Codex 登录');
      }
      setAccount(status);
      setLogoutCheck(false);
      setLogoutError('');
      if ((operationId && status.state === 'signedIn') ||
          (fromNotification && (status.state === 'signedOut' || status.state === 'signedIn'))) changed.current?.();
    } catch (e) {
      if (version.current === seq) {
        const message = errorText(e);
        setError(message.includes('-32601') ? '请更新电脑端后再管理 Codex 登录' : message);
      }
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
  useEffect(() => {
    if (!logoutTarget || loggingOut.current) return;
    // The target account changed while the confirmation was open: cancel without signing out.
    if (account?.state !== 'signedIn' || targetKey(account) !== logoutTarget.key) {
      setLogoutTarget(undefined);
      setNotice('账号状态已变化，已取消退出，未退出登录');
    }
  }, [account, logoutTarget]);
  const signedIn = account?.state === 'signedIn';
  function openLogout() {
    if (busy || loggingOut.current || logoutCheck || !account || account.state !== 'signedIn') return;
    setLogoutError('');
    setNotice('');
    if (!account.accountRef) {
      setLogoutError('无法核对要退出的账号，请刷新状态并确认电脑端已更新。');
      return;
    }
    setLogoutTarget({ key: targetKey(account), name: account.accountHint?.trim() || '当前 Codex 账号' });
  }
  async function logout() {
    const target = logoutTarget;
    if (!target || loggingOut.current || busy) return;
    loggingOut.current = true;
    setLogoutPending(true);
    setBusy(true);
    setError('');
    setNotice('');
    setLogoutError('');
    let sent = false;
    try {
      // Re-check the target against fresh status before signing out.
      const started = version.current;
      const current = await client.request<Status>('codex.auth.status', {});
      if (version.current !== started) {
        setLogoutTarget(undefined);
        return;
      }
      if (!validStatus(current)) throw new Error('请更新电脑端后再管理 Codex 登录');
      setAccount(current);
      if (current.state !== 'signedIn' || targetKey(current) !== target.key) {
        setLogoutTarget(undefined);
        setNotice('账号状态已变化，已取消退出，未退出登录');
        return;
      }
      sent = true;
      const result = await client.request<Status>('codex.auth.logout', { accountRef: target.key });
      if (!validStatus(result)) throw new Error('请更新电脑端后再管理 Codex 登录');
      setLogoutTarget(undefined);
      setAccount(result);
      changed.current?.();
    } catch (e) {
      setLogoutTarget(undefined);
      const raw = errorText(e);
      const message = raw.includes('-32601') ? '请更新电脑端后再管理 Codex 登录' : raw;
      if (!sent) {
        setLogoutCheck(true);
        setLogoutError(`无法核对账号状态：${message}。请先重新检查状态后再操作。`);
      } else {
        try {
          // The sign-out result is unknown: read the account state before allowing a retry.
          const check = await client.request<Status>('codex.auth.status', {});
          if (!validStatus(check)) throw new Error('请更新电脑端后再管理 Codex 登录');
          setAccount(check);
          setLogoutCheck(false);
          if (check.state === 'signedOut') changed.current?.();
          else setLogoutError(`退出未完成：${message}。已核对当前账号状态，可重试。`);
        } catch {
          setLogoutCheck(true);
          setLogoutError(`退出结果尚未确认：${message}。请先重新检查状态后再操作。`);
        }
      }
    } finally {
      loggingOut.current = false;
      setLogoutPending(false);
      setBusy(false);
    }
  }
  const cls = 'rounded-card border border-line px-3 py-1';
  const waitingAction = error ? '重新检查' : waiting ? '取消登录' : signedIn ? '重新登录' : '登录 Codex';
  const hideMain = mode !== 'manage' && signedIn && !error && !waiting;
  return <section aria-label="本地 Codex" className="col-span-full flex flex-wrap items-center gap-2 border-b border-line px-4 py-2 text-sm text-fg">
    <strong>本地 Codex</strong>
    <span role="status" className="text-muted">{notice && <><span>{notice}</span> · </>}{error || (account ? states[account.state] : '正在检查账号…')} {account?.accountHint}</span>
    {!hideMain && <button type="button" className={cls} disabled={busy || account?.state === 'cancelling'}
      onClick={() => void (error ? run('status') : waiting ? run('cancel', account.operationId) : run('start'))}>
      {waitingAction}
    </button>}
    {mode === 'manage' && error && !error.includes('请更新电脑端') && !waiting && !signedIn &&
      <button type="button" className={cls} disabled={busy} onClick={() => void run('start')}>重新登录</button>}
    {mode === 'manage' && signedIn &&
      <button type="button" className={cls} disabled={busy || logoutPending || logoutCheck} onClick={openLogout}>退出本环境</button>}
    {mode !== 'manage' && signedIn && (onManage
      ? <button type="button" className={cls} disabled={busy} onClick={async () => {
          setNavigationError(false);
          try { await onManage(); } catch { setNavigationError(true); }
        }}>管理账号</button>
      : <span className="text-muted">需要重新登录或退出时，请在服务管理页的账号区域操作。</span>)}
    {navigationError && <p role="alert" className="basis-full text-danger">未能打开账号管理，请重试或前往服务管理页。</p>}
    {logoutCheck && <button type="button" className={cls} disabled={busy} onClick={() => void run('status')}>重新检查状态</button>}
    {logoutError && <p role="alert" className="basis-full text-danger">{logoutError}</p>}
    {mode === 'manage' && logoutTarget && <section aria-label="确认退出账号" className="basis-full space-y-2 rounded-card border border-line p-3">
      <p>将退出账号「{logoutTarget.name}」。退出后当前环境失去该账号的登录，需要重新登录才能继续使用；模板与设置不会被删除。</p>
      <button type="button" className={cls} disabled={logoutPending} onClick={() => setLogoutTarget(undefined)}>取消</button>
      <button type="button" className={cls} disabled={busy || logoutPending || logoutCheck} onClick={() => void logout()}>确认退出</button>
    </section>}
  </section>;
}
