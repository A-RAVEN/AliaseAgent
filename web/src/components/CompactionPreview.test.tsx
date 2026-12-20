// @vitest-environment jsdom
// 整理预览：默认折叠版本/窗口/层级/详细提示，默认可见中文说明、范围与生效时机、接收服务与已有配置，
// 跨服务与目标变化警告在详情外独立显示。受控 result 与假 client，不发真实请求。
import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { CompactionPreview, SavedCompaction } from './CompactionPreview';
import type { CoreClient } from '../protocol';

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

const scope = '仅发送当前成员可见的历史、工具记录和旧摘要。新建或恢复成员时生效，在途批次不变。';
const base = {
  style: '软件开发',
  provider: 'partner',
  origin: 'https://api.partner.example',
  model: 'small',
  window: 6000,
  template: '整理员',
  crossProvider: false,
  scope,
  route: 'route-abc123',
  version: 'version-9f8e7d6c5b4a',
  needsReview: false,
  l1: '记录复现步骤与关键路径',
  l2: '整理决策与未完成事项',
};

it('默认折叠：details 未 open，版本、窗口、层级与详细提示仍在 DOM 可展开核对', () => {
  const { container } = render(<CompactionPreview result={{ key: 'k', preview: base }} />);
  const details = container.querySelector('details')!;
  expect(details).toBeTruthy();
  expect(details.open).toBe(false);
  expect(details.hasAttribute('open')).toBe(false);
  expect(within(details).getByText('版本、窗口、层级与详细提示')).toBeDefined();
  expect(within(details).getByText(`版本 ${base.version} · 窗口 ${base.window.toLocaleString()}`)).toBeDefined();
  expect(within(details).getByText(`整理方式 ${base.route}`)).toBeDefined();
  expect(within(details).getByText('L1 · 工作现场')).toBeDefined();
  expect(within(details).getByText(base.l1)).toBeDefined();
  expect(within(details).getByText('L2 · 长期记忆')).toBeDefined();
  expect(within(details).getByText(base.l2)).toBeDefined();
  const outside = (container.textContent ?? '').replace(details.textContent ?? '', '');
  expect(outside).not.toContain(base.version);
  expect(outside).not.toContain(base.l1);
  expect(outside).not.toContain(base.l2);
  expect(outside).not.toContain('整理方式');
  details.open = true;
  expect(details.open).toBe(true);
  expect(within(details).getByText(base.l1)).toBeDefined();
  expect(within(details).getByText(base.l2)).toBeDefined();
});

it('默认用易懂中文说明效果、接收服务与模型、范围与生效时机及已有配置', () => {
  const { container } = render(<CompactionPreview result={{ key: 'k', preview: base }} />);
  const details = container.querySelector('details')!;
  const outside = (container.textContent ?? '').replace(details.textContent ?? '', '');
  expect(outside).toContain('整理旧对话');
  expect(outside).toContain('摘要');
  expect(outside).toContain('记忆风格 · 软件开发');
  expect(outside).toContain('整理模板 整理员');
  expect(outside).toContain('整理服务 partner');
  expect(outside).toContain('模型 small');
  expect(outside).toContain('接收服务 https://api.partner.example');
  expect(outside).toContain('范围与生效时机');
  expect(outside).toContain(scope);
  expect(screen.getByText(scope)).toBeDefined();
  expect(details.textContent).not.toContain(scope);
});

it('显式 expanded 时详情展开，未传或 false 时默认折叠', () => {
  const result = { key: 'k', preview: base };
  const { container, rerender } = render(<CompactionPreview result={result} expanded />);
  expect(container.querySelector('details')!.open).toBe(true);
  rerender(<CompactionPreview result={result} expanded={false} />);
  expect(container.querySelector('details')!.open).toBe(false);
  rerender(<CompactionPreview result={result} />);
  expect(container.querySelector('details')!.open).toBe(false);
});

it('跨服务与目标变化警告各按自身条件显示在详情外，并可同时出现', () => {
  const onlyCross = render(<CompactionPreview result={{ key: 'k', preview: { ...base, crossProvider: true } }} />);
  expect(onlyCross.container.textContent).toContain('跨服务发送');
  expect(onlyCross.container.textContent).toContain('核对接收方 partner');
  expect(onlyCross.container.textContent).not.toContain('整理服务或模型已变化');
  expect(onlyCross.container.querySelector('details')!.textContent).not.toContain('跨服务发送');
  expect(screen.getAllByRole('alert')).toHaveLength(1);
  cleanup();

  const onlyReview = render(<CompactionPreview result={{ key: 'k', preview: { ...base, needsReview: true } }} />);
  expect(onlyReview.container.textContent).toContain('整理服务或模型已变化');
  expect(onlyReview.container.textContent).not.toContain('跨服务发送');
  expect(onlyReview.container.querySelector('details')!.textContent).not.toContain('整理服务或模型已变化');
  expect(screen.getAllByRole('alert')).toHaveLength(1);
  cleanup();

  const both = render(<CompactionPreview result={{ key: 'k', preview: { ...base, crossProvider: true, needsReview: true } }} />);
  const alerts = screen.getAllByRole('alert').map(node => node.textContent ?? '');
  expect(alerts).toHaveLength(2);
  expect(alerts.join('')).toContain('跨服务发送');
  expect(alerts.join('')).toContain('核对接收方 partner');
  expect(alerts.join('')).toContain('整理服务或模型已变化');
  expect(both.container.querySelector('details')!.textContent).not.toContain('跨服务发送');
  expect(both.container.querySelector('details')!.textContent).not.toContain('整理服务或模型已变化');
  cleanup();

  const none = render(<CompactionPreview result={{ key: 'k', preview: base }} />);
  expect(none.container.textContent).not.toContain('跨服务发送');
  expect(none.container.textContent).not.toContain('整理服务或模型已变化');
  expect(screen.queryAllByRole('alert')).toHaveLength(0);
});

it('有 origin 时默认展示接收服务，缺失时不编造；style 有值才展示', () => {
  const withExtras = render(<CompactionPreview result={{ key: 'k', preview: base }} />);
  expect(withExtras.container.textContent).toContain('接收服务 https://api.partner.example');
  expect(withExtras.container.textContent).toContain('记忆风格 · 软件开发');
  cleanup();

  for (const origin of [undefined, null, '']) {
    const view = render(<CompactionPreview result={{ key: 'k', preview: { ...base, origin } }} />);
    expect(view.container.textContent).not.toContain('接收服务');
    cleanup();
  }
  for (const style of [undefined, null, '']) {
    const view = render(<CompactionPreview result={{ key: 'k', preview: { ...base, style } }} />);
    expect(view.container.textContent).not.toContain('记忆风格');
    cleanup();
  }

  const noTemplate = render(<CompactionPreview result={{ key: 'k', preview: { ...base, template: '' } }} />);
  expect(noTemplate.container.textContent).toContain('整理模板 沿用当前模型');
});

it('没有预览时保留加载与错误状态文案', () => {
  const loading = render(<CompactionPreview result={{ key: '{"name":"整理员"}' }} />);
  expect(loading.container.textContent).toBe('正在核对整理目标…');
  cleanup();

  const empty = render(<CompactionPreview result={{ key: '' }} />);
  expect(empty.container.textContent).toBe('填写模板名称和模型后可预览。');
  cleanup();

  const failed = render(<CompactionPreview result={{ key: 'k', error: '整理模板不能直接引用自身' }} />);
  expect(failed.container.textContent).toBe('整理模板不能直接引用自身');
  cleanup();

  const failedEmptyKey = render(<CompactionPreview result={{ key: '', error: '无可用整理模型' }} />);
  expect(failedEmptyKey.container.textContent).toBe('无可用整理模型');
});

it('SavedCompaction 改为默认折叠，用假 client 读取已保存预览且不发出真实请求', async () => {
  const fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
  const request = vi.fn(async (method: string, params?: unknown) => {
    if (method === 'template.list' && (params as { compactionPreview?: { name?: string } })?.compactionPreview?.name === '整理员') {
      return { compactionPreview: { ...base } };
    }
    throw new Error(`未预期的请求 ${method}`);
  });
  const client = { request } as unknown as CoreClient;
  const { container } = render(<SavedCompaction client={client} name="整理员" onClose={vi.fn()} />);
  expect(container.textContent).toContain('整理预览 · 整理员');
  expect(container.querySelector('details')).toBeNull();

  await waitFor(() => expect(container.querySelector('details')).not.toBeNull());
  const details = container.querySelector('details')!;
  expect(details.open).toBe(false);
  expect(details.hasAttribute('open')).toBe(false);
  expect(within(details).getByText('版本、窗口、层级与详细提示')).toBeDefined();
  expect(within(details).getByText(`版本 ${base.version} · 窗口 ${base.window.toLocaleString()}`)).toBeDefined();
  expect(within(details).getByText('L1 · 工作现场')).toBeDefined();
  expect(within(details).getByText(base.l1)).toBeDefined();
  expect(within(details).getByText('L2 · 长期记忆')).toBeDefined();
  expect(within(details).getByText(base.l2)).toBeDefined();
  expect(within(details).getByText(`整理方式 ${base.route}`)).toBeDefined();
  expect(container.textContent).toContain('整理模板 整理员');
  expect(container.textContent).toContain('接收服务 https://api.partner.example');
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith('template.list', { compactionPreview: { name: '整理员' } });
  expect(fetchMock).not.toHaveBeenCalled();
});
