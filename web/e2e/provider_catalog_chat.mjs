import { randomUUID } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';

const duty = '值班成员';
const observer = '复核成员';
const success = '夹具交付成功';
const failures = new Map();

const textBlocks = (message) => typeof message.content === 'string' ? [message.content] :
  (message.content ?? []).filter(({ type }) => type === 'text').map(({ text }) => text);

function conversation({ system, messages }) {
  const prompt = Array.isArray(system) ? system.map(({ text }) => text).join('\n') : system ?? '';
  const roster = prompt.match(/^本群成员：([^\n]+?)。你是「([^\n]+?)」。$/m);
  const names = roster?.[1].split('、') ?? [];
  // Projected public member replies are user-shaped blocks with an attribution prefix.
  const turn = messages.findLastIndex((message) => message.role === 'user' &&
    textBlocks(message).some((text) => !names.some((name) => text.startsWith(`${name} 说：`)) &&
      !text.startsWith('请以 group_react 收尾')));
  const input = textBlocks(messages[turn] ?? {}).join('\n');
  const control = input.match(/\[qa-(retry|end|fail-once|forced-pass|partial):([a-zA-Z0-9_-]{1,32})\]/);
  const projected = messages.slice(turn + 1).flatMap(textBlocks);
  const delivered = projected.some((text) => names.some((name) => text.startsWith(`${name} 说：${success}`)));
  const continuation = messages.slice(turn + 1).flatMap(({ content }) =>
    Array.isArray(content) ? content : []);
  const toolResults = continuation.filter(({ type }) => type === 'tool_result');
  const toolCalls = continuation.filter(({ type }) => type === 'tool_use');
  return { names, actor: roster?.[2], input, mode: control?.[1], tag: control?.[2], delivered,
    projected, toolResults, toolCalls };
}

function increment(key) {
  if (!failures.has(key) && failures.size >= 128) failures.delete(failures.keys().next().value);
  const count = (failures.get(key) ?? 0) + 1;
  failures.set(key, count);
  return count;
}

const references = [
  '[合成验收简报](qa-preview-note.md)',
  '[源码第 80 行](<qa preview source.ts#L80>)',
  '[合成 HTML 看板](qa-preview-dashboard.html)',
  '[待恢复文件](qa-preview-pending.txt)',
].join(' · ');

const previewTools = {
  thought: ['read_file', { path: 'qa-preview-note.md' }],
  'command-ok': ['run_command', { command: "Start-Sleep -Seconds 4; Write-Output 'QA_CMD_OK'; exit 0" }],
  'command-fail': ['run_command', { command: "Write-Output 'QA_CMD_FAIL'; exit 7" }],
  edit: ['edit_file', { path: 'qa-preview-edit.txt', edits: [
    { old_text: 'QA_EDIT_BEFORE', new_text: 'QA_EDIT_AFTER' },
    { old_text: 'QA_COUNT=1', new_text: 'QA_COUNT=2' },
  ] }],
  'large-edit': ['edit_file', { path: 'qa-preview-large-edit.txt', edits: [
    { old_text: 'QA_EDIT_BEFORE', new_text: 'QA_EDIT_AFTER', replace_all: true },
  ] }],
  'https-link': ['web_fetch', { url: 'https://example.org/' }],
  image: ['generate_image', { prompt: '一张合成质量检查图，居中蓝色圆点，纯白背景。' }],
};

function previewReply({ input, toolResults, toolCalls }, tools, browserUrl) {
  const mode = input.match(/\[qa-preview:(references|thought|command-ok|command-fail|edit|large-edit|html-damaged|https-link|image|recovered|stream|browser)\]/)?.[1];
  if (!mode) return null;
  if (mode === 'references') return { text: references };
  if (mode === 'html-damaged') return { text: '[隔离 HTML 修复样例](qa-preview-damaged.html)' };
  if (mode === 'stream') {
    return { stream: Array.from({ length: 16 }, (_, index) =>
      `流式验收第 ${String(index + 1).padStart(2, '0')} 段。这一段来自隔离模型的真实增量事件。\n\n`) };
  }
  if (mode === 'browser') {
    if (toolResults.length > 0) return { text: '已收到本机浏览器页面访问结果。' };
    if (browserUrl && tools.has('browser_navigate')) {
      return { name: 'browser_navigate', input: { url: browserUrl } };
    }
    return { text: '当前夹具未提供浏览器工具或本机演示页。' };
  }
  if (mode === 'recovered') return { text: '已从实际配置切换到可用模板，正常收到本轮消息。' };
  const editing = mode === 'edit' || mode === 'large-edit';
  if (editing && !toolCalls.some(({ name }) => name === 'read_file')) {
    if (!tools.has('read_file')) return { text: '此样例需要先用 read_file 读取隔离文件，再调用 edit_file。' };
    return { name: 'read_file', input: { path: previewTools[mode][1].path } };
  }
  const editPending = editing && !toolCalls.some(({ name }) => name === 'edit_file');
  if (toolResults.length > 0 && !editPending) {
    if (mode === 'https-link') return { text: '[聊天中的 HTTPS 外链](https://example.org/)' };
    if (mode === 'image') {
      const data = JSON.stringify(toolResults);
      const image = data.match(/img_[a-f0-9-]{36}/i)?.[0];
      return { text: image ? `![夹具生成图](attachment:${image})` : '生成图工具未返回有效附件。' };
    }
    return { text: '收到本轮真实工具结果。' };
  }
  const [name, args] = previewTools[mode];
  if (!tools.has(name)) return { text: `当前模板未声明 ${name}，此样例没有调用工具。` };
  return {
    name, input: args,
    ...(mode === 'thought' && { thinking: '合成可见过程：先核对隔离简报，再检查工具回包。' }),
  };
}

function selectReply(conversation, tools, groupReview) {
  const { actor, names, mode, tag, delivered, toolCalls, toolResults } = conversation;
  if (tools.has('group_route')) {
    const expected = mode === 'retry' || mode === 'end'
      ? (groupReview ? [observer, duty] : [duty, observer]) : [duty];
    const members = delivered ? [] : expected.filter((name) => name !== actor && names.includes(name));
    return { name: 'group_route', input: { pass: true, message: '', members } };
  }
  if (tools.has('group_react')) {
    if (groupReview && actor === observer && (mode === 'retry' || mode === 'end')) {
      if (!toolCalls.some(({ name }) => name === 'read_file')) {
        if (!tools.has('read_file')) return { text: '复核成员夹具需要 read_file。' };
        groupReview.onRead?.(tag);
        return { name: 'read_file', input: { path: groupReview.filename } };
      }
      if (!JSON.stringify(toolResults).includes(groupReview.expectedText)) {
        return { text: '复核文件的真实读取结果未出现，本轮不交付。' };
      }
    }
    if (mode === 'forced-pass') return { name: 'group_react', input: { pass: true, message: '' } };
    if (actor === duty && (mode === 'end' || (mode === 'retry' && increment(`retry:${tag}`) <= 5))) {
      // The successful HTTP stream intentionally omits group_react. The real
      // core pauses after its correction budget and exposes Retry and End.
      return { text: '夹具故障：本轮未提交群成员交付。' };
    }
    const suffix = actor === duty && mode === 'retry' ? '（重试后的值班成员）' :
      actor === observer ? '（复核成员）' : '';
    return { name: 'group_react', input: { pass: false, message: success + suffix } };
  }
  return { text: success };
}

export async function sendFixtureChat(request, response, model, { browserUrl, groupReview,
  groupScenario } = {}) {
  const chunks = [];
  let bytes = 0;
  for await (const chunk of request) {
    bytes += chunk.length;
    if (bytes > 1024 * 1024) {
      response.writeHead(413).end();
      return;
    }
    chunks.push(chunk);
  }
  let body;
  try {
    body = JSON.parse(Buffer.concat(chunks));
    if (!Array.isArray(body.messages) || !Array.isArray(body.tools ?? [])) throw new Error();
  } catch {
    response.writeHead(400, { 'content-type': 'application/json' })
      .end(JSON.stringify({ error: { message: 'Invalid fixture request' } }));
    return;
  }
  const turn = conversation(body);
  if ((turn.mode === 'fail-once' && increment(`http:${turn.tag}`) === 1) ||
      (turn.mode === 'partial' && turn.actor === duty)) {
    response.writeHead(503, { 'content-type': 'application/json' })
      .end(JSON.stringify({ error: { message: 'Fixture temporary HTTP error' } }));
    return;
  }
  const tools = new Set(body.tools?.map(({ name }) => name));
  const reply = groupScenario?.reply?.(turn, tools) ??
    (turn.names.length ? null : previewReply(turn, tools, browserUrl)) ??
    selectReply(turn, tools, groupReview);
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  const event = (type, value = {}) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...value })}\n\n`);
  event('message_start', { message: { id: 'qa-fixture-turn', role: 'assistant', model,
    type: 'message', content: [], usage: { input_tokens: 10, output_tokens: 0 } } });
  if (groupScenario?.beforeReply) await groupScenario.beforeReply(turn, tools);
  if (turn.input.includes('[qa-delay]')) await delay(4000);
  if (response.destroyed) return;
  let index = 0;
  if (reply.thinking) {
    event('content_block_start', { index, content_block: { type: 'thinking', thinking: '' } });
    event('content_block_delta', { index, delta: { type: 'thinking_delta', thinking: reply.thinking } });
    await delay(1600);
    if (response.destroyed) return;
    event('content_block_stop', { index });
    index++;
  }
  event('content_block_start', { index, content_block: reply.name
    ? { type: 'tool_use', id: 'qa-fixture-' + randomUUID(), name: reply.name, input: {} }
    : { type: 'text', text: '' } });
  if (reply.stream) {
    for (const text of reply.stream) {
      if (response.destroyed) return;
      event('content_block_delta', { index, delta: { type: 'text_delta', text } });
      await delay(900);
    }
    if (response.destroyed) return;
  } else {
    event('content_block_delta', { index, delta: reply.name
      ? { type: 'input_json_delta', partial_json: JSON.stringify(reply.input) }
      : { type: 'text_delta', text: reply.text } });
  }
  event('content_block_stop', { index });
  event('message_delta', { delta: { stop_reason: reply.name ? 'tool_use' : 'end_turn' },
    usage: { output_tokens: 5 } });
  event('message_stop');
  response.end();
}
