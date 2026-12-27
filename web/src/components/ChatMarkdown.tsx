import { createContext, memo, useContext, useMemo, useState, type ReactNode } from 'react';
import ReactMarkdown, { type Options } from 'react-markdown';
import { FileText } from 'lucide-react';
import type { Root, RootContent, PhrasingContent } from 'mdast';
import { gfmTable } from 'micromark-extension-gfm-table';
import { gfmTableFromMarkdown } from 'mdast-util-gfm-table';
import { externalLinkTarget } from '../layout/externalLinkTarget';

export type ReferenceScope = { seq?: number; memberId?: string };
export const OpenReference = createContext<((target: string, scope: ReferenceScope, anchor: HTMLElement) => void) | null>(null);

// A segment cannot consume a separator. This keeps long prose and paths linear.
const candidates = /https?:\/\/[^\s<>，。；！？、）】]+|(?:[a-z]:[\\/]|\.{0,2}[\\/]|[\p{L}\p{N}_-]+[\\/])(?:[^\s\\/<>|"'()?，。；！？、]+[\\/])*[^\s<>|"'()?，。；！？、\\/]+\.[a-z\d]+(?::\d+|#L\d+)?/giu;

function detectBareReferences(tree: Root, source: string) {
  function visit(parent: { children: RootContent[] }) {
    parent.children = parent.children.flatMap((node): RootContent[] => {
      if (node.type !== 'text') {
        if ('children' in node && !['link', 'linkReference', 'code', 'inlineCode'].includes(node.type)) visit(node);
        return [node];
      }
      const result: PhrasingContent[] = [];
      let index = 0;
      const raw = source.slice(node.position?.start.offset, node.position?.end.offset);
      const escapedLinks = [...raw.matchAll(/\\\[[^\]\n]*\]\((?:<[^>\n]+>|[^)\n]+)\)/g)];
      let rawIndex = 0;
      for (const match of node.value.matchAll(candidates)) {
        const at = match.index!;
        const rawAt = raw.indexOf(match[0], rawIndex);
        if (rawAt >= 0) rawIndex = rawAt + match[0].length;
        if ((at && /[\p{L}\p{N}_:\\/.&%~-]/u.test(node.value[at - 1])) ||
            (rawAt > 0 && raw[rawAt - 1] === '\\') ||
            escapedLinks.some(escape => rawAt >= escape.index! && rawAt < escape.index! + escape[0].length)) continue;
        let url = match[0].replace(/[.,;!?，。；！？、）】]+$/u, '');
        if (/^https?:/i.test(url)) {
          url = url.split(/[，。；！？、）】]/u)[0];
          while (url.endsWith(')') && url.split(')').length > url.split('(').length) url = url.slice(0, -1);
        }
        result.push({type:'text', value:node.value.slice(index, at)},
          {type:'link', url, children:[{type:'text', value:url}]});
        index = at + url.length;
      }
      if (!index) return [node];
      result.push({type:'text', value:node.value.slice(index)});
      return result;
    });
  }
  visit(tree);
}

function keepSoftBreaks(parent: { children: RootContent[] }) {
  parent.children = parent.children.flatMap((node): RootContent[] => {
    if ('children' in node) {
      keepSoftBreaks(node);
      return [node];
    }
    if (node.type !== 'text' || !node.value.includes('\n')) return [node];
    return node.value.split('\n').flatMap((line, index): PhrasingContent[] => [
      ...(index ? [{ type: 'break' } as const] : []),
      ...(line ? [{ type: 'text', value: line } as const] : []),
    ]);
  });
}

function decode(value: string) {
  try { return decodeURIComponent(value); } catch { return value; }
}
function label(children: ReactNode, href: string, fallback: string) {
  const value = Array.isArray(children) && children.length === 1 ? children[0] : children;
  return typeof value === 'string' && decode(value).replaceAll('\\', '/') === decode(href).replaceAll('\\', '/') ? fallback : children;
}
export const Listen=createContext<((button:HTMLButtonElement)=>void)|null>(null);
const MessageScope = createContext<ReferenceScope>({});

function MarkdownLink({href = '', children}: {href?: string; children?: ReactNode}) {
  const open = useContext(OpenReference);
  const scope = useContext(MessageScope);
  const [missing,setMissing]=useState(false);
  const listen=useContext(Listen);
  const audio=/^#audio=(vid_[\w-]+)&t=(\d+(?:\.\d+)?)(?:&track=(\d+))?(?:&end=(\d+(?:\.\d+)?))?$/.exec(href);
  if(audio)return <button type="button" className="file-reference" data-audio={audio[1]} data-ms={audio[2]} data-track={audio[3]??'0'} data-end={audio[4]}
    onClick={e=>{if(listen)listen(e.currentTarget);else setMissing(true)}}>
    {children}{missing?'（请在原群回听）':''}</button>;
  if (/^https?:\/\//i.test(href)) {
    try {
      const url = new URL(href);
      return <a href={url.href} target={externalLinkTarget()} rel="noopener noreferrer" title={href}>{label(children, href, url.host)}</a>;
    } catch { return <>{children}</>; }
  }
  const path = decode(href).replaceAll('\\', '/');
  const filePath = path.replace(/(\.[\w-]+)(?::|#L)[1-9]\d*$/, '$1');
  if (!path || path.startsWith('#') || path.startsWith('//') ||
      (/^[a-z][\w+.-]*:/i.test(filePath) && !/^[a-z]:\//i.test(filePath))) return <>{children}</>;
  return <button className="file-reference" type="button" title={scope.seq == null ? '消息保存后可预览 · ' + path : path}
    disabled={!open || scope.seq == null} onClick={e => open?.(href, scope, e.currentTarget)}>
    <FileText size={14} aria-hidden="true"/>{label(children, href, path.split('/').at(-1) || path)}</button>;
}

const stableUrlTransform: NonNullable<Options['urlTransform']> = (url, key) =>
  key === 'href' ? url : '';

function remarkGfmTable(this: { data: () => object }) {
  const data = this.data() as {
    micromarkExtensions?: unknown[];
    fromMarkdownExtensions?: unknown[];
  };
  (data.micromarkExtensions ??= []).push(gfmTable());
  (data.fromMarkdownExtensions ??= []).push(gfmTableFromMarkdown());
}

const defaultImg: NonNullable<Options['components']>['img'] = ({ alt }) => <span>{alt}</span>;

const defaultTable: NonNullable<Options['components']>['table'] = ({ children }) => (
  <div className="markdown-table-wrap"><table>{children}</table></div>
);

export interface ChatMarkdownProps {
  text: string;
  scope?: ReferenceScope;
  components?: Options['components'];
  rehypePlugins?: Options['rehypePlugins'];
  preserveLineBreaks?: boolean;
}

export const ChatMarkdown = memo(function ChatMarkdown({
  text,
  scope = {},
  components,
  rehypePlugins,
  preserveLineBreaks = false,
}: ChatMarkdownProps) {
  const scopeValue = useMemo<ReferenceScope>(
    () => ({ seq: scope.seq, memberId: scope.memberId }),
    [scope.seq, scope.memberId],
  );
  const remarkPlugins = useMemo<NonNullable<Options['remarkPlugins']>>(
    () => [remarkGfmTable, () => (tree: Root) => {
      detectBareReferences(tree, text);
      if (preserveLineBreaks) keepSoftBreaks(tree);
    }],
    [text, preserveLineBreaks],
  );
  const mergedComponents = useMemo<NonNullable<Options['components']>>(
    () => ({ img: defaultImg, table: defaultTable, ...components, a: MarkdownLink }),
    [components],
  );
  return <MessageScope.Provider value={scopeValue}><div className="markdown-body chat-markdown"><ReactMarkdown
    remarkPlugins={remarkPlugins}
    rehypePlugins={rehypePlugins} urlTransform={stableUrlTransform}
    components={mergedComponents}>{text}</ReactMarkdown></div></MessageScope.Provider>;
}, (prev, next) =>
  prev.text === next.text &&
  prev.preserveLineBreaks === next.preserveLineBreaks &&
  prev.components === next.components &&
  prev.rehypePlugins === next.rehypePlugins &&
  prev.scope?.seq === next.scope?.seq &&
  prev.scope?.memberId === next.scope?.memberId,
);
