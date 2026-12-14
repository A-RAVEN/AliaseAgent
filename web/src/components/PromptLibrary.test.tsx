// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CoreClient, PromptComposition } from '../protocol';
import { CompositionEditor, ConfiguredCreation, InstancePromptFields, SavedPrompt } from './PromptLibrary';

afterEach(cleanup);

const first = { id: 'first', revision: 2, kind: 'fragment', name: '先读工件', summary: '', tags: [], body: '读工件' };
const second = { id: 'second', revision: 1, kind: 'fragment', name: '提交记录', summary: '', tags: [], body: '交记录' };
const template = { name: 'general', system_prompt: '模板自由文本', tools: ['read_file'] };

function mockClient() {
  const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
    switch (method) {
      case 'scene.list': return { scenes: [{ id: 'dev', name: '开发' }, { id: 'game', name: '战役' }] };
      case 'prompt.search': return { items: params?.sceneId === 'dev' ? [first, second] : [] };
      case 'prompt.read': return { item: { ...(params?.id === first.id ? first : second), revision: params?.revision } };
      case 'prompt.preview': return { rendered: '专属', segments: [{ source: 'private_notes', text: params?.privateNotes }], missingCapabilities: ['run_command'] };
      case 'prompt.snapshot': return { snapshot: { rendered: '归档', segments: [{ source: 'private_notes', text: params?.memberId }] } };
      default: throw new Error('Unexpected RPC ' + method);
    }
  });
  return { client: { request } as unknown as CoreClient, request };
}

describe('场景提示词管理', () => {
  it('按场景搜索，保留修订并重排片段，切换场景时清空引用', async () => {
    const { client, request } = mockClient();
    function Editor() {
      const [value, setValue] = useState<PromptComposition | null>(null);
      return <><CompositionEditor client={client} value={value} onChange={setValue} />
        <output data-testid="draft">{JSON.stringify(value)}</output></>;
    }
    render(<Editor />);
    await screen.findByRole('option', { name: '开发' });
    fireEvent.change(screen.getByLabelText('组合场景'), { target: { value: 'dev' } });
    fireEvent.click((await screen.findAllByRole('button', { name: '查看' }))[0]);
    await screen.findByRole('button', { name: '选用片段版本' });
    fireEvent.change(screen.getByLabelText('修订版本'), { target: { value: '1' } });
    fireEvent.click(screen.getByRole('button', { name: '读取版本' }));
    fireEvent.click(await screen.findByRole('button', { name: '选用片段版本' }));
    fireEvent.click(screen.getAllByRole('button', { name: '查看' })[1]);
    fireEvent.click(await screen.findByRole('button', { name: '选用片段版本' }));
    fireEvent.click(within(screen.getAllByRole('listitem')[1]).getByText('上移'));
    expect(JSON.parse(screen.getByTestId('draft').textContent!)).toEqual({
      sceneId: 'dev', fragments: [{ id: second.id, revision: 1 }, { id: first.id, revision: 1 }],
    });
    fireEvent.change(screen.getByLabelText('组合场景'), { target: { value: 'game' } });
    await screen.findByText('没有匹配素材');
    expect(JSON.parse(screen.getByTestId('draft').textContent!)).toEqual({ sceneId: 'game', fragments: [] });
    expect(request).toHaveBeenCalledWith('prompt.search', { sceneId: 'game', query: '' });
  });

  it('预览不创建实例且缺少能力不会改变工具，提交只发送目标实例配置', async () => {
    const { client, request } = mockClient();
    const create = vi.fn(async () => true);
    const close = vi.fn();
    render(<ConfiguredCreation client={client} templates={[template]} onClose={close} onCreate={create} />);
    fireEvent.change(screen.getByLabelText('本次共用说明'), { target: { value: '公开规则' } });
    fireEvent.change(screen.getByLabelText('本次专属说明'), { target: { value: '专属标记' } });
    fireEvent.change(screen.getByLabelText('实例追加说明'), { target: { value: '追加' } });
    fireEvent.click(screen.getByText('预览提示词'));
    await screen.findByText('缺少能力 · run_command');
    expect(screen.getByText('专属标记', { selector: 'pre' })).toBeTruthy();
    expect(create).not.toHaveBeenCalled();
    expect(request).toHaveBeenCalledExactlyOnceWith('prompt.preview', expect.objectContaining({
      systemPrompt: template.system_prompt, tools: template.tools, commonNotes: '公开规则', privateNotes: '专属标记',
    }));
    fireEvent.click(screen.getByRole('button', { name: '创建' }));
    await waitFor(() => expect(close).toHaveBeenCalledOnce());
    expect(create).toHaveBeenCalledExactlyOnceWith('group', {
      commonNotes: '公开规则', owner: {
        name: 'general', templateName: 'general', privateNotes: '专属标记', overrides: { systemPromptAppend: '追加' },
      },
    });
  });

  it('群成员预览继承群共用说明并随草稿切换清掉上一个结果', async () => {
    const { client, request } = mockClient();
    const { rerender } = render(<InstancePromptFields client={client} groupId="group" groupCommonNotes="公开规则"
      template={template} draft={{ privateNotes: '成员甲' }} onChange={() => undefined} />);
    expect(screen.getByText(/公开规则/)).toBeTruthy();
    fireEvent.click(screen.getByText('预览提示词'));
    await screen.findByText('成员甲');
    expect(request).toHaveBeenCalledWith('prompt.preview', expect.objectContaining({
      groupId: 'group', privateNotes: '成员甲',
    }));
    expect(request.mock.calls[0][1]).not.toHaveProperty('commonNotes');
    rerender(<InstancePromptFields client={client} groupId="group" groupCommonNotes="公开规则"
      template={template} draft={{ privateNotes: '成员乙' }} onChange={() => undefined} />);
    expect(screen.queryByText('成员甲')).toBeNull();
    fireEvent.click(screen.getByText('预览提示词'));
    await screen.findByText('成员乙');
  });

  it('已保存的预览只请求当前群成员', async () => {
    const { client, request } = mockClient();
    const { rerender } = render(<SavedPrompt key="owner" client={client} sessionId="group" memberId="owner" />);
    const open = () => {
      const details = screen.getByText('已保存的提示词').parentElement as HTMLDetailsElement;
      details.open = true;
      fireEvent(details, new Event('toggle'));
    };
    open();
    await screen.findByText('owner');
    rerender(<SavedPrompt key="player" client={client} sessionId="group" memberId="player" />);
    expect(screen.queryByText('owner')).toBeNull();
    open();
    await screen.findByText('player');
    expect(request.mock.calls).toEqual([
      ['prompt.snapshot', { sessionId: 'group', memberId: 'owner' }],
      ['prompt.snapshot', { sessionId: 'group', memberId: 'player' }],
    ]);
  });
});
