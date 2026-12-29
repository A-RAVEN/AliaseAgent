export interface FormattedUserError {
  /** 面向用户的清晰中文说明（剥离 JSON-RPC 码与已知内部错误码）。 */
  message: string;
  /** 原始错误文本，供折叠诊断或日志定位使用。 */
  detail?: string;
}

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

  return { message: stripped, detail: original };
}

export function userErrorMessage(raw: unknown, fallback?: string): string {
  return formatUserError(raw, fallback).message;
}
