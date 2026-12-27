// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { inspectPreview, showPreview } from '../workspace/reference';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { ChatMarkdown, OpenReference } from './ChatMarkdown';
import { GeneratedImageClient, PublicImageMessage } from './GeneratedImage';
import { ReferencePreview } from './ReferencePreview';

afterEach(cleanup);

it('uses the same scoped paging path for desktop commands and buttons and keeps partial HTML inert', async () => {
  const page = {path:'report.html',kind:'html',content:'<script>window.bad=true</script>',
    line:36001, startLine:35841, endLine:36096, truncated:true, previous:'p',next:'n'};
  const request = vi.fn().mockResolvedValueOnce(page)
    .mockResolvedValueOnce({...page, previous:null,next:'back',startLine:35585,endLine:35840})
    .mockResolvedValueOnce(page).mockRejectedValueOnce(new Error('文件已改变'));
  const {container}=render(<GeneratedImageClient.Provider value={{request} as unknown as CoreClient}>
    <ReferencePreview sessionId="s"><textarea defaultValue="留下草稿"/></ReferencePreview>
  </GeneratedImageClient.Provider>);
  const cmd={target:'reference',id:'s'};
  const target='report.html:36001';
  act(()=>showPreview({...cmd,action:'open',seq:18,reference:target}));
  await screen.findByText('第 35841–36096 行');
  expect(container.querySelector('iframe,script')).toBeNull();
  expect(inspectPreview('other')).toEqual({matched:false});
  expect(inspectPreview('s')).toMatchObject({matched:true,open:true,messageSeq:18,hasPrevious:true,hasNext:true});
  fireEvent.click(screen.getByRole('button',{name:'上一页'}));
  await screen.findByText('第 35585–35840 行');
  expect(request).toHaveBeenLastCalledWith('reference.preview',{sessionId:'s',target,seq:18,page:'previous',cursor:'p'});
  act(()=>showPreview({...cmd,action:'next'}));
  await screen.findByText('第 35841–36096 行');
  expect(request).toHaveBeenLastCalledWith('reference.preview',{sessionId:'s',target,seq:18,page:'next',cursor:'back'});
  act(()=>showPreview({...cmd,action:'next'}));
  await screen.findByText('文件已改变');
  expect(inspectPreview('s')).toMatchObject({failed:true,hasNext:false});
  act(()=>showPreview({...cmd,action:'close'}));
  expect(inspectPreview('s')).toMatchObject({open:false});
  expect(screen.getByDisplayValue('留下草稿')).toBeTruthy();
});

it('keeps user message line breaks without changing assistant Markdown or link handling', () => {
  const open = vi.fn();
  const text = 'E\n**Km** docs/notes.md\n[不安全](javascript:alert%281%29)';
  const { container } = render(<OpenReference.Provider value={open}>
    <ChatMarkdown preserveLineBreaks text={text} scope={{seq: 12}} />
    <ChatMarkdown text={text} scope={{seq: 13}} />
  </OpenReference.Provider>);
  const [user, assistant] = container.querySelectorAll('.chat-markdown');
  expect(user.querySelectorAll('p > br')).toHaveLength(2);
  expect(assistant.querySelectorAll('br')).toHaveLength(0);
  expect(user.querySelector('strong')?.textContent).toBe('Km');
  expect(user.querySelector('a')).toBeNull();
  fireEvent.click(user.querySelector('button')!);
  expect(open).toHaveBeenCalledWith('docs/notes.md', {seq: 12}, user.querySelector('button'));
});

it('renders a group brief with short actionable references and no image', () => {
  const open = vi.fn();
  const url = 'https://news.example/part/%E7%AE%80%E6%8A%A5?ref=week#sources';
  render(<OpenReference.Provider value={open}><PublicImageMessage scope={{sessionId:'g', publicSeq:12}} attachmentIds={[]}
    text={'**本周简报** · [来源报道](' + url + ') · ' + url + '。另附[核查底稿](<C:/资料/核查 底稿.md>)。'}/></OpenReference.Provider>);
  expect(screen.getByText('本周简报').tagName).toBe('STRONG');
  for (const name of ['来源报道','news.example']) {
    expect(screen.getByRole('link',{name}).getAttribute('href')).toBe(url);
  }
  const file = screen.getByRole('button',{name:'核查底稿'});
  fireEvent.click(file);
  const [target, scope] = open.mock.calls[0];
  expect(decodeURIComponent(target)).toBe('C:/资料/核查 底稿.md');
  expect(scope.seq).toBe(12);
});

it('keeps an authorized image between the linked source and the linked report', async () => {
  const request = vi.fn().mockResolvedValue({mediaType:'image/png',base64:'AA=='});
  const {container} = render(<GeneratedImageClient.Provider value={{request} as unknown as CoreClient}>
    <OpenReference.Provider value={vi.fn()}>
      <PublicImageMessage scope={{sessionId:'g',publicSeq:7}} attachmentIds={['chart']}
        text={'[数据来源](https://example.org)\n\n![月度趋势](attachment:chart)\n\n[底稿](report.md)'}/>
    </OpenReference.Provider>
  </GeneratedImageClient.Provider>);
  await screen.findByRole('img',{name:'月度趋势'});
  expect([...container.querySelectorAll('p')].map(p => p.querySelector('img')?.alt ?? p.textContent))
    .toEqual(['数据来源','月度趋势','底稿']);
  expect((screen.getByRole('button',{name:'底稿'}) as HTMLButtonElement).disabled).toBe(false);
  expect(request).toHaveBeenCalledTimes(1);
});

it('keeps paths in code and escaped Markdown literal', () => {
  const example = 'src/index.ts:42';
  const text = ['正文 ' + example + '，打开 ' + 'C:\\work\\test.log' + '。',
    '\n示例 ' + String.fromCharCode(96) + example + String.fromCharCode(96),
    '\n~~~sh\ncat src/index.ts\n~~~', '\n\\[示例](docs/example.md)'].join('\n');
  render(<OpenReference.Provider value={vi.fn()}><ChatMarkdown text={text} scope={{seq:1}}/></OpenReference.Provider>);
  expect(screen.getAllByRole('button').map(b => b.textContent)).toEqual(['index.ts:42','test.log']);
  expect(screen.getByText(example).tagName).toBe('CODE');
  expect(screen.getByText('[示例](docs/example.md)')).toBeTruthy();
});

it('preserves line references on a filename and only navigates HTTP sources', () => {
  render(<OpenReference.Provider value={vi.fn()}><ChatMarkdown scope={{seq:4}}
    text="[定位](report.ts:42) · [系统协议](custom:open) · [片段](#local) · [仓库](https://example.org/code#history)" />
  </OpenReference.Provider>);
  expect(screen.getAllByRole('button').map(b => b.textContent)).toEqual(['定位']);
  const links = screen.getAllByRole('link');
  expect(links).toHaveLength(1);
  expect(links[0].getAttribute('target')).toBe('_blank');
  expect(links[0].getAttribute('href')).toBe('https://example.org/code#history');
});

it('lets the Android shell handle external links in the main frame', () => {
  const userAgent = vi.spyOn(navigator, 'userAgent', 'get')
    .mockReturnValue('Mozilla/5.0 (Linux; Android) AliasAgentAndroid/1');
  try {
    render(<ChatMarkdown text="[仓库](https://example.org/code)" />);
    expect(screen.getByRole('link', { name: '仓库' }).getAttribute('target')).toBe('_self');
  } finally {
    userAgent.mockRestore();
  }
});

it('keeps the latest selection on late responses, restores focus and clears the previous view', async () => {
  let finish!: (value: unknown) => void;
  const request = vi.fn().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
    .mockResolvedValue({path:'C:/brief.md',kind:'markdown',content:'# 最新底稿',truncated:false});
  const view = (sessionId: string) => <GeneratedImageClient.Provider value={{request} as unknown as CoreClient}>
    <ReferencePreview sessionId={sessionId}><ChatMarkdown scope={{seq:1}} text="[甲](a.md) [乙](b.md)"/></ReferencePreview>
    </GeneratedImageClient.Provider>;
  const result = render(view('s'));
  const second = screen.getByRole('button',{name:'乙'});
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button',{name:'甲'}));
  fireEvent.click(second);
  await screen.findByRole('heading',{name:'最新底稿'});
  finish({path:'C:/old.txt',kind:'text',content:'旧文件',truncated:false});
  await waitFor(() => expect(screen.queryByText('旧文件')).toBeNull());
  fireEvent.keyDown(document,{key:'Escape'});
  expect(document.activeElement).toBe(second);
  fireEvent.click(second);
  result.rerender(view('another'));
  expect(screen.queryByRole('dialog')).toBeNull();
});

it('renders GFM pipe tables with clickable file references, preserves Chinese punctuation around bare URLs, and honors preserveLineBreaks on PublicImageMessage', () => {
  const open = vi.fn();
  const md = [
    '第一行说明',
    '第二行（参见 https://example.org/docs/guide）与 https://example.org/ref。',
    '',
    '| 文件 | 结论 |',
    '| --- | --- |',
    '| sidecar/src/spill.cpp:580 | 补齐 next_offset |',
    '| web/src/components/ChatMarkdown.tsx | 表格渲染通过 |',
  ].join('\n');
  const { container } = render(
    <OpenReference.Provider value={open}>
      <PublicImageMessage preserveLineBreaks scope={{ sessionId: 'g', publicSeq: 21 }} attachmentIds={[]} text={md} />
    </OpenReference.Provider>,
  );

  // GFM table structure inside horizontally scrollable wrapper
  const wrap = container.querySelector('.markdown-table-wrap');
  expect(wrap).toBeTruthy();
  const table = wrap?.querySelector('table');
  expect(table).toBeTruthy();
  expect(table?.querySelectorAll('thead tr th').length).toBe(2);
  expect(table?.querySelectorAll('tbody tr').length).toBe(2);
  expect(table?.querySelectorAll('tbody td').length).toBe(4);

  // Single line breaks preserved in prose without altering table structure
  expect(container.querySelectorAll('p > br').length).toBe(1);

  // Bare URLs exclude trailing Chinese punctuation (no GFM autolink-literal regression)
  const links = screen.getAllByRole('link');
  expect(links.map((l) => l.getAttribute('href'))).toEqual([
    'https://example.org/docs/guide',
    'https://example.org/ref',
  ]);

  // File reference inside table cell remains clickable
  const fileBtn = screen.getByRole('button', { name: 'spill.cpp:580' });
  fireEvent.click(fileBtn);
  expect(open).toHaveBeenCalledWith('sidecar/src/spill.cpp:580', { seq: 21, memberId: undefined }, fileBtn);
});
