import type { Session } from '../protocol';

export interface SessionTreeNode {
  session: Session;
  children: SessionTreeNode[];
}

export type SidebarVisualState = 'working' | 'attention' | 'unread' | 'idle';

export interface SessionReadState {
  baselineInitialized: boolean;
  readSeq: Record<string, number>;
  dismissedAttention: Record<string, string>;
}

export interface AggregatedVisualState {
  state: SidebarVisualState;
  fromDescendant: boolean;
  runningCount: number;
}

const PRIORITY: Record<SidebarVisualState, number> = {
  idle: 0,
  unread: 1,
  attention: 2,
  working: 3,
};

const STORAGE_PREFIX = 'aliasagent:session-read:';

export function emptySessionReadState(): SessionReadState {
  return { baselineInitialized: false, readSeq: {}, dismissedAttention: {} };
}

export function loadSessionReadState(scope: string | null): SessionReadState {
  if (!scope || typeof window === 'undefined' || !window.localStorage) {
    return emptySessionReadState();
  }
  try {
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${scope}`);
    if (!raw) return emptySessionReadState();
    const parsed = JSON.parse(raw) as Partial<SessionReadState>;
    const readSeq: Record<string, number> = {};
    if (parsed.readSeq && typeof parsed.readSeq === 'object') {
      for (const [k, v] of Object.entries(parsed.readSeq)) {
        if (typeof v === 'number' && Number.isFinite(v) && v >= 0) readSeq[k] = v;
      }
    }
    const dismissedAttention: Record<string, string> = {};
    if (parsed.dismissedAttention && typeof parsed.dismissedAttention === 'object') {
      for (const [k, v] of Object.entries(parsed.dismissedAttention)) {
        if (typeof v === 'string' && v.length > 0) dismissedAttention[k] = v;
      }
    }
    return {
      baselineInitialized: parsed.baselineInitialized === true,
      readSeq,
      dismissedAttention,
    };
  } catch {
    return emptySessionReadState();
  }
}

export function saveSessionReadState(scope: string | null, state: SessionReadState): void {
  if (!scope || typeof window === 'undefined' || !window.localStorage) return;
  try {
    window.localStorage.setItem(`${STORAGE_PREFIX}${scope}`, JSON.stringify(state));
  } catch {
    // Storage quota / private mode: degrade gracefully to in-memory state.
  }
}

/**
 * First-upgrade baseline: when the user first upgrades to L2, seed `readSeq` and
 * `dismissedAttention` from the initial `session.list` snapshot so historical groups
 * do not flash false unread dots or old failure badges. Any newly created group after
 * initialization starts at `readSeq = 0`, and any new failure produces a fresh `attentionKey`.
 */
export function ensureReadBaseline(
  current: SessionReadState,
  sessions: readonly Session[],
): SessionReadState {
  if (current.baselineInitialized) return current;
  const readSeq: Record<string, number> = { ...current.readSeq };
  const dismissedAttention: Record<string, string> = { ...current.dismissedAttention };
  for (const session of sessions) {
    const seq = typeof session.latestPublicSeq === 'number' ? session.latestPublicSeq : 0;
    if (seq > (readSeq[session.id] ?? 0)) {
      readSeq[session.id] = seq;
    }
    if (session.needsAttention && session.attentionKey) {
      dismissedAttention[session.id] = session.attentionKey;
    }
  }
  return {
    baselineInitialized: true,
    readSeq,
    dismissedAttention,
  };
}

export function markSessionRead(
  current: SessionReadState,
  session: Pick<Session, 'id' | 'latestPublicSeq' | 'attentionKey'>,
  overrideSeq?: number,
): SessionReadState {
  const targetSeq = Math.max(
    current.readSeq[session.id] ?? 0,
    typeof session.latestPublicSeq === 'number' ? session.latestPublicSeq : 0,
    typeof overrideSeq === 'number' ? overrideSeq : 0,
  );
  const prevSeq = current.readSeq[session.id] ?? 0;
  const prevAtt = current.dismissedAttention[session.id];
  const nextAtt = session.attentionKey || prevAtt;
  if (current.baselineInitialized && targetSeq === prevSeq && nextAtt === prevAtt) {
    return current;
  }
  const readSeq = targetSeq !== prevSeq
    ? { ...current.readSeq, [session.id]: targetSeq }
    : current.readSeq;
  const dismissedAttention = nextAtt && nextAtt !== prevAtt
    ? { ...current.dismissedAttention, [session.id]: nextAtt }
    : current.dismissedAttention;
  return {
    baselineInitialized: true,
    readSeq,
    dismissedAttention,
  };
}

export function computeOwnVisualState(
  session: Session,
  readState: SessionReadState,
  activeSessionId: string | null,
  documentVisible: boolean,
): SidebarVisualState {
  const runningCount = typeof session.runningCount === 'number' ? session.runningCount : 0;
  if (session.busy === true || runningCount > 0) {
    return 'working';
  }
  const isActivelyViewed = documentVisible && activeSessionId === session.id;
  if (session.needsAttention === true) {
    const key = session.attentionKey ?? '';
    const dismissed = readState.dismissedAttention[session.id];
    if (!isActivelyViewed && (!key || dismissed !== key)) {
      return 'attention';
    }
  }
  const latestSeq = typeof session.latestPublicSeq === 'number' ? session.latestPublicSeq : 0;
  const readSeq = readState.readSeq[session.id] ?? 0;
  if (!isActivelyViewed && latestSeq > readSeq) {
    return 'unread';
  }
  return 'idle';
}

function collectSubtreeBest(
  node: SessionTreeNode,
  ownStates: Map<string, SidebarVisualState>,
): { state: SidebarVisualState; runningCount: number } {
  let best: SidebarVisualState = 'idle';
  let runningCount = 0;
  const stack = [...node.children];
  while (stack.length > 0) {
    const item = stack.pop()!;
    const itemState = ownStates.get(item.session.id) ?? 'idle';
    if (PRIORITY[itemState] > PRIORITY[best]) {
      best = itemState;
    }
    const rc = typeof item.session.runningCount === 'number'
      ? item.session.runningCount
      : item.session.busy ? 1 : 0;
    runningCount += rc;
    for (const child of item.children) stack.push(child);
  }
  return { state: best, runningCount };
}

/**
 * Computes effective visual state for every session row. When a parent group is collapsed,
 * hidden descendants' highest-priority state (`working > attention > unread > idle`) rolls up
 * onto the parent row.
 */
export function aggregateSessionVisualStates(
  nodes: Map<string, SessionTreeNode>,
  collapsed: ReadonlySet<string>,
  readState: SessionReadState,
  activeSessionId: string | null,
  documentVisible: boolean,
): Map<string, AggregatedVisualState> {
  const ownStates = new Map<string, SidebarVisualState>();
  for (const [id, node] of nodes) {
    ownStates.set(id, computeOwnVisualState(node.session, readState, activeSessionId, documentVisible));
  }

  const result = new Map<string, AggregatedVisualState>();
  for (const [id, node] of nodes) {
    const own = ownStates.get(id) ?? 'idle';
    const ownRunning = typeof node.session.runningCount === 'number'
      ? node.session.runningCount
      : node.session.busy ? 1 : 0;
    if (collapsed.has(id) && node.children.length > 0) {
      const sub = collectSubtreeBest(node, ownStates);
      if (PRIORITY[sub.state] > PRIORITY[own]) {
        result.set(id, {
          state: sub.state,
          fromDescendant: true,
          runningCount: ownRunning + sub.runningCount,
        });
        continue;
      }
      if (own === 'working') {
        result.set(id, {
          state: 'working',
          fromDescendant: false,
          runningCount: ownRunning + sub.runningCount,
        });
        continue;
      }
    }
    result.set(id, { state: own, fromDescendant: false, runningCount: ownRunning });
  }
  return result;
}

export function statusDescription(agg: AggregatedVisualState): string | null {
  if (agg.state === 'working') {
    if (agg.fromDescendant) return '含子群正在工作';
    return agg.runningCount > 1 ? `正在工作（${agg.runningCount} 位成员）` : '正在工作';
  }
  if (agg.state === 'attention') {
    return agg.fromDescendant ? '含子群需要关注' : '需要关注';
  }
  if (agg.state === 'unread') {
    return agg.fromDescendant ? '含子群有新消息' : '有新消息';
  }
  return null;
}
