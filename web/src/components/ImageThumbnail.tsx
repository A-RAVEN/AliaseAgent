import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { usePhonePages } from '../layout/phoneNavigation';

export function ImageThumbnail({
  url, alt, imageTitle, testId, imageClassName, onReuse,
}: {
  url: string;
  alt: string;
  imageTitle?: string;
  testId?: string;
  imageClassName: string;
  onReuse?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const pageName = useId();
  const navigation = usePhonePages();
  const routeRef = useRef(navigation);
  routeRef.current = navigation;
  const trigger = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);

  const dismiss = useCallback(() => {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }, []);
  const enter = useCallback(() => setOpen(true), []);
  const close = useCallback(() => {
    const route = routeRef.current;
    if (route?.top === pageName) route.back(pageName);
    else dismiss();
  }, [dismiss, pageName]);

  useLayoutEffect(() => {
    const route = routeRef.current;
    if (!open || !route || route.phone) return;
    return route.registerDesktopLayer({ name: pageName, enter, leave: dismiss }, 30);
  }, [open, navigation?.phone, pageName, enter, dismiss]);

  useEffect(() => {
    if (!open) return;
    closeButton.current?.focus({ preventScroll: true });
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopImmediatePropagation();
      close();
    };
    document.addEventListener('keydown', escape, true);
    return () => document.removeEventListener('keydown', escape, true);
  }, [open, close]);

  useEffect(() => () => {
    const route = routeRef.current;
    if (route?.top === pageName) route.back(pageName);
  }, [pageName]);

  return <>
    <button ref={trigger} type="button" title={imageTitle ? '打开附件原图' : '打开图片'}
      className="block max-w-full rounded-card border border-line"
      onClick={() => {
        if (navigation?.phone) navigation.open({ name: pageName, enter, leave: dismiss });
        else enter();
      }}>
      <img data-testid={testId} title={imageTitle} alt={alt} src={url} className={imageClassName} />
    </button>
    {open && createPortal(
      <div role="dialog" aria-label={alt} aria-modal="true"
        className="fixed inset-0 z-50 flex flex-col items-center justify-center bg-black/80 p-4">
        <img src={url} alt={alt} className="min-h-0 max-w-full flex-1 object-contain" />
        {onReuse && <button type="button" className="mt-2 rounded-card bg-surface px-3 py-2"
          onClick={() => { onReuse(); close(); }}>添加到下一条消息</button>}
        <button ref={closeButton} type="button" className="mt-2 rounded-card bg-surface px-3 py-2"
          onClick={close}>关闭</button>
      </div>, document.body)}
  </>;
}
