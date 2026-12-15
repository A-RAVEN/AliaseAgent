// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { ImageModelPicker } from './ImageModelPicker';
import type { ImageGenerationTarget } from '../protocol';

afterEach(cleanup);
const providers = {
  A: { provider_id: 'first', image_models: ['shared/id', 'only-a'] },
  B: { provider_id: 'second', image_models: ['shared/id'] },
  Manual: { provider_id: 'manual-only' },
  Antigravity: { provider_id: 'agy', kind: 'antigravity', image_models: ['not-an-image-provider-agy'] },
  Codex: { provider_id: 'local', kind: 'codex', image_models: ['not-an-image-provider'] },
};

it('selects a model directly across catalogs and retains the correct source on reload', () => {
  const onChange = vi.fn();
  const picker = (value: ImageGenerationTarget | null) =>
    <ImageModelPicker global providers={providers} value={value} onChange={onChange} />;
  const { rerender } = render(picker(null));
  const select = screen.getByRole<HTMLSelectElement>('combobox');
  const option = screen.getByRole<HTMLOptionElement>('option', { name: 'shared/id · B' });
  expect(screen.getByText('shared/id · A')).toBeTruthy();
  expect(screen.queryByText(/not-an-image-provider/)).toBeNull();
  fireEvent.change(select, { target: { value: option.value } });
  const target = { provider_id: 'second', model: 'shared/id', source: 'catalog' } as const;
  expect(onChange).toHaveBeenCalledWith(target);
  rerender(picker(target));
  expect(select.selectedOptions[0].textContent).toBe('shared/id · B');
});

it('preserves unavailable targets and supports manual entry and inheritance from the same menu', () => {
  const onChange = vi.fn();
  const saved = { provider_id: 'manual-only', model: 'old/id', source: 'catalog' } as const;
  const picker = (value: ImageGenerationTarget | null) =>
    <ImageModelPicker providers={providers} value={value} defaultTarget={saved} onChange={onChange} />;
  const { rerender } = render(picker(saved));
  const select = screen.getByRole<HTMLSelectElement>('combobox');
  expect(select.selectedOptions[0].textContent).toContain('old/id（当前目录未列出）');
  const manual = screen.getByRole<HTMLOptionElement>('option', { name: '手填模型 ID · Manual' });
  fireEvent.change(select, { target: { value: manual.value } });
  expect(onChange).toHaveBeenCalledWith({ ...saved, source: 'manual' });
  rerender(picker({ ...saved, source: 'manual' }));
  fireEvent.change(screen.getByRole('textbox'), { target: { value: 'new/id' } });
  expect(onChange).toHaveBeenCalledWith({ ...saved, source: 'manual', model: 'new/id' });
  fireEvent.change(select, { target: { value: '' } });
  expect(onChange).toHaveBeenCalledWith(null);
});
