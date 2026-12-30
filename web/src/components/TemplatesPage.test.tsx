// @vitest-environment jsdom
// 模板编辑器：Codex provider 下恢复工具勾选控件（change `add-external-harness-agent`
// 任务 14.5）。判据：控件真实渲染、勾选进入 `template.save` payload、页面上不再出现
// 「工具不适用」的旧口径。
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { PhoneNavigation, usePhoneNavigation, usePhoneViewport } from '../layout/phoneNavigation';
import { TemplatesPage, CommandSettings } from './TemplatesPage';
import { inspectEditor, canShowEditor } from '../workspaceEditor';
import type { CoreClient, TemplateListResult } from '../protocol';

afterEach(() => {cleanup(); vi.restoreAllMocks();vi.unstubAllGlobals();});

it('工作区等模板加载后聚焦，重定位不覆盖已有修改，读回只报告视口内的控件', async () => {
  const {client, requests} = fakeClient({providers:['gateway'],templates:[
    {name:'general',provider:'gateway',system_prompt:'初始',tools:[]},
  ]});
  const editor = {target:'templateEditor',id:'general',focus:'systemPrompt'} as const;
  const props={client,onClose:vi.fn(),onChanged:vi.fn()};
  const {rerender}=render(<TemplatesPage {...props} editorRequest={{editor,done:vi.fn()}} />);
  const field = await screen.findByTestId('template-form-system-prompt');
  await waitFor(()=>expect(document.activeElement).toBe(field));
  expect(inspectEditor(editor)).toMatchObject({matched:true,dirty:false,focused:'systemPrompt'});
  rerender(<TemplatesPage {...props} />);
  fireEvent.change(field,{target:{value:'私有提示'}});
  expect(canShowEditor({...editor,id:'other'})).toBe(false);
  expect(inspectEditor({...editor,id:'other'})).toEqual({matched:false});
  rerender(<TemplatesPage {...props} editorRequest={{editor:{...editor,focus:'maxContextTokens'},done:vi.fn()}} />);
  const advanced = screen.getByTestId('template-form-max-context');
  expect(advanced.closest('details')?.open).toBe(true);
  expect((field as HTMLTextAreaElement).value).toBe('私有提示');
  vi.stubGlobal('visualViewport', {height:280,width:360,offsetTop:20,offsetLeft:0});
  vi.spyOn(screen.getByTestId('template-form-save'),'getBoundingClientRect').mockReturnValue(new DOMRect(50,248,60,44));
  vi.spyOn(screen.getByTestId('template-form-cancel'),'getBoundingClientRect').mockReturnValue(new DOMRect(150,270,60,44));
  expect(inspectEditor(editor)).toMatchObject({dirty:true,focused:'maxContextTokens',saveVisible:true,cancelVisible:false,saveHeight:44,cancelHeight:44});
  for (const focus of ['toolSearch','lastTool'] as const) {
    rerender(<TemplatesPage {...props} editorRequest={{editor:{...editor,focus},done:vi.fn()}} />);
    expect(inspectEditor(editor)).toMatchObject({focused:focus,dirty:true});
  }
  expect(JSON.stringify(inspectEditor(editor))).not.toContain('私有提示');
  expect(requests.some(r=>r.method==='template.save')).toBe(false);
});

it('窄屏视口缩小时保存和取消独立于字段滚动区，关闭后移除键盘偏移', async () => {
  const viewport = Object.assign(new EventTarget(), { height: window.innerHeight, offsetTop: 0 });
  vi.stubGlobal('visualViewport', viewport);
  const { client } = fakeClient({ providers: ['gateway'] });
  function Page() {
    usePhoneViewport(true);
    return <TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />;
  }
  const { unmount } = render(<Page />);
  const add = await screen.findByTestId('template-add');
  await waitFor(() => expect((add as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(add);
  const fields = screen.getByTestId('template-fields');
  const save = screen.getByTestId('template-form-save');
  const cancel = screen.getByTestId('template-form-cancel');
  expect(fields.nextElementSibling).toBe(save.closest('footer'));
  expect(save.closest('footer')).toBe(cancel.closest('footer'));
  expect(fields.contains(screen.getByTestId('template-form-name'))).toBe(true);
  viewport.height = 280;
  viewport.offsetTop = 53;
  viewport.dispatchEvent(new Event('resize'));
  const root = document.documentElement;
  expect(root.dataset.keyboardOpen).toBe('true');
  expect(root.style.getPropertyValue('--phone-height')).toBe('280px');
  expect(root.style.getPropertyValue('--phone-top')).toBe('53px');
  viewport.height = window.innerHeight;
  viewport.offsetTop = 0;
  viewport.dispatchEvent(new Event('resize'));
  expect(root.dataset.keyboardOpen).toBe('false');
  unmount();
  expect(root.style.getPropertyValue('--phone-top')).toBe('');
  expect(root.dataset.keyboardOpen).toBeUndefined();
});

it('手机返回可继续编辑或逐层退出，未填名称会定位错误',async () => {
  vi.stubGlobal('matchMedia', vi.fn(() => ({matches:true,addEventListener:vi.fn(),removeEventListener:vi.fn()})));
  const {client}=fakeClient({providers:['gateway']});
  function Page() {
    const nav=usePhoneNavigation();
    return <PhoneNavigation.Provider value={nav}>
      <button onClick={()=>nav.open({name:'templates'})}>模板列表</button>
      <output data-testid="page-name">{nav.top}</output>
      <TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()}/>
    </PhoneNavigation.Provider>;
  }
  render(<Page/>);
  fireEvent.click(screen.getByText('模板列表'));
  const add=await screen.findByTestId('template-add');
  await waitFor(()=>expect((add as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(add);
  fireEvent.click(screen.getByTestId('template-form-save'));
  const input=screen.getByTestId('template-form-name');
  await waitFor(()=>expect(document.activeElement).toBe(input));
  fireEvent.change(input,{target:{value:'草稿'}});
  const confirm=vi.spyOn(window,'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true);
  const back=()=>window.dispatchEvent(new Event('aliasagent:back',{cancelable:true}));
  back();
  await waitFor(()=>expect(confirm).toHaveBeenCalledOnce());
  expect((input as HTMLInputElement).value).toBe('草稿');
  await waitFor(()=>expect(screen.getByTestId('page-name').textContent).toBe('template-editor'));
  back();
  await waitFor(()=>expect(screen.queryByTestId('template-form-save')).toBeNull());
  expect(screen.getByTestId('page-name').textContent).toBe('templates');
});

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
            gateway: {models:[{id:'image-model',context_window:64000,modalities:{input:['text','image']}}]},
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

it('取消已有授权操作后，模板保留未保存的提示词与编辑状态', async () => {
  const {client, requests} = fakeClient({
    localCodex: '@local/codex',
    templates: [{name:'核查', provider:'@local/codex', system_prompt:'已保存', tools:[]}],
  });
  const calls: Array<[string, unknown]> = [];
  const request = client.request;
  client.request = async <T,>(method: string, params?: Record<string, unknown>) => {
    if (!method.startsWith('codex.auth.')) return request<T>(method, params);
    calls.push([method, params]);
    if (method === 'codex.auth.cancel') return {state:'cancelled'} as T;
    if (method !== 'codex.auth.status') throw new Error('编辑期间不应变更授权');
    return (calls.length === 1 ? {state:'pending',operationId:'op'} : {state:'signedIn'}) as T;
  };
  const editor = {target:'templateEditor',id:'核查',focus:'systemPrompt'} as const;
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()}
    editorRequest={{editor,done:vi.fn()}} />);
  const field = await screen.findByTestId<HTMLTextAreaElement>('template-form-system-prompt');
  expect(field.value).toBe('已保存');
  fireEvent.change(field, {target:{value:'未保存的提示词'}});
  fireEvent.click(await screen.findByText('取消登录'));
  await screen.findByText('管理账号');
  expect(screen.queryByText('退出本环境')).toBeNull();
  expect(screen.queryByText('重新登录')).toBeNull();
  expect(screen.getByText(/已登录/)).toBeTruthy();
  expect(calls).toEqual([
    ['codex.auth.status', {}],
    ['codex.auth.cancel', {operationId:'op'}],
    ['codex.auth.status', {}],
  ]);
  fireEvent.click(screen.getByText('管理账号'));
  await screen.findByText('退出本环境');
  fireEvent.click(screen.getByText('返回模板'));
  await screen.findByText('管理账号');
  expect(screen.queryByText('退出本环境')).toBeNull();
  expect(requests.some(({method}) => method === 'workspace.show')).toBe(false);
  expect(calls.slice(3)).toEqual([['codex.auth.status', {}], ['codex.auth.status', {}]]);
  expect(screen.getByTestId<HTMLTextAreaElement>('template-form-system-prompt').value).toBe('未保存的提示词');
  expect(inspectEditor(editor)).toMatchObject({matched:true,dirty:true});
  expect(requests.some(({method}) => method === 'template.save')).toBe(false);
});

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

  it('explains the read-only group sandbox and bridge authorization for external targets', async () => {
    setup();
    await add();
    target('@local');
    expect(screen.getByText(
      '勾选的工具通过 MCP 桥提供给 Codex，可按需勾选或取消。群聊中 Codex 在只读沙箱运行，认领工作后才能经 AliasAgent 工具桥修改文件与执行命令；Codex 自带的工具由外部运行时提供。',
    )).toBeTruthy();
    expect(screen.queryByText(/群聊受群工作授权约束/)).toBeNull();
    target('gateway');
    expect(screen.getByText('网关自动提供 load_skill · 必带工具')).toBeTruthy();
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
    const [, copy] = await screen.findAllByTestId('template-edit');
    fireEvent.click(copy);
    target('@local');
    expect(tool('read_image').checked).toBe(false);
    expect(tool('read_file').checked).toBe(false);

    expect(screen.queryByTestId('template-edit')).toBeNull();
    const confirm = vi.spyOn(window,'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true);
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    expect(screen.getByTestId('template-form-name')).toBeTruthy();
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    expect(confirm).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getAllByTestId('template-edit')[0]);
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

it('搜索不改模型，确认精确 ID 同步填入窗口和图片，保护 general', async () => {
  const {client,requests} = fakeClient({providers:['gateway'], templates:[{name:'general',provider:'gateway',model:'old'}]});
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()}/>);
  fireEvent.click(await screen.findByTestId('template-edit'));
  const model = screen.getByTestId('template-form-model');
  fireEvent.change(model,{target:{value:'image-model'}});
  expect((screen.getByTestId('template-form-save') as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByTestId('template-modality-image') as HTMLInputElement).checked).toBe(false);
  fireEvent.click(screen.getByText('使用目录模型'));
  expect((screen.getByTestId('template-form-max-context') as HTMLInputElement).value).toBe('64000');
  expect((screen.getByTestId('template-modality-image') as HTMLInputElement).checked).toBe(true);
  expect(requests.some(r=>r.method==='template.save')).toBe(false);
  vi.spyOn(window,'confirm').mockReturnValue(true);
  fireEvent.click(screen.getByTestId('template-form-cancel'));
  expect(screen.queryByTestId('template-delete')).toBeNull();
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
    vi.spyOn(window,'confirm').mockReturnValue(true);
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
  fireEvent.click(screen.getByText('确认模型 ID'));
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
  fireEvent.click(screen.getByText('确认模型 ID'));
  fireEvent.change(screen.getByLabelText('记忆风格'), { target: { value: '软件开发' } });
  expect(screen.getByText('保留关键路径')).toBeDefined();
  await waitFor(()=>expect((screen.getByTestId('template-form-save') as HTMLButtonElement).disabled).toBe(false));
  expect(screen.getAllByText('记录复现步骤').length).toBeGreaterThan(0);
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
  vi.spyOn(window,'confirm').mockReturnValue(true);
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

it('命令等待全局设置只写 grace，失败保留原值', async () => {
  const request = vi.fn().mockRejectedValueOnce(new Error('保存失败')).mockResolvedValueOnce({graceMs: 3000});
  const onSave = vi.fn();
  render(<CommandSettings value={5000} client={{request} as unknown as CoreClient} onSave={onSave} />);
  const input = screen.getByLabelText('同步等待时间');
  expect(inspectEditor({target:'commandSettings'})).toEqual({matched:true,graceMs:5000});
  fireEvent.change(input, {target:{value:'3000'}});
  await screen.findByText('保存失败');
  expect(onSave).not.toHaveBeenCalled();
  fireEvent.change(input, {target:{value:'3000'}});
  await waitFor(() => expect(onSave).toHaveBeenCalledWith(3000));
  expect(request).toHaveBeenCalledWith('command.setGrace',{graceMs:3000});
});

it('命令等待不向核心提交越界和小数', () => {
  const request = vi.fn();
  render(<CommandSettings value={5000} client={{request} as unknown as CoreClient} onSave={vi.fn()} />);
  fireEvent.change(screen.getByLabelText('同步等待时间'), {target:{value:'custom'}});
  const field = screen.getByRole('spinbutton') as HTMLInputElement;
  for (const value of ['0','600001','1.5','']) {
    fireEvent.change(field, {target:{value}});
    expect(field.checkValidity()).toBe(false);
    fireEvent.click(screen.getByText('保存'));
  }
  expect(request).not.toHaveBeenCalled();
});

it('音轨读取继承与覆盖独立保存，不把默认读工具写进原名单',async()=>{
  const {client,requests}=fakeClient({toolPolicyVersion:1,tools:['generate_video','audio_overview','read_audio_section'],
    templates:[{name:'制片',provider:'codex-local',model:'gpt-6.2-sol',tools:['generate_video','audio_overview'],
      toolOverrides:{read_audio_section:false},toolStates:{audio_overview:{source:'default',available:true,enabled:true,defaultEnabled:true,reason:''}}}]});
  const editor={target:'templateEditor',id:'制片',focus:'systemPrompt'} as const;
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} editorRequest={{editor,done:vi.fn()}}/>);
  expect((await screen.findByLabelText(/音频概览/) as HTMLSelectElement).value).toBe('default');
  expect((screen.getByLabelText(/音频精读/) as HTMLSelectElement).value).toBe('false');
  fireEvent.change(screen.getByLabelText(/音频精读/),{target:{value:'default'}});
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(()=>expect(requests.find(r=>r.method==='template.save')?.params).toMatchObject({
    tools:['generate_video'],toolOverrides:{read_audio_section:null}}));
});

it('视频默认和逐项覆盖不回写到静态工具名单',async()=>{
  const {client,requests}=fakeClient({toolPolicyVersion:1,tools:['read_image','read_video_frames','read_video','video_overview'],
    templates:[{name:'核查',provider:'codex-local',model:'gpt-6.2-sol',tools:['read_image','read_video_frames'],
      toolOverrides:{video_overview:false},toolStates:{read_video:{source:'default',available:false,enabled:false,defaultEnabled:false,reason:'此模型不能回看'}}}]});
  const editor={target:'templateEditor',id:'核查',focus:'systemPrompt'} as const;
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} editorRequest={{editor,done:vi.fn()}}/>);
  expect((await screen.findByLabelText(/视频概览/) as HTMLSelectElement).value).toBe('false');
  expect((screen.getByLabelText(/连续帧精读/) as HTMLSelectElement).value).toBe('default');
  expect(screen.getByText(/此模型不能回看/)).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/视频概览/),{target:{value:'default'}});
  fireEvent.change(screen.getByLabelText(/连续帧精读/),{target:{value:'false'}});
  fireEvent.click(screen.getByTestId('template-form-save'));
  await waitFor(()=>expect(requests.find(r=>r.method==='template.save')?.params).toMatchObject({
    tools:['read_image'],toolOverrides:{video_overview:null,read_video_frames:false}}));
});

it('方向键和点击选择目录项，输入法回车不确认，切到未知模型清除上个模型的能力', async () => {
  const {client}=fakeClient({providers:['gateway'],templates:[{name:'general',provider:'gateway',model:'old'}]});
  render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()}/>);
  fireEvent.click(await screen.findByTestId('template-edit'));
  const model=screen.getByTestId('template-form-model');
  const image=screen.getByTestId('template-modality-image') as HTMLInputElement;
  fireEvent.change(model,{target:{value:'image-'}});
  fireEvent.keyDown(model,{key:'ArrowDown'});
  fireEvent.keyDown(model,{key:'Enter',isComposing:true});
  expect(image.checked).toBe(false);
  fireEvent.keyDown(model,{key:'Enter'});
  expect(image.checked).toBe(true);
  fireEvent.change(model,{target:{value:'unknown'}});
  fireEvent.click(screen.getByText('确认模型 ID'));
  expect(image.checked).toBe(false);
  fireEvent.change(model,{target:{value:'image-'}});
  fireEvent.click(screen.getByRole('option',{name:/image-model/}));
  expect(image.checked).toBe(true);
  fireEvent.click(image);
  fireEvent.change(model,{target:{value:'image-'}});
  fireEvent.click(screen.getByRole('option',{name:/image-model/}));
  expect(image.checked).toBe(false);
  fireEvent.click(screen.getByText('改用目录设置'));
  expect(image.checked).toBe(true);
});

it('CLI 重选原模型后用户只改一次提示词，关闭请求也保留原稿', async()=>{
  const {client,requests}=fakeClient({providers:['gateway'],templates:[
    {name:'general',provider:'gateway',model:'image-model',max_context_tokens:64000,input_modalities:['text','image'],tools:[]}]});
  const props={client,onClose:vi.fn(),onChanged:vi.fn()};
  const editor={target:'templateEditor' as const,id:'general'};
  const {rerender}=render(<TemplatesPage {...props}/>);
  fireEvent.click(await screen.findByTestId('template-edit'));
  rerender(<TemplatesPage {...props} editorRequest={{editor:{...editor,modelId:'image-model'},done:vi.fn()}}/>);
  rerender(<TemplatesPage {...props}/>);
  const field=screen.getByTestId('template-form-system-prompt');
  fireEvent.change(field,{target:{value:'一次粘贴的人工草稿'}});
  rerender(<TemplatesPage {...props} editorRequest={{editor:{...editor,action:'close' as const},done:vi.fn()}}/>);
  expect(screen.getByTestId<HTMLTextAreaElement>('template-form-system-prompt').value).toBe('一次粘贴的人工草稿');
  expect(requests.some(r=>r.method==='template.save')).toBe(false);
});

describe('TemplatesPage 无 Provider 与无外部执行器内联指引', () => {
  it('加载中与加载失败时不误闪空服务提示，仅在干净加载且无 Provider 时显示', async () => {
    // 1) 挂起加载中：不应出现空服务提示
    const pendingClient = {
      request: vi.fn(() => new Promise(() => {})),
    } as unknown as CoreClient;
    const { unmount } = render(
      <TemplatesPage client={pendingClient} onClose={vi.fn()} onChanged={vi.fn()} />,
    );
    expect(screen.queryByTestId('templates-no-providers-hint')).toBeNull();
    unmount();

    // 2) 加载失败：不应出现空服务提示
    const failingClient = {
      request: vi.fn(() => Promise.reject(new Error('network down'))),
    } as unknown as CoreClient;
    const failedView = render(
      <TemplatesPage client={failingClient} onClose={vi.fn()} onChanged={vi.fn()} />,
    );
    await waitFor(() => expect(failingClient.request).toHaveBeenCalled());
    expect(screen.queryByTestId('templates-no-providers-hint')).toBeNull();
    failedView.unmount();

    // 3) 干净加载成功但 providers 为空：显示提示且添加按钮禁用
    const { client } = fakeClient({ providers: [], templates: [] });
    render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
    const hint = await screen.findByTestId('templates-no-providers-hint');
    expect(hint.textContent).toContain('Provider 配置');
    expect((screen.getByTestId('template-add') as HTMLButtonElement).disabled).toBe(true);
  });

  it('模板编辑器仅在无已配置或本地外部执行器时显示外部运行指引，存在外部执行器时隐藏', async () => {
    // 仅普通网关：显示指引
    const { client: gwOnly } = fakeClient({
      providers: ['gateway'],
      templates: [{ name: 'general', provider: 'gateway', model: 'm1' }],
    });
    const first = render(<TemplatesPage client={gwOnly} onClose={vi.fn()} onChanged={vi.fn()} />);
    fireEvent.click(await screen.findByTestId('template-edit'));
    const extHint = screen.getByTestId('template-external-provider-hint');
    expect(extHint.textContent).toContain('Codex');
    expect(extHint.textContent).toContain('Provider 配置');
    first.unmount();

    // 存在本地探测到的 Codex：隐藏指引
    const withLocalClient = {
      request: vi.fn(async (method: string) => {
        if (method === 'template.list') {
          return {
            templates: [{ name: 'general', provider: 'gateway', model: 'm1', system_prompt: '', tools: [] }],
            providers: ['gateway'],
            localCodex: '@local/codex',
            tools: [],
            defaultTools: [],
            thinkingEfforts: ['low', 'high'],
            effectiveNote: '',
          };
        }
        if (method === 'config.get') {
          return { missing: false, providers: { gateway: { models: [] } } };
        }
        return {};
      }),
    } as unknown as CoreClient;
    render(<TemplatesPage client={withLocalClient} onClose={vi.fn()} onChanged={vi.fn()} />);
    fireEvent.click(await screen.findByTestId('template-edit'));
    expect(screen.queryByTestId('template-external-provider-hint')).toBeNull();
  });
});

describe('模板页内的气泡拼装与分层预览（阶段 O1）', () => {
  it('模板编辑器内的场景组合渲染气泡、分层预览按 L0→L4，场景素材库可被 inspect 命中且不误命中模板编辑器', async () => {
    const promptComposition = {
      sceneId: 'dev',
      role: { id: 'role', revision: 1 },
      fragments: [{ id: 'frag-a', revision: 1 }, { id: 'frag-b', revision: 2 }],
    };
    const { client } = fakeClient({
      providers: ['gateway'],
      templates: [{ name: '实现者', provider: 'gateway', system_prompt: '保留自由文本', tools: ['read_file'], promptComposition }],
    });
    const inner = client.request;
    client.request = async <T,>(method: string, params?: Record<string, unknown>) => {
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] } as T;
      if (method === 'prompt.search') return { items: [] } as T;
      if (method === 'prompt.read') {
        const id = String(params?.id ?? '');
        const name = id === 'role' ? '审查员' : id === 'frag-a' ? '先读工件' : '提交记录';
        return { item: { id, revision: Number(params?.revision ?? 1), kind: id === 'role' ? 'role' : 'fragment',
          name, summary: '', tags: [], body: name + '正文' } } as T;
      }
      if (method === 'prompt.preview') {
        return {
          rendered: '完整组装正文',
          segments: [],
          promptLayersHash: 'h'.repeat(64),
          layers: [
            { layer: 'L0', source: 'global_file', status: 'skipped', reason: 'not_found', path: 'AGENTS.md',
              sha256: 'a'.repeat(64), tokens: 0, chars: 0 },
            { layer: 'L1', source: 'workspace_file', status: 'loaded', path: 'AGENTS.md',
              sha256: 'b'.repeat(64), tokens: 12, chars: 40, text: '[项目规则 · AGENTS.md]\n规则正文' },
            { layer: 'L2', source: 'group_fragment', status: 'truncated', reason: 'window_budget_exceeded',
              sceneId: 'dev', id: 'frag-a', revision: 1, name: '先读工件',
              sha256: 'c'.repeat(64), tokens: 8, chars: 30, text: '[群共享片段 · 先读工件 v1]\n片段正文' },
          ],
        } as T;
      }
      return inner<T>(method, params);
    };
    render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} />);
    fireEvent.click((await screen.findAllByTestId('template-edit'))[0]);
    // 模板编辑器内打开场景组合：角色卡一条强调气泡 + 两条带序号片段气泡。
    fireEvent.click(screen.getByRole('button', { name: '场景组合' }));
    await waitFor(() => expect(document.querySelectorAll('[data-prompt-bubble="role"]')).toHaveLength(1));
    const bubbles = () => [...document.querySelectorAll<HTMLElement>('[data-prompt-bubble="fragment"]')];
    expect(bubbles()).toHaveLength(2);
    expect(bubbles()[0].textContent).toContain('#1');
    expect(bubbles()[1].textContent).toContain('#2');
    const bubbleButton = (node: HTMLElement, label: string) =>
      [...node.querySelectorAll('button')].find((button) => button.textContent === label)!;
    fireEvent.click(bubbleButton(bubbles()[1], '上移'));
    await waitFor(() => expect(bubbles()[0].textContent).toContain('提交记录'));
    fireEvent.click(bubbleButton(bubbles()[1], '移除片段'));
    await waitFor(() => expect(bubbles()).toHaveLength(1));
    // 分层预览：L0→L4 串行气泡，自动文件层虚线 + 状态徽章，数据库片段实线带序号。
    fireEvent.click(screen.getByRole('button', { name: '预览提示词' }));
    await screen.findByText(/L1 项目规则/);
    const files = [...document.querySelectorAll<HTMLElement>('[data-prompt-bubble="file"]')];
    expect(files).toHaveLength(2);
    const previewRoot = files[0].closest('ol')!.parentElement!;
    const fragments = previewRoot.querySelectorAll('[data-prompt-bubble="fragment"]');
    expect(files[0].textContent).toContain('已跳过');
    expect(files[1].className).toContain('border-dashed');
    expect(files[1].textContent).toContain('已加载');
    expect(fragments).toHaveLength(1);
    expect(fragments[0].textContent).toContain('#1');
    expect(fragments[0].textContent).toContain('已截断');
    expect(fragments[0].textContent).toContain('先读工件');
    // 回到列表后点「场景素材库」：promptLibrary 命中，模板编辑器不误命中。
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    fireEvent.click(await screen.findByRole('button', { name: '场景素材库' }));
    await waitFor(() => expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true }));
    expect(inspectEditor({ target: 'templateEditor', id: '实现者' })).toMatchObject({ matched: false });
  });
});

describe('同伴协作备注与只读草稿（阶段 P2）', () => {
  function setup(templates: TemplateListResult['templates'] = []) {
    const { client, requests } = fakeClient({
      providers: ['gateway'],
      templates,
      tools: ['read_file', 'list_dir', 'run_command'],
    });
    render(<TemplatesPage client={client} onClose={() => {}} onChanged={() => {}} />);
    return { client, requests };
  }

  it('主表单紧邻系统提示词提供备注与草稿按钮，编辑回填、去空白保存并支持清空', async () => {
    const { requests } = setup([
      { name: 'coder', provider: 'gateway', model: 'm', system_prompt: '角色', peer_notes: '易早退，派工写清验收' },
    ]);
    fireEvent.click(await screen.findByTestId('template-edit'));
    const notes = screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement;
    expect(notes.value).toBe('易早退，派工写清验收');
    // 不藏在折叠的高级设置里，且位于系统提示词之后（主表单区）。
    expect(notes.closest('details')).toBeNull();
    expect(notes.compareDocumentPosition(screen.getByTestId('template-form-system-prompt')) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy();
    const draftButton = screen.getByTestId('template-peer-notes-draft') as HTMLButtonElement;
    expect(draftButton.closest('details')).toBeNull();
    expect(draftButton.disabled).toBe(false);

    fireEvent.change(notes, { target: { value: '  改写后的备注  ' } });
    fireEvent.click(screen.getByTestId('template-form-save'));
    await waitFor(() => expect(requests.find((entry) => entry.method === 'template.save')?.params)
      .toMatchObject({ name: 'coder', peerNotes: '改写后的备注' }));

    // 清空后保存：向核心发空串，由核心移除 `peer_notes` 键。
    fireEvent.click(await screen.findByTestId('template-edit'));
    fireEvent.change(screen.getByTestId('template-form-peer-notes'), { target: { value: '   ' } });
    fireEvent.click(screen.getByTestId('template-form-save'));
    await waitFor(() => expect(requests.filter((entry) => entry.method === 'template.save').at(-1)?.params)
      .toMatchObject({ name: 'coder', peerNotes: '' }));
  });

  it('新建与派生都不继承源模板的同伴备注，草稿按钮在未保存前禁用', async () => {
    const { requests } = setup([
      { name: 'coder', provider: 'gateway', model: 'm', peer_notes: '源模板备注' },
    ]);
    fireEvent.click(await screen.findByTestId('template-add'));
    expect((screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement).value).toBe('');
    expect((screen.getByTestId('template-peer-notes-draft') as HTMLButtonElement).disabled).toBe(true);
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    fireEvent.click(screen.getByTestId('template-form-cancel'));

    fireEvent.click(await screen.findByRole('button', { name: '派生' }));
    expect((screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement).value).toBe('');
    fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: 'coder-copy' } });
    fireEvent.click(screen.getByTestId('template-form-save'));
    await waitFor(() => expect(requests.find((entry) => entry.method === 'template.derive')?.params)
      .toMatchObject({ source: 'coder', name: 'coder-copy', changes: expect.objectContaining({ peerNotes: '' }) }));
  });

  it('草稿按钮只回填并标为未保存，零样本保留已填内容且提示原因', async () => {
    const { client, requests } = setup([{ name: 'coder', provider: 'gateway', model: 'm' }]);
    const inner = client.request;
    const draftCalls: unknown[] = [];
    let draft: Record<string, unknown> = {
      templateName: 'coder', sampleSteps: 12,
      stats: { avgToolsPerStep: 4.2, correctionSteps: 2, skippedSteps: 1, failedSteps: 0 },
      draft: '近期协作 12 步，平均每步调用 4.2 次工具；派工时请一次写清验收边界与自测命令。',
      note: '草稿仅基于近期本地协作统计生成，不会自动保存；请按实际体验删改后手动保存。',
    };
    client.request = async <T,>(method: string, params?: Record<string, unknown>) => {
      if (method === 'template.peerNotes.draft') {
        draftCalls.push(params);
        return draft as T;
      }
      return inner<T>(method, params);
    };

    fireEvent.click(await screen.findByTestId('template-edit'));
    fireEvent.click(screen.getByTestId('template-peer-notes-draft'));
    const notes = await waitFor(() => {
      const field = screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement;
      expect(field.value).toBe('近期协作 12 步，平均每步调用 4.2 次工具；派工时请一次写清验收边界与自测命令。');
      return field;
    });
    expect(draftCalls).toEqual([{ templateName: 'coder' }]);
    expect(screen.getByTestId('templates-page').dataset.dirty).toBe('true');
    expect(screen.getByTestId('template-peer-notes-hint').textContent).toContain('不会自动保存');
    expect(requests.some((entry) => entry.method === 'template.save')).toBe(false);

    // 零样本：只给中性提示，不覆盖用户已填的内容，也不写盘。
    fireEvent.change(notes, { target: { value: '手写内容' } });
    draft = {
      templateName: 'coder', sampleSteps: 0,
      stats: { avgToolsPerStep: 0, correctionSteps: 0, skippedSteps: 0, failedSteps: 0 },
      draft: '',
      note: '暂无该模板的群协作历史记录，请先积累几轮真实协作后再生成草稿，或直接手动填写。',
    };
    fireEvent.click(screen.getByTestId('template-peer-notes-draft'));
    await waitFor(() => expect(screen.getByTestId('template-peer-notes-hint').textContent)
      .toContain('暂无该模板的群协作历史记录'));
    expect((screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement).value).toBe('手写内容');
    expect(requests.some((entry) => entry.method === 'template.save')).toBe(false);
  });

  it('过期草稿响应不改动新表单、提示或忙碌态，也不自动保存', async () => {
    const { client, requests } = setup([
      { name: 'coder', provider: 'gateway', model: 'm' },
      { name: 'reader', provider: 'gateway', model: 'm', peer_notes: '读者备注' },
    ]);
    const inner = client.request;
    const pending: Array<{ resolve: (value: unknown) => void; reject: (error: Error) => void }> = [];
    client.request = async <T,>(method: string, params?: Record<string, unknown>) => {
      if (method === 'template.peerNotes.draft') {
        return await new Promise<T>((resolve, reject) => {
          pending.push({ resolve: resolve as (value: unknown) => void, reject });
        });
      }
      return inner<T>(method, params);
    };
    const reply = (text: string) => ({
      templateName: 'coder', sampleSteps: 3,
      stats: { avgToolsPerStep: 2, correctionSteps: 0, skippedSteps: 0, failedSteps: 0 },
      draft: text,
      note: '草稿仅基于近期本地协作统计生成，不会自动保存。',
    });
    const notesField = () => screen.getByTestId('template-form-peer-notes') as HTMLTextAreaElement;
    const draftButton = () => screen.getByTestId('template-peer-notes-draft') as HTMLButtonElement;

    // ① 取消后打开另一份模板：A 的旧草稿不能覆盖 B，也不留提示或忙碌态。
    fireEvent.click((await screen.findAllByTestId('template-edit'))[0]);
    fireEvent.click(draftButton());
    expect(draftButton().textContent).toBe('正在生成草稿…');
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    fireEvent.click((await screen.findAllByTestId('template-edit'))[1]);
    await act(async () => { pending.shift()!.resolve(reply('A 的旧草稿')); });
    expect(notesField().value).toBe('读者备注');
    expect(screen.queryByTestId('template-peer-notes-hint')).toBeNull();
    expect(draftButton().textContent).toBe('基于协作记录生成草稿');
    expect(draftButton().disabled).toBe(false);

    // ② 派生表单不接收上一份表单的失败结果（含其错误提示）。
    fireEvent.click(draftButton());
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    fireEvent.click((await screen.findAllByRole('button', { name: '派生' }))[0]);
    await act(async () => { pending.shift()!.reject(new Error('网关超时')); });
    expect(notesField().value).toBe('');
    expect(screen.queryByTestId('template-peer-notes-hint')).toBeNull();
    expect(draftButton().disabled).toBe(true);

    // ③ 请求期间手改备注：旧草稿不得覆盖手填内容，也不留提示，忙碌态复位。
    fireEvent.click(screen.getByTestId('template-form-cancel'));
    fireEvent.click((await screen.findAllByTestId('template-edit'))[0]);
    fireEvent.click(draftButton());
    fireEvent.change(notesField(), { target: { value: '手写的内容' } });
    await act(async () => { pending.shift()!.resolve(reply('迟到的草稿')); });
    expect(notesField().value).toBe('手写的内容');
    expect(screen.queryByTestId('template-peer-notes-hint')).toBeNull();
    expect(draftButton().disabled).toBe(false);
    expect(draftButton().textContent).toBe('基于协作记录生成草稿');
    expect(requests.some((entry) => entry.method === 'template.save')).toBe(false);
  });
});

describe('纯 CLI 新建模板入口（阶段 P1）', () => {
  const toolGroups = [
    { id: 'files', label: '文件', tools: [
      { name: 'read_file', summary: '读取文本' },
      { name: 'write_file', summary: '写入文本' },
    ] },
    { id: 'time', label: '时间', tools: [{ name: 'get_current_time', summary: '当前时间' }] },
  ];
  function setup(overrides: Partial<TemplateListResult> = {}) {
    const { client, requests } = fakeClient({
      providers: ['gateway'],
      localCodex: '@local/codex',
      tools: ['read_file', 'write_file', 'get_current_time'],
      toolGroups,
      executionTargets: [
        { provider: 'gateway', recommendedTools: ['read_file'] },
        { provider: '@local/codex', recommendedTools: ['read_file', 'write_file'] },
      ],
      ...overrides,
    });
    return { client, requests };
  }

  it('workspace.show create 打开指定执行方式的新建表单并展开聚焦工具搜索，inspect 如实命中且不保存', async () => {
    const { client, requests } = setup();
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const done = vi.fn();
    const editor = { target: 'templateEditor', action: 'create', provider: '@local/codex', focus: 'toolSearch' } as const;
    const { rerender } = render(<TemplatesPage {...props} />);
    await waitFor(() => expect(requests.some((entry) => entry.method === 'template.list')).toBe(true));
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });

    rerender(<TemplatesPage {...props} editorRequest={{ editor, done }} />);
    const search = await screen.findByRole('searchbox', { name: '搜索工具名称或用途' });
    await waitFor(() => expect(document.activeElement).toBe(search));
    expect(search.closest('details')?.open).toBe(true);
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('@local/codex');
    expect(screen.getByTestId<HTMLInputElement>('template-tool-read_file').checked).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('template-tool-write_file').checked).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('template-tool-get_current_time').checked).toBe(false);
    expect(screen.getByTestId<HTMLInputElement>('template-form-name').value).toBe('');
    expect(done).toHaveBeenCalledOnce();
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toMatchObject({
      matched: true, dirty: false, focused: 'toolSearch',
    });
    expect(screen.getByTestId('templates-page').dataset.workspaceDerive).toBeUndefined();
    expect(requests.some((entry) => entry.method === 'template.save' || entry.method === 'template.derive')).toBe(false);
  });

  it('指定不可用的 provider 绝不静默回退到 providers[0]，inspect 保持未命中', async () => {
    const { client, requests } = setup({ localCodex: undefined });
    const done = vi.fn();
    const editor = { target: 'templateEditor', action: 'create', provider: '@local/codex' } as const;
    render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} editorRequest={{ editor, done }} />);
    await waitFor(() => expect(done).toHaveBeenCalled());
    expect(screen.queryByTestId('template-form-name')).toBeNull();
    expect(screen.queryByTestId('template-form-provider')).toBeNull();
    expect(screen.getByTestId('templates-page').dataset.workspaceEditor).toBeUndefined();
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });
    expect(screen.queryByTestId('template-form-save')).toBeNull();
    expect(requests.some((entry) => entry.method === 'template.save')).toBe(false);
  });

  it('省略 provider 时取 providers[0] 并按其推荐工具勾选', async () => {
    const { client } = setup();
    const done = vi.fn();
    const editor = { target: 'templateEditor', action: 'create', focus: 'name' } as const;
    render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} editorRequest={{ editor, done }} />);
    const name = await screen.findByTestId('template-form-name');
    await waitFor(() => expect(document.activeElement).toBe(name));
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('gateway');
    expect(screen.getByTestId<HTMLInputElement>('template-tool-read_file').checked).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('template-tool-write_file').checked).toBe(false);
    expect(done).toHaveBeenCalledOnce();
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toMatchObject({
      matched: true, dirty: false, focused: 'name',
    });
  });

  it('未保存的脏草稿不被覆盖：同一新建表单只聚焦，换 provider 也不改写原稿', async () => {
    const { client } = setup();
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const { rerender } = render(<TemplatesPage {...props} />);
    fireEvent.click(await screen.findByTestId('template-add'));
    fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: '手写草稿' } });
    expect(screen.getByTestId('templates-page').dataset.dirty).toBe('true');

    const done = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create', focus: 'name' }, done }} />);
    await waitFor(() => expect(done).toHaveBeenCalledOnce());
    expect(screen.getByTestId<HTMLInputElement>('template-form-name').value).toBe('手写草稿');
    expect(document.activeElement).toBe(screen.getByTestId('template-form-name'));
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('gateway');
    expect(screen.getByTestId('templates-page').dataset.dirty).toBe('true');

    const done2 = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create', provider: '@local/codex', focus: 'name' }, done: done2 }} />);
    await waitFor(() => expect(done2).toHaveBeenCalledOnce());
    expect(screen.getByTestId<HTMLInputElement>('template-form-name').value).toBe('手写草稿');
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('gateway');
    expect(screen.getByTestId('templates-page').dataset.dirty).toBe('true');
  });

  it('派生表单不被 inspect(action=create) 误匹配，干净的派生/已有模板表单可被安全重置为新建表单', async () => {
    const { client, requests } = setup({
      templates: [{ name: '实现者', provider: 'gateway', model: 'm', tools: ['read_file'] }],
    });
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const { rerender } = render(<TemplatesPage {...props} />);
    fireEvent.click(await screen.findByRole('button', { name: '派生' }));
    expect(screen.getByTestId('templates-page').dataset.workspaceDerive).toBe('true');
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });

    const done = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create', provider: '@local/codex' }, done }} />);
    await waitFor(() => expect(done).toHaveBeenCalledOnce());
    await waitFor(() => expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toMatchObject({ matched: true, dirty: false }));
    expect(screen.getByTestId('templates-page').dataset.workspaceDerive).toBeUndefined();
    expect(screen.getByTestId('templates-page').dataset.workspaceId).toBeUndefined();
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('@local/codex');
    expect(screen.getByTestId<HTMLInputElement>('template-tool-read_file').checked).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('template-tool-write_file').checked).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('template-form-name').value).toBe('');
    expect(requests.some((entry) => entry.method === 'template.derive' || entry.method === 'template.save')).toBe(false);
  });

  it('已有模板的脏草稿不被新建入口覆盖', async () => {
    const { client } = setup({
      templates: [{ name: '实现者', provider: 'gateway', model: 'm', tools: ['read_file'] }],
    });
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const { rerender } = render(<TemplatesPage {...props} />);
    fireEvent.click(await screen.findByTestId('template-edit'));
    fireEvent.change(screen.getByTestId('template-form-system-prompt'), { target: { value: '未保存提示词' } });
    const done = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create', provider: '@local/codex' }, done }} />);
    await waitFor(() => expect(done).toHaveBeenCalledOnce());
    expect(screen.getByTestId<HTMLTextAreaElement>('template-form-system-prompt').value).toBe('未保存提示词');
    expect(screen.getByTestId('templates-page').dataset.workspaceId).toBe('实现者');
    expect(screen.getByTestId('templates-page').dataset.dirty).toBe('true');
    expect(screen.getByTestId<HTMLSelectElement>('template-form-provider').value).toBe('gateway');
  });

  it('场景素材库打开时新建入口先关素材库再打开干净新建表单', async () => {
    const { client } = setup();
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const { rerender } = render(<TemplatesPage {...props} />);
    fireEvent.click(await screen.findByRole('button', { name: '场景素材库' }));
    await waitFor(() => expect(screen.queryByTestId('templates-page')).toBeNull());
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: false, pending: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(true);

    const done = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create', focus: 'name' }, done }} />);
    const name = await screen.findByTestId('template-form-name');
    await waitFor(() => expect(document.activeElement).toBe(name));
    expect(done).toHaveBeenCalledOnce();
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toMatchObject({
      matched: true, dirty: false, focused: 'name',
    });
  });

  it('素材库有新场景名、素材正文或进行中操作时新建入口不关闭也不卸载素材库', async () => {
    const { client } = setup();
    const inner = client.request;
    let pendingCreate = false;
    client.request = async <T,>(method: string, params?: Record<string, unknown>) => {
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] } as T;
      if (method === 'prompt.search') return { items: [] } as T;
      if (method === 'scene.create' && pendingCreate) return await new Promise<T>(() => {});
      return inner<T>(method, params);
    };
    const props = { client, onClose: vi.fn(), onChanged: vi.fn() };
    const { rerender } = render(<TemplatesPage {...props} />);
    fireEvent.click(await screen.findByRole('button', { name: '场景素材库' }));
    const sceneName = await screen.findByLabelText<HTMLInputElement>('新场景名称');
    const library = () => screen.getByRole('heading', { name: '场景素材库' });

    // ① 未保存的新场景名。
    fireEvent.change(sceneName, { target: { value: '未保存场景' } });
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: true });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    const done1 = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create' }, done: done1 }} />);
    await waitFor(() => expect(done1).toHaveBeenCalledOnce());
    expect(library()).toBeTruthy();
    expect(screen.getByLabelText<HTMLInputElement>('新场景名称').value).toBe('未保存场景');
    expect(screen.queryByTestId('template-form-name')).toBeNull();

    // ② 未保存的素材正文。
    fireEvent.change(sceneName, { target: { value: '' } });
    const addMaterial = await screen.findByRole('button', { name: '新建素材' });
    fireEvent.click(addMaterial);
    const body = screen.getByLabelText<HTMLTextAreaElement>('Markdown 正文');
    fireEvent.change(body, { target: { value: '未保存正文' } });
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: true });
    const done2 = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create' }, done: done2 }} />);
    await waitFor(() => expect(done2).toHaveBeenCalledOnce());
    expect(library()).toBeTruthy();
    expect(screen.getByLabelText<HTMLTextAreaElement>('Markdown 正文').value).toBe('未保存正文');
    expect(screen.queryByTestId('template-form-name')).toBeNull();

    // ③ 进行中操作（scene.create 未返回）。
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: false, pending: false });
    pendingCreate = true;
    fireEvent.change(screen.getByLabelText('新场景名称'), { target: { value: '进行中场景' } });
    fireEvent.click(screen.getByRole('button', { name: '创建场景' }));
    await waitFor(() => expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, pending: true }));
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    const done3 = vi.fn();
    rerender(<TemplatesPage {...props} editorRequest={{ editor: { target: 'templateEditor', action: 'create' }, done: done3 }} />);
    await waitFor(() => expect(done3).toHaveBeenCalledOnce());
    expect(library()).toBeTruthy();
    expect(screen.queryByTestId('template-form-name')).toBeNull();
  });

  it('建群等流程内嵌的新建模板不算独立 create 目标且阻断外部导航', async () => {
    const { client } = setup();
    render(<TemplatesPage client={client} onClose={vi.fn()} onChanged={vi.fn()} onCreated={vi.fn()} />);
    await screen.findByTestId('template-form-name');
    const root = screen.getByTestId('templates-page');
    expect(root.dataset.workspaceNested).toBe('true');
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'templateEditor', id: 'general' })).toBe(false);
  });
});
