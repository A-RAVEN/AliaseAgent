import { copyText } from '../clipboard';
import { PanelSeparator } from './PanelSeparator';
import { lazy, Suspense, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Copy, FileText, X } from 'lucide-react';
import { useVirtualizer } from '@tanstack/react-virtual';
import ReactMarkdown from 'react-markdown';
import { GeneratedImageClient } from './GeneratedImage';
import { OpenReference, type ReferenceScope } from './ChatMarkdown';
import { usePhonePages } from '../layout/phoneNavigation';
import { registerPreview } from '../workspace/reference';

type FilePreview = {
  path:string; content:string; truncated:boolean; line:number|null; kind:'code'|'markdown'|'html'|'text';
  previous?:string; next?:string; startLine?:number; endLine?:number; startByte?:number; endByte?:number; version?:string;
};
type Direction = 'previous'|'next';
type Source = {target:string; scope:ReferenceScope; path:string};
type Selection = Source & {result?:FilePreview; error?:string};
const HtmlPreview = lazy(async () => ({default: (await import('./ReferenceHtmlPreview')).ReferenceHtmlPreview}));

function CodePreview({file}: {file:FilePreview}) {
  const viewport = useRef<HTMLDivElement>(null);
  const first = file.startLine ?? 1;
  const lines = useMemo(() => file.content.replace(/(?:\r\n?|\n)$/, '').split(/\r\n?|\n/), [file.content]);
  const rows = useVirtualizer({
    count: lines.length, getScrollElement: () => viewport.current,
    estimateSize: () => 22, overscan: 10,
  });
  useLayoutEffect(() => {
    if (file.line && file.line >= first && file.line - first < lines.length) rows.scrollToIndex(file.line - first, {align:'center'});
  }, [file.line, first, lines, rows]);
  return <div className="reference-code" ref={viewport}>
    <div style={{height:rows.getTotalSize(), position:'relative'}}>
      {rows.getVirtualItems().map(row => <div key={row.index} className="code-line"
        data-selected={file.line === row.index + first} style={{transform:'translateY(' + row.start + 'px)'}}>
        <span aria-hidden style={{width:Math.max(5,String(first+lines.length-1).length)+'ch'}}>{row.index + first}</span>{lines[row.index] || ' '}</div>)}
    </div>
  </div>;
}

function PreviewBody({file, close}: {file:FilePreview; close:() => void}) {
  if (file.kind === 'html' && file.truncated === false && !file.next && !file.previous) return <Suspense fallback={<p className="p-4 text-muted">正在打开报告…</p>}>
    <HtmlPreview html={file.content} close={close} />
  </Suspense>;
  if (file.kind === 'markdown' && !file.line) return <div className="markdown-body p-4"><ReactMarkdown components={{
    img: ({alt}) => <span>{alt}</span>, a: ({children}) => <span>{children}</span>,
  }}>{file.content}</ReactMarkdown></div>;
  if (file.kind === 'code' || file.line || file.previous || file.next) return <CodePreview file={file} />;
  return <pre className="whitespace-pre-wrap break-words p-4 text-sm">{file.content}</pre>;
}

export function ReferencePreview({children, sessionId, view}: {children:ReactNode; sessionId?:string|null; view?:string}) {
  const client = useContext(GeneratedImageClient);
  const navigation = usePhonePages();
  const navigationRef = useRef(navigation);
  navigationRef.current = navigation;
  const [selection,setSelection] = useState<Selection|null>(null);
  const anchor = useRef<HTMLElement|null>(null);
  const token = useRef(0);
  const closeButton = useRef<HTMLButtonElement>(null);
  const [copied,setCopied] = useState('');
  const retry = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    setSelection(null);
    return () => { token.current++; };
  }, [sessionId,view]);
  const dismiss = useCallback(() => {
    token.current++;
    setSelection(null);
    const restoreFocus = () => anchor.current?.focus({preventScroll:true});
    if (navigationRef.current?.phone) requestAnimationFrame(restoreFocus);
    else restoreFocus();
  }, []);
  const close = useCallback(() => {
    const route = navigationRef.current;
    if (route?.top === 'reference-preview') route.back('reference-preview');
    else dismiss();
  }, [dismiss]);
  const isOpen = selection !== null;
  useLayoutEffect(() => {
    const route = navigationRef.current;
    if (!isOpen || !route || route.phone) return;
    return route.registerDesktopLayer({
      name: 'reference-preview',
      enter: () => retry.current?.(),
      leave: dismiss,
    }, 20);
  }, [isOpen, navigation?.phone, dismiss]);
  useEffect(() => {
    if (!isOpen) return;
    closeButton.current?.focus({preventScroll:true});
    const handleKey = (e:KeyboardEvent) => { if (e.key === 'Escape') close(); };
    document.addEventListener('keydown', handleKey);
    return () => document.removeEventListener('keydown', handleKey);
  }, [isOpen,close]);
  const read = useCallback(({target,scope,path}:Source, page?:Direction, cursor?:string) => {
    const request = ++token.current;
    const selected = {target,scope,path};
    setCopied('');
    setSelection(selected);
    if (!client || !sessionId) { setSelection({...selected,error:'核心未连接'}); return; }
    client.request<FilePreview>('reference.preview',{sessionId,target,...scope,...(page && {page,cursor})}).then(result => {
      if (token.current === request) setSelection({...selected,result});
    }, error => {
      const message = error instanceof Error ? error.message : String(error);
      if (token.current === request) setSelection({...selected,error:message.replace(/^\[-?\d+\]\s*/, '')});
    });
  },[client,sessionId]);
  const open = useCallback((target:string, scope:ReferenceScope, source?:HTMLElement) => {
    anchor.current = source ?? null;
    const enter = () => read({target, scope, path:source?.title || target});
    retry.current = enter;
    const route = navigationRef.current;
    if (route?.phone) route.open({ name: 'reference-preview', enter, leave: dismiss });
    else enter();
  }, [dismiss, read]);
  const result = selection?.result;
  const move = useCallback((direction:Direction) => {
    const cursor = result?.[direction];
    if (selection && cursor) read(selection, direction, cursor);
  },[selection,result,read]);
  useLayoutEffect(() => {
    if (!sessionId) return;
    return registerPreview(sessionId,{
      show(command) {
        if (command.action === 'open') open(command.reference,{seq:command.seq});
        else if (command.action === 'close') { if (isOpen) close(); }
        else move(command.action);
      },
      inspect: () => ({
        matched:true, open:isOpen, loading:isOpen && !result && !selection?.error, failed:!!selection?.error,
        messageSeq:selection?.scope.seq ?? 0,
        startLine:result?.startLine ?? 0, endLine:result?.endLine ?? 0,
        startByte:result?.startByte ?? 0, endByte:result?.endByte ?? 0,
        hasPrevious:!!result?.previous, hasNext:!!result?.next,
      }),
    });
  },[sessionId,open,isOpen,close,move,result,selection]);
  const displayPath = result?.path || selection?.path || '';
  const filename = displayPath.split(/[\\/]/).at(-1);
  return <OpenReference.Provider value={open}><div className="reference-layout" data-preview-open={isOpen}>{children}{selection && <PanelSeparator panel="preview" />}{selection &&
    <aside className="reference-preview" role="dialog" aria-modal={navigation?.phone || undefined} aria-label="文件预览">
      <header><FileText size={18}/><strong>{filename}</strong>
        <button type="button" aria-label="关闭预览" ref={closeButton} onClick={close}><X size={20}/></button></header>
      {displayPath && <details className="reference-path"><summary>{result ? '文件路径' : '引用路径'}</summary>
        <div>{displayPath} <button title={result ? '复制完整路径' : '复制引用路径'} onClick={async () => {
          setCopied(await copyText(displayPath) ? '已复制' : '复制失败');
        }}><Copy size={14}/></button> {copied}</div></details>}
      {result && (result.previous || result.next) ? <>
        <nav aria-label="文件翻页" className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2 text-sm">
          <button type="button" disabled={!result.previous} className="cursor-pointer disabled:opacity-40" onClick={()=>move('previous')}>上一页</button>
          <span role="status">第 {result.startLine}–{result.endLine} 行{result.startLine === result.endLine && ' · 字节 '+result.startByte+'–'+result.endByte}</span>
          <button type="button" disabled={!result.next} className="cursor-pointer disabled:opacity-40" onClick={()=>move('next')}>下一页</button>
        </nav>
        {result.kind === 'html' && <p className="px-4 py-2 text-warn">报告仅显示源码片段，脚本已停用</p>}
      </> : result?.truncated && <p role="status" className="px-4 py-2 text-warn">文件较大，当前核心仅支持部分预览{result.kind === 'html' ? '，仅显示源码片段' : ''}</p>}
      <section className="reference-content">{selection.error ? <div className="p-4">
        <p role="alert" className="text-warn">{selection.error}</p>
        <button type="button" className="mt-2 rounded-card border border-line px-3 py-2" onClick={() => retry.current?.()}>重新打开引用</button>
      </div>
        : result ? <PreviewBody file={result} close={close}/> : <p role="status" className="p-4 text-muted">正在读取文件…</p>}</section>
    </aside>}</div></OpenReference.Provider>;
}
