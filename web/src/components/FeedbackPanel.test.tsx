// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FeedbackPanel } from './FeedbackPanel';
import type { CoreClient } from '../protocol';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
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
});
