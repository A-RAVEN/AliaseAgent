// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { inspectEditor, canShowEditor } from '../workspaceEditor';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CoreClient, PromptComposition, RolePreset } from '../protocol';
import { PromptLibrary, PromptPreview, CompositionEditor, ConfiguredCreation, InstancePromptFields, SavedPrompt, coordinatorPresetOverrides } from './PromptLibrary';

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
  it('新增模板返回原成员位置，目录未刷新时只提示刷新，保留其余草稿', async () => {
    const request=vi.fn(async (method:string) => {
      if (method==='config.get') return {providers:{p:{kind:'codex'}}};
      if (method==='template.list') return {templates:[template],tools:[],providers:['p']};
      return {};
    });
    const props={client:{request} as unknown as CoreClient,onClose:vi.fn(),onCreate:vi.fn(),onTemplatesChanged:vi.fn()};
    const {rerender}=render(<ConfiguredCreation templates={[template]} {...props}/>);
    fireEvent.change(screen.getByLabelText('本次共用说明'),{target:{value:'保留这条公告'}});
    fireEvent.click(screen.getByText('＋ general'));
    fireEvent.click(screen.getAllByText('新增模板')[1]);
    fireEvent.change(await screen.findByTestId('template-form-name'), {target:{value:'同伴'}});
    fireEvent.click(screen.getByTestId('template-form-save'));
    fireEvent.click(await screen.findByText('刷新模板'));
    expect(props.onTemplatesChanged).toHaveBeenCalledTimes(2);
    rerender(<ConfiguredCreation templates={[template,{...template,name:'同伴'}]} {...props}/>);
    expect((screen.getByLabelText('成员模板') as HTMLSelectElement).value).toBe('同伴');
    expect((screen.getByLabelText('本次共用说明') as HTMLTextAreaElement).value).toBe('保留这条公告');
    fireEvent.click(screen.getByText('取消'));
    expect(props.onCreate).not.toHaveBeenCalled();
    expect(request.mock.calls.filter(([method])=>method==='template.save')).toHaveLength(1);
    expect(request.mock.calls.some(([method])=>method==='template.delete')).toBe(false);
  });

  it('角色卡可从正文建议摘要、选择能力并添加标签',async () => {
    const request=vi.fn(async (method:string,params?:Record<string,unknown>)=>{
      if (method==='template.list') return {tools:['read_file']};
      if (method==='scene.list') return {scenes:[{id:'dev',name:'开发'}]};
      if (method==='prompt.search') return {items:[]};
      return {item:{...first,...params}};
    });
    render(<PromptLibrary client={{request} as unknown as CoreClient} onClose={vi.fn()}/>);
    await screen.findByText('开发');
    fireEvent.change(screen.getByRole('combobox',{name:'场景'}),{target:{value:'dev'}});
    fireEvent.click(screen.getByText('新建素材'));
    fireEvent.change(screen.getByLabelText('名称'),{target:{value:'评审'}});
    fireEvent.change(screen.getByLabelText('Markdown 正文'),{target:{value:'核对变更。保留上下文'}});
    fireEvent.click(await screen.findByLabelText('read_file'));
    fireEvent.change(screen.getByLabelText('标签'),{target:{value:'新标签'}});
    fireEvent.click(screen.getByText('保存素材'));
    await waitFor(()=>expect(request).toHaveBeenCalledWith('prompt.save',expect.objectContaining({
      name:'评审',summary:'核对变更',capabilities:['read_file'],tags:['新标签']
    })));
  });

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

  it('工作区对滚动区裁切的字段报告不可见，传统导航也不能丢弃编辑', () => {
    const {client}=mockClient();
    const editor = {target:'groupCreate',focus:'ownerName'} as const;
    render(<ConfiguredCreation client={client} templates={[template]} onClose={vi.fn()} onCreate={vi.fn()}
      editorRequest={{editor,done:vi.fn()}} />);
    const input = screen.getByLabelText('显示名');
    const scroll = input.closest('fieldset')!;
    scroll.style.overflowY='auto';
    vi.spyOn(input,'getBoundingClientRect').mockReturnValue(new DOMRect(20,100,140,44));
    const clip = vi.spyOn(scroll,'getBoundingClientRect').mockReturnValue(new DOMRect(0,20,240,90));
    expect(inspectEditor(editor)).toMatchObject({focused:'ownerName',fieldVisible:false});
    clip.mockReturnValue(new DOMRect(0,20,240,180));
    expect(inspectEditor(editor)).toMatchObject({fieldVisible:true});
    fireEvent.change(input,{target:{value:'修改'}});
    expect(canShowEditor()).toBe(false);
    expect(canShowEditor(editor)).toBe(true);
  });

  it('工作区定位建群说明，读回成员数，不泄露正文或覆盖草稿', () => {
    const {client}=mockClient();
    const editor = {target:'groupCreate', focus:'commonNotes'} as const;
    const create = vi.fn(async () => true);
    render(<ConfiguredCreation client={client} templates={[template]} onClose={vi.fn()} onCreate={create}
      editorRequest={{editor, done:vi.fn()}} />);
    const input = screen.getByLabelText('本次共用说明');
    expect(input.closest('details')?.open).toBe(true);
    expect(document.activeElement).toBe(input);
    expect(inspectEditor(editor)).toMatchObject({matched:true, focused:'commonNotes', dirty:false, members:1});
    fireEvent.change(input,{target:{value:'未发布'}});
    fireEvent.click(screen.getByText('＋ general'));
    expect(inspectEditor(editor)).toMatchObject({dirty:true, members:2});
    expect(JSON.stringify(inspectEditor(editor))).not.toContain('未发布');
    expect(canShowEditor({target:'templateEditor',id:'general'})).toBe(false);
    expect(create).not.toHaveBeenCalled();
  });

  it('选好同伴并填写说明后取消，不发建群请求', () => {
    const { client, request } = mockClient();
    const create = vi.fn(async () => true);
    const close = vi.fn();
    render(<ConfiguredCreation client={client} templates={[template]} onClose={close} onCreate={create} />);
    fireEvent.click(screen.getByText('＋ general'));
    fireEvent.change(screen.getByLabelText('本次共用说明'), { target: { value: '仅草稿' } });
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(close).toHaveBeenCalledOnce();
    expect(create).not.toHaveBeenCalled();
    expect(request.mock.calls.some(([method]) => method === 'group.create')).toBe(false);
  });

  it('换根不携带未决请求，回到原根可以按原 ID 查询', async () => {
    const {client}=mockClient();
    const create=vi.fn().mockRejectedValueOnce(new Error('lost')).mockResolvedValue(true);
    const pane=(scope:string)=><ConfiguredCreation key={scope} scope={scope} client={client} templates={[template]} onCreate={create} onClose={vi.fn()}/>;
    const {rerender}=render(pane('root-a'));
    fireEvent.click(screen.getByText('和 general 开聊'));
    await screen.findByText('核对建群结果');
    rerender(pane('root-b'));
    expect(screen.queryByText('核对建群结果')).toBeNull();
    rerender(pane('root-a'));
    fireEvent.click(screen.getByText('核对建群结果'));
    await waitFor(()=>expect(create.mock.calls[1]).toEqual([...create.mock.calls[0],true]));
  });

  it.each(['group_deleted','request_conflict'])('明确回执 %s 可以退出并重新建群',async reason=>{
    const {client}=mockClient();
    const create=vi.fn().mockRejectedValueOnce(new Error('offline')).mockRejectedValueOnce(new Error(reason));
    const show=()=>render(<ConfiguredCreation scope={'resolved-'+reason} client={client} templates={[template]} onCreate={create} onClose={vi.fn()}/>);
    const first=show();
    fireEvent.click(screen.getByText('和 general 开聊'));
    fireEvent.click(await screen.findByText('核对建群结果'));
    await screen.findByText(reason);
    first.unmount();
    show();
    expect(screen.queryByText('核对建群结果')).toBeNull();
    expect(screen.getByText('和 general 开聊')).toBeTruthy();
  });

  it('断线期间禁止提交，核对未写入后手动复用原请求',async () => {
    const {client}=mockClient();
    const create=vi.fn().mockRejectedValueOnce(new Error('连接断开')).mockResolvedValueOnce(false).mockResolvedValue(true);
    const close=vi.fn();
    const pane=(ready:boolean)=><ConfiguredCreation client={client} templates={[template]} onCreate={create} onClose={close} canSubmit={ready}/>;
    const {rerender}=render(pane(false));
    fireEvent.click(screen.getByText('等待电脑确认建群能力'));
    expect(create).not.toHaveBeenCalled();
    rerender(pane(true));
    fireEvent.click(screen.getByText('和 general 开聊'));
    fireEvent.click(await screen.findByText('核对建群结果'));
    const retry=await screen.findByText('重试建群');
    expect(create.mock.calls).toHaveLength(2);
    expect(create.mock.calls[1]).toEqual([...create.mock.calls[0],true]);
    fireEvent.click(retry);
    await waitFor(()=>expect(close).toHaveBeenCalledOnce());
    expect(create.mock.calls[2]).toEqual(create.mock.calls[0]);
  });

  it('同模板两人免输入建群，回执未知仅核对原请求',async () => {
    const {client}=mockClient();
    const create=vi.fn(async () => true).mockRejectedValueOnce(new Error('连接断开'));
    const close=vi.fn();
    render(<ConfiguredCreation client={client} templates={[template]} onCreate={create} onClose={close}/>);
    fireEvent.click(screen.getByText('＋ general'));
    fireEvent.click(screen.getByText('创建群聊 · 2 人'));
    fireEvent.click(await screen.findByText('核对建群结果'));
    await waitFor(()=>expect(close).toHaveBeenCalledOnce());
    expect(create.mock.calls[1]).toEqual([...create.mock.calls[0],true]);
    expect(create).toHaveBeenCalledWith('group',expect.objectContaining({
      owner:{name:'general',templateName:'general'},members:[{name:'general2',templateName:'general'}]
    }));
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
    fireEvent.click(screen.getByRole('button', { name: '和 general 开聊' }));
    await waitFor(() => expect(close).toHaveBeenCalledOnce());
    expect(create).toHaveBeenCalledExactlyOnceWith('group', {
      clientRequestId: expect.any(String), commonNotes: '公开规则', owner: {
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

  it('素材库以响应式卡片网格展示角色卡与片段，并保留查看按钮', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'template.list') return { tools: [] };
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] };
      if (method === 'prompt.search') return { items: [
        { ...first, kind: 'role', name: '审查员', summary: '把关变更', tags: ['审查', '交付'] },
        second,
      ] };
      return { item: first };
    });
    render(<PromptLibrary client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    fireEvent.change(await screen.findByRole('combobox', { name: '场景' }), { target: { value: 'dev' } });
    const cards = await screen.findAllByRole('article');
    expect(cards).toHaveLength(2);
    expect(cards[0].className).toContain('rounded-panel');
    expect(cards[0].className).toContain('p-3');
    expect(cards[0].className).toContain('hover:bg-surface-2');
    // 只读标签胶囊一律 <span>，不做成按钮（手机宽 44px 触控规则会挤压）。
    expect(within(cards[0]).getByText('角色卡').tagName).toBe('SPAN');
    expect(within(cards[0]).getByText('v2').tagName).toBe('SPAN');
    expect(within(cards[0]).getByText('审查').tagName).toBe('SPAN');
    expect(within(cards[1]).getByText('片段').tagName).toBe('SPAN');
    expect(within(cards[1]).getByRole('button', { name: '查看' })).toBeTruthy();
  });

  it('组合区用序号气泡框拼装片段，可调序与移除', async () => {
    const { client } = mockClient();
    function Editor() {
      const [value, setValue] = useState<PromptComposition | null>({ sceneId: 'dev', fragments: [
        { id: first.id, revision: 2 }, { id: second.id, revision: 1 }] });
      return <><CompositionEditor client={client} value={value} onChange={setValue} />
        <output data-testid="draft">{JSON.stringify(value)}</output></>;
    }
    const { container } = render(<Editor />);
    await screen.findByRole('option', { name: '开发' });
    const bubbles = container.querySelectorAll('[data-prompt-bubble="fragment"]');
    expect(bubbles).toHaveLength(2);
    expect(bubbles[0].textContent).toContain('#1');
    expect(bubbles[1].textContent).toContain('#2');
    fireEvent.click(within(screen.getAllByRole('listitem')[1] as HTMLElement).getByText('上移'));
    expect(JSON.parse(screen.getByTestId('draft').textContent!)).toEqual({
      sceneId: 'dev', fragments: [{ id: second.id, revision: 1 }, { id: first.id, revision: 2 }],
    });
    fireEvent.click(within(screen.getAllByRole('listitem')[0] as HTMLElement).getByText('移除片段'));
    expect(JSON.parse(screen.getByTestId('draft').textContent!)).toEqual({
      sceneId: 'dev', fragments: [{ id: first.id, revision: 2 }],
    });
  });

  it('分层预览按 L0→L4 串行气泡流渲染，文件层虚线带状态徽章', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'prompt.preview') return {
        rendered: '完整正文',
        segments: [],
        promptLayersHash: 'h'.repeat(64),
        layers: [
          { layer: 'L0', source: 'global_file', status: 'skipped', reason: 'not_found', path: 'AGENTS.md', sha256: 'a'.repeat(64), tokens: 0, chars: 0 },
          { layer: 'L1', source: 'workspace_file', status: 'loaded', path: 'AGENTS.md', sha256: 'b'.repeat(64), tokens: 12, chars: 40, text: '[项目规则 · AGENTS.md]\n规则正文' },
          { layer: 'L2', source: 'group_fragment', status: 'truncated', reason: 'window_budget_exceeded', sceneId: 'dev', id: 'first', revision: 2, name: '先读工件', sha256: 'c'.repeat(64), tokens: 8, chars: 30, text: '[群共享片段 · 先读工件 v2]\n片段正文' },
        ],
      };
      return {};
    });
    render(<PromptPreview client={{ request } as unknown as CoreClient} draft={{ systemPrompt: '模板' }} />);
    fireEvent.click(screen.getByRole('button', { name: '预览提示词' }));
    await screen.findByText(/L1 项目规则/);
    const files = document.querySelectorAll('[data-prompt-bubble="file"]');
    const fragments = document.querySelectorAll('[data-prompt-bubble="fragment"]');
    expect(files).toHaveLength(2);
    expect(files[1].className).toContain('border-dashed');
    expect(files[1].textContent).toContain('已加载');
    expect(files[0].textContent).toContain('已跳过');
    expect(fragments).toHaveLength(1);
    expect(fragments[0].textContent).toContain('#1');
    expect(fragments[0].textContent).toContain('已截断');
    expect(screen.getByText('完整组装正文')).toBeTruthy();
  });

  it('建群向导的群共享片段与工作区规则默认在折叠区，并计入未保存状态', async () => {
    const { client, request } = mockClient();
    const create = vi.fn(async () => true);
    render(<ConfiguredCreation client={client} templates={[template]} onCreate={create} onClose={vi.fn()} />);
    const details = screen.getByText(/群共享片段与工作区规则/).closest('details') as HTMLDetailsElement;
    expect(details.open).toBe(false);
    // 折叠时不提前发 scene.list / prompt.search。
    expect(request.mock.calls.some(([method]) => method === 'scene.list')).toBe(false);
    const ruleToggle = screen.getByLabelText('自动加载工作区规则（AGENTS.md / CLAUDE.md）') as HTMLInputElement;
    fireEvent.click(ruleToggle);
    expect(ruleToggle.checked).toBe(false);
    expect(document.querySelector('[data-workspace-editor="groupCreate"]')?.getAttribute('data-dirty')).toBe('true');
    fireEvent.click(screen.getByRole('button', { name: '和 general 开聊' }));
    await waitFor(() => expect(create).toHaveBeenCalledWith('group', expect.objectContaining({
      loadWorkspaceInstructions: false,
    })));
  });

  it('素材库根节点可被 workspace.inspect 命中（无必填 id）', async () => {
    const { client } = mockClient();
    render(<PromptLibrary client={client} onClose={vi.fn()} />);
    await screen.findByText('开发');
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true });
    // 素材库在前台时，模板编辑器不会被误判为命中。
    expect(inspectEditor({ target: 'templateEditor', id: 'general' })).toMatchObject({ matched: false });
  });

  it('输入标签后取消草稿清掉残留输入，素材库恢复可被新建模板与建群导航', async () => {
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method === 'template.list') return { tools: [] };
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] };
      if (method === 'prompt.search') return { items: params?.sceneId === 'dev' ? [first] : [] };
      if (method === 'prompt.read') return { item: { ...first, revision: params?.revision } };
      return {};
    });
    render(<PromptLibrary client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: '新建素材' }));
    fireEvent.change(screen.getByLabelText('标签'), { target: { value: '未添加的标签' } });
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: true, pending: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'groupCreate' })).toBe(false);

    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    await waitFor(() => expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: false, pending: false }));
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(true);
    expect(canShowEditor({ target: 'groupCreate' })).toBe(true);
    expect(screen.queryByLabelText('标签')).toBeNull();

    // 草稿被其他素材替换时同样清掉标签输入。
    fireEvent.click(screen.getByRole('button', { name: '新建素材' }));
    fireEvent.change(screen.getByLabelText('标签'), { target: { value: '替换前标签' } });
    fireEvent.click((await screen.findAllByRole('button', { name: '查看' }))[0]);
    await waitFor(() => expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ dirty: false, pending: false }));
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(true);
    fireEvent.click(await screen.findByRole('button', { name: '修订' }));
    expect(screen.getByLabelText<HTMLInputElement>('标签').value).toBe('');
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ dirty: false, pending: false });
  });

  it('输入标签后直接保存素材：标签随保存提交，保存成功后恢复可被新建模板与建群导航', async () => {
    const saved = { ...first, id: 'saved', revision: 1, name: '带标签', body: '正文', tags: ['直接保存标签'] };
    const request = vi.fn(async (method: string, params?: Record<string, unknown>) => {
      if (method === 'template.list') return { tools: [] };
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] };
      if (method === 'prompt.search') return { items: [] };
      if (method === 'prompt.save') return { item: saved };
      if (method === 'prompt.read') return { item: { ...saved, revision: params?.revision } };
      return {};
    });
    render(<PromptLibrary client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: '新建素材' }));
    fireEvent.change(screen.getByLabelText('名称'), { target: { value: '带标签' } });
    fireEvent.change(screen.getByLabelText('Markdown 正文'), { target: { value: '正文' } });
    fireEvent.change(screen.getByLabelText('标签'), { target: { value: '直接保存标签' } });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'groupCreate' })).toBe(false);

    fireEvent.click(screen.getByRole('button', { name: '保存素材' }));
    await waitFor(() => expect(request).toHaveBeenCalledWith('prompt.save', expect.objectContaining({
      name: '带标签', body: '正文', tags: ['直接保存标签'],
    })));
    await waitFor(() => expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: false, pending: false }));
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(true);
    expect(canShowEditor({ target: 'groupCreate' })).toBe(true);
    fireEvent.click(await screen.findByRole('button', { name: '修订' }));
    expect(screen.getByLabelText<HTMLInputElement>('标签').value).toBe('');
  });

  it('保存素材失败时保留正文与标签并继续阻止离开', async () => {
    const request = vi.fn(async (method: string) => {
      if (method === 'template.list') return { tools: [] };
      if (method === 'scene.list') return { scenes: [{ id: 'dev', name: '开发' }] };
      if (method === 'prompt.search') return { items: [] };
      if (method === 'prompt.save') throw new Error('磁盘已满');
      return {};
    });
    render(<PromptLibrary client={{ request } as unknown as CoreClient} onClose={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: '新建素材' }));
    fireEvent.change(screen.getByLabelText('名称'), { target: { value: '待保存' } });
    fireEvent.change(screen.getByLabelText('Markdown 正文'), { target: { value: '保留正文' } });
    fireEvent.change(screen.getByLabelText('标签'), { target: { value: '保留标签' } });
    fireEvent.click(screen.getByRole('button', { name: '保存素材' }));
    await screen.findByText('磁盘已满');
    expect(screen.getByLabelText<HTMLTextAreaElement>('Markdown 正文').value).toBe('保留正文');
    expect(screen.getByLabelText<HTMLInputElement>('标签').value).toBe('保留标签');
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: true, pending: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'groupCreate' })).toBe(false);
  });
});

describe('ConfiguredCreation 统筹群快捷建群', () => {
  const coordinatorTemplate = {
    name: 'general',
    system_prompt: '',
    tools: [
      'read_file', 'write_file', 'list_dir', 'grep_file',
      'group_create_child', 'group_workspace_status', 'group_workspace_merge', 'run_command',
    ],
  };
  const presets: RolePreset[] = [
    {
      name: 'coordinator-owner',
      label: '统筹群主',
      systemPrompt: '统筹群主提示词',
      tools: ['read_file', 'list_dir', 'grep_file', 'group_create_child', 'group_workspace_status',
        'group_workspace_merge', 'group_workspace_reclaim', 'job_output'],
    },
    {
      name: 'coordinator-planner',
      label: '规划与工件员',
      systemPrompt: '  规划员提示词  ',
      tools: ['read_file', 'write_file', 'list_dir'],
      writablePaths: ['openspec/**', 'Docs/**'],
    },
    {
      name: 'coordinator-reviewer',
      label: '统筹审查员',
      systemPrompt: '审查员提示词',
      tools: ['read_file', 'group_workspace_status', 'job_list'],
    },
    { name: 'dev-coder', label: '开发编码员', systemPrompt: '开发提示词', tools: ['read_file', 'write_file'] },
  ];
  const listDirs = vi.fn(async (path: string | null) => ({
    path: path ?? 'C:\\repo',
    parent: null,
    directories: [{ name: 'repo', path: 'C:\\repo' }],
    exists: true,
    isDirectory: true,
  }));

  it('仅桌面渲染默认关闭的统筹群开关，移动端不渲染统筹群建群控件', () => {
    const { client } = mockClient();
    const desktop = render(<ConfiguredCreation client={client} templates={[coordinatorTemplate]}
      rolePresets={presets} listWorkspaceDirs={listDirs} onCreate={vi.fn()} onClose={vi.fn()} />);
    const toggle = screen.getByLabelText<HTMLInputElement>('开启统筹群模式（多子群并行）');
    expect(toggle.checked).toBe(false);
    expect(screen.queryByTestId('coordinator-workspace-pick')).toBeNull();
    expect(screen.queryByLabelText('统筹角色预设')).toBeNull();
    desktop.unmount();

    render(<ConfiguredCreation client={client} templates={[coordinatorTemplate]} remote
      rolePresets={presets} listWorkspaceDirs={listDirs} onCreate={vi.fn()} onClose={vi.fn()} />);
    expect(screen.queryByLabelText('开启统筹群模式（多子群并行）')).toBeNull();
    expect(screen.queryByTestId('coordinator-mode-toggle')).toBeNull();
    expect(screen.queryByLabelText('统筹角色预设')).toBeNull();
    expect(screen.queryByText(/统筹群/)).toBeNull();
  });

  it('勾选后经 FolderPickerDialog 选择工作区并按预设交集组装 overrides 提交', async () => {
    listDirs.mockClear();
    const { client } = mockClient();
    const create = vi.fn(async () => true);
    const close = vi.fn();
    render(<ConfiguredCreation client={client} templates={[coordinatorTemplate]} rolePresets={presets}
      listWorkspaceDirs={listDirs} onCreate={create} onClose={close} />);
    fireEvent.click(screen.getByLabelText('开启统筹群模式（多子群并行）'));
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '和 general 开聊' }).disabled).toBe(true);
    expect(screen.getByText('请先选择工作区目录后再提交。')).toBeTruthy();

    fireEvent.click(screen.getByTestId('coordinator-workspace-pick'));
    expect(await screen.findByTestId('folder-picker')).toBeTruthy();
    await waitFor(() => expect(listDirs).toHaveBeenCalledWith(null));
    fireEvent.click(await screen.findByTestId('folder-picker-confirm'));
    await waitFor(() => expect(screen.queryByTestId('folder-picker')).toBeNull());
    expect(screen.getByTestId('coordinator-workspace-path').textContent).toBe('C:\\repo');
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '和 general 开聊' }).disabled).toBe(false);

    fireEvent.click(screen.getByText('＋ general'));
    const [ownerPreset, memberPreset] = screen.getAllByLabelText<HTMLSelectElement>('统筹角色预设');
    expect(Array.from(ownerPreset.options).map((option) => option.value)).toEqual([
      '', 'coordinator-owner', 'coordinator-planner', 'coordinator-reviewer',
    ]);
    expect(Array.from(ownerPreset.options).map((option) => option.textContent)).toEqual([
      '无预设',
      '统筹群主（coordinator-owner）',
      '规划与工件员（coordinator-planner）',
      '统筹审查员（coordinator-reviewer）',
    ]);
    fireEvent.change(ownerPreset, { target: { value: 'coordinator-owner' } });
    fireEvent.change(memberPreset, { target: { value: 'coordinator-planner' } });
    fireEvent.click(screen.getByRole('button', { name: '创建群聊 · 2 人' }));

    await waitFor(() => expect(close).toHaveBeenCalledOnce());
    expect(create).toHaveBeenCalledExactlyOnceWith('group', expect.objectContaining({
      workspaceIsolationEnabled: true,
      workspace: 'C:\\repo',
      owner: {
        name: 'general',
        templateName: 'general',
        overrides: {
          toolsSubset: [
            'read_file', 'list_dir', 'grep_file', 'group_create_child',
            'group_workspace_status', 'group_workspace_merge',
          ],
          systemPromptAppend: '统筹群主提示词',
        },
      },
      members: [{
        name: 'general2',
        templateName: 'general',
        overrides: {
          toolsSubset: ['read_file', 'write_file', 'list_dir'],
          systemPromptAppend: '规划员提示词',
          writablePaths: ['openspec/**', 'Docs/**'],
        },
      }],
    }));
  });

  it('预设组装仅收紧不越权：手选子集可继续收窄，实例追加说明接在预设提示词后', () => {
    const owner = coordinatorPresetOverrides(
      { name: 'coordinator-owner', systemPrompt: ' 预设提示词 ', tools: ['read_file', 'group_create_child', 'run_command'] },
      ['read_file', 'group_create_child', 'write_file'],
      ['read_file', 'write_file'],
      ' 实例补充 ',
    );
    expect(owner).toEqual({
      toolsSubset: ['read_file'],
      systemPromptAppend: '预设提示词\n\n实例补充',
    });
    expect('writablePaths' in owner).toBe(false);

    const planner = coordinatorPresetOverrides(
      { name: 'coordinator-planner', tools: ['read_file'], writablePaths: [] },
      ['read_file'],
      undefined,
    );
    expect(planner).toEqual({ toolsSubset: ['read_file'], writablePaths: [] });
  });
});
