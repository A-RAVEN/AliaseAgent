import { mergeToolModels, normalizeThinking, normalizeToolCalls, type ToolCardModel } from '../chat/model';
import type { AgentEvent, Message } from '../protocol';
import type { GroupActivity } from './activity';

interface ToolStart {
  startedAfterSeq: number;
  startOrder: number;
}

export interface MemberLiveTool {
  runId: string;
  tool: ToolCardModel;
  start?: ToolStart;
  persistedSeq?: number | null;
}

function callKey(runId: string, toolId: string): string {
  return JSON.stringify([runId, toolId]);
}

interface RawCall {
  id?: unknown;
  runId?: unknown;
  jobId?: unknown;
  startedAfterSeq?: unknown;
  startOrder?: unknown;
}

function toolStart(call?: RawCall): ToolStart | undefined {
  const seq = call?.startedAfterSeq;
  const order = call?.startOrder;
  return typeof seq === 'number' && Number.isSafeInteger(seq)
    && typeof order === 'number' && Number.isSafeInteger(order)
    ? { startedAfterSeq: seq, startOrder: order }
    : undefined;
}

export function mergeMemberToolEvent(
  previous: Record<string, MemberLiveTool>,
  event: AgentEvent,
): Record<string, MemberLiveTool> {
  const { data, groupId, memberId } = event;
  if (!groupId || !memberId || typeof data.runId !== 'string' || typeof data.id !== 'string') return previous;
  const [tool] = normalizeToolCalls([data], { sessionId: groupId, groupId, memberId });
  const key = JSON.stringify([memberId, data.runId, tool.id]);
  const existing = previous[key];
  return {
    ...previous,
    [key]: {
      runId: data.runId,
      tool: existing ? mergeToolModels(existing.tool, tool) : tool,
      start: existing?.start ?? toolStart(data),
    },
  };
}

function rawCalls(message: Message): RawCall[] {
  return Array.isArray(message.toolCalls) ? message.toolCalls : [];
}

export function removePersistedMemberTools(
  previous: Record<string, MemberLiveTool>,
  messages: readonly Message[],
  persistedEvent=false,
): Record<string, MemberLiveTool> {
  const persisted = new Map(messages.flatMap((message) => rawCalls(message)
    .map((call) => [JSON.stringify([message.author, call?.runId, call?.id]), toolStart(call)] as const)));
  const retained = Object.entries(previous).filter(([key, call]) =>
    (call.tool.status === "executing" && call.tool.toolName === "run_command") || !persisted.has(key) || (!persistedEvent && call.start !== undefined && persisted.get(key) === undefined));
  return retained.length === Object.keys(previous).length ? previous : Object.fromEntries(retained);
}

interface PrivateSegment {
  key: string;
  author: string | null;
  seq: number | null;
  content: string;
  thinking: ReturnType<typeof normalizeThinking>;
  tools: ToolCardModel[];
  runId: string | null;
}

function toolSegment({ runId, tool, persistedSeq }: MemberLiveTool): PrivateSegment {
  return {
    key: callKey(runId, tool.id), author: tool.memberId ?? null, seq: persistedSeq ?? null,
    content: '', thinking: [], tools: [tool], runId,
  };
}

export function memberPrivateSegments(
  messages: Message[],
  groupId: string,
  liveTools: MemberLiveTool[],
  activities: GroupActivity[],
) {
  const completions = new Map<string, {status:string; exit_code:number; duration_ms:number}>();
  for (const m of messages) {
    if (!m.id.startsWith('job-settled-') || !m.content.startsWith('[运行时通知 job-settled] ')) continue;
    try {
      const notice = JSON.parse(m.content.slice('[运行时通知 job-settled] '.length).split('\n')[0]);
      if (notice.kind === 'job-settled' && 'job-settled-' + notice.job_id === m.id) {
        completions.set(notice.job_id, notice);
      }
    } catch { /* Keep the original text if an old notification cannot be parsed. */ }
  }
  const pending = new Map(liveTools.map((entry) => [callKey(entry.runId, entry.tool.id), entry]));
  const positioned = new Map<string, MemberLiveTool & { start: ToolStart }>();
  const rows: PrivateSegment[] = [];
  const unpositionedRuns = new Set<string>();

  for (const message of messages) {
    const thinking = normalizeThinking(message.thinking).filter((block) => block.text.trim());
    const calls = rawCalls(message);
    const tools = normalizeToolCalls(calls, {
      sessionId: groupId,
      groupId,
      memberId: message.author ?? undefined,
    }).flatMap((tool) => {
      if (message.seq) tool.messageSeq=message.seq;
      const call = calls.find((entry) => entry?.id === tool.id);
      const runId = call?.runId;
      if (typeof runId !== 'string') return [tool];

      const key = callKey(runId, tool.id);
      const previous = positioned.get(key) ?? pending.get(key);
      pending.delete(key);
      const settled = typeof call?.jobId === 'string' ? completions.get(call.jobId) : undefined;
      const merged = previous ? (call?.jobId ? mergeToolModels(tool, previous.tool) : mergeToolModels(previous.tool, tool)) : {...tool};
      if (settled) {
        merged.status = settled.status === 'done' ? 'done' : 'error';
        merged.result = (merged.result ?? '') + '\n[exit code: ' + settled.exit_code + ']';
      }
      const start = toolStart(call) ?? previous?.start;
      if (!start) {
        unpositionedRuns.add(runId);
        return [merged];
      }
      positioned.set(key, { runId, tool: merged, start, persistedSeq: previous?.persistedSeq ?? message.seq });
      return [];
    });
    const firstRunId = calls[0]?.runId;
    const hasBody = Boolean(message.content.trim()) || thinking.length > 0;
    const runId = !hasBody && tools.length > 0 && typeof firstRunId === 'string'
      && calls.every((call) => call?.runId === firstRunId) ? firstRunId : null;
    if (!hasBody && tools.length === 0 && calls.length > 0) continue;
    rows.push({
      key: runId ? callKey(runId, tools[0].id) : 'message:' + message.id,
      author: message.author, seq: message.seq, content: message.content,
      thinking, tools, runId,
    });
  }

  for (const [key, entry] of pending) {
    if (entry.start) positioned.set(key, { ...entry, start: entry.start });
    else {
      unpositionedRuns.add(entry.runId);
      rows.push(toolSegment(entry));
    }
  }

  const knownOrders = new Set([...positioned.values()].map(({ start }) => start.startOrder));
  for (const activity of activities) {
    if (activity.status !== 'executing' || knownOrders.has(activity.order)
      || unpositionedRuns.has(activity.runId)) continue;
    const [tool] = normalizeToolCalls([activity], { sessionId: groupId, groupId, memberId: activity.memberId });
    positioned.set(callKey(activity.runId, activity.id), {
      runId: activity.runId, tool,
      start: { startedAfterSeq: activity.afterSeq, startOrder: activity.order },
    });
  }

  const orderedCalls = [...positioned.values()].sort((a, b) =>
    a.start.startedAfterSeq - b.start.startedAfterSeq || a.start.startOrder - b.start.startOrder);
  const segments: PrivateSegment[] = [];
  const append = (segment: PrivateSegment) => {
    const previous = segments[segments.length - 1];
    if (segment.runId && previous?.runId === segment.runId) {
      const byId = new Map(previous.tools.map((tool) => [tool.id, tool]));
      for (const tool of segment.tools) {
        const existing = byId.get(tool.id);
        byId.set(tool.id, existing ? mergeToolModels(existing, tool) : tool);
      }
      previous.tools = [...byId.values()];
    } else {
      segments.push(segment);
    }
  };

  let next = 0;
  for (const row of rows) {
    while (next < orderedCalls.length
      && orderedCalls[next].start.startedAfterSeq < (row.seq ?? Infinity)) {
      append(toolSegment(orderedCalls[next++]));
    }
    append(row);
  }
  while (next < orderedCalls.length) append(toolSegment(orderedCalls[next++]));
  return segments;
}
