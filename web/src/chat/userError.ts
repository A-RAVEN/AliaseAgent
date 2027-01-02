export interface FormattedUserError {
  /** 面向用户的清晰中文说明（剥离 JSON-RPC 码与已知内部错误码）。 */
  message: string;
  /** 原始错误文本，供折叠诊断或日志定位使用。 */
  detail?: string;
}

export type ProviderOrGatewayErrorCode =
  | 'provider_billing_exhausted'
  | 'provider_auth_failed'
  | 'provider_permission_denied'
  | 'provider_rate_limited'
  | 'provider_upstream_error'
  | 'gateway_timeout'
  | 'gateway_transport_error'
  | 'context_length_exceeded';

export interface KnownProviderOrGatewayErrorInput {
  error?: string | null;
  reasonCode?: string | null;
  provider?: string | null;
  model?: string | null;
}

const KNOWN_PROVIDER_GATEWAY_CODES: ReadonlySet<ProviderOrGatewayErrorCode> = new Set([
  'provider_billing_exhausted',
  'provider_auth_failed',
  'provider_permission_denied',
  'provider_rate_limited',
  'provider_upstream_error',
  'gateway_timeout',
  'gateway_transport_error',
  'context_length_exceeded',
]);

const INTERNAL_CODE_LABELS: Readonly<Record<string, string>> = {
  context_source_unavailable: '该上下文来源暂不可用，请刷新后重试',
  context_content_changed: '原文内容已更新，请重新核对后再操作',
  context_revision_conflict: '上下文版本已更新，请刷新后重试',
  execution_permission_required: '当前操作需要先获得授权',
  execution_grant_expired: '该操作授权已过期，请重新确认',
  protocol_corrections_exhausted: '成员未能按要求完成本次回复，请查看过程或重试',
  tool_recovery_blocked: '操作受阻，成员未能答复，请查看过程后重试',
  cache_miss_storm_stopped: '检测到连续缓存未命中并超出安全保护阈值，已主动暂停本轮（历史与已完成工作均已保留，可查看成员上下文诊断后重试）',
  group_work_runner_incompatible: '当前所选成员暂不支持承接这项工作',
  owner_required: '需要由群主执行此操作',
  no_speaker: '请先选择要发言的成员',
  no_trigger: '没有可响应的触发消息',
  recipient_required: '请先指定接收对象',
  member_busy: '该成员正在忙，请稍后再试',
  work_still_running: '工作仍在进行中，请等待完成或先取消',
  template_not_found: '找不到所选 Agent 模板，请刷新后重试',
  busy: '当前会话正在处理中，请稍后再试',
};

const EXTERNAL_PROTOCOL_PATTERNS: readonly RegExp[] = [
  /^Codex\s+\S+\s+rejected\s*\(code=/i,
  /^Codex\s+turn\s+\S+\s*[：:]/i,
  /^Antigravity\s+\S+\s*\(/i,
];

const EXTERNAL_PROTOCOL_MESSAGE = '外部执行器处理失败，请重试或在成员视图查看详情';

const INTERNAL_CODE_PATTERN = new RegExp(
  `^(${Object.keys(INTERNAL_CODE_LABELS).join('|')})(?:\\s*[:：—-]+\\s*(.*))?$`,
);

const HAS_CJK = /[\u4e00-\u9fff]/;

// 匹配 Rust 网关错误附带的公开 `[provider / model]` 归属前缀（允许 model 自身包含 `/`，
// 如 `[magpie / deepseek/deepseek-flash]`，要求分隔符 `/` 两侧有空白）。
const PROVIDER_MODEL_TAG = /\[([^\[\]\r\n]{1,120}?)\s+\/\s+([^\[\]\r\n]{1,120}?)\]/;

function cleanAttribution(value: string | null | undefined): string {
  if (typeof value !== 'string') return '';
  const cleaned = value.replace(/[\r\n\t]+/g, ' ').trim();
  return cleaned.length > 120 ? cleaned.slice(0, 120) : cleaned;
}

export function isKnownProviderOrGatewayReasonCode(
  code: string | null | undefined,
): code is ProviderOrGatewayErrorCode {
  if (typeof code !== 'string') return false;
  return KNOWN_PROVIDER_GATEWAY_CODES.has(code.trim().toLowerCase() as ProviderOrGatewayErrorCode);
}

function detectProviderOrGatewayCode(
  reasonCode: string | null | undefined,
  errorText: string,
): { code: ProviderOrGatewayErrorCode; httpStatus?: string } | null {
  const normalizedReason = typeof reasonCode === 'string' ? reasonCode.trim().toLowerCase() : '';
  const http5xxMatch = /\bHTTP\s+(5\d\d)\b/i.exec(errorText);

  if (KNOWN_PROVIDER_GATEWAY_CODES.has(normalizedReason as ProviderOrGatewayErrorCode)) {
    return {
      code: normalizedReason as ProviderOrGatewayErrorCode,
      httpStatus: http5xxMatch?.[1],
    };
  }

  // 已明确标为其他非供应商内部原因码时，不借用 error 原文猜测为供应商故障。
  if (normalizedReason && normalizedReason !== 'failed' && normalizedReason !== 'member_failed') {
    return null;
  }

  if (!errorText) return null;

  if (/\bprovider_billing_exhausted\b/i.test(errorText)) {
    return { code: 'provider_billing_exhausted' };
  }
  if (/\bprovider_auth_failed\b/i.test(errorText)) {
    return { code: 'provider_auth_failed' };
  }
  if (/\bprovider_permission_denied\b/i.test(errorText)) {
    return { code: 'provider_permission_denied' };
  }
  if (/\bprovider_rate_limited\b/i.test(errorText)) {
    return { code: 'provider_rate_limited' };
  }
  if (/\bprovider_upstream_error\b/i.test(errorText)) {
    return { code: 'provider_upstream_error', httpStatus: http5xxMatch?.[1] };
  }
  if (/\bcontext_length_exceeded\b/i.test(errorText)) {
    return { code: 'context_length_exceeded' };
  }
  if (/\bgateway_timeout\b/i.test(errorText) || /gateway transfer idle timeout/i.test(errorText)) {
    return { code: 'gateway_timeout' };
  }
  if (
    /\bgateway_transport_error\b/i.test(errorText) ||
    /\bconnection error:/i.test(errorText) ||
    /\bend=transport_error\b/i.test(errorText)
  ) {
    return { code: 'gateway_transport_error' };
  }

  // 兼容旧核心/历史记录的原始 HTTP 状态串（不包含 HTTP 400，避免泄露请求体诊断）
  if (/\bHTTP\s+402\b/i.test(errorText)) return { code: 'provider_billing_exhausted' };
  if (/\bHTTP\s+401\b/i.test(errorText)) return { code: 'provider_auth_failed' };
  if (/\bHTTP\s+403\b/i.test(errorText)) return { code: 'provider_permission_denied' };
  if (/\bHTTP\s+429\b/i.test(errorText)) return { code: 'provider_rate_limited' };
  if (http5xxMatch) return { code: 'provider_upstream_error', httpStatus: http5xxMatch[1] };

  return null;
}

function formatProviderSubject(provider: string, model: string): string {
  if (provider && model) return `供应商「${provider}」（${model}）`;
  if (provider) return `供应商「${provider}」`;
  if (model) return `模型「${model}」`;
  return '模型供应商';
}

/**
 * 封闭的供应商/网关故障翻译器：
 * - 仅识别封闭故障分类码与已知 HTTP 401/402/403/429/5xx 网关错误；
 * - 优先使用显式传入的公开 `provider`/`model`，缺省时再从 `[provider / model]` 前缀提取；
 * - 无法识别时返回 `null`，确保共享群聊与配对移动端绝不泄露未知原始错误正文。
 */
export function knownProviderOrGatewayError(
  input: KnownProviderOrGatewayErrorInput,
): string | null {
  const errorText = typeof input.error === 'string'
    ? input.error.replace(/^\[-?\d+\]\s*/, '').trim()
    : '';
  const detected = detectProviderOrGatewayCode(input.reasonCode, errorText);
  if (!detected) return null;

  let provider = cleanAttribution(input.provider);
  let model = cleanAttribution(input.model);
  if ((!provider || !model) && errorText) {
    const tag = PROVIDER_MODEL_TAG.exec(errorText);
    if (tag) {
      if (!provider) provider = cleanAttribution(tag[1]);
      if (!model) model = cleanAttribution(tag[2]);
    }
  }

  const subject = formatProviderSubject(provider, model);
  switch (detected.code) {
    case 'provider_billing_exhausted':
      return `${subject}余额或额度不足（HTTP 402），请充值或切换模型后重试`;
    case 'provider_auth_failed':
      return `${subject}鉴权失败（HTTP 401），请检查 API Key 或登录状态后重试`;
    case 'provider_permission_denied':
      return `${subject}拒绝访问或无当前模型权限（HTTP 403），请检查账户权限或切换模型`;
    case 'provider_rate_limited':
      return `${subject}触发限流或配额受限（HTTP 429），请稍后重试`;
    case 'provider_upstream_error': {
      const tag = detected.httpStatus ? `HTTP ${detected.httpStatus}` : '上游服务异常';
      return `${subject}服务暂时不可用（${tag}），请稍后重试`;
    }
    case 'gateway_timeout':
      return `${subject}响应超时，请稍后重试`;
    case 'gateway_transport_error':
      return `${subject}网络连接中断，请检查网络或代理设置后重试`;
    case 'context_length_exceeded':
      return `${subject}输入上下文超出模型长度限制，请精简内容或清理上下文后重试`;
  }
}

function rawErrorText(raw: unknown): string {
  if (raw instanceof Error) return raw.message;
  if (typeof raw === 'string') return raw;
  if (raw === null || raw === undefined) return '';
  return String(raw);
}

/**
 * 面向用户的统一错误格式化（仅用于展示层；不得改动 protocol.ts 底层原始错误串）：
 * - 保留原始文本为 `detail`；
 * - 剥离前导 `[-32xxx]` JSON-RPC 错误码；
 * - 映射或剥离已知内部错误码前缀，尽量保留后面的具体中文原因（成员名 / token / 路径）；
 * - 将已知供应商/网关故障翻译为含供应商/模型归属的清晰中文说明；
 * - 将 Codex / Antigravity 外部协议报错归口为清晰中文说明；
 * - 已是清晰中文的错误原文返回。
 */
export function formatUserError(
  raw: unknown,
  fallback = '操作失败，请稍后重试',
): FormattedUserError {
  const original = rawErrorText(raw).trim();
  if (!original) return { message: fallback };

  const stripped = original.replace(/^\[-?\d+\]\s*/, '').trim();
  if (!stripped) return { message: fallback, detail: original };

  for (const pattern of EXTERNAL_PROTOCOL_PATTERNS) {
    if (pattern.test(stripped)) {
      return { message: EXTERNAL_PROTOCOL_MESSAGE, detail: original };
    }
  }

  const codeMatch = INTERNAL_CODE_PATTERN.exec(stripped);
  if (codeMatch) {
    const code = codeMatch[1];
    const rest = (codeMatch[2] ?? '').replace(/^\[-?\d+\]\s*/, '').trim();
    if (rest && HAS_CJK.test(rest)) {
      return { message: rest, detail: original };
    }
    return { message: INTERNAL_CODE_LABELS[code] ?? fallback, detail: original };
  }

  const knownGateway = knownProviderOrGatewayError({ error: stripped });
  if (knownGateway) {
    return { message: knownGateway, detail: original };
  }

  return { message: stripped, detail: original };
}

export function userErrorMessage(raw: unknown, fallback?: string): string {
  return formatUserError(raw, fallback).message;
}

export function formatTurnFailedNotice(
  data: Record<string, unknown>,
  isRemoteMobile: boolean,
): string {
  const known = knownProviderOrGatewayError({
    error: isRemoteMobile ? undefined : (typeof data.error === 'string' ? data.error : undefined),
    reasonCode: typeof data.reasonCode === 'string' ? data.reasonCode : undefined,
    provider: typeof data.provider === 'string' ? data.provider : undefined,
    model: typeof data.model === 'string' ? data.model : undefined,
  });
  if (known) return `整轮失败：${known}`;
  if (isRemoteMobile) return '整轮失败：本次回复未完成，请稍后重试';
  return `整轮失败：${userErrorMessage(data.error, '(没有错误文本)')}`;
}
