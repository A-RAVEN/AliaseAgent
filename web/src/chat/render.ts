import {
  displayPartKey,
  messageDisplayParts,
  mergeToolModels,
  normalizeMessage,
  type ChatView,
  type DisplayPart,
  type NormalizedMessage,
  type ThinkingCardModel,
  type ToolCardModel,
} from './model';

export { emptyChatView } from './model';
export type { ChatView } from './model';

export type ChatItemKind =
  | 'user'
  | 'assistant'
  | 'tool-group'
  | 'thinking'
  | 'streaming'
  | 'indicator';

export interface ChatItem {
  imagesSupportedAtSend?: boolean;
  referenceSeq?: number;
  savedImages?: { sessionId: string; ids: string[] };
  /** 稳定 key（React list 用；展开状态也按它持有）。 */
  key: string;
  kind: ChatItemKind;
  text?: string;
  thinking?: ThinkingCardModel;
  /** 用户消息的附件路径（change `web-management-ui` 2.2）。 */
  attachments?: string[];
  /** `tool-group`：相邻工具活动，按首次出现顺序排列。 */
  tools?: ToolCardModel[];
  /** `tool-group`：整轮还在生成时报告当前动作；分页/刷新后不变量。 */
  running?: boolean;
  /** `tool-group` 的稳定轮次身份（工具详情展开状态由此隔离）。 */
  turnKey?: string;
  /** `indicator`：外部执行器首字前的实时阶段文案（缺省渲染「正在生成…」）。 */
  label?: string;
}

/** Keep the mounted row when a page reveals an earlier member of its tool group. */
export function retainToolGroupKeys(items: ChatItem[], previous: ChatItem[]): ChatItem[] {
  const previousByMember = new Map<string, string>();
  const memberKey = (item: ChatItem, id: string) => JSON.stringify([item.turnKey, id]);
  for (const item of previous) {
    for (const tool of item.tools ?? []) previousByMember.set(memberKey(item, tool.id), item.key);
  }
  const currentKeys = new Set(items.map((item) => item.key));
  const claimed = new Set<string>();
  return items.map((item) => {
    for (const tool of item.tools ?? []) {
      const key = previousByMember.get(memberKey(item, tool.id));
      if (key && !claimed.has(key) && (key === item.key || !currentKeys.has(key))) {
        claimed.add(key);
        return { ...item, key };
      }
    }
    return item;
  });
}

interface TurnDraft {
  key: string;
  user: NormalizedMessage | null;
  legacy: (ChatItem | string)[];
  parts: Map<string, { part: DisplayPart; live: boolean; referenceSeq?: number; savedImages?: ChatItem['savedImages'] }>;
  tools: Map<string, ToolCardModel>;
}

function createTurn(key: string, user: NormalizedMessage | null): TurnDraft {
  return { key, user, legacy: [], parts: new Map(), tools: new Map() };
}

function addToolToTurn(turn: TurnDraft, tool: ToolCardModel): void {
  const existing = turn.tools.get(tool.id);
  turn.tools.set(tool.id, existing ? mergeToolModels(existing, tool) : tool);
}

function addMessageBody(turn: TurnDraft, message: NormalizedMessage, savedImages?: ChatItem['savedImages']): void {
  for (const block of message.thinking) {
    if (!block.text.trim()) continue;
    turn.legacy.push({
      key: `thinking:${message.id}:${block.index}`,
      kind: 'thinking',
      thinking: block,
    });
  }
  if (message.content.trim().length > 0) {
    turn.legacy.push({ key: `assistant:${message.id}`, kind: 'assistant', text: message.content,
      ...(message.seq != null && {referenceSeq: message.seq}),
      ...(savedImages && { savedImages }) });
  }
}

/** 把消息与 live 活动归并成**用户轮**；返回顺序稳定，live 工具已并进所属轮。 */
function groupTurns(view: ChatView): TurnDraft[] {
  const turns: TurnDraft[] = [];
  const owners = new Map<string, TurnDraft>();
  let current: TurnDraft | null = null;

  for (const [index, raw] of view.messages.entries()) {
    const message = normalizeMessage(raw);
    if (message.role === 'user') {
      current = createTurn(`turn:${message.id}`, message);
      turns.push(current);
      owners.set(message.id, current);
      continue;
    }
    if (current === null) {
      // 会话以 assistant 开头（没有 user）时，整段前缀归同一个“开场轮”。key 不能取
      // 首条 assistant id：上翻 prepend 更早的 assistant 会换掉首条，展开状态就丢了。
      current = createTurn('turn:start', null);
      turns.push(current);
    }
    const parts = messageDisplayParts(raw);
    const savedImages = raw.sessionId && raw.attachment_ids?.length
      ? { sessionId: raw.sessionId, ids: raw.attachment_ids } : undefined;
    if (parts.length > 0) {
      for (const part of parts) {
        owners.set(part.turnId, current);
        const ids = part.kind === 'text'
          ? savedImages?.ids.filter(id => part.text.includes('(attachment:' + id + ')')) : undefined;
        current.parts.set(displayPartKey(part), { part, live: false, ...(raw.seq != null && {referenceSeq: raw.seq}),
          ...(savedImages && ids?.length && { savedImages: { ...savedImages, ids } }) });
      }
    } else {
      addMessageBody(current, message, savedImages);
      const hasLaterAssistant = view.messages[index + 1]?.role === 'assistant';
      if (raw.isFinal === false || (raw.isFinal !== true && hasLaterAssistant)) {
        current.legacy.push(...message.toolCalls.map((tool) => tool.id));
      }
    }
    for (const tool of message.toolCalls) addToolToTurn(current, tool);
  }

  // live 活动并进它所属的轮：优先找已包含同 id 的那一轮（迟到的 tool.result /
  // tool.call 不能因为分页或消息落定而被挪到别的轮）；找不到才并进当前最后一轮。
  let active = turns.length > 0 ? turns[turns.length - 1] : null;
  const ensureActive = (): TurnDraft => {
    if (active === null) {
      const created = createTurn('turn:live', null);
      active = created;
      turns.push(created);
      return created;
    }
    return active;
  };

  for (const { index, text, signature } of view.liveThinking) {
    if (!text.trim()) continue;
    ensureActive().legacy.push({
      key: `live-thinking:${index}`,
      kind: 'thinking',
      thinking: { index, text, signature },
    });
  }

  for (const part of view.liveDisplayParts ?? []) {
    const target = owners.get(part.turnId)
      ?? (part.kind === 'tool' ? turns.find((turn) => turn.tools.has(part.toolId)) : undefined)
      ?? ensureActive();
    owners.set(part.turnId, target);
    const key = displayPartKey(part);
    if (!target.parts.has(key)) target.parts.set(key, { part, live: true });
  }

  for (const tool of Object.values(view.tools)) {
    const target = tool.displayTurnId === undefined
      ? turns.slice().reverse().find((turn) => turn.tools.has(tool.id))
      : owners.get(tool.displayTurnId);
    addToolToTurn(target ?? ensureActive(), tool);
  }

  return turns;
}

function orderedTurnItems(
  turn: TurnDraft,
  streamingText: string,
  running: boolean,
  streamingPhase?: string,
): ChatItem[] {
  const items: ChatItem[] = [];
  const seenTools = new Set<string>();
  const parts = [...turn.parts.values()].sort((a, b) => a.part.order - b.part.order);
  const turnKey = parts.length ? `turn:${parts[0].part.turnId}` : turn.key;
  const hasPositions = parts.length > 0 || turn.legacy.some((item) => typeof item === 'string');
  let group: ChatItem | undefined;
  const addTool = (id: string) => {
    const tool = turn.tools.get(id);
    if (!tool || seenTools.has(id)) return;
    seenTools.add(id);
    if (!group) {
      const key = hasPositions ? `tool-group:${turnKey}:${id}` : `tool-group:${turnKey}`;
      group = { key, kind: 'tool-group', tools: [], turnKey, running: false };
      items.push(group);
    }
    group.tools!.push(tool);
  };
  const addBody = (item: ChatItem) => {
    group = undefined;
    items.push(item);
  };

  for (const item of turn.legacy) {
    if (typeof item === 'string') addTool(item);
    else addBody(item);
  }
  for (const { part, live, savedImages, referenceSeq } of parts) {
    if (part.kind === 'tool') {
      addTool(part.toolId);
      continue;
    }
    if (!part.text.trim()) continue;
    const key = `display:${displayPartKey(part)}`;
    addBody(part.kind === 'thinking'
      ? { key, kind: 'thinking', thinking: { text: part.text, index: part.index ?? 0, signature: part.signature } }
      : { key, kind: live ? 'streaming' : 'assistant', text: part.text,
          ...(referenceSeq != null && {referenceSeq}),
          ...(savedImages && { savedImages }) });
  }
  if (streamingText.trim()) addBody({ key: 'streaming', kind: 'streaming', text: streamingText });
  if (parts.length === 0) {
    for (const id of turn.tools.keys()) addTool(id);
  }
  if (running) {
    const groups = items.filter((item) => item.kind === 'tool-group');
    const activeGroup = groups.slice().reverse().find((item) => item.tools?.some((tool) => tool.status === 'executing'))
      ?? groups.at(-1);
    if (activeGroup) activeGroup.running = true;
    else if (!items.some((item) => item.kind === 'streaming')) {
      items.push({
        key: 'streaming-indicator',
        kind: 'indicator',
        ...(streamingPhase ? { label: streamingPhase } : {}),
      });
    }
  }
  return items;
}

export function renderMessages(view: ChatView): ChatItem[] {
  const items: ChatItem[] = [];
  const turns = groupTurns(view);
  const activeTurn = turns.length > 0 ? turns[turns.length - 1] : null;

  for (const turn of turns) {
    if (turn.user !== null) {
      items.push({
        key: `user:${turn.user.id}`,
        kind: 'user',
        imagesSupportedAtSend: turn.user.imagesSupportedAtSend,
        text: turn.user.content,
        ...(turn.user.seq != null && {referenceSeq: turn.user.seq}),
        attachments: turn.user.attachments,
      });
    }
    const isActive = turn === activeTurn;
    items.push(
      ...orderedTurnItems(
        turn,
        isActive ? view.streamingText : '',
        isActive && view.isStreaming,
        isActive ? view.streamingPhase : undefined,
      ),
    );
  }

  // 没有消息 / live 活动时仍要保留流式文本与“正在生成”指示（既有行为：
  // `agent.streaming=false` 与最后一条 assistant.message 的到达顺序并非严格）。
  if (items.length === 0) {
    if (view.streamingText.trim().length > 0) {
      items.push({ key: 'streaming', kind: 'streaming', text: view.streamingText });
    } else if (view.isStreaming) {
      items.push({
        key: 'streaming-indicator',
        kind: 'indicator',
        ...(view.streamingPhase ? { label: view.streamingPhase } : {}),
      });
    }
  }

  return items;
}
