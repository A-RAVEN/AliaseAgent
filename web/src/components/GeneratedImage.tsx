import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { ChatMarkdown } from './ChatMarkdown';
import { ImageThumbnail } from './ImageThumbnail';
import { isPhoneViewport } from '../layout/phone';
import type { Element, Root } from 'hast';
import type { Components } from 'react-markdown';
import type { CoreClient } from '../protocol';
import { toolImageDataUrl, type ToolImageResult } from '../chat/toolImage';

export const GeneratedImageClient = createContext<CoreClient | null>(null);
export const ReadChatAttachment = createContext<((paths: string[], retry?: boolean) => Promise<void>) | null>(null);
export const ReuseGeneratedImage = createContext<((name: string, url: string) => void) | null>(null);

export function AttachmentLink({path, index, failed}: {path: string; index: number; failed: boolean}) {
  const read = useContext(ReadChatAttachment);
  const [loading, setLoading] = useState(false);
  if (!read) return null;
  return <button type="button" disabled={loading} className="rounded-card border border-line p-2 text-sm"
    onClick={async () => {
      setLoading(true);
      try { await read([path], failed); } finally { setLoading(false); }
    }}>{loading ? '正在读取…' : failed ? '重试读取' : '查看图片'} · 附件 {index + 1}</button>;
}

interface ImageScope {
  sessionId: string;
  memberId?: string;
  publicSeq?: number;
}

/** The request cache belongs to one mounted message and its visibility scope. */
function useImageReader({ sessionId, memberId, publicSeq }: ImageScope) {
  const client = useContext(GeneratedImageClient);
  return useMemo(() => {
    const requests = new Map<string, Promise<string>>();
    return (attachmentId: string) => {
      let request = requests.get(attachmentId);
      if (!request) {
        request = Promise.resolve().then(async () => {
          if (!client) throw new Error('核心未连接');
          const params = new URLSearchParams({ sessionId, attachmentId });
          if (memberId !== undefined) params.set('memberId', memberId);
          if (publicSeq !== undefined) params.set('publicSeq', String(publicSeq));
          const preview = client.generatedImageUrl?.(params);
          if (preview) {
            const response = await fetch(preview, { mode: 'same-origin' });
            if (!response.ok) throw new Error('图片不存在或不属于当前视图');
            const blob = await response.blob();
            if (!['image/png', 'image/jpeg', 'image/webp', 'image/gif'].includes(blob.type)) {
              throw new Error('没有可显示的图片');
            }
            return await new Promise<string>((resolve, reject) => {
              const reader = new FileReader();
              reader.onload = () => resolve(reader.result as string);
              reader.onerror = () => reject(new Error('图片读取失败'));
              reader.readAsDataURL(blob);
            });
          }
          const result = await client.request<ToolImageResult>('generatedImage.read', {
            sessionId, memberId, publicSeq, attachmentId,
          });
          const url = toolImageDataUrl(result);
          if (!url) throw new Error('没有可显示的图片');
          return url;
        });
        requests.set(attachmentId, request);
        request.catch(() => requests.delete(attachmentId));
      }
      return request;
    };
  }, [client, sessionId, memberId, publicSeq]);
}

function Thumbnail({ id, alt, read }: {
  id: string; alt: string; read: (id: string) => Promise<string>;
}) {
  const [result, setResult] = useState<{ url?: string; error?: string }>();
  const [requested, setRequested] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const deferred = isPhoneViewport() && requested !== id;
  const reuse = useContext(ReuseGeneratedImage);
  useEffect(() => {
    let active = true;
    setResult(undefined);
    if (deferred) return;
    read(id).then(url => active && setResult({ url }),
      error => active && setResult({ error: error instanceof Error ? error.message : String(error) }));
    return () => { active = false; };
  }, [id, read, deferred, retry]);
  if (deferred) return <button type="button" className="rounded-card border border-line p-2 text-sm" onClick={() => setRequested(id)}>查看图片 · {alt}</button>;
  if (!result) return <span className="text-xs text-muted">正在读取图片…</span>;
  if (!result.url) return <span className="text-xs text-warn">图片无法显示：{result.error} <button type="button" onClick={() => setRetry(n => n + 1)}>重试</button></span>;
  const url = result.url;
  return <ImageThumbnail url={url} alt={alt}
    imageClassName="max-h-64 max-w-full rounded-card object-contain"
    onReuse={reuse ? () => reuse(id, url) : undefined} />;
}

export function GeneratedToolImage({ id, scope }: { id: string; scope: ImageScope }) {
  const read = useImageReader(scope);
  return <Thumbnail read={read} id={id} alt="生成的图片" />;
}

function placeImages(root: Root, allowed: ReadonlySet<string>) {
  const placed = new Set<string>();
  function walk(parent: Root | Element) {
    for (const node of parent.children) {
      if (node.type !== 'element') continue;
      if (node.tagName === 'img') {
        const src = String(node.properties.src ?? '');
        const id = src.startsWith('attachment:') ? src.slice('attachment:'.length) : '';
        if (allowed.has(id)) {
          placed.add(id);
          node.properties.attachmentId = id;
        }
        delete node.properties.src;
      } else walk(node);
    }
  }
  walk(root);
  for (const id of allowed) {
    if (!placed.has(id)) root.children.push({
      type: 'element', tagName: 'p', properties: {}, children: [{
        type: 'element', tagName: 'img', properties: { attachmentId: id }, children: [],
      }],
    });
  }
}

export function PublicImageMessage({ text, attachmentIds, scope, referenceSeq, referenceMember, preserveLineBreaks = false }: {
  text: string; attachmentIds: readonly string[]; scope: ImageScope; referenceSeq?:number; referenceMember?:string; preserveLineBreaks?: boolean;
}) {
  const read = useImageReader(scope);
  // Keep the renderer type stable across session refreshes. Otherwise React
  // remounts an in-flight thumbnail and resets the user's tap to load it.
  const components = useMemo<Components>(() => ({
    img: ({ node, alt }) => {
      const id = node?.properties.attachmentId;
      return typeof id === 'string'
        ? <Thumbnail id={id} read={read} alt={alt || '生成的图片'} />
        : <span>{alt || '未附图片'}</span>;
    },
  }), [read]);
  return <ChatMarkdown text={text} preserveLineBreaks={preserveLineBreaks}
    scope={{seq:referenceSeq ?? scope.publicSeq, memberId:referenceMember}}
    rehypePlugins={[() => (root: Root) => placeImages(root, new Set(attachmentIds))]} components={components}/>;
}
