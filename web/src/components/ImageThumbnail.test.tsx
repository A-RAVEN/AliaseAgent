// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { PhoneNavigation, usePhoneNavigation } from '../layout/phoneNavigation';
import { ImageThumbnail } from './ImageThumbnail';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const url = 'data:image/png;base64,AA==';

it('opens the original upload and returns keyboard focus on close', () => {
  render(<ImageThumbnail url={url} alt="上传的附件" imageTitle="fixture.png"
    testId="attachment-thumbnail" imageClassName="object-cover" />);
  const button = screen.getByTitle('打开附件原图');
  fireEvent.click(screen.getByTestId('attachment-thumbnail'));
  const dialog = screen.getByRole('dialog', { name: '上传的附件' });
  expect(within(dialog).getByRole('img').getAttribute('src')).toBe(url);
  expect(within(dialog).queryByText('添加到下一条消息')).toBeNull();
  expect(document.activeElement).toBe(within(dialog).getByRole('button', { name: '关闭' }));
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(document.activeElement).toBe(button);
});

it('closes a picture with Android Back or the Close button without leaving chat', async () => {
  vi.stubGlobal('matchMedia', vi.fn(() => ({
    matches: true, addEventListener: () => {}, removeEventListener: () => {},
  })));
  function Chat() {
    const navigation = usePhoneNavigation();
    return <PhoneNavigation.Provider value={navigation}>
      <button type="button" onClick={() => navigation.open({ name: 'chat' })}>进入聊天</button>
      <output>{navigation.main}</output>
      <ImageThumbnail url={url} alt="生成的图片" imageClassName="object-contain" />
    </PhoneNavigation.Provider>;
  }
  render(<Chat />);
  fireEvent.click(screen.getByRole('button', { name: '进入聊天' }));
  fireEvent.click(screen.getByTitle('打开图片'));
  expect(screen.getByRole('dialog')).toBeTruthy();
  const back = new Event('aliasagent:back', { cancelable: true });
  window.dispatchEvent(back);
  expect(back.defaultPrevented).toBe(true);
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(screen.getByText('chat')).toBeTruthy();

  fireEvent.click(screen.getByTitle('打开图片'));
  fireEvent.click(screen.getByRole('button', { name: '关闭' }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(screen.getByText('chat')).toBeTruthy();
});
