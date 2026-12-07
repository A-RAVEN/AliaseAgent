import { PanelSeparator } from './PanelSeparator';
import { lazy, Suspense, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Copy, FileText, X } from 'lucide-react';
import { useVirtualizer } from '@tanstack/react-virtual';
import ReactMarkdown from 'react-markdown';
import { GeneratedImageClient } from './GeneratedImage';
import { OpenReference, type ReferenceScope } from './ChatMarkdown';

type FilePreview = {path:string; content:string; truncated:boolean; line:number|null; kind:'code'|'markdown'|'html'|'text'};
type Selection = {path:string; result?:FilePreview; error?:string};
const HtmlPreview = lazy(async () => ({default: (await import('./ReferenceHtmlPreview')).ReferenceHtmlPreview}));

function CodePreview({file}: {file:FilePreview}) {
  const viewport = useRef<HTMLDivElement>(null);
  const lines = useMemo(() => file.content.split(/\r?\n/), [file.content]);
  const rows = useVirtualizer({
    count: lines.length, getScrollElement: () => viewport.current,
    estimateSize: () => 22, overscan: 10,
  });
  useLayoutEffect(() => {
    if (file.line && file.line <= lines.length) rows.scrollToIndex(file.line - 1, {align:'center'});
  }, [file.line, lines, rows]);
  return <div className="reference-code" ref={viewport}>
    <div style={{height:rows.getTotalSize(), position:'relative'}}>
      {rows.getVirtualItems().map(row => <div key={row.index} className="code-line"
        data-selected={file.line === row.index + 1} style={{transform:'translateY(' + row.start + 'px)'}}>
        <span aria-hidden>{row.index + 1}</span>{lines[row.index] || ' '}</div>)}
    </div>
  </div>;
}

function PreviewBody({file, close}: {file:FilePreview; close:() => void}) {
  if (file.kind === 'html' && !file.truncated) return <Suspense fallback={<p className="p-4 text-muted">正在打开报告…</p>}>
    <HtmlPreview html={file.content} close={close} />
  </Suspense>;
  if (file.kind === 'markdown') return <div className="markdown-body p-4"><ReactMarkdown components={{
    img: ({alt}) => <span>{alt}</span>, a: ({children}) => <span>{children}</span>,
  }}>{file.content}</ReactMarkdown></div>;
  if (file.kind === 'code') return <CodePreview file={file} />;
  return <pre className="whitespace-pre-wrap break-words p-4 text-sm">{file.content}</pre>;
}

export function ReferencePreview({children, sessionId, view}: {children:ReactNode; sessionId?:string|null; view?:string}) {
  const client = useContext(GeneratedImageClient);
  const [selection,setSelection] = useState<Selection|null>(null);
  const anchor = useRef<HTMLElement|null>(null);
  const token = useRef(0);
  const closeButton = useRef<HTMLButtonElement>(null);
  const [copied,setCopied] = useState('');
  useLayoutEffect(() => {
    setSelection(null);
    return () => { token.current++; };
  }, [sessionId,view]);
  const close = useCallback(() => {
    token.current++;
    setSelection(null);
    anchor.current?.focus({preventScroll:true});
  }, []);
  const isOpen = selection !== null;
  useEffect(() => {
    if (!isOpen) return;
    closeButton.current?.focus({preventScroll:true});
    const handleKey = (e:KeyboardEvent) => { if (e.key === 'Escape') close(); };
    document.addEventListener('keydown', handleKey);
    return () => document.removeEventListener('keydown', handleKey);
  }, [isOpen,close]);
  const open = useCallback((target:string, scope:ReferenceScope, source:HTMLElement) => {
    const request = ++token.current;
    const path = source.title || target;
    anchor.current = source;
    setCopied('');
    setSelection({path});
    if (!client || !sessionId) { setSelection({path,error:'核心未连接'}); return; }
    client.request<FilePreview>('reference.preview',{sessionId,target, ...scope}).then(result => {
      if (token.current === request) setSelection({path,result});
    }, error => {
      const message = error instanceof Error ? error.message : String(error);
      if (token.current === request) setSelection({path,error:message.replace(/^\[-?\d+\]\s*/, '')});
    });
  },[client,sessionId]);
  const result = selection?.result;
  const displayPath = result?.path || selection?.path || '';
  const filename = displayPath.split(/[\\/]/).at(-1);
  return <OpenReference.Provider value={open}><div className="reference-layout" data-preview-open={isOpen}>{children}{selection && <PanelSeparator panel="preview" />}{selection &&
    <aside className="reference-preview" role="dialog" aria-label="文件预览">
      <header><FileText size={18}/><strong>{filename}</strong>
        <button type="button" aria-label="关闭预览" ref={closeButton} onClick={close}><X size={20}/></button></header>
      {displayPath && <details className="reference-path"><summary>{result ? '文件路径' : '引用路径'}</summary>
        <div>{displayPath} <button title={result ? '复制完整路径' : '复制引用路径'} onClick={async () => {
          try {await navigator.clipboard.writeText(displayPath); setCopied('已复制');} catch {setCopied('复制失败');}
        }}><Copy size={14}/></button> {copied}</div></details>}
      {result?.truncated && <p role="status" className="px-4 py-2 text-warn">文件较大，内容已截断{result.kind === 'html' ? '，仅显示源码片段' : ''}</p>}
      <section className="reference-content">{selection.error ? <p role="alert" className="p-4 text-warn">{selection.error}</p>
        : result ? <PreviewBody file={result} close={close}/> : <p role="status" className="p-4 text-muted">正在读取文件…</p>}</section>
    </aside>}</div></OpenReference.Provider>;
}
