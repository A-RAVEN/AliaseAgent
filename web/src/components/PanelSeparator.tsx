import { useLayoutEffect, useRef, useState } from 'react';

type Panel = 'sessions' | 'members' | 'preview';

const limits = {
  sessions: { name: '会话列表', min: 168, max: 480 },
  members: { name: '群信息', min: 240, max: 600 },
  preview: { name: '文件预览', min: 280, max: 1200 },
};

export function PanelSeparator({ panel }: { panel: Panel }) {
  const ref = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; width: number; pointer: number; moved: boolean } | null>(null);
  const [range, setRange] = useState({ width: 0, max: limits[panel].max });
  const key = 'aliasagent.panel.' + panel;
  const before = panel === 'sessions';
  function target() {
    return (before ? ref.current?.previousElementSibling : ref.current?.nextElementSibling) as HTMLElement | null;
  }
  function maximum() {
    const available = ref.current?.parentElement?.clientWidth ?? 0;
    return Math.max(limits[panel].min, Math.min(limits[panel].max,
      before ? Math.floor(available * .38) : available - 328));
  }
  function apply(width: number | null) {
    const el = target();
    if (!el) return;
    if (width === null) el.style.removeProperty('--panel-preference');
    else el.style.setProperty('--panel-preference', width + 'px');
  }
  function save(width: number | null) {
    apply(width);
    try {
      if (width === null) localStorage.removeItem(key);
      else localStorage.setItem(key, String(width));
    } catch { /* Storage may be unavailable in transient browser profiles. */ }
  }
  function constrained(width: number) {
    return Math.max(limits[panel].min, Math.min(maximum(), Math.round(width)));
  }

  useLayoutEffect(() => {
    const el = target();
    const parent = ref.current?.parentElement;
    if (!el || !parent) return;
    try {
      const stored = Number(localStorage.getItem(key));
      if (Number.isFinite(stored) && stored >= limits[panel].min) apply(stored);
    } catch { /* Continue with the stylesheet default. */ }
    const measure = () => {
      if (panel === 'preview') {
        parent.toggleAttribute('data-preview-overlay', parent.clientWidth < limits.preview.min + 328);
      }
      const max = maximum();
      const width = el.offsetWidth;
      setRange(previous => previous.width === width && previous.max === max ? previous : { width, max });
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(parent);
    observer.observe(el);
    return () => {
      observer.disconnect();
      if (panel === 'preview') parent.removeAttribute('data-preview-overlay');
      if (drag.current) delete document.documentElement.dataset.panelDragging;
    };
  }, [panel]);

  return <div ref={ref} role="separator" tabIndex={0} aria-orientation="vertical"
    data-testid={'resize-' + panel} className={'panel-separator resize-' + panel}
    aria-label={'调整' + limits[panel].name + '宽度'} aria-valuemin={limits[panel].min}
    aria-valuemax={range.max} aria-valuenow={range.width} aria-valuetext={range.width + ' 像素'}
    title={'拖动调整' + limits[panel].name + '宽度，双击恢复默认'}
    onDoubleClick={() => save(null)}
    onKeyDown={event => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      event.preventDefault();
      const direction = event.key === 'ArrowRight' ? 1 : -1;
      save(constrained((target()?.offsetWidth ?? 0) + direction * (before ? 16 : -16)));
    }}
    onPointerDown={event => {
      if (event.button !== 0 || !event.isPrimary) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      drag.current = { x: event.clientX, width: target()?.offsetWidth ?? 0, pointer: event.pointerId, moved: false };
      document.documentElement.dataset.panelDragging = panel;
    }}
    onPointerMove={event => {
      const start = drag.current;
      if (start?.pointer !== event.pointerId) return;
      if (event.clientX === start.x && !start.moved) return;
      start.moved = true;
      apply(constrained(start.width + (event.clientX - start.x) * (before ? 1 : -1)));
    }}
    onLostPointerCapture={() => {
      const start = drag.current;
      if (!start) return;
      drag.current = null;
      delete document.documentElement.dataset.panelDragging;
      const width = target()?.offsetWidth;
      if (start.moved && width) save(constrained(width));
    }}
  />;
}
