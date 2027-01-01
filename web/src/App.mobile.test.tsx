// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
  document.querySelector('meta[name="aliasagent-mobile-access"]')?.remove();
  delete document.documentElement.dataset.aliasagentMobile;
});

it('手机仅在本代身份核验后展示内容，迟到应答、临时拒绝、旧核心和换根都不能提交原稿', async () => {
  const meta=document.createElement('meta');
  meta.name='aliasagent-mobile-access';
  document.head.appendChild(meta);
  vi.stubEnv('VITE_RECONNECT_BASE_MS','25');
  const replies = [204, 403, 204, 204, 204];
  const fetch = vi.fn(async () => new Response(null, {status:replies.shift() ?? 204}));
  vi.stubGlobal('fetch',fetch);
  const methods:string[]=[];
  const sockets:Socket[]=[];
  const responses:Record<string,unknown>={
    'template.list':{templates:[{name:'general',provider:'gateway',system_prompt:'',tools:[]}],
      tools:[],providers:['gateway'],defaultTools:[],thinkingEfforts:[]},
    'session.list':{sessions:[]},
    'config.get':{missing:false,providers:{gateway:{models:[]}}},
  };
  class Socket {
    readyState=1;
    onopen?:()=>void;
    onclose?:()=>void;
    onmessage?:(ev:{data:string})=>void;
    identity?: (root:string, capable:boolean)=>void;
    constructor(){sockets.push(this);queueMicrotask(()=>this.onopen?.());}
    close(){this.readyState=3;this.onclose?.();}
    send(raw:string){
      const {id,method}=JSON.parse(raw);
      methods.push(method);
      const reply=(result:unknown)=>this.onmessage?.({data:JSON.stringify({jsonrpc:'2.0',id,result})});
      if(method==='core.ping'){
        this.identity=(dataRoot,capable)=>reply({profile:'test',dataRoot,atomicGroupCreate:capable,groupCreateStatus:capable});
      } else queueMicrotask(()=>reply(responses[method]??{}));
    }
  }
  vi.stubGlobal('WebSocket',Socket);
  const {default:App}=await import('./App');
  render(<App/>);
  const status=()=>document.documentElement.dataset.aliasagentMobile;
  const pending=async(i:number)=>waitFor(()=>expect(sockets[i]?.identity).toBeDefined(),{timeout:3500});
  const open=async(i:number,root:string,capable:boolean)=>{
    await act(async()=>sockets[i].identity!(root,capable));
    await waitFor(()=>expect(status()).toBe('ready'));
  };
  await pending(0);
  await open(0,'A',true);
  fireEvent.click(screen.getByTestId('session-create'));
  const field=await screen.findByLabelText('本次共用说明');
  // 配对移动端不渲染统筹群建群写控件。
  expect(screen.queryByLabelText('开启统筹群模式（多子群并行）')).toBeNull();
  expect(screen.queryByTestId('coordinator-mode-toggle')).toBeNull();
  fireEvent.change(field,{target:{value:'只给 A'}});
  act(()=>sockets[0].close());
  expect(status()).toBe('reconnecting');
  await pending(1);
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(status()).toBe('reconnecting');
  fireEvent.click(screen.getByText('等待电脑确认建群能力'));
  act(()=>sockets[1].close());
  await pending(2);
  await act(async()=>sockets[1].identity!('A',true));
  expect(status()).toBe('reconnecting');
  await open(2,'A',false);
  expect(screen.getByDisplayValue('只给 A')).toBeTruthy();
  fireEvent.click(screen.getByText('请更新电脑端后建群'));
  act(()=>sockets[2].close());
  await pending(3);
  await open(3,'B',true);
  expect(screen.queryByDisplayValue('只给 A')).toBeNull();
  expect(methods.filter(m=>m==='group.create' || m==='group.create.status')).toEqual([]);
},15000);

it('配对移动端打开群时只发活跃 group.list({})、绝不传归档查询参数也不渲染已归档折叠区', async () => {
  vi.resetModules();
  const meta = document.createElement('meta');
  meta.name = 'aliasagent-mobile-access';
  document.head.appendChild(meta);
  vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 204 })));
  const calls: Array<{ method: string; params: Record<string, unknown> }> = [];
  const activeGroup = {
    id: 'g-mobile-1',
    title: '手机活跃群',
    kind: 'group',
    agentType: 'general',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm1',
    members: [{ id: 'm1', name: '甲', template: 'general', removedAt: null, createdAt: 1 }],
  };
  const responses: Record<string, unknown> = {
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [],
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
    },
    'session.list': { sessions: [activeGroup], archivedCount: 3 },
    'group.list': { groups: [activeGroup], archivedCount: 3 },
    'group.chain': { groupId: 'g-mobile-1', status: 'idle', rounds: 0, steps: [] },
    'group.work.list': { works: [] },
    'message.query': { messages: [], hasMore: false, nextCursor: null },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
  };
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onclose?: () => void;
    onmessage?: (ev: { data: string }) => void;
    constructor() {
      queueMicrotask(() => this.onopen?.());
    }
    close() {
      this.readyState = 3;
      this.onclose?.();
    }
    send(raw: string) {
      const { id, method, params } = JSON.parse(raw);
      calls.push({ method, params: (params ?? {}) as Record<string, unknown> });
      const reply = (result: unknown) =>
        this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) });
      if (method === 'core.ping') {
        queueMicrotask(() =>
          reply({
            profile: 'test',
            dataRoot: 'mobile/dev1',
            atomicGroupCreate: true,
            groupCreateStatus: true,
          }),
        );
      } else {
        queueMicrotask(() => reply(responses[method] ?? {}));
      }
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const { default: App } = await import('./App');
  render(<App />);
  await waitFor(() =>
    expect(calls.some((c) => c.method === 'group.list')).toBe(true),
  );
  const listCalls = calls.filter(
    (c) => c.method === 'group.list' || c.method === 'session.list',
  );
  expect(listCalls.length).toBeGreaterThanOrEqual(2);
  for (const call of listCalls) {
    expect(call.params.includeArchived).toBeUndefined();
    expect(call.params.archivedOnly).toBeUndefined();
  }
  expect(screen.queryByTestId('archived-section')).toBeNull();
  expect(screen.queryByTestId('archived-toggle')).toBeNull();
  expect(screen.queryByText(/已归档/)).toBeNull();
}, 15000);
