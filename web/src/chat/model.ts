// 消息 / 工具 / 思考的**归一**层（change `web-chat-screen` 任务 3.1 / design D7）。
//
// live 与 history 拿到的形状不同（见 design D7）：
//   - live 的 tool.call/tool.result 是 `ToolCallActivity.toJson()`：`toolName/status/
//     result/resultPreview`，状态缺省 `executing`；
//   - 中间助手消息落库时 toolCalls 是原始 `{type,id,name,input}`（工具还没跑），
//     工具结果回来后富化写库但**不再发 assistant.message**；
//   - 最终助手消息的 toolCalls 是整轮并集（与中间消息重叠）；
//   - thinking 在 live 事件里带 index，在 history 的 thinkingJson 里没有 index。
//
// 这里只做"把两种形状变成同一种"，不渲染（渲染在 `render.ts`）。不丢内容：
// 解析不出的字段保留原值/占位，不静默抹掉。

export type ToolStatus = 'executing' | 'done' | 'error';

/** 搜索结果的一节（`ResultSection.toJson()`，change `improve-chat-tool-experience` 3.3）。 */
export interface ResultItemModel {
  title: string | null;
  url: string | null;
  content: string | null;
}

export interface ResultSectionModel {
  label: string;
  error: string | null;
  items: ResultItemModel[];
}

/** edit_file 的一处真实改动（`EditHunk.toJson()` 的 snake_case 字段）。 */
export interface EditHunkModel {
  startLine: number;
  oldText: string;
  newText: string;
}

/** 工具卡所属会话的身份（change `browser-headless-panel` 任务 6.1）。
 *
 * 单聊：`sessionId`。群成员：`sessionId` = 组 id，另带 `groupId` + `memberId`
 * （成员事件 payload 已有这两个字段）。「看页面」入口据此发 `browser.screenshot`，
 * 核心再构造成员句柄（MUST NOT 把组 id 当成员 context 名）。 */
export interface ToolIdentity {
  sessionId?: string;
  groupId?: string;
  memberId?: string;
}

export interface ToolCardModel {
  videoRead?: Record<string,unknown>;
  videoJobId?: string;
  messageSeq?: number;
  detailRef?: string;
  detailMessageId?: string;
  displayTurnId?: string;
  id: string;
  toolName: string;
  input: Record<string, unknown>;
  /**
   * `false` = 这条活动没有收到过开始参数（旧记录缺字段 / 结束先到）。
   * 界面必须显示「参数信息不可用」，MUST NOT 把未知当成确认无参数。
   */
  inputAvailable: boolean;
  status: ToolStatus;
  result: string | null;
  resultPreview: string | null;
  /** 搜索结果的结构化分节（旧记录没有该字段 ⇒ 空数组，回退到原文）。 */
  resultSections: ResultSectionModel[];
  /** edit_file 的真实差异；旧记录没有 ⇒ 空数组。 */
  hunks: EditHunkModel[];
  /** sidecar 因体积过大省略差异时的原因（如 `too large`）。 */
  hunksOmitted: string | null;
  /**
   * `read_image` 的工具结果图片路径。**只用于受控 RPC 的归属查询**：
   * 页面 MUST NOT 直接把该路径交给 `<img>` 或任意文件读取接口。
   */
  imagePath: string | null;
  /** 所属会话 id（单聊 = 会话 id；群成员卡 = 组 id）。 */
  sessionId?: string;
  /** 群成员身份（单聊卡没有这两项）。 */
  groupId?: string;
  memberId?: string;
}

export interface ThinkingCardModel {
  index: number;
  text: string;
  signature?: string | null;
}

export type DisplayPart = {
  turnId: string;
  id: string;
  order: number;
} & (
  | { kind: 'text'; text: string }
  | { kind: 'thinking'; text: string; index?: number; signature?: string | null }
  | { kind: 'tool'; toolId: string }
);

export function isDisplayPart(value: unknown): value is DisplayPart {
  const part = asRecord(value);
  if (!part || typeof part.turnId !== 'string' || typeof part.id !== 'string'
    || typeof part.order !== 'number' || !Number.isFinite(part.order)) return false;
  if (part.kind === 'tool') return typeof part.toolId === 'string';
  return (part.kind === 'text' || part.kind === 'thinking') && typeof part.text === 'string';
}

export function displayPartKey(part: DisplayPart): string {
  return JSON.stringify([part.turnId, part.id, part.kind === 'thinking' ? part.index ?? 0 : null]);
}

export function messageDisplayParts(message: RawMessage): DisplayPart[] {
  return Array.isArray(message.displayParts) ? message.displayParts.filter(isDisplayPart) : [];
}

export function toolActivityKey(tool: ToolCardModel): string {
  return tool.displayTurnId === undefined ? tool.id : JSON.stringify([tool.displayTurnId, tool.id]);
}

function messageTurnIds(messages: RawMessage[]): (string | undefined)[] {
  let turnId: string | undefined;
  return messages.map((message) => {
    if (message.role === 'user') turnId = message.id;
    return messageDisplayParts(message)[0]?.turnId ?? turnId;
  });
}

/** 线上消息形状（`serializeMessage`：驼峰，toolCalls/thinking 已解码）。 */
export interface RawMessage {
  imagesSupportedAtSend?: boolean;
  attachment_ids?: string[];
  id: string;
  role: 'user' | 'assistant';
  content: string;
  seq?: number | null;
  sessionId?: string;
  toolCalls?: unknown;
  thinking?: unknown;
  createdAt?: number;
  isFinal?: boolean;
  displayParts?: DisplayPart[] | null;
  /** 附件路径（change `web-management-ui` 2.2）：渲染缩略图要靠 `attachment.read`。 */
  attachments?: string[];
  /** 消息作者（群成员 id；用户消息 / 单聊为 null）。change `browser-headless-panel`：
   * 历史消息里的成员工具卡要靠它恢复 memberId（groupId 由消息的 sessionId 给出）。 */
  author?: string | null;
}

export interface NormalizedMessage {
  imagesSupportedAtSend?: boolean;
  id: string;
  role: 'user' | 'assistant';
  content: string;
  seq: number | null;
  toolCalls: ToolCardModel[];
  thinking: ThinkingCardModel[];
  attachments: string[];
}

export interface ChatView {
  liveDisplayParts?: DisplayPart[];
  /** 已落定的消息（history 页 + live 的 user.message/assistant.message）。 */
  messages: RawMessage[];
  /** live 工具事件（还没并进任何消息的那些，按 id）。 */
  tools: Record<string, ToolCardModel>;
  /** 当前轮的 live 思考块（带 index，按 index 合并/累加）。 */
  liveThinking: ThinkingCardModel[];
  /** 当前轮的流式文本缓冲（每条 assistant.message 落定时清空）。 */
  streamingText: string;
  /** 整轮流式态（只信 agent.streaming，不用 turn.completed）。 */
  isStreaming: boolean;
  /** 外部执行器首字前的实时准备阶段文案（非持久化，出字/结束即清空）。 */
  streamingPhase?: string;
}

export const emptyChatView: ChatView = {
  messages: [],
  tools: {},
  liveThinking: [],
  streamingText: '',
  isStreaming: false,
};

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function asToolStatus(value: unknown, hasResult: boolean): ToolStatus {
  if (value === 'done' || value === 'error' || value === 'executing') return value;
  // 旧记录可能没有 status 但已经带结果文本：有结果就不能再显示“执行中”。
  return hasResult ? 'done' : 'executing';
}

function asStringOrNull(value: unknown): string | null {
  return typeof value === 'string' ? value : null;
}

function asPositiveInt(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : null;
}

function normalizeResultItems(raw: unknown): ResultItemModel[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry) => {
    const record = asRecord(entry);
    if (!record) return [];
    const title = asStringOrNull(record.title);
    const url = asStringOrNull(record.url);
    const content = asStringOrNull(record.content);
    if (title === null && url === null && content === null) return [];
    return [{ title, url, content }];
  });
}

function normalizeResultSections(raw: unknown): ResultSectionModel[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry) => {
    const record = asRecord(entry);
    if (!record) return [];
    const label = asStringOrNull(record.label) ?? '';
    const rawError = asStringOrNull(record.error);
    const error = rawError !== null && rawError.length > 0 ? rawError : null;
    const items = normalizeResultItems(record.items);
    // 一节没有任何可见内容才丢弃；有 items/error 但缺 label 时用占位，不静默丢内容。
    if (label.length === 0 && items.length === 0 && error === null) return [];
    return [
      {
        label: label.length > 0 ? label : '（未命名来源）',
        error,
        items,
      },
    ];
  });
}

function normalizeHunks(raw: unknown): EditHunkModel[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry) => {
    const record = asRecord(entry);
    if (!record) return [];
    const startLine = asPositiveInt(record.start_line ?? record.startLine);
    const oldText = asStringOrNull(record.old_text ?? record.oldText);
    const newText = asStringOrNull(record.new_text ?? record.newText);
    if (startLine === null || oldText === null || newText === null) return [];
    return [{ startLine, oldText, newText }];
  });
}

/** 工具图片只接受 `{path}` 形状（与核心 `ToolCallActivity.imageJson` 一致）。 */
function normalizeImagePath(raw: unknown): string | null {
  const record = asRecord(raw);
  if (!record) return null;
  const path = asStringOrNull(record.path);
  return path !== null && path.length > 0 ? path : null;
}

/**
 * toolCalls → 工具卡模型（`name` → `toolName`，缺 status 补 `executing`，按 id 去重）。
 *
 * 去重规则：同一个 id 走 [mergeToolModels]（结束结果覆盖开始，但迟到的开始不能
 * 把已终止状态降回执行中，也不能擦掉已有参数/结果）。
 *
 * `identity`（change `browser-headless-panel` 6.1）：live 工具事件带事件信封上的
 * `sessionId`/`groupId`/`memberId`；历史消息带消息自身的 `sessionId` + `author`
 * （群成员消息 author 非空 ⇒ groupId = sessionId、memberId = author）。
 */
export function normalizeToolCalls(
  raw: unknown,
  identity?: ToolIdentity,
): ToolCardModel[] {
  if (!Array.isArray(raw)) return [];
  const byId = new Map<string, ToolCardModel>();
  raw.forEach((entry, index) => {
    const record = asRecord(entry);
    if (!record) return;
    const rawId = record.id;
    const id = typeof rawId === 'string' && rawId.length > 0 ? rawId : `tool-${index}`;
    const name = record.toolName ?? record.name;
    // 旧记录可能连 `input` 键都没有：那是“参数信息不可用”，不是“确认无参数”。
    const input = asRecord(record.input);
    const inputAvailable =
      typeof record.inputAvailable === 'boolean'
        ? record.inputAvailable
        : input !== null;
    const result = asStringOrNull(record.result);
    const resultPreview = asStringOrNull(record.resultPreview) ?? result;
    const resultSections = normalizeResultSections(record.resultSections);
    const hunks = normalizeHunks(record.hunks);
    const imagePath = normalizeImagePath(record.image);
    // 旧记录可能没有 status，但结果正文 / 差异 / 来源 / 图片任一存在就说明已结束。
    const hasResult =
      result !== null ||
      resultPreview !== null ||
      resultSections.length > 0 ||
      hunks.length > 0 ||
      imagePath !== null;
    const tool: ToolCardModel = {
      id,
      ...(typeof record.videoJobId==='string' ? {videoJobId:record.videoJobId} : {}),
      ...(asRecord(record.videoRead) ? {videoRead:asRecord(record.videoRead)!} : {}),
      detailRef: asStringOrNull(record.detailRef) ?? undefined,
      detailMessageId: asStringOrNull(record.detailMessageId) ?? undefined,
      toolName: typeof name === 'string' && name.length > 0 ? name : 'unknown',
      input: input ?? {},
      inputAvailable,
      status: asToolStatus(record.status, hasResult),
      result,
      resultPreview,
      resultSections,
      hunks,
      hunksOmitted: asStringOrNull(record.hunksOmitted),
      imagePath,
      sessionId: asStringOrNull(identity?.sessionId) ?? undefined,
      groupId: asStringOrNull(identity?.groupId) ?? undefined,
      memberId: asStringOrNull(identity?.memberId) ?? undefined,
    };
    const previous = byId.get(id);
    byId.set(id, previous === undefined ? tool : mergeToolModels(previous, tool));
  });
  return [...byId.values()];
}

/** thinking 块 → 模型（index 缺省按数组位置派生，`thinking`/`text` 两种字段都认）。 */
export function normalizeThinking(raw: unknown): ThinkingCardModel[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry, position) => {
    const record = asRecord(entry);
    if (!record) return [];
    const rawIndex = record.index;
    const index = typeof rawIndex === 'number' ? rawIndex : position;
    const text = record.thinking ?? record.text;
    return [
      {
        index,
        text: typeof text === 'string' ? text : '',
        signature: asStringOrNull(record.signature),
      },
    ];
  });
}

export function normalizeMessage(raw: RawMessage): NormalizedMessage {
  const sessionId = asStringOrNull(raw.sessionId) ?? undefined;
  const author = asStringOrNull(raw.author) ?? undefined;
  // 群成员消息：author 非空 ⇒ 组 id 就是消息的 sessionId，成员 id 是 author。
  // 单聊消息 author 为 null：cards 只带 sessionId（够路由，不多带假身份）。
  const identity: ToolIdentity = author
    ? { sessionId, groupId: sessionId, memberId: author }
    : { sessionId };
  return {
    id: raw.id,
    role: raw.role,
    content: typeof raw.content === 'string' ? raw.content : '',
    seq: typeof raw.seq === 'number' ? raw.seq : null,
    toolCalls: normalizeToolCalls(raw.toolCalls, identity),
    thinking: normalizeThinking(raw.thinking),
    ...(typeof raw.imagesSupportedAtSend === 'boolean' && { imagesSupportedAtSend: raw.imagesSupportedAtSend }),
    attachments: Array.isArray(raw.attachments)
      ? raw.attachments.filter((path): path is string => typeof path === 'string')
      : [],
  };
}

/**
 * 按 id 合并消息：已存在的用新版本替换（保留原位置），新消息追加到末尾。
 *
 * 分页（上翻插到前面由调用方处理顺序）、重连重拉、live 追加都走这一份规则，
 * 避免同一 id 渲染两遍。
 */
export function mergeMessages(existing: RawMessage[], incoming: RawMessage[]): RawMessage[] {
  const positions = new Map<string, number>();
  const merged = existing.slice();
  merged.forEach((message, index) => positions.set(message.id, index));
  for (const message of incoming) {
    const position = positions.get(message.id);
    if (position === undefined) {
      positions.set(message.id, merged.length);
      merged.push(message);
    } else {
      merged[position] = message;
    }
  }
  return merged;
}

/**
 * 同 activity.id 的两条工具记录合并（live 事件可交错 / 重复）：
 *   - 后到的「开始」不能把已终止的状态降回执行中，也不能擦掉结果；
 *   - 后到的「结束」以新状态/结果为准，但缺参数时沿用已有的开始参数；
 *   - 结构化字段与身份缺哪边补哪边。
 */
export function mergeToolModels(
  existing: ToolCardModel,
  incoming: ToolCardModel,
): ToolCardModel {
  const incomingIsStart = incoming.status === 'executing';
  const keepTerminal = incomingIsStart && existing.status !== 'executing';
  const base = keepTerminal ? existing : incoming;
  const hasIncomingInput = Object.keys(incoming.input ?? {}).length > 0;
  const incomingSections = incoming.resultSections ?? [];
  const incomingHunks = incoming.hunks ?? [];
  const useIncomingStructured = !keepTerminal;
  return {
    ...base,
    toolName:
      incoming.toolName !== 'unknown' ? incoming.toolName : existing.toolName,
    input: hasIncomingInput ? incoming.input : existing.input,
    inputAvailable: existing.inputAvailable || incoming.inputAvailable,
    status: base.status,
    result: keepTerminal ? existing.result : (incoming.result ?? existing.result),
    resultPreview: keepTerminal
      ? existing.resultPreview
      : (incoming.resultPreview ?? existing.resultPreview),
    resultSections:
      useIncomingStructured && incomingSections.length > 0
        ? incomingSections
        : (existing.resultSections ?? []),
    hunks:
      useIncomingStructured && incomingHunks.length > 0
        ? incomingHunks
        : (existing.hunks ?? []),
    hunksOmitted: incoming.hunksOmitted ?? existing.hunksOmitted,
    imagePath: incoming.imagePath ?? existing.imagePath,
    sessionId: incoming.sessionId ?? existing.sessionId,
    groupId: incoming.groupId ?? existing.groupId,
    memberId: incoming.memberId ?? existing.memberId,
    displayTurnId: incoming.displayTurnId ?? existing.displayTurnId,
  };
}

/** 把一条工具事件合并进消息里同 id 的 toolCall；没有匹配则返回 null。 */
export function updateToolInMessages(
  messages: RawMessage[],
  tool: ToolCardModel,
): RawMessage[] | null {
  let changed = false;
  const turns = tool.displayTurnId === undefined ? null : messageTurnIds(messages);
  const next = messages.map((message, index) => {
    if (turns && turns[index] !== tool.displayTurnId) return message;
    if (!Array.isArray(message.toolCalls)) return message;
    let messageChanged = false;
    const toolCalls = message.toolCalls.map((entry) => {
      const record = asRecord(entry);
      if (!record) return entry;
      const id = typeof record.id === 'string' ? record.id : '';
      if (id !== tool.id) return entry;
      messageChanged = true;
      const [existing] = normalizeToolCalls([record]);
      const merged = existing === undefined ? tool : mergeToolModels(existing, tool);
      return {
        ...record,
        // 统一成富化形状，历史与 live 落到同一个 toolCalls 形状上。同 id 的迟到
        // 「开始」不能把已经结束的状态/结果降级（事件可交错、可重复）。
        toolName: merged.toolName,
        input: merged.input,
        inputAvailable: merged.inputAvailable,
        status: merged.status,
        result: merged.result,
        resultPreview: merged.resultPreview,
        resultSections: merged.resultSections,
        hunks: merged.hunks,
        hunksOmitted: merged.hunksOmitted,
        image: merged.imagePath === null ? record.image : { path: merged.imagePath },
        // 身份必须一起并进消息：否则「并进消息」之后重新渲染的工具卡会丢掉
        // sessionId/groupId/memberId，「看页面」入口的路由就错了。live 事件缺身份
        // 时保留历史记录已有的身份（不能用一个缺失值把路由擦掉）。
        sessionId: merged.sessionId ?? asStringOrNull(record.sessionId),
        groupId: merged.groupId ?? asStringOrNull(record.groupId),
        memberId: merged.memberId ?? asStringOrNull(record.memberId),
      };
    });
    if (!messageChanged) return message;
    changed = true;
    return { ...message, toolCalls };
  });
  return changed ? next : null;
}

/** 消息里已经带上这些工具 id 时，把 live 的孤儿工具卡丢掉（否则重复渲染）。 */
export function dropToolsMergedIntoMessages(
  tools: Record<string, ToolCardModel>,
  messages: RawMessage[],
): Record<string, ToolCardModel> {
  const mergedIds = new Set<string>();
  const turns = messageTurnIds(messages);
  for (const [index, message] of messages.entries()) {
    for (const tool of normalizeToolCalls(message.toolCalls)) {
      mergedIds.add(tool.id);
      mergedIds.add(toolActivityKey({ ...tool, displayTurnId: turns[index] }));
    }
  }
  const remaining: Record<string, ToolCardModel> = {};
  for (const [id, tool] of Object.entries(tools)) {
    if (!mergedIds.has(id)) remaining[id] = tool;
  }
  return remaining;
}
