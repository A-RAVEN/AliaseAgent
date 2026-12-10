import { useLayoutEffect, useRef, type ComponentPropsWithoutRef, type RefObject } from 'react';

type DraftProps = ComponentPropsWithoutRef<'textarea'> & {
  expanded: boolean;
  inputRef?: RefObject<HTMLTextAreaElement | null>;
};

export function ChatDraftInput({ expanded, inputRef, ...props }: DraftProps) {
  const localRef = useRef<HTMLTextAreaElement>(null);
  const ref = inputRef ?? localRef;
  // Older WebViews need a measured height for wrapped lines and restored drafts.
  useLayoutEffect(() => {
    const input = ref.current;
    if (!input || expanded || globalThis.CSS?.supports('field-sizing', 'content')) return;
    const measure = () => {
      const scroll = input.scrollTop;
      const border = input.offsetHeight - input.clientHeight;
      input.style.height = '0px';
      input.style.height = `${input.scrollHeight + border}px`;
      input.scrollTop = scroll;
    };
    measure();
    let width = input.clientWidth;
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => {
      if (width === input.clientWidth) return;
      width = input.clientWidth;
      measure();
    });
    observer?.observe(input);
    return () => {
      observer?.disconnect();
      input.style.removeProperty('height');
    };
  }, [ref, expanded, props.value]);

  return <textarea {...props} ref={ref} rows={expanded ? 8 : 1} data-auto-grow={!expanded || undefined} />;
}
