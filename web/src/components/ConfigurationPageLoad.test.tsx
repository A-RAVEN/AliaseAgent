// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { ConnectionStatus, CoreClient } from '../protocol';
import { ProvidersPage } from './ProvidersPage';
import { TemplatesPage } from './TemplatesPage';

afterEach(cleanup);

it.each([
  ['ProvidersPage', ProvidersPage, 'provider-row', 'provider-edit', 'provider-form-base-url'],
  ['TemplatesPage', TemplatesPage, 'template-row', 'template-edit', 'template-form-system-prompt'],
] as const)('%s retries configuration and preserves the draft through a network restart',
  async (_name, Page, rowId, editId, inputId) => {
    let failed = true;
    let revision = 1;
    const request = vi.fn(async (method: string) => {
      if (failed) throw new Error('网络暂时不可用');
      if (method === 'config.get') {
        return { providers: {
          gateway: { baseUrl: 'https://example.test' },
          ...(revision === 2 ? { extra: {} } : {}),
        } };
      }
      return {
        templates: [{ name: 'general', provider: 'gateway' },
          ...(revision === 2 ? [{ name: 'extra', provider: 'gateway' }] : [])],
        tools: [],
        providers: ['gateway'],
      };
    });
    const client = { request } as unknown as CoreClient;
    const page = (connectionStatus: ConnectionStatus) =>
      <Page client={client} connectionStatus={connectionStatus} onClose={() => {}} onChanged={() => {}} />;

    const { rerender } = render(page('reconnecting'));
    expect(screen.getByText(/等待连接核心/)).toBeTruthy();
    expect(screen.queryByText(/还没有任何 Provider/)).toBeNull();
    expect(request).not.toHaveBeenCalled();

    rerender(page('open'));
    const retry = await screen.findByRole('button', { name: '重试读取' });
    expect(screen.getByRole('alert').textContent).toContain('网络暂时不可用');
    expect(screen.queryByText(/还没有任何 Provider/)).toBeNull();
    failed = false;
    fireEvent.click(retry);
    expect(await screen.findByTestId(rowId)).toBeTruthy();

    fireEvent.click(screen.getByTestId(editId));
    const input = screen.getByTestId(inputId) as HTMLInputElement | HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: 'unsaved draft' } });
    rerender(page('reconnecting'));
    expect(screen.getByText(/等待连接核心/)).toBeTruthy();
    expect(input.value).toBe('unsaved draft');

    revision = 2;
    rerender(page('open'));
    if (Page === TemplatesPage) {
      await waitFor(() => expect((screen.getByTestId('template-form-save') as HTMLButtonElement).disabled).toBe(false));
      expect(screen.queryByTestId(rowId)).toBeNull();
      expect((screen.getByTestId(inputId) as HTMLTextAreaElement).value).toBe('unsaved draft');
      const confirm = vi.spyOn(window,'confirm').mockReturnValue(true);
      fireEvent.click(screen.getByTestId('template-form-cancel'));
      confirm.mockRestore();
    }
    await waitFor(() => expect(screen.getAllByTestId(rowId)).toHaveLength(2));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(input.value).toBe('unsaved draft');
  },
);
