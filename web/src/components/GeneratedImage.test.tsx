// @vitest-environment jsdom
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { GeneratedImageClient, PublicImageMessage } from './GeneratedImage';
import { ToolTurnGroup } from './ToolTurnGroup';

afterEach(cleanup);
const scope = { sessionId: 'group', publicSeq: 12 };

it('shows the saved native Codex image while its tool details are collapsed', async () => {
  const request = vi.fn(async () => ({ mediaType: 'image/png', base64: 'AA==' }));
  render(<GeneratedImageClient.Provider value={{ request } as unknown as CoreClient}>
    <ToolTurnGroup turnKey="turn" running={false} expanded={false} expandedTools={{}}
      onToggle={() => {}} onToggleTool={() => {}} tools={[{
        id: 'call', sessionId: 'single', toolName: 'imageGeneration', input: {},
        inputAvailable: true, status: 'done', result: '{"attachment_id":"native-id"}',
        resultPreview: null, resultSections: [], hunks: [], hunksOmitted: null, imagePath: null,
      }]} />
  </GeneratedImageClient.Provider>);
  expect(await screen.findByRole('img', { name: '生成的图片' })).toBeTruthy();
  expect(request).toHaveBeenCalledWith('generatedImage.read',
    expect.objectContaining({ sessionId: 'single', attachmentId: 'native-id' }));
});
function mount(text: string, ids: string[], missing = false) {
  const request = vi.fn(async () => {
    if (missing) throw new Error('文件缺失');
    return { mediaType: 'image/png', base64: 'AA==' };
  });
  const view = render(<GeneratedImageClient.Provider value={{ request } as unknown as CoreClient}>
    <PublicImageMessage text={text} attachmentIds={ids} scope={scope} />
  </GeneratedImageClient.Provider>);
  return { request, ...view };
}

it('places images next to their paragraphs, then appends remaining attachments in list order', async () => {
  const text = '方案 A\n\n![红色](attachment:a)\n\n方案 B\n\n![蓝色](attachment:b)\n\n结论';
  for (let replay = 0; replay < 2; replay++) {
    const { request, container, unmount } = mount(text, ['b', 'a', 'c']);
    await waitFor(() => expect(screen.getAllByRole('img')).toHaveLength(3));
    const parts = Array.from(container.querySelectorAll('p')).map(p => p.querySelector('img')?.alt ?? p.textContent);
    expect(parts).toEqual(['方案 A', '红色', '方案 B', '蓝色', '结论', '生成的图片']);
    expect(request).toHaveBeenCalledTimes(3);
    expect(request).toHaveBeenCalledWith('generatedImage.read', { ...scope, attachmentId: 'b', memberId: undefined });
    unmount();
  }
});

it('reads only permitted images, shares repeated reads and treats code as an example', async () => {
  const text = ['![私有](attachment:private)', '示例 `![图](attachment:c)`',
    '![第一处](attachment:a) ![第二处](attachment:a)'].join('\n\n');
  const { request } = mount(text, ['a', 'c', 'a']);
  await waitFor(() => expect(screen.getAllByRole('img')).toHaveLength(3));
  expect(request).toHaveBeenCalledTimes(2);
  expect(screen.getByText('私有')).toBeTruthy();
  expect(screen.getByText('![图](attachment:c)').tagName).toBe('CODE');
});

it('does not request unpublished IDs and keeps the rest of a message after a missing file', async () => {
  const { request, unmount } = mount('![未发布](attachment:other)', []);
  expect(screen.getByText('未发布')).toBeTruthy();
  expect(request).not.toHaveBeenCalled();
  unmount();
  mount('![成品](attachment:gone)\n\n后续说明', ['gone'], true);
  expect(await screen.findByText(/文件缺失/)).toBeTruthy();
  expect(screen.getByText('后续说明')).toBeTruthy();
});
