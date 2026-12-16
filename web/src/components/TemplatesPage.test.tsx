// @vitest-environment jsdom
// 模板编辑器：Codex provider 下恢复工具勾选控件（change `add-external-harness-agent`
// 任务 14.5）。判据：控件真实渲染、勾选进入 `template.save` payload、页面上不再出现
// 「工具不适用」的旧口径。
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { TemplatesPage } from './TemplatesPage';
import type { CoreClient, TemplateListResult } from '../protocol';

afterEach(cleanup);

function fakeClient(overrides: Partial<TemplateListResult> = {}) {
  const requests: { method: string; params: unknown }[] = [];
  const client = {
    request: vi.fn(async (method: string, params?: unknown) => {
      requests.push({ method, params });
      if (method === 'compactionStyle.save') {
        overrides.compactionStyles = overrides.compactionStyles?.map(s => ({ ...s, ...(params as object) }));
      }
      if (method === 'compactionStyle.delete') overrides.compactionStyles = [];

      if (method === 'template.list' && (params as { compactionPreview?: unknown })?.compactionPreview) {
        return { compactionPreview: { provider: 'partner', model: 'small', window: 6000,
          scope: '接收本人可见的旧摘要', crossProvider: true, route: 'checked', template: '整理员',
          version: 'style-version', l1: '记录复现步骤', l2: '整理决策' } };
      }
      if (method === 'template.list') {
        return {
          templates: [],
          tools: ['read_file', 'list_dir', 'run_command'],
          providers: ['codex-local'],
          defaultTools: [],
          thinkingEfforts: ['low', 'high', 'ultra'],
          allowedModalities: ['text', 'image'],
          effectiveNote: '只有推理强度从下一条消息起生效。',
          ...overrides,
        };
      }
      if (method === 'config.get') {
        return {
          providers: {
            gateway: {},
            'codex-local': {
              kind: 'codex',
              models: [
                {
                  id: 'gpt-6.2-sol',
                  display_name: 'GPT 6.2 Sol',
                  supported_reasoning_levels: [
                    { effort: 'low' },
                    { effort: 'ultra' },
                  ],
                  default_reasoning_effort: 'ultra',
                },
              ],
            },
          },
        };
      }
      if (method === 'provider.probe') return { entries: [] };
      return {};
    }),
  };
  return { client: client as unknown as CoreClient, requests };
}

describe('模板编辑器：Codex provider 的工具勾选（任务 14.5）', () => {
  it('Codex provider 下渲染工具勾选控件，勾选进入 template.save payload', async () => {
    const { client, requests } = fakeClient();
    render(<TemplatesPage client={client} onClose={() => {}} onChanged={() => {}} />);

    fireEvent.click(await screen.findByTestId('template-add'));
    // Codex provider 的工具面与内置同语义：控件必须在（旧版在这里隐藏）。
    expect(screen.getByTestId('template-form-tools')).toBeTruthy();
    expect(screen.queryByText(/工具、输入模态、上下文窗口与压缩参数对 Codex provider 不适用/)).toBeNull();

    fireEvent.change(screen.getByTestId('template-form-name'), {
      target: { value: 'codex-writer' },
    });
    fireEvent.change(screen.getByTestId('template-form-model'), {
      target: { value: 'gpt-6.2-sol' },
    });
    fireEvent.click(screen.getByTestId('template-tool-read_file'));
    fireEvent.click(screen.getByTestId('template-form-save'));

    await waitFor(() => {
      expect(requests.some((entry) => entry.method === 'template.save')).toBe(true);
    });
    const save = requests.find((entry) => entry.method === 'template.save')!;
    const payload = save.params as Record<string, unknown>;
    console.log('[量] template.save payload', payload);
    expect(payload.provider).toBe('codex-local');
    expect(payload.model).toBe('gpt-6.2-sol');
    expect(payload.tools).toEqual(['read_file']);
    expect(payload).not.toHaveProperty('kind');
  });
});

describe('模板工具库', () => {
  const readGroup = {
    id: 'file-read',
    label: '查找与读取文件',
    tools: [
      { name: 'read_file', summary: '读取文本' },
      { name: 'list_dir', summary: '列出目录' },
      { name: 'read_image', summary: '查看图片' },
    ],
  };
  const commandGroup = {
    id: 'commands',
    label: '执行命令',
    tools: [{ name: 'run_command', summary: '运行命令' }],
  };
  function setup(templates: TemplateListResult['templates'] = []) {
    const directory: Partial<TemplateListResult> = {
      templates,
      tools: ['read_file', 'list_dir', 'read_image', 'run_command'],
      toolGroups: [readGroup, commandGroup],
      providers: ['gateway', 'codex-local'],
      localCodex: '@local',
      executionTargets: [
        { provider: 'gateway', recommendedTools: ['read_file', 'list_dir', 'run_command'] },
        { provider: 'codex-local', recommendedTools: ['read_image'] },
        { provider: '@local', recommendedTools: ['read_image'] },
      ],
    };
    const { client, requests } = fakeClient(directory);
    render(<TemplatesPage client={client} onClose={() => {}} onChanged={() => {}} />);
    return { directory, requests };
  }

  const tool = (name: string) => screen.getByTestId<HTMLInputElement>(`template-tool-${name}`);
  const target = (value: string) => fireEvent.change(screen.getByTestId('template-form-provider'), {
    target: { value },
  });
  async function add() {
    await waitFor(() => expect(screen.getByTestId<HTMLButtonElement>('template-add').disabled).toBe(false));
    fireEvent.click(screen.getByTestId('template-add'));
  }

  it('keeps recommendations until manual selection and keeps selections on directory refresh', async () => {
    const { directory } = setup();
    await add();
    expect(tool('run_command').checked).toBe(true);
    target('@local');
    expect(screen.getByText('提供给 Codex 的 AliasAgent 工具')).toBeTruthy();
    expect(tool('read_file').checked).toBe(false);
    expect(tool('run_command').checked).toBe(false);
    expect(tool('read_image').checked).toBe(true);
    target('codex-local');
    expect(tool('read_image').checked).toBe(true);
    fireEvent.click(tool('read_file'));
    target('gateway');
    expect(tool('read_image').checked).toBe(true);
    expect(tool('run_command').checked).toBe(false);

    directory.toolGroups = [{ ...readGroup, tools: readGroup.tools.slice(1) }, commandGroup];
    window.dispatchEvent(new Event('focus'));
    expect(await screen.findByRole('button', { name: '移除 read_file' })).toBeTruthy();
    expect(tool('read_image').checked).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: '移除 read_file' }));
    expect(screen.queryByRole('button', { name: '移除 read_file' })).toBeNull();
  });

  it('reflects mixed selection and only adjusts matches when searching by purpose', async () => {
    const { requests } = setup();
    await add();
    const grouped = screen.getByRole<HTMLInputElement>('checkbox', { name: '查找与读取文件，选择整组' });
    expect(grouped.indeterminate).toBe(true);
    fireEvent.click(grouped);
    expect(grouped.checked).toBe(true);
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: '读取文本' } });
    expect(screen.getByText('查找与读取文件（3/3）')).toBeTruthy();
    expect(screen.queryByTestId('template-tool-list_dir')).toBeNull();
    fireEvent.click(screen.getByRole('checkbox', { name: '查找与读取文件，选择匹配项' }));
    fireEvent.change(search, { target: { value: '' } });
    expect(tool('read_file').checked).toBe(false);
    expect(tool('list_dir').checked).toBe(true);
    const group = screen.getByRole('button', { name: '查找与读取文件（2/3）' });
    fireEvent.click(group);
    expect(group.getAttribute('aria-expanded')).toBe('false');
    fireEvent.change(search, { target: { value: 'read_image' } });
    expect(tool('read_image').checked).toBe(true);
    fireEvent.change(search, { target: { value: '' } });

    fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: 'reader' } });
    fireEvent.click(screen.getByTestId('template-form-save'));
    expect(requests.find(({ method }) => method === 'template.save')?.params).toMatchObject({
      tools: ['list_dir', 'run_command', 'read_image'],
    });
    await waitFor(() => expect(screen.queryByTestId('template-form-save')).toBeNull());
  });

  it('opens saved and derived templates with their explicit tools and saves an explicit empty array', async () => {
    const { requests } = setup([
      { name: 'reader', provider: 'gateway', tools: ['read_file', 'list_dir'] },
      { name: 'reader-copy', provider: 'gateway', tools: [] },
    ]);
    const [source, copy] = await screen.findAllByTestId('template-edit');
    fireEvent.click(copy);
    target('@local');
    expect(tool('read_image').checked).toBe(false);
    expect(tool('read_file').checked).toBe(false);

    fireEvent.click(source);
    target('codex-local');
    expect(tool('read_file').checked).toBe(true);
    expect(tool('list_dir').checked).toBe(true);
    expect(tool('read_image').checked).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: '清空所有选择' }));
    fireEvent.click(screen.getByTestId('template-form-save'));
    expect(requests.find(({ method }) => method === 'template.save')?.params).toMatchObject({
      name: 'reader',
      tools: [],
    });
    await waitFor(() => expect(screen.queryByTestId('template-form-save')).toBeNull());
  });
});

describe('场景组合模板草稿', () => {
  it('取消派生不写入，派生保留自由文本、工具和固定版本', async () => {
    const promptComposition = { sceneId: 'dev', role: { id: 'role', revision: 3 }, fragments: [] };
    const { client, requests } = fakeClient({
      templates: [{
        name: '实现者', provider: 'codex-local', system_prompt: '保留自由文本',
        tools: ['read_file'], promptComposition,
      }],
    });
    render(<TemplatesPage client={client} onClose={() => {}} onChanged={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: '派生' }));
    fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: '取消的草稿' } });
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    expect(requests.some(({ method }) => method === 'template.derive')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: '派生' }));
    fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: '验收员' } });
    fireEvent.click(screen.getByTestId('template-form-save'));
    await waitFor(() => expect(requests).toContainEqual({
      method: 'template.derive',
      params: {
        source: '实现者', name: '验收员',
        changes: expect.objectContaining({
          promptComposition, systemPrompt: '保留自由文本', tools: ['read_file'],
        }),
      },
    }));
  });
});

it('local Antigravity retains a manually typed model and empty tools without a catalog', async () => {
  const { client, requests } = fakeClient({ localAntigravity: '@local/antigravity' });
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  fireEvent.click(await screen.findByTestId('template-add'));
  const change = (name: string, value: string) => fireEvent.change(screen.getByTestId('template-form-' + name), { target: { value } });
  change('name', 'writer');
  change('provider', '@local/antigravity');
  change('model', 'manual-model');
  expect(screen.getByText('提供给 Antigravity 的 AliasAgent 工具')).toBeTruthy();
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(() => expect(requests.find(r => r.method === 'template.save')?.params)
    .toMatchObject({ provider: '@local/antigravity', model: 'manual-model', tools: [] }));
});

it('预览整理去向与分层要求，保存绑定预览并支持显式清空', async () => {
  const {client, requests} = fakeClient({providers:['gateway','partner','codex-local'], templates:[
    {name:'工作',provider:'gateway',model:'m',compaction_instructions:'旧要求'},
    {name:'整理员',provider:'partner',model:'small'},
    {name:'外部',provider:'codex-local',model:'ext'},
  ]});
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  fireEvent.click((await screen.findAllByTestId('template-edit'))[0]);
  const target = screen.getByLabelText('整理模板');
  expect(target.textContent).not.toContain('外部');
  fireEvent.change(target,{target:{value:'整理员'}});
  fireEvent.change(screen.getByLabelText('通用整理要求'),{target:{value:''}});
  fireEvent.change(screen.getByLabelText('L1 工作现场补充'),{target:{value:'复现'}});
  fireEvent.change(screen.getByLabelText('L2 长期记忆补充'),{target:{value:'决策'}});
  await screen.findByText(/跨服务发送/);
  expect(screen.getByText('记录复现步骤')).toBeDefined();
  expect(screen.getByText('整理决策')).toBeDefined();
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(() => expect(requests.find(r => r.method === 'template.save')?.params).toMatchObject({
    compactionTemplate:'整理员',compactionRoute:'checked',compactionInstructions:'',
    compactionL1Instructions:'复现',compactionL2Instructions:'决策',
  }));
});

const shared = {
  name: '软件开发', compactionInstructions: '保留关键路径',
  compactionL1Instructions: '记录复现步骤', compactionL2Instructions: '整理决策', users: ['成员甲'],
};

it('创建模板直接选择共享风格，不必逐一填写要求', async () => {
  const { client, requests } = fakeClient({ providers: ['gateway'], compactionStyles: [shared] });
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  const add = await screen.findByTestId('template-add');
  await waitFor(() => expect((add as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(add);
  fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: '工程师' } });
  fireEvent.change(screen.getByTestId('template-form-model'), { target: { value: 'm' } });
  fireEvent.change(screen.getByLabelText('记忆风格'), { target: { value: '软件开发' } });
  expect(screen.getByText('保留关键路径')).toBeDefined();
  await screen.findByText('记录复现步骤');
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(() => expect(requests.find(r => r.method === 'template.save')?.params)
    .toMatchObject({ name: '工程师', compactionStyle: '软件开发' }));
  expect(requests.find(r => r.method === 'template.save')?.params).not.toHaveProperty('compactionInstructions');
});

it('修改风格、另存和删除的影响范围可见，删除后模板保留等价要求', async () => {
  const { client, requests } = fakeClient({ providers: ['gateway'], compactionStyles: [shared],
    templates: [{ name: '成员甲', provider: 'gateway', model: 'm', compaction_style: shared.name }] });
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
  fireEvent.click(await screen.findByTestId('template-edit'));
  fireEvent.click(screen.getByText('另存为新风格'));
  expect((screen.getByLabelText('风格名称') as HTMLInputElement).value).toBe('');
  expect((screen.getByLabelText('通用整理要求') as HTMLTextAreaElement).value).toBe('保留关键路径');
  fireEvent.click(screen.getByText('取消操作'));
  fireEvent.click(screen.getByText('编辑风格'));
  expect(screen.getByText(/使用中的模板有 成员甲/)).toBeDefined();
  fireEvent.change(screen.getByLabelText('通用整理要求'), { target: { value: '重点记路径' } });
  fireEvent.click(screen.getByText('保存风格'));
  await waitFor(() => expect(requests.find(r => r.method === 'compactionStyle.save')?.params)
    .toMatchObject({ originalName: '软件开发', compactionInstructions: '重点记路径' }));
  fireEvent.click(await screen.findByText('删除风格'));
  expect(requests.some(r => r.method === 'compactionStyle.delete')).toBe(false);
  fireEvent.click(screen.getByText('确认删除风格'));
  await waitFor(() => expect(requests.find(r => r.method === 'compactionStyle.delete')?.params)
    .toEqual({ name: '软件开发' }));
  expect((await screen.findByLabelText('通用整理要求') as HTMLTextAreaElement).value).toBe('重点记路径');
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(() => expect(requests.find(r => r.method === 'template.save')?.params)
    .toMatchObject({ compactionStyle: '', compactionInstructions: '重点记路径' }));
});
