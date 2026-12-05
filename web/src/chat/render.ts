// `ChatView` → 屏幕 item 的纯渲染函数（change `web-chat-screen` 任务 3.1 /
// change `improve-chat-tool-experience` 3.1 / design D2）。
//
// 规则（按**用户轮次**归并，而不是按 assistant 消息各画一排工具卡）：
//   1. 一条 user 消息开启一轮；它之后、下一条 user 之前的 assistant 消息都属于这轮；
//   2. 每轮内正文（含非空思考块）按消息顺序出 item，正文非空才出气泡；
//   3. 该轮所有工具活动按 activity.id 去重后收进**一个** `tool-group` item，
//      放在本轮正文之后；中间消息落库的原始 toolCalls 与最终消息聚合的整轮
//      toolCalls 因此只出现一次（历史与 live 落到同一形状）；
//   4. 当前轮的 live 思考 / 未被消息收编的 live 工具并进最后一轮；流式文本作为
//      本轮最后一段正文，仍排在执行过程入口上方；
//   5. 轮次 key 取自 user 消息 id（会话以 assistant 开头时取首条 assistant id），
//      上翻分页不会改变已加载轮次的归属。
import {
  mergeToolModels,
  normalizeMessage,
  type ChatView,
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
  /** 稳定 key（React list 用；展开状态也按它持有）。 */
  key: string;
  kind: ChatItemKind;
  text?: string;
  thinking?: ThinkingCardModel;
  /** 用户消息的附件路径（change `web-management-ui` 2.2）。 */
  attachments?: string[];
  /** `tool-group`：该用户轮的全部工具活动（已按 id 去重、保持首次出现顺序）。 */
  tools?: ToolCardModel[];
  /** `tool-group`：整轮还在生成时报告当前动作；分页/刷新后不变量。 */
  running?: boolean;
  /** `tool-group` 的稳定轮次身份（展开状态按它持有，分页不串轮）。 */
  turnKey?: string;
}

interface TurnDraft {
  key: string;
  user: NormalizedMessage | null;
  bodies: ChatItem[];
  tools: Map<string, ToolCardModel>;
  toolOrder: ToolCardModel[];
}

function createTurn(key: string, user: NormalizedMessage | null): TurnDraft {
  return { key, user, bodies: [], tools: new Map(), toolOrder: [] };
}

function addToolToTurn(turn: TurnDraft, tool: ToolCardModel): void {
  const existing = turn.tools.get(tool.id);
  if (existing !== undefined) {
    // 同一 activity.id：后到的版本覆盖前面（live 的结束状态比历史开始参数新）。
    turn.tools.set(tool.id, tool);
    const index = turn.toolOrder.findIndex((entry) => entry.id === tool.id);
    if (index >= 0) turn.toolOrder[index] = tool;
    return;
  }
  turn.tools.set(tool.id, tool);
  turn.toolOrder.push(tool);
}

function addMessageBody(turn: TurnDraft, message: NormalizedMessage): void {
  for (const block of message.thinking) {
    turn.bodies.push({
      key: `thinking:${message.id}:${block.index}`,
      kind: 'thinking',
      thinking: block,
    });
  }
  if (message.content.trim().length > 0) {
    turn.bodies.push({ key: `assistant:${message.id}`, kind: 'assistant', text: message.content });
  }
  for (const tool of message.toolCalls) addToolToTurn(turn, tool);
}

/** 把消息与 live 活动归并成**用户轮**；返回顺序稳定，live 工具已并进所属轮。 */
function groupTurns(view: ChatView): TurnDraft[] {
  const turns: TurnDraft[] = [];
  let current: TurnDraft | null = null;

  for (const raw of view.messages) {
    const message = normalizeMessage(raw);
    if (message.role === 'user') {
      current = createTurn(`turn:${message.id}`, message);
      turns.push(current);
      continue;
    }
    if (current === null) {
      // 会话以 assistant 开头（没有 user）时，整段前缀归同一个“开场轮”。key 不能取
      // 首条 assistant id：上翻 prepend 更早的 assistant 会换掉首条，展开状态就丢了。
      current = createTurn('turn:start', null);
      turns.push(current);
    }
    addMessageBody(current, message);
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

  for (const block of view.liveThinking) {
    ensureActive().bodies.push({
      key: `live-thinking:${block.index}`,
      kind: 'thinking',
      thinking: block,
    });
  }

  for (const tool of Object.values(view.tools)) {
    let target: TurnDraft | null = null;
    for (let index = turns.length - 1; index >= 0; index -= 1) {
      if (turns[index].tools.has(tool.id)) {
        target = turns[index];
        break;
      }
    }
    const turn = target ?? ensureActive();
    const existing = turn.tools.get(tool.id);
    // live 表里的迟到「开始」不能覆盖消息里已经落定的终态（同 id 合并语义）。
    addToolToTurn(
      turn,
      existing === undefined ? tool : mergeToolModels(existing, tool),
    );
  }

  return turns;
}

/**
 * `ChatView` → 屏幕 item。
 *
 * 工具组只出现在**有工具**的轮次；空正文的中间工具轮不会再产生助手空气泡。
 * 当前轮的流式文本排在执行过程入口之前；有执行过程时运行态由组行统一报告，
 * 不再额外叠一个 generic「正在生成…」（纯文本轮保持原指示）。
 */
export function renderMessages(view: ChatView): ChatItem[] {
  const items: ChatItem[] = [];
  const turns = groupTurns(view);
  const activeTurn = turns.length > 0 ? turns[turns.length - 1] : null;

  for (const turn of turns) {
    if (turn.user !== null) {
      items.push({
        key: `user:${turn.user.id}`,
        kind: 'user',
        text: turn.user.content,
        attachments: turn.user.attachments,
      });
    }
    items.push(...turn.bodies);

    const isActive = turn === activeTurn;
    const hasToolGroup = turn.toolOrder.length > 0;
    if (isActive && view.streamingText.length > 0) {
      items.push({ key: 'streaming', kind: 'streaming', text: view.streamingText });
    } else if (isActive && view.isStreaming && !hasToolGroup) {
      // 有执行过程时，运行状态由工具组那一行统一报（正在执行：… / 正在生成答复），
      // 不再额外叠一个 generic 的「正在生成…」；纯文本轮仍保留原指示。
      items.push({ key: 'streaming-indicator', kind: 'indicator' });
    }

    if (hasToolGroup) {
      items.push({
        key: `tool-group:${turn.key}`,
        kind: 'tool-group',
        turnKey: turn.key,
        tools: turn.toolOrder,
        running: isActive && view.isStreaming,
      });
    }
  }

  // 没有消息 / live 活动时仍要保留流式文本与“正在生成”指示（既有行为：
  // `agent.streaming=false` 与最后一条 assistant.message 的到达顺序并非严格）。
  if (items.length === 0) {
    if (view.streamingText.length > 0) {
      items.push({ key: 'streaming', kind: 'streaming', text: view.streamingText });
    } else if (view.isStreaming) {
      items.push({ key: 'streaming-indicator', kind: 'indicator' });
    }
  }

  return items;
}
