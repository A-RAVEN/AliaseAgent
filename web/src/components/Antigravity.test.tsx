// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { ProvidersPage } from './ProvidersPage';
import { Wizard } from './Wizard';

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it.each([390, 1280])('Antigravity setup and provider draft at width %i', async width => {
  vi.stubGlobal('innerWidth', width);
  const request = vi.fn(async (method: string, _params?: unknown) => {
    if (method === 'template.list') return { localAntigravity: '@local/antigravity', defaultTools: [] };
    if (method === 'config.get') return { providers: {} };
    if (method === 'config.save') throw new Error('save failed');
    return {};
  });
  const client = { request } as unknown as CoreClient;
  const wizard = render(<Wizard client={client} onDone={vi.fn()} />);
  fireEvent.click(await screen.findByText('使用本地 Antigravity'));
  await waitFor(() => expect(request).toHaveBeenCalledWith('template.save',
    expect.objectContaining({ provider: '@local/antigravity', model: '' })));
  wizard.unmount();
  render(<ProvidersPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  fireEvent.click(await screen.findByTestId('provider-add'));
  const change = (name: string, value: string) => fireEvent.change(screen.getByTestId('provider-form-' + name), { target: { value } });
  change('name', 'work');
  change('kind', 'antigravity');
  expect(screen.queryByTestId('provider-form-api-key')).toBeNull();
  change('command', 'E:/cli/agy.exe');
  fireEvent.click(screen.getByTestId('provider-form-save'));
  await screen.findByText(/save failed/);
  expect((screen.getByTestId('provider-form-command') as HTMLInputElement).value).toBe('E:/cli/agy.exe');
});
