// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FeedbackPanel } from './FeedbackPanel';
import type { CoreClient } from '../protocol';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('FeedbackPanel', () => {
  it('opens prefilled GitHub URL when token is not configured and refreshes preview when toggling diagnostics', async () => {
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method === 'feedback.token.status') {
        return { configured: false, repo: 'A-RAVEN/AliaseAgent' };
      }
      if (method === 'feedback.prepare') {
        const withDiag = params?.includeDiagnostics !== false;
        return {
          repo: 'A-RAVEN/AliaseAgent',
          title: 'CLI 报错',
          category: 'external-agent',
          labels: ['external-agent', 'feedback'],
          markdown: withDiag
            ? '复现步骤\n\n---\n### 脱敏环境信息\n- **AliasAgent Version**: `1.8.9`'
            : '复现步骤',
          prefilledUrl: 'https://github.com/A-RAVEN/AliaseAgent/issues/new?title=test',
          urlBodyTruncated: false,
          tokenConfigured: false,
        };
      }
      throw new Error(`unexpected ${method}`);
    });
    const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);
    render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);

    await waitFor(() => expect(request).toHaveBeenCalledWith('feedback.token.status', {}));
    await waitFor(() =>
      expect(screen.getByTestId('feedback-github-status').textContent).toContain('未连接'),
    );
    expect(screen.queryByTestId('feedback-import-gh-button')).toBeNull();
    expect(screen.getByTestId('feedback-client-id-input')).toBeTruthy();

    fireEvent.click(screen.getByTestId('feedback-category-external-agent'));
    fireEvent.change(screen.getByTestId('feedback-title-input'), { target: { value: 'CLI 报错' } });
    fireEvent.change(screen.getByTestId('feedback-body-input'), { target: { value: '复现步骤' } });

    fireEvent.click(screen.getByTestId('feedback-preview-toggle'));
    await waitFor(() => expect(screen.getByTestId('feedback-preview-content').textContent).toContain('AliasAgent Version'));

    // Unchecking diagnostics must immediately refresh the open preview to remove diagnostics.
    fireEvent.click(screen.getByTestId('feedback-diagnostics-toggle'));
    await waitFor(() => expect(screen.getByTestId('feedback-preview-content').textContent).toBe('复现步骤'));

    fireEvent.click(screen.getByTestId('feedback-open-web-button'));
    await waitFor(() =>
      expect(openSpy).toHaveBeenCalledWith(
        'https://github.com/A-RAVEN/AliaseAgent/issues/new?title=test',
        '_blank',
        'noopener,noreferrer',
      ),
    );
  });

  it('submits directly to GitHub Issue when token is configured and displays issue link', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'feedback.token.status') {
        return { configured: true, repo: 'A-RAVEN/AliaseAgent' };
      }
      if (method === 'feedback.submit') {
        return {
          submitted: true,
          repo: 'A-RAVEN/AliaseAgent',
          issueNumber: 42,
          issueUrl: 'https://github.com/A-RAVEN/AliaseAgent/issues/42',
          title: '直发测试',
          labels: ['bug', 'feedback'],
        };
      }
      throw new Error(`unexpected ${method}`);
    });
    render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);

    await waitFor(() => expect(screen.getByTestId('feedback-submit-button')).toBeTruthy());
    expect(screen.getByTestId('feedback-auth-source-badge').textContent).toBe('手动 PAT');
    fireEvent.change(screen.getByTestId('feedback-title-input'), { target: { value: '直发测试' } });
    fireEvent.change(screen.getByTestId('feedback-body-input'), { target: { value: '内容说明' } });
    fireEvent.click(screen.getByTestId('feedback-submit-button'));

    await waitFor(() => expect(screen.getByTestId('feedback-submitted').textContent).toContain('42'));
    expect(request).toHaveBeenCalledWith('feedback.submit', {
      title: '直发测试',
      body: '内容说明',
      category: 'bug',
      includeDiagnostics: true,
      dryRun: false,
    });
  });

  it('runs browser device flow pending -> slow_down -> authorized and switches to connected', async () => {
    vi.useFakeTimers();
    const clipboardWrite = vi.fn(async (_text: string) => undefined);
    const originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: clipboardWrite },
      configurable: true,
    });
    try {
      let polls = 0;
      const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
        if (method === 'feedback.token.status') {
          return {
            configured: false,
            repo: 'A-RAVEN/AliaseAgent',
            authSource: null,
            ghCliAvailable: false,
            deviceClientIdConfigured: false,
          };
        }
        if (method === 'feedback.github.device.start') {
          return {
            flowId: 'flow-1',
            userCode: 'ABCD-1234',
            verificationUri: 'https://github.com/login/device',
            expiresIn: 900,
            interval: 1,
          };
        }
        if (method === 'feedback.github.device.poll') {
          polls += 1;
          if (polls === 1) return { status: 'pending', interval: 1 };
          if (polls === 2) return { status: 'slow_down', interval: 4 };
          return {
            status: 'authorized',
            configured: true,
            authSource: 'device_flow',
            repo: 'A-RAVEN/AliaseAgent',
          };
        }
        throw new Error(`unexpected ${method} ${JSON.stringify(params ?? {})}`);
      });
      await act(async () => {
        render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
      });
      expect(screen.getByTestId('feedback-github-status').textContent).toContain('未连接');

      fireEvent.change(screen.getByTestId('feedback-client-id-input'), {
        target: { value: 'Iv1.public-client' },
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('feedback-device-start-button'));
      });
      expect(request).toHaveBeenCalledWith('feedback.github.device.start', {
        clientId: 'Iv1.public-client',
      });
      expect(screen.getByTestId('feedback-user-code').textContent).toBe('ABCD-1234');
      expect(screen.getByTestId('feedback-verification-link').getAttribute('href')).toBe(
        'https://github.com/login/device',
      );

      await act(async () => {
        fireEvent.click(screen.getByTestId('feedback-copy-user-code'));
      });
      expect(clipboardWrite).toHaveBeenCalledWith('ABCD-1234');

      expect(polls).toBe(0);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(polls).toBe(1);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(polls).toBe(2);
      expect(screen.getByTestId('feedback-device-status').textContent).toContain('放慢');

      // slow_down returned interval 4s: no poll at 3s, one poll at 4s.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(polls).toBe(2);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(polls).toBe(3);
      expect(screen.queryByTestId('feedback-user-code')).toBeNull();
      expect(screen.getByTestId('feedback-github-status').textContent).toContain('已连接');
      expect(screen.getByTestId('feedback-auth-source-badge').textContent).toBe('浏览器授权');
      expect(screen.getByTestId('feedback-submit-button')).toBeTruthy();

      // Authorized stops polling and does not cancel a finished flow.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(10000);
      });
      expect(polls).toBe(3);
      expect(request.mock.calls.some(([method]) => method === 'feedback.github.device.cancel')).toBe(
        false,
      );
    } finally {
      if (originalClipboard) {
        Object.defineProperty(navigator, 'clipboard', originalClipboard);
      } else {
        Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true });
      }
    }
  });

  it('cancels the device flow from the panel and stops polling', async () => {
    vi.useFakeTimers();
    try {
      let polls = 0;
      const request = vi.fn(async (method: string) => {
        if (method === 'feedback.token.status') {
          return {
            configured: false,
            repo: 'A-RAVEN/AliaseAgent',
            authSource: null,
            ghCliAvailable: false,
            deviceClientIdConfigured: true,
          };
        }
        if (method === 'feedback.github.device.start') {
          return {
            flowId: 'flow-cancel',
            userCode: 'WXYZ-9876',
            verificationUri: 'https://github.com/login/device',
            expiresIn: 900,
            interval: 1,
          };
        }
        if (method === 'feedback.github.device.poll') {
          polls += 1;
          return { status: 'pending', interval: 1 };
        }
        if (method === 'feedback.github.device.cancel') {
          return { cancelled: true };
        }
        throw new Error(`unexpected ${method}`);
      });
      await act(async () => {
        render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
      });
      expect(screen.queryByTestId('feedback-client-id-input')).toBeNull();
      await act(async () => {
        fireEvent.click(screen.getByTestId('feedback-device-start-button'));
      });
      expect(request).toHaveBeenCalledWith('feedback.github.device.start', {});
      expect(screen.getByTestId('feedback-user-code').textContent).toBe('WXYZ-9876');

      await act(async () => {
        fireEvent.click(screen.getByTestId('feedback-device-cancel-button'));
      });
      expect(request).toHaveBeenCalledWith('feedback.github.device.cancel', {
        flowId: 'flow-cancel',
      });
      expect(screen.queryByTestId('feedback-user-code')).toBeNull();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(10000);
      });
      expect(polls).toBe(0);
      expect(
        request.mock.calls.filter(([method]) => method === 'feedback.github.device.cancel'),
      ).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('cancels an unfinished device flow when the panel unmounts', async () => {
    vi.useFakeTimers();
    try {
      let polls = 0;
      const request = vi.fn(async (method: string) => {
        if (method === 'feedback.token.status') {
          return {
            configured: false,
            repo: 'A-RAVEN/AliaseAgent',
            authSource: null,
            ghCliAvailable: false,
            deviceClientIdConfigured: true,
          };
        }
        if (method === 'feedback.github.device.start') {
          return {
            flowId: 'flow-unmount',
            userCode: 'UNMT-4321',
            verificationUri: 'https://github.com/login/device',
            expiresIn: 900,
            interval: 1,
          };
        }
        if (method === 'feedback.github.device.poll') {
          polls += 1;
          return { status: 'pending', interval: 1 };
        }
        if (method === 'feedback.github.device.cancel') {
          return { cancelled: true };
        }
        throw new Error(`unexpected ${method}`);
      });
      let view!: ReturnType<typeof render>;
      await act(async () => {
        view = render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('feedback-device-start-button'));
      });
      expect(screen.getByTestId('feedback-user-code').textContent).toBe('UNMT-4321');

      await act(async () => {
        view.unmount();
      });
      expect(request).toHaveBeenCalledWith('feedback.github.device.cancel', {
        flowId: 'flow-unmount',
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(10000);
      });
      expect(polls).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('imports local gh credentials on success and switches to connected with gh source', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'feedback.token.status') {
        return {
          configured: false,
          repo: 'A-RAVEN/AliaseAgent',
          authSource: null,
          ghCliAvailable: true,
          deviceClientIdConfigured: true,
        };
      }
      if (method === 'feedback.github.importGh') {
        return {
          imported: true,
          configured: true,
          authSource: 'gh_cli',
          repo: 'A-RAVEN/AliaseAgent',
        };
      }
      throw new Error(`unexpected ${method}`);
    });
    render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('feedback-import-gh-button')).toBeTruthy());
    fireEvent.click(screen.getByTestId('feedback-import-gh-button'));
    await waitFor(() =>
      expect(screen.getByTestId('feedback-github-status').textContent).toContain('已连接'),
    );
    expect(screen.getByTestId('feedback-auth-source-badge').textContent).toBe('本机 gh');
    expect(screen.getByTestId('feedback-submit-button')).toBeTruthy();
    expect(request).toHaveBeenCalledWith('feedback.github.importGh', {});
  });

  it('shows a clear error when importing local gh credentials fails', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'feedback.token.status') {
        return {
          configured: false,
          repo: 'A-RAVEN/AliaseAgent',
          authSource: null,
          ghCliAvailable: true,
          deviceClientIdConfigured: true,
        };
      }
      if (method === 'feedback.github.importGh') {
        throw new Error(
          '本机 gh 尚未登录：请先在终端执行 gh auth login，或改用浏览器短码授权/手动 PAT。',
        );
      }
      throw new Error(`unexpected ${method}`);
    });
    render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('feedback-import-gh-button')).toBeTruthy());
    fireEvent.click(screen.getByTestId('feedback-import-gh-button'));
    await waitFor(() =>
      expect(screen.getByTestId('feedback-error').textContent).toContain('本机 gh 尚未登录'),
    );
    expect(screen.getByTestId('feedback-github-status').textContent).toContain('未连接');
  });

  it('disconnects a connected source and supports the collapsed manual PAT fallback', async () => {
    let configured = true;
    let source: 'device_flow' | 'gh_cli' | 'pat' | null = 'device_flow';
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method === 'feedback.token.status') {
        return {
          configured,
          repo: 'A-RAVEN/AliaseAgent',
          authSource: source,
          ghCliAvailable: true,
          deviceClientIdConfigured: true,
        };
      }
      if (method === 'feedback.token.clear') {
        configured = false;
        source = null;
        return { configured: false, repo: 'A-RAVEN/AliaseAgent', authSource: null };
      }
      if (method === 'feedback.token.set') {
        expect(params).toEqual({ token: 'github_pat_manual_123' });
        configured = true;
        source = 'pat';
        return { configured: true, repo: 'A-RAVEN/AliaseAgent', authSource: 'pat' };
      }
      throw new Error(`unexpected ${method}`);
    });
    render(<FeedbackPanel client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    await waitFor(() =>
      expect(screen.getByTestId('feedback-auth-source-badge').textContent).toBe('浏览器授权'),
    );
    expect(screen.getByTestId('feedback-submit-button')).toBeTruthy();

    fireEvent.click(screen.getByTestId('feedback-disconnect-button'));
    await waitFor(() =>
      expect(screen.getByTestId('feedback-github-status').textContent).toContain('未连接'),
    );
    expect(request).toHaveBeenCalledWith('feedback.token.clear', {});
    expect(screen.queryByTestId('feedback-auth-source-badge')).toBeNull();
    expect(screen.getByTestId('feedback-import-gh-button')).toBeTruthy();
    expect(screen.queryByTestId('feedback-token-input')).toBeNull();

    fireEvent.click(screen.getByTestId('feedback-token-toggle'));
    fireEvent.change(screen.getByTestId('feedback-token-input'), {
      target: { value: 'github_pat_manual_123' },
    });
    fireEvent.click(screen.getByTestId('feedback-token-save'));
    await waitFor(() =>
      expect(screen.getByTestId('feedback-auth-source-badge').textContent).toBe('手动 PAT'),
    );
    expect(screen.getByTestId('feedback-submit-button')).toBeTruthy();
    expect(screen.queryByTestId('feedback-token-input')).toBeNull();
  });
});
