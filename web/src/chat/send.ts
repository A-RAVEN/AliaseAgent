// 单聊发送的纯逻辑（change `improve-chat-tool-experience` 任务 4.1）。
//
// 这里只放能独立证明的小规则：把核心的发送失败解析成「模板 + 缺失工具」、按工具目录
// 算出模板缺哪些工具、以及 Enter / Shift+Enter / 输入法合成时是否该发送。组件只消费
// 结果，不各自复制一套判据（避免与核心的 `UnknownToolsException` / `ToolCatalog` 漂移）。
import type { PendingImage } from './attachments';

/** 一次发送失败的可显示信息（成功时不存在）。 */
export interface SendFailureInfo {
  /** 原文（核心错误码文本；不吞掉无法解析的部分）。 */
  message: string;
  /** 失败指向的模板名；解析不出时是调用方给的当前模板（可能为 null）。 */
  templateName: string | null;
  /** 模板里当前不可用的工具名（解析不出时为空数组，不假装「没有缺失」）。 */
  missingTools: string[];
}

/** `onSend` 的返回：只有核心确认接收（用户消息已写入）才算成功。 */
export type SendOutcome = { ok: true } | { ok: false; failure: SendFailureInfo };

/** 供重试用的发送快照（App 记「最后一次提交」；Composer 自己也有当前草稿）。 */
export interface SentSnapshot {
  text: string;
  images: PendingImage[];
}

/**
 * 解析核心的发送失败文本。
 *
 * 核心格式（`lib/services/tool_catalog.dart` 的 `UnknownToolsException.toString()`，
 * `agent.send` 会把它包进「agent.send 失败：…」）：
 *   `未知工具：a、b（模板 "general"）：不在 ToolCatalog 中。…`
 *
 * 只解析能确认的字段：工具清单按 `、` 拆；模板名取 `模板 "<名>"`。解析不出的保持
 * `missingTools: []`、`templateName: fallbackTemplate` —— 不把未知失败说成缺工具。
 */
export function parseSendFailure(
  message: string,
  fallbackTemplate: string | null = null,
): SendFailureInfo {
  const raw = typeof message === 'string' ? message : String(message ?? '');
  const toolsMatch = /未知工具：([^（：\n]+)/.exec(raw);
  const missingTools = toolsMatch
    ? toolsMatch[1]
        .split('、')
        .map((name) => name.trim())
        .filter((name) => name.length > 0)
    : [];
  const templateMatch = /模板\s*["“]([^"”]+)["”]/.exec(raw);
  return {
    message: raw,
    templateName: templateMatch?.[1] ?? fallbackTemplate,
    missingTools,
  };
}

/**
 * 模板声明但当前工具目录里没有的工具（保序；空数组 = 没有可确认的缺失）。
 *
 * `availableTools` 为空时返回空数组：工具目录还没加载（例如首帧）不能据此误报
 * 「模板缺全部工具」。最终判据仍由核心在创建实例时给出。
 */
export function missingTemplateTools(
  templateTools: readonly string[] | null | undefined,
  availableTools: readonly string[] | null | undefined,
): string[] {
  const available = new Set(availableTools ?? []);
  if (available.size === 0) return [];
  return (templateTools ?? []).filter(
    (name) => typeof name === 'string' && name.length > 0 && !available.has(name),
  );
}

/**
 * 文本输入框上的 Enter 是否应触发发送。
 *
 * 三个必须排除的情形：
 *   1. Shift+Enter = 换行（默认行为，不 preventDefault）；
 *   2. 输入法组词中的 Enter（候选确认）不发送；
 *   3. 浏览器在合成态给的 `keyCode === 229`（React 的 nativeEvent 也要看）。
 */
export function shouldSendOnEnter(event: {
  key: string;
  shiftKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
  nativeEvent?: { isComposing?: boolean; keyCode?: number };
}): boolean {
  if (event.key !== 'Enter' || event.shiftKey) return false;
  if (event.isComposing === true) return false;
  if (event.nativeEvent?.isComposing === true) return false;
  if (event.keyCode === 229 || event.nativeEvent?.keyCode === 229) return false;
  return true;
}
