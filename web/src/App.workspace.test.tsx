// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import App from './App';

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it('工作区从连接登记到模板定位和只读核对，拒绝覆盖未保存编辑', async () => {
  const methods: string[] = [];
  const reports: unknown[] = [];
  const responses: Record<string, unknown> = {
    'core.ping': {profile:'test', dataRoot:'test-editor', sessionListEvents:true},
    'template.list': {templates:[{name:'general',provider:'gateway',system_prompt:'',tools:[]}],
      tools:[], providers:['gateway'], defaultTools:[], thinkingEfforts:[]},
    'session.list': { sessions:[] },
    'config.get': { missing:false, providers:{gateway:{models:[]}} },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: {data:string}) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const {method,id,params} = JSON.parse(data);
      methods.push(method);
      if (method === 'workspace.report') reports.push(params);
      queueMicrotask(() => this.onmessage?.({data:JSON.stringify({jsonrpc:'2.0',id,result:responses[method] ?? {}})}));
    }
    close() { this.readyState = 3; }
    notify(method:string, params:unknown) {
      this.onmessage?.({data:JSON.stringify({jsonrpc:'2.0',method,params})});
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));
  const editor = {target:'templateEditor',id:'general'};
  await act(async () => socket.notify('workspace.show',{...editor,focus:'systemPrompt'}));
  const field = await screen.findByTestId('template-form-system-prompt');
  expect(document.activeElement).toBe(field);
  fireEvent.change(field, {target:{value:'未发布的正文'}});
  await act(async () => socket.notify('workspace.show',{target:'groupCreate'}));
  await act(async () => socket.notify('workspace.inspect',{token:'one',editor}));
  expect(reports).toEqual([{token:'one',state:expect.objectContaining({matched:true,dirty:true,focused:'systemPrompt'})}]);
  expect(JSON.stringify(reports)).not.toContain('未发布的正文');
  expect(methods).not.toContain('template.save');
  expect(methods).not.toContain('group.create');
});
