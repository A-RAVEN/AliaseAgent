// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { VideoRecipients } from './VideoRecipients';
import type { VideoRecipient } from './VideoRecipients';

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

const listenPromises = /能听|已听|可以听取|能够听取|听过|听取了/;

it('空列表不渲染容器或占位', () => {
  const { container } = render(<VideoRecipients recipients={[]} hasAudio={true} />);
  expect(container.firstChild).toBeNull();
  expect(container.textContent).toBe('');
  expect(screen.queryByRole('list')).toBeNull();
});

it('五种接收方式都给出简短中文说明，界面不出现内部协议值', () => {
  const recipients: VideoRecipient[] = [
    { name: '小林', mode: 'native' },
    { name: '阿岚', mode: 'frames' },
    { name: '小周', mode: 'analysis' },
    { name: '小陈', mode: 'unavailable' },
    { name: '小何', mode: 'unknown' },
  ];
  const { container } = render(<VideoRecipients recipients={recipients} hasAudio={null} />);
  const rows = screen.getAllByRole('listitem').map(row => row.textContent ?? '');
  expect(rows).toHaveLength(5);
  expect(rows[0]).toContain('原片可尝试交给模型');
  expect(rows[0]).toContain('声音未必能识别');
  expect(rows[0]).toContain('小林');
  expect(rows[1]).toContain('抽帧只看画面');
  expect(rows[1]).toContain('听不到音轨');
  expect(rows[1]).toContain('阿岚');
  expect(rows[2]).toContain('另一个分析服务');
  expect(rows[2]).toContain('可能向它发送画面');
  expect(rows[2]).toContain('小周');
  expect(rows[3]).toContain('无法查看');
  expect(rows[3]).toContain('小陈');
  expect(rows[4]).toContain('能力未知');
  expect(rows[4]).toContain('小何');
  const page = container.textContent ?? '';
  for (const raw of ['native', 'frames', 'analysis', 'unavailable', 'unknown']) {
    expect(page).not.toContain(raw);
  }
});

it('相同能力合并为一条，全部相同时不逐个标名', () => {
  const recipients: VideoRecipient[] = [
    { name: '小林', mode: 'native' },
    { name: '阿岚', mode: 'native' },
  ];
  const { container } = render(<VideoRecipients recipients={recipients} hasAudio={false} />);
  const rows = screen.getAllByRole('listitem').map(row => row.textContent ?? '');
  expect(rows).toHaveLength(1);
  expect(rows[0]).toContain('原片可尝试交给模型');
  const page = container.textContent ?? '';
  expect(page).not.toContain('小林');
  expect(page).not.toContain('阿岚');
  expect(page).not.toContain('：');
});

it('能力有差异时在对应能力旁标出姓名，同能力跨位置合并', () => {
  const recipients: VideoRecipient[] = [
    { name: '小林', mode: 'native' },
    { name: '小周', mode: 'frames' },
    { name: '阿岚', mode: 'native' },
  ];
  render(<VideoRecipients recipients={recipients} hasAudio={true} />);
  const rows = screen.getAllByRole('listitem').map(row => row.textContent ?? '');
  expect(rows).toHaveLength(2);
  expect(rows[0]).toContain('原片可尝试交给模型');
  expect(rows[0]).toContain('小林');
  expect(rows[0]).toContain('阿岚');
  expect(rows[0]).not.toContain('小周');
  expect(rows[1]).toContain('抽帧只看画面');
  expect(rows[1]).toContain('小周');
  expect(rows[1]).not.toContain('小林');
});

it.each([
  [true, '文件含音轨'],
  [false, '文件无音轨'],
  [null, '音轨未知'],
] as const)('hasAudio 为 %s 时只保守说明音轨情况，不承诺听取', (hasAudio, audio) => {
  const recipients: VideoRecipient[] = [
    { name: '小林', mode: 'native' },
    { name: '阿岚', mode: 'frames' },
  ];
  const { container } = render(<VideoRecipients recipients={recipients} hasAudio={hasAudio} />);
  const page = container.textContent ?? '';
  expect(page).toContain(audio);
  expect(page).not.toMatch(listenPromises);
  expect(page).not.toMatch(/MB|大小|上限|文件大小/);
});

it('能力未知或无法查看时不承诺读取或听取，纯展示组件不发请求', () => {
  const fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
  const recipients: VideoRecipient[] = [
    { name: '小林', mode: 'unknown' },
    { name: '阿岚', mode: 'unavailable' },
  ];
  const { container } = render(<VideoRecipients recipients={recipients} hasAudio={true} />);
  const page = container.textContent ?? '';
  expect(page).toContain('能力未知');
  expect(page).toContain('无法查看');
  expect(page).toContain('小林');
  expect(page).toContain('阿岚');
  expect(page).not.toMatch(listenPromises);
  expect(page).not.toContain('已读取');
  expect(fetchMock).not.toHaveBeenCalled();
});
