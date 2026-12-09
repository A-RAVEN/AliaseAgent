import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { isPhoneViewport, PHONE_QUERY } from './phone';

type Page = {
  name: string;
  enter?: () => void;
  leave?: () => void;
};

export function usePhoneNavigation() {
  const [phone, setPhone] = useState(isPhoneViewport);
  const [pages, setPages] = useState<number[]>([]);
  const stack = useRef<number[]>([]);
  const entries = useRef(new Map<number, Page>());
  const sequence = useRef(0);
  const goingBack = useRef(false);
  const desktopLayers = useRef(new Map<string, { page: Page; order: number }>());
  const readingStates = useRef(new Map<string, unknown>());
  const readingSequences = useRef(new Map<string, number>());

  function registerDesktopLayer(page: Page, order: number) {
    const layer = { page, order };
    desktopLayers.current.set(page.name, layer);
    return () => {
      if (desktopLayers.current.get(page.name) === layer) desktopLayers.current.delete(page.name);
    };
  }

  function move(next: number[]) {
    const previous = stack.current;
    let shared = 0;
    while (shared < previous.length && previous[shared] === next[shared]) shared++;
    stack.current = next;
    for (const id of previous.slice(shared).reverse()) entries.current.get(id)?.leave?.();
    for (const id of next.slice(shared)) entries.current.get(id)?.enter?.();
    setPages(next);
  }

  useEffect(() => {
    if (!window.matchMedia) return;
    const query = window.matchMedia(PHONE_QUERY);
    const onWidth = () => {
      if (query.matches && desktopLayers.current.size > 0) {
        if (!stack.current.length) push({ name: 'chat' }, false);
        for (const { page } of [...desktopLayers.current.values()].sort((a, b) => a.order - b.order)) {
          if (!stack.current.some(id => entries.current.get(id)?.name === page.name)) push(page, false);
        }
      }
      setPhone(query.matches);
    };
    query.addEventListener('change', onWidth);
    return () => query.removeEventListener('change', onWidth);
  }, []);

  useEffect(() => {
    const state = { ...history.state, aliasChat: [] };
    history.replaceState(state, '');
    const onPop = (event: PopStateEvent) => {
      goingBack.current = false;
      const next: number[] = event.state?.aliasChat ?? [];
      move(next.filter(id => entries.current.has(id)));
    };
    const onAndroidBack = (event: Event) => {
      if (stack.current.length) {
        event.preventDefault();
        back();
        return;
      }
      const top = [...desktopLayers.current.values()].sort((a, b) => b.order - a.order)[0];
      if (top?.page.leave) {
        event.preventDefault();
        top.page.leave();
      }
    };
    window.addEventListener('popstate', onPop);
    window.addEventListener('aliasagent:back', onAndroidBack);
    return () => {
      window.removeEventListener('popstate', onPop);
      window.removeEventListener('aliasagent:back', onAndroidBack);
    };
  }, []);

  function open(page: Page, replace = false) {
    if (!phone) {
      page.enter?.();
      return;
    }
    push(page, true, replace);
  }

  function push(page: Page, enter: boolean, replace = false) {
    const id = ++sequence.current;
    entries.current.set(id, page);
    const next = [...(replace ? stack.current.slice(0, -1) : stack.current), id];
    history[replace ? 'replaceState' : 'pushState']({ ...history.state, aliasChat: next }, '');
    if (enter) move(next);
    else {
      stack.current = next;
      setPages(next);
    }
    // A new navigation invalidates the browser's forward branch.
    for (const entry of entries.current.keys()) {
      if (!next.includes(entry)) entries.current.delete(entry);
    }
  }

  function back(expected?: string) {
    if (!stack.current.length || goingBack.current) return;
    if (expected && entries.current.get(stack.current.at(-1)!)?.name !== expected) return;
    goingBack.current = true;
    history.back();
  }

  const names = pages.map(id => entries.current.get(id)?.name);
  return { phone, main: names[0], top: names.at(-1), open, back, registerDesktopLayer, readingStates, readingSequences };
}

export const PhoneNavigation = createContext<ReturnType<typeof usePhoneNavigation> | null>(null);
export const usePhonePages = () => useContext(PhoneNavigation);

export function usePhoneEditor<T>(
  name: string,
  draft: T,
  setDraft: (draft: T) => void,
  closed: T,
) {
  const navigation = usePhonePages();
  const active = draft !== closed;
  const phone = navigation?.phone;
  useEffect(() => {
    if (!navigation || !phone) return;
    if (!active) {
      navigation.back(name);
    } else if (navigation.top !== name) {
      navigation.open({
        name,
        enter: () => setDraft(draft),
        leave: () => setDraft(closed),
      });
    }
  }, [active, phone]);

  return phone && active;
}

export function useReadingState<T>(key: string, initial: () => T): T {
  const cache = usePhonePages()?.readingStates.current;
  const fallback = useRef<T>(null);
  if (!cache) {
    if (fallback.current === null) fallback.current = initial();
    return fallback.current;
  }
  if (!cache.has(key)) cache.set(key, initial());
  return cache.get(key) as T;
}

export function usePhoneViewport(phone: boolean) {
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!phone || !viewport) return;
    const root = document.documentElement;
    const update = () => {
      root.style.setProperty('--phone-height', `${viewport.height}px`);
      root.style.setProperty('--phone-top', `${viewport.offsetTop}px`);
      root.dataset.keyboardOpen = String(window.innerHeight - viewport.height > 100);
    };
    update();
    viewport.addEventListener('resize', update);
    viewport.addEventListener('scroll', update);
    return () => {
      viewport.removeEventListener('resize', update);
      viewport.removeEventListener('scroll', update);
      root.style.removeProperty('--phone-height');
      root.style.removeProperty('--phone-top');
      delete root.dataset.keyboardOpen;
    };
  }, [phone]);
}
