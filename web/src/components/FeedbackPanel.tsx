// 桌面端「反馈问题」覆盖层（change `add-external-agent-prompt-and-feedback`，扩展 `add-github-device-flow-auth`）。
//
// 仅在桌面本机（非 remoteMobile）展示：
// - 支持选择反馈分类、填写标题与说明、默认附带脱敏环境信息并实时预览；
// - 提供「连接 GitHub」区块：浏览器短码授权（Device Flow，轮询 pending/slow_down 至终态，
//   面板关闭自动取消）、一键复用本机 gh 登录（仅在检测到 gh 时显示）、折叠的手动 Fine-grained PAT 兜底；
// - 已连接时展示来源徽标（浏览器授权 / 本机 gh / 手动 PAT）与断开连接；
// - 已配置 Token 时直接调用 `feedback.submit` 创建 GitHub Issue 并展示可点击链接；
// - 未配置 Token 时零门槛打开 GitHub 预填表单或一键复制脱敏 Markdown。
import { useEffect, useRef, useState } from 'react';
import { Check, Copy, ExternalLink, KeyRound, Send, X } from 'lucide-react';
import type { CoreClient } from '../protocol';

type FeedbackCategory = 'bug' | 'enhancement' | 'external-agent';
type AuthSource = 'device_flow' | 'gh_cli' | 'pat';

interface TokenStatusResult {
  configured: boolean;
  repo: string;
  authSource?: AuthSource | null;
  ghCliAvailable?: boolean;
  deviceClientIdConfigured?: boolean;
}

interface TokenMutationResult {
  configured: boolean;
  repo?: string;
  authSource?: AuthSource | null;
}

interface ImportGhResult {
  imported?: boolean;
  configured: boolean;
  authSource?: AuthSource | null;
  repo?: string;
}

interface DeviceStartResult {
  flowId: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

interface DevicePollResult {
  status: 'pending' | 'slow_down' | 'authorized' | 'expired' | 'denied' | 'cancelled' | string;
  interval?: number;
  configured?: boolean;
  authSource?: AuthSource | null;
  repo?: string;
}

interface PrepareResult {
  repo: string;
  title: string;
  category: string;
  labels: string[];
  markdown: string;
  prefilledUrl: string;
  urlBodyTruncated: boolean;
  tokenConfigured: boolean;
}

interface SubmitResult {
  submitted: boolean;
  repo: string;
  title: string;
  labels: string[];
  issueNumber?: number;
  issueUrl?: string;
  reason?: string;
  markdown?: string;
  prefilledUrl?: string;
}

export interface FeedbackPanelProps {
  client: CoreClient;
  onClose: () => void;
}

const CATEGORIES: ReadonlyArray<{ id: FeedbackCategory; label: string }> = [
  { id: 'bug', label: '缺陷反馈' },
  { id: 'enhancement', label: '功能建议' },
  { id: 'external-agent', label: '外部 Agent 体验' },
];

const AUTH_SOURCE_LABELS: Record<AuthSource, string> = {
  device_flow: '浏览器授权',
  gh_cli: '本机 gh',
  pat: '手动 PAT',
};

function authSourceLabel(source: AuthSource | null): string {
  return source ? AUTH_SOURCE_LABELS[source] : AUTH_SOURCE_LABELS.pat;
}

export async function copyTextWithFallback(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below when clipboard API is unavailable in WebView context.
  }
  try {
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', 'true');
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(area);
    return ok;
  } catch {
    return false;
  }
}

export function FeedbackPanel({ client, onClose }: FeedbackPanelProps) {
  const [category, setCategory] = useState<FeedbackCategory>('bug');
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');
  const [includeDiagnostics, setIncludeDiagnostics] = useState(true);
  const [tokenConfigured, setTokenConfigured] = useState(false);
  const [authSource, setAuthSource] = useState<AuthSource | null>(null);
  const [ghCliAvailable, setGhCliAvailable] = useState(false);
  const [deviceClientIdConfigured, setDeviceClientIdConfigured] = useState(false);
  const [clientIdInput, setClientIdInput] = useState('');
  const [repo, setRepo] = useState('A-RAVEN/AliaseAgent');
  const [showTokenBox, setShowTokenBox] = useState(false);
  const [tokenInput, setTokenInput] = useState('');
  const [tokenBusy, setTokenBusy] = useState(false);
  const [tokenNotice, setTokenNotice] = useState<string | null>(null);

  const [deviceFlow, setDeviceFlow] = useState<DeviceStartResult | null>(null);
  const [deviceStatus, setDeviceStatus] = useState('');
  const activeFlowRef = useRef<string | null>(null);

  const [showPreview, setShowPreview] = useState(false);
  const [previewMarkdown, setPreviewMarkdown] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copiedMarkdown, setCopiedMarkdown] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitted, setSubmitted] = useState<SubmitResult | null>(null);

  useEffect(() => {
    let active = true;
    void client
      .request<TokenStatusResult>('feedback.token.status', {})
      .then((res) => {
        if (!active) return;
        setTokenConfigured(Boolean(res.configured));
        setAuthSource(res.authSource ?? null);
        setGhCliAvailable(Boolean(res.ghCliAvailable));
        setDeviceClientIdConfigured(Boolean(res.deviceClientIdConfigured));
        if (res.repo) setRepo(res.repo);
      })
      .catch(() => {
        // Leave default unconfigured state on transient error.
      });
    return () => {
      active = false;
    };
  }, [client]);

  // 面板卸载时取消未完成的 Device Flow，避免遗留内存状态。
  useEffect(() => {
    return () => {
      const flowId = activeFlowRef.current;
      if (flowId) {
        activeFlowRef.current = null;
        void client.request('feedback.github.device.cancel', { flowId }).catch(() => {
          // Best-effort cleanup when the panel closes.
        });
      }
    };
  }, [client]);

  useEffect(() => {
    if (!deviceFlow) return;
    const flowId = deviceFlow.flowId;
    let disposed = false;
    let timer: number | undefined;
    let intervalSec = Math.max(1, deviceFlow.interval || 5);

    const schedule = () => {
      timer = window.setTimeout(() => {
        if (!disposed) void pollOnce();
      }, intervalSec * 1000);
    };

    async function pollOnce(): Promise<void> {
      try {
        const res = await client.request<DevicePollResult>('feedback.github.device.poll', {
          flowId,
        });
        if (disposed) return;
        if (res.status === 'authorized') {
          activeFlowRef.current = null;
          setTokenConfigured(true);
          setAuthSource(
            res.authSource === 'gh_cli' || res.authSource === 'pat' ? res.authSource : 'device_flow',
          );
          if (res.repo) setRepo(res.repo);
          setDeviceFlow(null);
          setDeviceStatus('');
          setTokenNotice('已通过浏览器短码授权连接 GitHub（保存至 Windows 凭据管理器）。');
          return;
        }
        if (res.status === 'pending') {
          setDeviceStatus('等待浏览器授权中…');
          schedule();
          return;
        }
        if (res.status === 'slow_down') {
          intervalSec = Math.max(1, res.interval ?? intervalSec + 5);
          setDeviceStatus(`GitHub 要求放慢轮询，已调整为每 ${intervalSec} 秒检查一次。`);
          schedule();
          return;
        }
        activeFlowRef.current = null;
        setDeviceFlow(null);
        setDeviceStatus('');
        if (res.status === 'expired') {
          setError('GitHub 授权已过期，请重新发起浏览器短码授权。');
        } else if (res.status === 'denied') {
          setError('GitHub 授权被拒绝，请重新发起浏览器短码授权。');
        } else if (res.status === 'cancelled') {
          setTokenNotice('已取消浏览器短码授权。');
        } else {
          setError('GitHub 授权返回未知状态，请重试。');
        }
      } catch (e) {
        if (disposed) return;
        activeFlowRef.current = null;
        setDeviceFlow(null);
        setDeviceStatus('');
        setError(e instanceof Error ? e.message : String(e));
      }
    }

    schedule();
    return () => {
      disposed = true;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [client, deviceFlow]);

  const canSubmit = title.trim().length > 0 && body.trim().length > 0 && !busy;

  const preparePayload = async (): Promise<PrepareResult> => {
    return client.request<PrepareResult>('feedback.prepare', {
      title: title.trim(),
      body: body.trim(),
      category,
      includeDiagnostics,
    });
  };

  useEffect(() => {
    if (!showPreview) return;
    if (!title.trim() || !body.trim()) {
      setPreviewMarkdown(null);
      return;
    }
    let active = true;
    void client
      .request<PrepareResult>('feedback.prepare', {
        title: title.trim(),
        body: body.trim(),
        category,
        includeDiagnostics,
      })
      .then((prepared) => {
        if (!active) return;
        setPreviewMarkdown(prepared.markdown);
      })
      .catch((e) => {
        if (!active) return;
        setError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      active = false;
    };
  }, [client, showPreview, title, body, category, includeDiagnostics]);

  const handleTogglePreview = async () => {
    if (showPreview) {
      setShowPreview(false);
      return;
    }
    setError(null);
    if (!title.trim() || !body.trim()) {
      setError('请先填写标题与问题描述后再预览脱敏正文。');
      return;
    }
    setShowPreview(true);
  };

  const handleCopyMarkdown = async () => {
    setError(null);
    if (!title.trim() || !body.trim()) {
      setError('请先填写标题与问题描述。');
      return;
    }
    setBusy(true);
    try {
      const prepared = await preparePayload();
      const ok = await copyTextWithFallback(prepared.markdown);
      if (!ok) {
        setError('复制到剪贴板失败，请展开预览后手动复制。');
        setPreviewMarkdown(prepared.markdown);
        setShowPreview(true);
      } else {
        setCopiedMarkdown(true);
        window.setTimeout(() => setCopiedMarkdown(false), 2000);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenPrefilled = async () => {
    setError(null);
    if (!title.trim() || !body.trim()) {
      setError('请先填写标题与问题描述。');
      return;
    }
    setBusy(true);
    try {
      const prepared = await preparePayload();
      window.open(prepared.prefilledUrl, '_blank', 'noopener,noreferrer');
      if (prepared.urlBodyTruncated) {
        setTokenNotice('正文较长已在链接中截断，建议点击「复制 Markdown」粘贴完整内容。');
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDirectSubmit = async () => {
    setError(null);
    setSubmitted(null);
    if (!title.trim() || !body.trim()) {
      setError('请先填写标题与问题描述。');
      return;
    }
    setBusy(true);
    try {
      const res = await client.request<SubmitResult>('feedback.submit', {
        title: title.trim(),
        body: body.trim(),
        category,
        includeDiagnostics,
        dryRun: false,
      });
      if (res.submitted) {
        setSubmitted(res);
      } else if (res.prefilledUrl) {
        setTokenConfigured(false);
        setAuthSource(null);
        setError('当前未配置 GitHub Token，已为你准备好网页预填链接。');
        window.open(res.prefilledUrl, '_blank', 'noopener,noreferrer');
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImportGh = async () => {
    setTokenNotice(null);
    setError(null);
    setTokenBusy(true);
    try {
      const res = await client.request<ImportGhResult>('feedback.github.importGh', {});
      if (res.configured) {
        setTokenConfigured(true);
        setAuthSource(
          res.authSource === 'device_flow' || res.authSource === 'pat' ? res.authSource : 'gh_cli',
        );
        if (res.repo) setRepo(res.repo);
        setTokenNotice('已复用本机 gh 登录并保存至 Windows 凭据管理器。');
      } else {
        setTokenNotice('本机 gh 未返回可用登录状态，请先在终端执行 gh auth login。');
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setTokenBusy(false);
    }
  };

  const handleStartDeviceFlow = async () => {
    setTokenNotice(null);
    setError(null);
    const trimmedClientId = clientIdInput.trim();
    if (!deviceClientIdConfigured && !trimmedClientId) {
      setError('请先填写公开 GitHub OAuth Client ID（不含密钥），或改用本机 gh 登录 / 手动 PAT。');
      return;
    }
    setTokenBusy(true);
    try {
      const params: Record<string, unknown> = {};
      if (trimmedClientId) params.clientId = trimmedClientId;
      const started = await client.request<DeviceStartResult>('feedback.github.device.start', params);
      activeFlowRef.current = started.flowId;
      setDeviceFlow(started);
      setDeviceStatus('等待在浏览器中完成授权…');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setTokenBusy(false);
    }
  };

  const handleCancelDeviceFlow = async () => {
    const flow = deviceFlow;
    if (!flow) return;
    activeFlowRef.current = null;
    setDeviceFlow(null);
    setDeviceStatus('');
    setTokenNotice('已取消浏览器短码授权。');
    try {
      await client.request('feedback.github.device.cancel', { flowId: flow.flowId });
    } catch {
      // Local state is already cleared; cancellation is best-effort.
    }
  };

  const handleCopyUserCode = async () => {
    if (!deviceFlow) return;
    const ok = await copyTextWithFallback(deviceFlow.userCode);
    setTokenNotice(ok ? '已复制一次性短码。' : '复制短码失败，请手动选择复制。');
  };

  const handleSaveToken = async () => {
    setTokenNotice(null);
    setError(null);
    if (!tokenInput.trim()) {
      setTokenNotice('请先粘贴 GitHub Fine-grained PAT。');
      return;
    }
    setTokenBusy(true);
    try {
      const res = await client.request<TokenMutationResult>('feedback.token.set', {
        token: tokenInput.trim(),
      });
      setTokenConfigured(Boolean(res.configured));
      setAuthSource(res.authSource ?? 'pat');
      setTokenInput('');
      setShowTokenBox(false);
      setTokenNotice('已保存至 Windows 凭据管理器（不会写入明文配置）。');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setTokenBusy(false);
    }
  };

  const handleClearToken = async () => {
    setTokenNotice(null);
    setError(null);
    setTokenBusy(true);
    try {
      const res = await client.request<TokenMutationResult>('feedback.token.clear', {});
      setTokenConfigured(Boolean(res.configured));
      setAuthSource(null);
      setTokenInput('');
      setDeviceFlow(null);
      setDeviceStatus('');
      activeFlowRef.current = null;
      setTokenNotice('已断开 GitHub 连接并清除本机保存的 Token。');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setTokenBusy(false);
    }
  };

  return (
    <div
      data-testid="feedback-panel"
      className="flex h-full flex-col overflow-y-auto bg-surface p-6 text-fg"
    >
      <div className="mx-auto flex w-full max-w-2xl flex-col gap-4">
        <div className="flex items-center justify-between border-b border-line pb-3">
          <div>
            <h2 className="text-base font-semibold text-fg">反馈问题到 GitHub</h2>
            <p className="text-xs text-muted">目标仓库：{repo}（默认仅附带脱敏环境信息，不含聊天正文与密钥）</p>
          </div>
          <button
            type="button"
            aria-label="关闭反馈面板"
            onClick={onClose}
            className="rounded-card p-2 text-muted hover:bg-surface-2 hover:text-fg"
          >
            <X size={16} aria-hidden="true" />
          </button>
        </div>

        <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="反馈分类">
          {CATEGORIES.map((item) => {
            const selected = category === item.id;
            return (
              <button
                key={item.id}
                type="button"
                role="radio"
                aria-checked={selected}
                data-testid={`feedback-category-${item.id}`}
                onClick={() => setCategory(item.id)}
                className={
                  selected
                    ? 'rounded-card border border-accent bg-surface-2 px-3 py-1 text-sm font-medium text-fg'
                    : 'rounded-card border border-line bg-surface px-3 py-1 text-sm text-muted hover:bg-surface-2 hover:text-fg'
                }
              >
                {item.label}
              </button>
            );
          })}
        </div>

        <div className="flex flex-col gap-1">
          <label htmlFor="feedback-title" className="text-sm font-medium text-fg">
            标题
          </label>
          <input
            id="feedback-title"
            data-testid="feedback-title-input"
            type="text"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder="简明概括遇到的问题或建议"
            className="rounded-card border border-line bg-surface-2 px-3 py-2 text-sm text-fg focus:outline-none"
          />
        </div>

        <div className="flex flex-col gap-1">
          <label htmlFor="feedback-body" className="text-sm font-medium text-fg">
            详细说明
          </label>
          <textarea
            id="feedback-body"
            data-testid="feedback-body-input"
            rows={6}
            value={body}
            onChange={(e) => setBody(e.target.value)}
            placeholder="描述操作步骤、预期行为、实际结果或 CLI 报错"
            className="rounded-card border border-line bg-surface-2 px-3 py-2 text-sm text-fg focus:outline-none"
          />
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="flex items-center gap-2 text-sm text-muted">
            <input
              type="checkbox"
              data-testid="feedback-diagnostics-toggle"
              checked={includeDiagnostics}
              onChange={(e) => setIncludeDiagnostics(e.target.checked)}
            />
            附带脱敏环境信息（版本 / 系统 / 环境，不含聊天与凭据）
          </label>
          <button
            type="button"
            data-testid="feedback-preview-toggle"
            onClick={() => void handleTogglePreview()}
            className="rounded-card px-2 py-1 text-xs text-muted hover:bg-surface-2 hover:text-fg"
          >
            {showPreview ? '收起脱敏预览' : '预览脱敏正文'}
          </button>
        </div>

        {showPreview && previewMarkdown !== null && (
          <pre
            data-testid="feedback-preview-content"
            className="max-h-48 overflow-auto whitespace-pre-wrap rounded-card border border-line bg-surface-2 p-3 text-xs text-fg"
          >
            {previewMarkdown}
          </pre>
        )}

        <div className="rounded-card border border-line bg-surface-2 p-3">
          <div className="flex items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2 text-xs text-fg">
              <KeyRound size={14} aria-hidden="true" />
              <span data-testid="feedback-github-status">
                GitHub 连接：{tokenConfigured ? '已连接' : '未连接'}
              </span>
              {tokenConfigured && (
                <span
                  data-testid="feedback-auth-source-badge"
                  className="rounded-card border border-line bg-surface px-2 py-1 text-xs text-muted"
                >
                  {authSourceLabel(authSource)}
                </span>
              )}
            </div>
            {tokenConfigured && (
              <button
                type="button"
                disabled={tokenBusy}
                data-testid="feedback-disconnect-button"
                onClick={() => void handleClearToken()}
                className="rounded-card border border-line bg-surface px-3 py-1 text-xs text-muted hover:bg-surface-2 hover:text-fg disabled:opacity-50"
              >
                断开连接
              </button>
            )}
          </div>

          {!tokenConfigured && (
            <div className="mt-3 flex flex-col gap-2">
              {ghCliAvailable && (
                <button
                  type="button"
                  disabled={tokenBusy}
                  data-testid="feedback-import-gh-button"
                  onClick={() => void handleImportGh()}
                  className="w-fit rounded-card border border-line bg-surface px-3 py-1 text-xs text-fg hover:bg-surface-2 disabled:opacity-50"
                >
                  一键复用本机 gh 登录
                </button>
              )}

              {deviceFlow ? (
                <div className="flex flex-col gap-2 rounded-card border border-line bg-surface p-3">
                  <p className="text-xs text-muted">
                    请在浏览器打开 GitHub 授权页面，并输入以下一次性短码：
                  </p>
                  <div className="flex flex-wrap items-center gap-2">
                    <span
                      data-testid="feedback-user-code"
                      className="text-2xl font-semibold tracking-widest text-fg"
                    >
                      {deviceFlow.userCode}
                    </span>
                    <button
                      type="button"
                      data-testid="feedback-copy-user-code"
                      onClick={() => void handleCopyUserCode()}
                      className="flex items-center gap-1 rounded-card border border-line bg-surface-2 px-2 py-1 text-xs text-fg hover:bg-surface"
                    >
                      <Copy size={12} aria-hidden="true" />
                      复制短码
                    </button>
                  </div>
                  <a
                    data-testid="feedback-verification-link"
                    href={deviceFlow.verificationUri}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="flex w-fit items-center gap-1 text-xs underline"
                  >
                    在浏览器打开授权页面
                    <ExternalLink size={12} aria-hidden="true" />
                  </a>
                  <p data-testid="feedback-device-status" className="text-xs text-muted">
                    {deviceStatus}
                  </p>
                  <button
                    type="button"
                    data-testid="feedback-device-cancel-button"
                    onClick={() => void handleCancelDeviceFlow()}
                    className="w-fit rounded-card border border-line bg-surface px-3 py-1 text-xs text-muted hover:bg-surface-2 hover:text-fg"
                  >
                    取消
                  </button>
                </div>
              ) : (
                <>
                  {!deviceClientIdConfigured && (
                    <div className="flex flex-col gap-1">
                      <label htmlFor="feedback-client-id" className="text-xs text-muted">
                        公开 GitHub OAuth Client ID（不含密钥）
                      </label>
                      <input
                        id="feedback-client-id"
                        data-testid="feedback-client-id-input"
                        type="text"
                        value={clientIdInput}
                        onChange={(e) => setClientIdInput(e.target.value)}
                        placeholder="例如 Iv1.xxxxxxxxxxxxxxxx"
                        className="rounded-card border border-line bg-surface px-3 py-1 text-xs text-fg focus:outline-none"
                      />
                    </div>
                  )}
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      disabled={tokenBusy}
                      data-testid="feedback-device-start-button"
                      onClick={() => void handleStartDeviceFlow()}
                      className="rounded-card border border-line bg-surface px-3 py-1 text-xs text-fg hover:bg-surface-2 disabled:opacity-50"
                    >
                      浏览器短码授权
                    </button>
                    <button
                      type="button"
                      data-testid="feedback-token-toggle"
                      onClick={() => setShowTokenBox((prev) => !prev)}
                      className="rounded-card px-2 py-1 text-xs text-muted hover:bg-surface hover:text-fg"
                    >
                      {showTokenBox ? '收起手动 PAT' : '手动粘贴 Fine-grained PAT（高级）'}
                    </button>
                  </div>
                  {showTokenBox && (
                    <div className="flex flex-col gap-2 rounded-card border border-line bg-surface p-3">
                      <p className="text-xs text-muted">
                        只需在 GitHub 创建仅限 {repo} 单个仓库、权限仅为 Issues: Read and write 的 Fine-grained PAT，保存于 Windows 凭据管理器，绝不写明文配置。
                      </p>
                      <div className="flex gap-2">
                        <input
                          type="password"
                          data-testid="feedback-token-input"
                          value={tokenInput}
                          onChange={(e) => setTokenInput(e.target.value)}
                          placeholder="粘贴 Fine-grained PAT（仅保存，不回显）"
                          className="flex-1 rounded-card border border-line bg-surface px-3 py-1 text-xs text-fg focus:outline-none"
                        />
                        <button
                          type="button"
                          disabled={tokenBusy}
                          data-testid="feedback-token-save"
                          onClick={() => void handleSaveToken()}
                          className="rounded-card border border-line bg-surface px-3 py-1 text-xs text-fg hover:bg-surface-2 disabled:opacity-50"
                        >
                          保存
                        </button>
                      </div>
                    </div>
                  )}
                </>
              )}
            </div>
          )}
          {tokenNotice && <p className="mt-2 text-xs text-muted">{tokenNotice}</p>}
        </div>

        {error && (
          <div data-testid="feedback-error" className="rounded-card border border-line bg-surface-2 p-3 text-sm text-danger">
            {error}
          </div>
        )}

        {submitted?.submitted && (
          <div data-testid="feedback-submitted" className="flex items-center justify-between gap-2 rounded-card border border-line bg-surface-2 p-3 text-sm text-fg">
            <span>已创建 GitHub Issue（编号 {submitted.issueNumber}）</span>
            {submitted.issueUrl && (
              <a
                href={submitted.issueUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="flex items-center gap-1 text-xs underline"
              >
                打开 Issue
                <ExternalLink size={12} aria-hidden="true" />
              </a>
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center gap-2 pt-2">
          {tokenConfigured ? (
            <>
              <button
                type="button"
                disabled={!canSubmit}
                data-testid="feedback-submit-button"
                onClick={() => void handleDirectSubmit()}
                className="flex items-center gap-2 rounded-card bg-accent px-4 py-2 text-sm font-medium text-accent-fg disabled:opacity-50"
              >
                <Send size={14} aria-hidden="true" />
                {busy ? '提交中...' : '提交到 GitHub Issue'}
              </button>
              <button
                type="button"
                disabled={!canSubmit}
                data-testid="feedback-open-web-button"
                onClick={() => void handleOpenPrefilled()}
                className="flex items-center gap-2 rounded-card border border-line bg-surface px-3 py-2 text-sm text-fg hover:bg-surface-2 disabled:opacity-50"
              >
                <ExternalLink size={14} aria-hidden="true" />
                网页预填打开
              </button>
            </>
          ) : (
            <button
              type="button"
              disabled={!canSubmit}
              data-testid="feedback-open-web-button"
              onClick={() => void handleOpenPrefilled()}
              className="flex items-center gap-2 rounded-card bg-accent px-4 py-2 text-sm font-medium text-accent-fg disabled:opacity-50"
            >
              <ExternalLink size={14} aria-hidden="true" />
              在 GitHub 网页打开预填表单
            </button>
          )}
          <button
            type="button"
            disabled={!canSubmit}
            data-testid="feedback-copy-markdown-button"
            onClick={() => void handleCopyMarkdown()}
            className="flex items-center gap-2 rounded-card border border-line bg-surface px-3 py-2 text-sm text-fg hover:bg-surface-2 disabled:opacity-50"
          >
            {copiedMarkdown ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
            {copiedMarkdown ? '已复制 Markdown' : '复制 Markdown'}
          </button>
        </div>
      </div>
    </div>
  );
}
