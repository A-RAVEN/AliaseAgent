// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Session } from '../protocol';
import { SessionList } from './SessionList';

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: () => number }) => ({
    getTotalSize: () => count * estimateSize(),
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, start: index * estimateSize() })),
  }),
}));

afterEach(cleanup);

const session: Session = {
  id: 'session',
  title: '原会话',
  agentType: 'general',
  parentSessionId: null,
  createdAt: 0,
  updatedAt: 0,
  kind: 'single',
  overrides: null,
  reactionsEnabled: false,
  maxRounds: null,
  parallelEnabled: false,
  workspace: null,
  ownerMemberId: null,
};

function setup() {
  const props = {
    sessions: [session],
    currentSessionId: session.id,
    onSelect: vi.fn(),
    onCreate: vi.fn(),
    onRename: vi.fn(),
    onDelete: vi.fn(),
  };
  const view = render(<SessionList {...props} />);
  const edit = () => {
    fireEvent.click(screen.getByRole('button', { name: `重命名 ${session.title}` }));
    return screen.getByRole<HTMLInputElement>('textbox', { name: '会话名称' });
  };
  return { ...props, edit, disconnect: () => view.rerender(<SessionList {...props} disabled />) };
}

describe('SessionList 内联重命名', () => {
  it('点击取消丢弃草稿并保留原会话和选中状态', () => {
    const { edit, onRename, onSelect } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '不保存的草稿' } });
    fireEvent.blur(field);
    fireEvent.click(screen.getByRole('button', { name: '取消' }));

    expect(onRename).not.toHaveBeenCalled();
    expect(onSelect).not.toHaveBeenCalled();
    expect(screen.getByTestId('session-row').getAttribute('aria-current')).toBe('true');
    expect(edit().value).toBe(session.title);
  });

  it('点击保存提交去除首尾空白的名称，同时保持选中会话', () => {
    const { edit, onRename, onSelect } = setup();
    fireEvent.change(edit(), { target: { value: ' 新会话名称 ' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    expect(onRename).toHaveBeenCalledExactlyOnceWith(session.id, '新会话名称');
    expect(onSelect).not.toHaveBeenCalled();
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(screen.getByTestId('session-row').getAttribute('aria-current')).toBe('true');
  });

  it('输入法确认不提交，随后普通 Enter 提交，Escape 取消', () => {
    const { edit, onRename } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '中文组词' } });
    const composingEnter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true });
    Object.defineProperty(composingEnter, 'isComposing', { value: true });
    fireEvent(field, composingEnter);
    fireEvent.keyDown(field, { key: 'Enter', keyCode: 229 });
    expect(onRename).not.toHaveBeenCalled();
    expect(field.value).toBe('中文组词');

    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onRename).toHaveBeenCalledExactlyOnceWith(session.id, '中文组词');
    fireEvent.keyDown(edit(), { key: 'Escape' });
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(onRename).toHaveBeenCalledTimes(1);
  });

  it('空白或断线时不可提交，仍可取消', () => {
    const { edit, onRename, disconnect } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '   ' } });
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存' }).disabled).toBe(true);
    fireEvent.keyDown(field, { key: 'Enter' });
    fireEvent.change(field, { target: { value: '未联网的草稿' } });
    disconnect();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存' }).disabled).toBe(true);
    fireEvent.keyDown(field, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(onRename).not.toHaveBeenCalled();
  });
});
