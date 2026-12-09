import { useCallback, useEffect, useRef, useState } from 'react';
import type { ConnectionStatus } from '../protocol';

export function useConfigurationPageLoad(
  status: ConnectionStatus,
  read: () => Promise<() => void>,
  refreshOnFocus = false,
) {
  const generation = useRef(0);
  const [loading, setLoading] = useState(true);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(async () => {
    if (status !== 'open') return;
    const request = ++generation.current;
    setLoading(true);
    setError(null);
    try {
      const apply = await read();
      if (request !== generation.current) return;
      apply();
      setLoaded(true);
    } catch (cause) {
      if (request !== generation.current) return;
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      if (request === generation.current) setLoading(false);
    }
  }, [status, read]);

  useEffect(() => {
    if (status === 'open') {
      void load();
      if (refreshOnFocus) window.addEventListener('focus', load);
    } else {
      setLoading(true);
      setError(null);
    }
    return () => {
      generation.current++;
      window.removeEventListener('focus', load);
    };
  }, [load, status, refreshOnFocus]);

  return { load, loaded, loading, error, current: status === 'open' && loaded && !loading && !error };
}

export function ConfigurationPageLoadStatus({
  status,
  result,
}: {
  status: ConnectionStatus;
  result: ReturnType<typeof useConfigurationPageLoad>;
}) {
  if (status !== 'open') {
    return <p role="status" className="px-4 py-2 text-sm text-muted">等待连接核心，恢复后将自动刷新。</p>;
  }
  if (result.error) {
    return (
      <div className="flex flex-wrap items-center gap-2 border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm">
        <p role="alert" className="text-danger">读取配置失败：{result.error}</p>
        <button type="button" onClick={() => void result.load()}
          className="rounded-card border border-line px-2 py-1 text-fg">重试读取</button>
      </div>
    );
  }
  if (result.loading) {
    return <p role="status" className="px-4 py-2 text-sm text-muted">正在读取配置…</p>;
  }
  return null;
}
