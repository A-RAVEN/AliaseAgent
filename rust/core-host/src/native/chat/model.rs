use super::*;
use crate::gateway::{Gateway, GatewayEvent, GatewayRequest};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub(super) mod group_prompts;
pub(crate) mod prompt_layers;
pub(super) mod recovery;
pub(super) mod media;
pub(super) mod projection;
pub(super) use projection::{render_row, validate_attachment};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FailureSummary {
    pub code: &'static str,
    pub summary: String,
    #[allow(dead_code)]
    pub http_status: Option<u16>,
    pub retryable: bool,
}

pub(super) fn is_public_provider_reason_code(code: &str) -> bool {
    matches!(
        code,
        "provider_auth_failed"
            | "provider_billing_exhausted"
            | "provider_permission_denied"
            | "provider_rate_limited"
            | "provider_upstream_error"
            | "gateway_timeout"
            | "gateway_transport_error"
            | "context_length_exceeded"
    )
}

pub(super) fn is_closed_failure_code(code: &str) -> bool {
    is_public_provider_reason_code(code)
        || matches!(
            code,
            "tool_recovery_blocked"
                | "cache_miss_storm_stopped"
                | "protocol_corrections_exhausted"
                | "delegation_expired"
                | "cancelled"
                | "participant_revoked"
                | "interrupted"
                | "member_failed"
                | "user_skipped"
                | "job_notice_failed"
                | "group_execution_failed"
        )
}

fn parse_http_status_code(text: &str) -> Option<u16> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 8 <= bytes.len() {
        if bytes[i..i + 5].eq_ignore_ascii_case(b"http ") {
            let digits = &bytes[i + 5..i + 8];
            let after_ok = bytes.get(i + 8).is_none_or(|b| !b.is_ascii_digit());
            if digits.iter().all(u8::is_ascii_digit)
                && after_ok
                && let Ok(s) = std::str::from_utf8(digits)
                && let Ok(code) = s.parse::<u16>()
                && (100..=599).contains(&code)
            {
                return Some(code);
            }
        }
        i += 1;
    }
    None
}

fn is_safe_public_label(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && !trimmed.chars().any(|c| c.is_control() || c == '\n' || c == '\r')
}

/// Only extracts public `[provider / model]` from our own `Response::ingest`
/// prefix format (`[provider / model] gateway code=...`), rejecting arbitrary text.
pub(super) fn extract_safe_attribution(error: &str) -> (Option<String>, Option<String>) {
    let Some(rest) = error.strip_prefix('[') else {
        return (None, None);
    };
    let Some((inside, tail)) = rest.split_once("] gateway code=") else {
        return (None, None);
    };
    let _ = tail;
    if let Some((provider, model)) = inside.split_once(" / ") {
        let p = provider.trim();
        let m = model.trim();
        return (
            is_safe_public_label(p).then(|| p.to_owned()),
            is_safe_public_label(m).then(|| m.to_owned()),
        );
    }
    let single = inside.trim();
    if is_safe_public_label(single) {
        (Some(single.to_owned()), None)
    } else {
        (None, None)
    }
}

fn attribution_suffix(provider: Option<&str>, model: Option<&str>) -> String {
    let p = provider.map(str::trim).filter(|s| is_safe_public_label(s));
    let m = model.map(str::trim).filter(|s| is_safe_public_label(s));
    match (p, m) {
        (Some(p), Some(m)) => format!("（供应商 {p} / 模型 {m}）"),
        (Some(p), None) => format!("（供应商 {p}）"),
        (None, Some(m)) => format!("（模型 {m}）"),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
pub(super) fn classify_failure(
    error: &str,
    reason_code: Option<&str>,
    stop_reason: Option<&str>,
) -> FailureSummary {
    let (p, m) = extract_safe_attribution(error);
    classify_failure_with_attribution(error, reason_code, stop_reason, p.as_deref(), m.as_deref())
}

pub(super) fn classify_failure_with_attribution(
    error: &str,
    reason_code: Option<&str>,
    stop_reason: Option<&str>,
    provider: Option<&str>,
    model: Option<&str>,
) -> FailureSummary {
    let (extracted_p, extracted_m) = extract_safe_attribution(error);
    let eff_provider = provider
        .map(str::trim)
        .filter(|s| is_safe_public_label(s))
        .or(extracted_p.as_deref());
    let eff_model = model
        .map(str::trim)
        .filter(|s| is_safe_public_label(s))
        .or(extracted_m.as_deref());
    let suffix = attribution_suffix(eff_provider, eff_model);

    let rc = reason_code.map(str::trim).unwrap_or("");
    let sr = stop_reason.map(str::trim).unwrap_or("");
    let lower = error.to_ascii_lowercase();
    let http_status = parse_http_status_code(error);

    // 1. Explicit closed reason_code / stop_reason always takes precedence over
    //    free-text heuristics so non-provider failures whose raw text happens to
    //    mention words like "timeout", "eof", or "connection" are never misclassified.
    match rc {
        "context_length_exceeded" => {
            return FailureSummary {
                code: "context_length_exceeded",
                summary: format!("上下文长度超过模型上限{suffix}，请压缩上下文或开启新会话"),
                http_status,
                retryable: false,
            };
        }
        "provider_billing_exhausted" => {
            return FailureSummary {
                code: "provider_billing_exhausted",
                summary: format!("模型供应商余额或额度不足（HTTP 402）{suffix}，请先充值或调整额度后重试"),
                http_status: http_status.or(Some(402)),
                retryable: false,
            };
        }
        "provider_auth_failed" => {
            return FailureSummary {
                code: "provider_auth_failed",
                summary: format!("模型供应商认证失败（HTTP 401）{suffix}，请检查 API Key 或登录凭据"),
                http_status: http_status.or(Some(401)),
                retryable: false,
            };
        }
        "provider_permission_denied" => {
            return FailureSummary {
                code: "provider_permission_denied",
                summary: format!("模型供应商拒绝访问或无权使用该模型（HTTP 403）{suffix}"),
                http_status: http_status.or(Some(403)),
                retryable: false,
            };
        }
        "provider_rate_limited" => {
            return FailureSummary {
                code: "provider_rate_limited",
                summary: format!("模型供应商触发限流或配额受限（HTTP 429）{suffix}，可稍后重试"),
                http_status: http_status.or(Some(429)),
                retryable: true,
            };
        }
        "provider_upstream_error" => {
            let code_text = http_status
                .filter(|s| (500..=599).contains(s))
                .map(|s| format!("（HTTP {s}）"))
                .unwrap_or_default();
            return FailureSummary {
                code: "provider_upstream_error",
                summary: format!("模型供应商上游服务异常{code_text}{suffix}，可稍后重试"),
                http_status,
                retryable: true,
            };
        }
        "gateway_timeout" => {
            return FailureSummary {
                code: "gateway_timeout",
                summary: format!("模型请求超时{suffix}，可稍后重试"),
                http_status,
                retryable: true,
            };
        }
        "gateway_transport_error" => {
            return FailureSummary {
                code: "gateway_transport_error",
                summary: format!("模型网络连接中断或上游无响应{suffix}，可稍后重试"),
                http_status,
                retryable: true,
            };
        }
        code if code == CACHE_MISS_STORM_STOPPED => {
            return FailureSummary {
                code: CACHE_MISS_STORM_STOPPED,
                summary: "检测到缓存异常波动，系统已自动熔断保护".into(),
                http_status,
                retryable: false,
            };
        }
        code if code == recovery::BLOCKED => {
            return FailureSummary {
                code: recovery::BLOCKED,
                summary: "工具调用连续异常，已停止自动重试".into(),
                http_status,
                retryable: false,
            };
        }
        "protocol_corrections_exhausted" => {
            return FailureSummary {
                code: "protocol_corrections_exhausted",
                summary: "成员回复格式多次不符合要求，已暂停等待处理".into(),
                http_status,
                retryable: true,
            };
        }
        "delegation_expired" => {
            return FailureSummary {
                code: "delegation_expired",
                summary: "跨群委托已超时失效".into(),
                http_status,
                retryable: false,
            };
        }
        "cancelled" => {
            return FailureSummary {
                code: "cancelled",
                summary: "本次执行已取消".into(),
                http_status,
                retryable: false,
            };
        }
        "participant_revoked" => {
            return FailureSummary {
                code: "participant_revoked",
                summary: "外部参与权限已撤销".into(),
                http_status,
                retryable: false,
            };
        }
        "interrupted" => {
            return FailureSummary {
                code: "interrupted",
                summary: "群聊执行中断，可检查状态后重试".into(),
                http_status,
                retryable: true,
            };
        }
        _ => {}
    }

    match sr {
        "delegation_expired" | "expired" => {
            return FailureSummary {
                code: "delegation_expired",
                summary: "跨群委托已超时失效".into(),
                http_status,
                retryable: false,
            };
        }
        "cancelled" => {
            return FailureSummary {
                code: "cancelled",
                summary: "本次执行已取消".into(),
                http_status,
                retryable: false,
            };
        }
        "participant_revoked" => {
            return FailureSummary {
                code: "participant_revoked",
                summary: "外部参与权限已撤销".into(),
                http_status,
                retryable: false,
            };
        }
        "interrupted" => {
            return FailureSummary {
                code: "interrupted",
                summary: "群聊执行中断，可检查状态后重试".into(),
                http_status,
                retryable: true,
            };
        }
        _ => {}
    }

    // 2. Structured gateway / HTTP error classification from error text.
    if lower.contains("context_length_exceeded:") || fold::overflow(error) {
        return FailureSummary {
            code: "context_length_exceeded",
            summary: format!("上下文长度超过模型上限{suffix}，请压缩上下文或开启新会话"),
            http_status,
            retryable: false,
        };
    }
    if lower.contains("provider_billing_exhausted:")
        || http_status == Some(402)
        || lower.contains("insufficient_balance")
        || lower.contains("balance or quota exhausted")
        || lower.contains("quota exhausted")
    {
        return FailureSummary {
            code: "provider_billing_exhausted",
            summary: format!("模型供应商余额或额度不足（HTTP 402）{suffix}，请先充值或调整额度后重试"),
            http_status: http_status.or(Some(402)),
            retryable: false,
        };
    }
    if lower.contains("provider_auth_failed:")
        || http_status == Some(401)
        || lower.contains("authentication_error")
    {
        return FailureSummary {
            code: "provider_auth_failed",
            summary: format!("模型供应商认证失败（HTTP 401）{suffix}，请检查 API Key 或登录凭据"),
            http_status: http_status.or(Some(401)),
            retryable: false,
        };
    }
    if lower.contains("provider_permission_denied:")
        || http_status == Some(403)
        || lower.contains("permission_error")
    {
        return FailureSummary {
            code: "provider_permission_denied",
            summary: format!("模型供应商拒绝访问或无权使用该模型（HTTP 403）{suffix}"),
            http_status: http_status.or(Some(403)),
            retryable: false,
        };
    }
    if lower.contains("provider_rate_limited:")
        || http_status == Some(429)
        || lower.contains("rate_limit_error")
    {
        return FailureSummary {
            code: "provider_rate_limited",
            summary: format!("模型供应商触发限流或配额受限（HTTP 429）{suffix}，可稍后重试"),
            http_status: http_status.or(Some(429)),
            retryable: true,
        };
    }
    if lower.contains("provider_upstream_error:")
        || http_status.is_some_and(|s| (500..=599).contains(&s))
        || lower.contains("overloaded_error")
    {
        let code_text = http_status
            .map(|s| format!("（HTTP {s}）"))
            .unwrap_or_default();
        return FailureSummary {
            code: "provider_upstream_error",
            summary: format!("模型供应商上游服务异常{code_text}{suffix}，可稍后重试"),
            http_status,
            retryable: true,
        };
    }

    // 3. Exact non-gateway runtime failure markers before narrow gateway transport/timeout checks.
    if error == CACHE_MISS_STORM_STOPPED {
        return FailureSummary {
            code: CACHE_MISS_STORM_STOPPED,
            summary: "检测到缓存异常波动，系统已自动熔断保护".into(),
            http_status,
            retryable: false,
        };
    }
    if error == recovery::BLOCKED {
        return FailureSummary {
            code: recovery::BLOCKED,
            summary: "工具调用连续异常，已停止自动重试".into(),
            http_status,
            retryable: false,
        };
    }
    if lower.contains("protocol_corrections_exhausted") {
        return FailureSummary {
            code: "protocol_corrections_exhausted",
            summary: "成员回复格式多次不符合要求，已暂停等待处理".into(),
            http_status,
            retryable: true,
        };
    }
    if error == "cancelled" {
        return FailureSummary {
            code: "cancelled",
            summary: "本次执行已取消".into(),
            http_status,
            retryable: false,
        };
    }
    if lower.contains("group_host_ended") || lower.contains("chain_interrupted") {
        return FailureSummary {
            code: "interrupted",
            summary: "群聊执行中断，可检查状态后重试".into(),
            http_status,
            retryable: true,
        };
    }

    let has_gateway_context = lower.contains("gateway code=")
        || lower.contains("gateway ")
        || lower.contains("end=timeout")
        || lower.contains("end=transport_error")
        || lower.contains("transfer idle timeout")
        || lower.contains("connection error:");
    if lower.contains("end=timeout")
        || lower.contains("transfer idle timeout")
        || (has_gateway_context && (lower.contains("timeout") || lower.contains("timed out")))
    {
        return FailureSummary {
            code: "gateway_timeout",
            summary: format!("模型请求超时{suffix}，可稍后重试"),
            http_status,
            retryable: true,
        };
    }
    if lower.contains("end=transport_error")
        || lower.contains("gateway_missing_terminal")
        || lower.contains("connection error:")
        || (has_gateway_context
            && (lower.contains("connection")
                || lower.contains("dns")
                || lower.contains("tls")
                || lower.contains("ssl")
                || lower.contains("eof")))
    {
        return FailureSummary {
            code: "gateway_transport_error",
            summary: format!("模型网络连接中断或上游无响应{suffix}，可稍后重试"),
            http_status,
            retryable: true,
        };
    }

    FailureSummary {
        code: "member_failed",
        summary: format!("子群或成员执行失败{suffix}，请查看目标群详情"),
        http_status,
        retryable: false,
    }
}

fn sanitize_mobile_error_object(obj: &mut serde_json::Map<String, Value>) {
    let raw_error = obj
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let existing_rc = obj
        .get("reasonCode")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let existing_sr = obj
        .get("stopReason")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let existing_provider = obj
        .get("provider")
        .and_then(Value::as_str)
        .filter(|s| is_safe_public_label(s))
        .map(str::to_owned);
    let existing_model = obj
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| is_safe_public_label(s))
        .map(str::to_owned);

    let has_raw_error = raw_error.as_deref().is_some_and(|s| !s.trim().is_empty());
    let is_failed = obj.get("status").and_then(Value::as_str) == Some("failed");

    if has_raw_error || (is_failed && existing_rc.is_some()) {
        let err_str = raw_error.as_deref().unwrap_or("");
        let (ext_p, ext_m) = extract_safe_attribution(err_str);
        let provider = existing_provider.or(ext_p);
        let model = existing_model.or(ext_m);
        let summary = classify_failure_with_attribution(
            err_str,
            existing_rc.as_deref(),
            existing_sr.as_deref(),
            provider.as_deref(),
            model.as_deref(),
        );
        // Strip raw error text completely for paired mobile views.
        if obj.contains_key("error") {
            obj.insert("error".into(), Value::Null);
        }
        let keep_existing_rc = existing_rc
            .as_deref()
            .is_some_and(|c| is_closed_failure_code(c) && c != "group_execution_failed");
        if !keep_existing_rc {
            obj.insert("reasonCode".into(), json!(summary.code));
        }
        obj.insert("retryable".into(), json!(summary.retryable));
        if let Some(p) = provider {
            obj.insert("provider".into(), json!(p));
        }
        if let Some(m) = model {
            obj.insert("model".into(), json!(m));
        }
    } else if obj.get("error").is_some_and(|v| !v.is_null()) {
        obj.insert("error".into(), Value::Null);
    }
}

pub(crate) fn sanitize_mobile_rpc_response(method: &str, value: &mut Value) {
    if !matches!(
        method,
        "group.chain"
            | "send.status"
            | "agent.send"
            | "group.send"
            | "group.step.retry"
            | "group.step.end"
    ) {
        return;
    }
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    sanitize_mobile_error_object(obj);
    if let Some(steps) = obj.get_mut("steps").and_then(Value::as_array_mut) {
        for step in steps {
            if let Some(step_obj) = step.as_object_mut() {
                sanitize_mobile_error_object(step_obj);
            }
        }
    }
    if let Some(result_obj) = obj.get_mut("result").and_then(Value::as_object_mut) {
        sanitize_mobile_error_object(result_obj);
    }
    if let Some(receipt_obj) = obj.get_mut("receipt").and_then(Value::as_object_mut) {
        sanitize_mobile_error_object(receipt_obj);
        if let Some(res_obj) = receipt_obj.get_mut("result").and_then(Value::as_object_mut) {
            sanitize_mobile_error_object(res_obj);
        }
    }
    if let Some(chain_obj) = obj.get_mut("chain").and_then(Value::as_object_mut) {
        sanitize_mobile_error_object(chain_obj);
        if let Some(steps) = chain_obj.get_mut("steps").and_then(Value::as_array_mut) {
            for step in steps {
                if let Some(step_obj) = step.as_object_mut() {
                    sanitize_mobile_error_object(step_obj);
                }
            }
        }
    }
}

pub(crate) fn sanitize_mobile_turn_failed(params: &Value) -> Value {
    let mut out = params.clone();
    if let Some(data) = out.get_mut("data").and_then(Value::as_object_mut) {
        sanitize_mobile_error_object(data);
        data.remove("error");
    }
    out
}

// Scope the rows before parsing any tool result or historical attachment.
// A lease may include its own later tool rounds, never another request's
// subsequently accepted user text or a different author's private activity.
// `min_seq`/`max_seq` only narrow the read range; the lease, the member's
// `history_after_seq` and every row visibility check stay exactly the same.
pub(in crate::native::chat) fn history(
    turn: &Turn,
    conn: &Connection,
) -> Result<Vec<Value>, RpcError> {
    history_range(turn, conn, None, None)
}
pub(in crate::native::chat) fn history_range(
    turn: &Turn,
    conn: &Connection,
    min_seq: Option<i64>,
    max_seq: Option<i64>,
) -> Result<Vec<Value>, RpcError> {
    let visibility = turn.lease["visibilitySeq"].as_i64();
    let mut rows = projection::history_range(
        conn,
        &turn.sid,
        turn.member(),
        visibility,
        min_seq,
        max_seq,
    )?;
    if let Some(mid) = turn.member()
        && rows.iter().any(|row| {
            row["toolCalls"].as_array().is_some_and(|calls| {
                calls.iter().any(|call| {
                    call["name"] == "read_context_source"
                        || call["toolName"] == "read_context_source"
                })
            })
        })
        && !Config::load_from(&turn.core, &turn.sid, Some(mid), Some(conn), true)?
            .names
            .iter()
            .any(|s| s == "read_context_source")
    {
        recall::revalidate(conn, &turn.sid, mid, &mut rows, false, visibility)?;
    }
    Ok(rows)
}

#[derive(Clone)]
pub(super) struct Config {
    pub percentage_defaults: Vec<(&'static str, i64)>,
    pub compaction: Result<Option<store::compaction::Snapshot>, String>,
    pub template_name: String,
    pub template: Value,
    pub provider: Value,
    pub model: String,
    pub images: bool,
    pub workspace: PathBuf,
    pub system: String,
    pub thinking: String,
    pub effort: String,
    pub window: i64,
    pub names: Vec<String>,
    pub writable_paths: Option<Vec<String>>,
    pub members: Vec<group::Member>,
    pub child: bool,
    pub parallel_max: usize,
    /// Ordered five-layer prompt metadata (never frozen into prompt_snapshots).
    pub prompt_layers: Vec<Value>,
    pub prompt_layers_hash: String,
}

fn thinking(explicit: Option<&str>, catalog: &Value) -> (String, String) {
    const ALLOWED: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
    let levels: Vec<_> = ALLOWED
        .into_iter()
        .filter(|level| {
            catalog["supported_reasoning_levels"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v["effort"] == *level))
        })
        .collect();
    let effort = explicit.or_else(|| levels.get(levels.len().saturating_sub(1) / 2).copied());
    if let Some(effort) = effort.filter(|s| ALLOWED.contains(s)) {
        ("adaptive".into(), effort.into())
    } else {
        ("disabled".into(), String::new())
    }
}

static SUMMARY_OUTPUT_LIMIT_MODELS: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

fn normalized_base_url(provider: &Value) -> String {
    provider["base_url"]
        .as_str()
        .unwrap_or("")
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

pub(super) fn needs_output_limit(provider:&Value)->bool{
    let base=provider["base_url"].as_str().unwrap_or("").trim();
    base.is_empty() || reqwest::Url::parse(base).ok().is_some_and(|u|u.host_str()==Some("api.anthropic.com"))
}

pub(super) fn summary_output_limit_required(provider: &Value, model: &str) -> bool {
    if needs_output_limit(provider) {
        return true;
    }
    let key = (normalized_base_url(provider), model.trim().to_owned());
    SUMMARY_OUTPUT_LIMIT_MODELS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap()
        .contains(&key)
}

pub(super) fn remember_summary_output_limit(provider: &Value, model: &str) {
    let key = (normalized_base_url(provider), model.trim().to_owned());
    SUMMARY_OUTPUT_LIMIT_MODELS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap()
        .insert(key);
}

pub(super) fn attempt_http_response(
    conn: &Connection,
    sid: &str,
    owner: &str,
    attempt_id: &str,
) -> (Option<u16>, Option<String>) {
    let mut status: Option<u16> = None;
    let mut response: Option<String> = None;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT h.kind, b.data, b.codec, h.bytes, h.original_digest
         FROM history_events h
         JOIN history_bytes b ON h.payload = b.id
         WHERE h.session_id = ?1 AND h.owner = ?2 AND h.attempt_id = ?3
           AND h.kind IN ('http.status', 'response')
         ORDER BY h.seq DESC",
    ) && let Ok(rows) = stmt.query_map(params![sid, owner, attempt_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Vec<u8>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
        ))
    }) {
        for (kind, data, codec, bytes, digest) in rows.flatten() {
            let Ok(decoded) = history::decode(data, &codec, bytes, &digest) else {
                continue;
            };
            let Ok(text) = String::from_utf8(decoded) else {
                continue;
            };
            if kind == "http.status" && status.is_none() {
                status = text.trim().parse::<u16>().ok();
            } else if kind == "response" && response.is_none() {
                response = Some(text);
            }
            if status.is_some() && response.is_some() {
                break;
            }
        }
    }
    (status, response)
}

pub(super) fn should_retry_summary_with_output_limit(
    http_status: Option<u16>,
    raw_response: Option<&str>,
    gateway_error: &str,
) -> bool {
    if http_status != Some(400) {
        return false;
    }
    if fold::overflow(gateway_error) {
        return false;
    }
    if let Some(raw) = raw_response {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("context_length_exceeded")
            || lower.contains("context length")
            || lower.contains("prompt is too long")
            || lower.contains("too many tokens")
            || lower.contains("maximum context")
        {
            return false;
        }
        if lower.contains("max_tokens")
            || lower.contains("invalid_request_error")
            || lower.contains("invalid request")
        {
            return true;
        }
    }
    let diag = gateway_error.to_ascii_lowercase();
    if diag.contains("context_length_exceeded:")
        || diag.contains("tool_pair:")
        || diag.contains("media:")
        || diag.contains("messages:")
    {
        return false;
    }
    diag.contains("parameter:") || diag.contains("unknown:")
}

impl Config {
    // A visual delegate can switch both provider and model after Config::load.
    pub(super) fn catalog_output(&self) -> Option<i64> {
        self.provider["models"].as_array()?.iter()
            .find(|entry| entry["id"] == self.model)?["max_output_tokens"]
            .as_i64().filter(|n| *n > 0)
    }

    pub(super) fn resolve_output(&self, budget: &mut Value, summary: bool) {
        let required = if summary {
            summary_output_limit_required(&self.provider, &self.model)
        } else {
            needs_output_limit(&self.provider)
        };
        let ceiling = self.catalog_output();
        let input = budget["inputTokens"].as_i64().unwrap_or(self.window);
        let remaining = self.window.saturating_sub(input);
        let orig_requested = (remaining > 0 && (required || (!summary && ceiling.is_some())))
            .then(|| ceiling.unwrap_or(remaining).min(remaining));
        let candidate = budget["candidateTokens"].as_i64();
        let requested = match (orig_requested, candidate) {
            (Some(orig), Some(cand)) if cand > input => {
                Some(orig.min(self.window.saturating_sub(cand).max(1)))
            }
            _ => orig_requested,
        };
        budget["requestedMaxTokens"] = json!(requested);
        if let Some(n) = orig_requested
            && !summary && budget["reservedOutputTokens"].as_i64().is_some_and(|r| r > n)
        {
            let reserve = requested.unwrap_or(n);
            budget["reservedOutputTokens"] = json!(reserve);
            budget["outputSource"] = json!("remainingWindow");
            budget["excessTokens"] = json!(0);
            budget["fits"] = json!(true);
        }
    }

    pub(super) fn external(&self) -> bool {
        matches!(
            self.provider["kind"].as_str(),
            Some("codex" | "antigravity")
        )
    }
    pub fn load(core: &Core, sid: &str, member: Option<&str>) -> Result<Self, RpcError> {
        Self::load_from(core, sid, member, None, true)
    }
    pub(super) fn load_with(
        core: &Core,
        sid: &str,
        member: Option<&str>,
        conn: &Connection,
    ) -> Result<Self, RpcError> {
        Self::load_from(core, sid, member, Some(conn), true)
    }
    pub(super) fn load_readonly(
        core: &Core,
        sid: &str,
        member: Option<&str>,
        conn: &Connection,
    ) -> Result<Self, RpcError> {
        Self::load_from(core, sid, member, Some(conn), false)
    }
    fn load_from(
        core: &Core,
        sid: &str,
        member: Option<&str>,
        existing: Option<&Connection>,
        require_workspace_dir: bool,
    ) -> Result<Self, RpcError> {
        let (template_name, workspace, overrides, session_overrides, snap, common, mut members, child, fragments) = {
            let guard;
            let conn = match existing {
                Some(conn) => conn,
                None => {
                    guard = db(core)?;
                    &*guard
                }
            };
            if is_group(&conn, sid)? != member.is_some() {
                return Err(invalid("会话身份不匹配"));
            }
            // Session-level overrides stay separate: a member's own row must
            // never overwrite the group switch such as loadWorkspaceInstructions.
            let (mut name,workspace,session_raw,child):(String,Option<String>,Option<String>,bool)=conn.query_row(
                "SELECT agent_type,workspace,overrides_json,parent_session_id IS NOT NULL FROM sessions WHERE id=?1",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            let session_overrides = parse(session_raw);
            let mut overrides = session_overrides.clone();
            let mut members = vec![];
            if let Some(member) = member {
                let (member_name, member_raw): (String, Option<String>) = conn.query_row("SELECT template_name,overrides_json FROM group_members WHERE id=?1 AND group_session_id=?2 AND removed_at IS NULL",
                    params![member,sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(||invalid("成员不属于此群"))?;
                name = member_name;
                overrides = parse(member_raw);
                members = group::roster(&conn, sid)?;
            }
            let snapshot=conn.query_row("SELECT snapshot_json FROM prompt_snapshots WHERE session_id=?1 AND recipient_key=?2",
                params![sid,member.unwrap_or("")],|r|r.get::<_,String>(0)).optional()?;
            let common = conn
                .query_row(
                    "SELECT body FROM prompt_common_notes WHERE session_id=?1",
                    [sid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            let fragments = prompt_layers::group_fragment_parts(&conn, sid);
            (
                name,
                workspace,
                overrides,
                session_overrides,
                parse(snapshot),
                common,
                members,
                child,
                fragments,
            )
        };
        let workspace = match workspace.filter(|s| !s.is_empty()) {
            Some(path) => PathBuf::from(path),
            None if core.profile == "daily" => PathBuf::from(
                std::env::var_os("USERPROFILE").ok_or_else(|| invalid("USERPROFILE 不可用"))?,
            ),
            None => {
                let path = core.root.join("workspace");
                std::fs::create_dir_all(&path)?;
                path
            }
        };
        if require_workspace_dir && (!workspace.is_absolute() || !workspace.is_dir()) {
            return Err(invalid(format!("工作路径不可用：{}", workspace.display())));
        }
        let global = store::load_config(core)?;
        // L4 同伴协作备注：此时数据库锁已释放且配置已读完，才逐项解析生效值
        // （优先群内 `overrides.peerNotes`，其次模板 `peer_notes`），不改 `Member.revision`。
        for m in &mut members {
            m.peer_notes =
                store::effective_peer_notes(&global, &m.template_name, m.overrides_json.as_deref());
        }
        let mut template = global["agent_types"]
            .get(&template_name)
            .cloned()
            .ok_or_else(|| invalid(format!("模板 {template_name} 不存在")))?;
        if !template.is_object() {
            return Err(invalid("模板格式无效"));
        }
        let mut percentage_defaults = Vec::new();
        crate::compaction_plan::resolve_percentages(&mut template, |key, default| {
            percentage_defaults.push((key, default));
        });
        let target = required(&template, "provider")?;
        let provider = match global["providers"].get(target) {
            Some(p) => p.clone(),
            None if target == "@local/codex" => json!({"kind":"codex"}),
            None if target == "@local/antigravity" => json!({"kind":"antigravity"}),
            None => return Err(invalid(format!("Provider {target} 不存在"))),
        };
        let external = matches!(provider["kind"].as_str(), Some("codex" | "antigravity"));
        let model = template["model"].as_str().unwrap_or("").to_owned();
        if provider["kind"]
            .as_str()
            .is_some_and(|kind| !matches!(kind, "" | "codex" | "antigravity"))
        {
            return Err(invalid(format!("Provider {target} 类型不受支持")));
        }
        if model.is_empty() && !external {
            return Err(invalid("缺少模型名称"));
        }
        let catalog = provider["models"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["id"] == model))
            .unwrap_or(&Value::Null);
        let window = catalog["context_window"]
            .as_i64()
            .filter(|n| *n > 0)
            .or_else(|| template["max_context_tokens"].as_i64())
            .unwrap_or_default();
        if window <= 0 && !external {
            return Err(invalid(format!(
                "模板 {template_name} 的上下文窗口无法确定"
            )));
        }
        let explicit = overrides["thinkingEffort"]
            .as_str()
            .or(template["thinking_effort"].as_str());
        let (thinking, effort) = if external {
            ("disabled".into(), explicit.unwrap_or_default().into())
        } else {
            thinking(explicit, catalog)
        };
        let images = !external
            && template["input_modalities"].as_array().is_some_and(|a| {
                a.iter().all(|v| v == "text" || v == "image") && a.iter().any(|v| v == "image")
            });
        let subset = overrides["toolsSubset"].as_array();
        let resolved = store::resolved_tools(&global,&template);
        let mut names: Vec<String> = resolved["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|n| {
                subset.is_none_or(|s| s.iter().any(|v| v == *n))
                    && (!child || *n != "spawn_subagent")
                    && (*n != "read_context_source" || (!external && member.is_some()))
                    && !matches!(*n, "group_react" | "group_route")
            })
            .map(str::to_owned)
            .collect();
        if std::env::var_os("ALIASAGENT_DISABLE_AUDIO_ANALYSIS").is_some(){
            names.retain(|n|!matches!(n.as_str(),"audio_overview"|"read_audio_section"));
        }
        if member.is_none(){names.retain(|n|!matches!(n.as_str(),"audio_edit"|"audio_export"|"audio_preview"|"music_notes"|"music_parts"|"music_midi"|"music_compose_midi"|"music_overview"|"read_music_section"|"compare_music"|"audio_overview"|"read_audio_section"|"read_audio"|"video_overview"|"read_video"|"read_video_frames"|"generate_video"|"video_status"|"video_cancel"))}
        if !names.iter().any(|n| n == "load_skill") {
            names.push("load_skill".into())
        }
        // Resolve the effective subset before adding dynamic MCP and round tools.
        if let Some(name) = names.iter().find(|name| !tools::available(name)) {
            return Err(invalid(format!("模板引用的工具尚未注册：{name}")));
        }
        // L3 keeps its exact original order; L0–L2 only prepend non-empty
        // sections, so an instance without rule files or shared fragments
        // renders byte-for-byte as before.
        let mut l3: Vec<prompt_layers::Part> = vec![];
        let push_l3 = |parts: &mut Vec<prompt_layers::Part>, source: &'static str, text: &str| {
            if !text.trim().is_empty() {
                parts.push(prompt_layers::Part::loaded(prompt_layers::L3, source, text));
            }
        };
        if member.is_some() && snap["segments"].is_array() {
            for segment in snap["segments"].as_array().unwrap() {
                let source = segment["source"].as_str().unwrap_or("");
                // A snapshot may only contribute L3: never re-inject L0/L1/L2/L4.
                if matches!(source, "common_notes" | "append" | "private_notes")
                    || prompt_layers::NON_L3.contains(&source)
                {
                    continue;
                }
                let source = match source {
                    "role" => "role",
                    "fragment" => "fragment",
                    _ => "system_prompt",
                };
                push_l3(&mut l3, source, segment["text"].as_str().unwrap_or(""));
            }
        } else {
            push_l3(
                &mut l3,
                "system_prompt",
                snap["rendered"]
                    .as_str()
                    .or(template["system_prompt"].as_str())
                    .unwrap_or(""),
            );
        }
        if member.is_some() {
            if let Some(common) = &common {
                push_l3(&mut l3, "common_notes", common);
            }
            for segment in snap["segments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["source"] == "private_notes")
            {
                push_l3(&mut l3, "private_notes", segment["text"].as_str().unwrap_or(""));
            }
        }
        if (member.is_some() || snap.is_null())
            && let Some(append) = overrides["systemPromptAppend"].as_str()
        {
            push_l3(&mut l3, "append", append);
        }
        // L4 runtime protocol: identity, delegation boundary, working directory
        // and standing requirements stay authoritative over L0–L3.
        let mut l4: Vec<String> = vec![];
        if let Some(id) = member {
            group_prompts::member(&mut l4, &members, id)?;
        }
        if child {
            l4.push("你是一次性子 Agent。完成交付的任务，仅把最终结论回传给父 Agent。".into())
        }
        l4.push(format!("当前工作目录：{}", workspace.display()));
        for line in template["standing_requirements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            l4.push(line.into())
        }
        let mut parts = prompt_layers::file_parts(&prompt_layers::Scope {
            data_root: &core.root,
            workspace: Some(&workspace),
            external,
            load_workspace: session_overrides["loadWorkspaceInstructions"]
                .as_bool()
                .unwrap_or(true),
            window,
        });
        parts.extend(fragments);
        parts.extend(l3);
        parts.extend(
            l4.into_iter()
                .map(|text| prompt_layers::Part::loaded(prompt_layers::L4, prompt_layers::RUNTIME, text)),
        );
        let writable_paths = store::validate_writable_paths(&overrides["writablePaths"])?;
        let layers = prompt_layers::assemble(&parts);
        let system = layers.sections.join("\n\n");
        Ok(Self {
            percentage_defaults,
            compaction: store::compaction::snapshot(&global, &template_name, &template),
            template_name,
            template,
            provider,
            model,
            images,
            workspace,
            system,
            thinking,
            effort,
            window,
            names,
            writable_paths,
            members,
            child,
            parallel_max: global["tool"]["parallel_max"].as_u64().unwrap_or(0) as usize,
            prompt_layers: layers.entries,
            prompt_layers_hash: layers.hash,
        })
    }
    pub fn surface(&self, turn: &Turn) -> (String, Value) {
        let mut system = self.system.clone();
        let mut definitions = tools::definitions(&self.names);
        super::super::mcp::expand(&mut definitions);
        if turn.mode() != "ordinary" {
            let mut control = group_prompts::round(
                &mut system,
                turn.mode() == "owner",
                turn.lease["forced"] == true,
                self.members.len() == 1,
            );
            if turn.mode()=="owner" && self.members.len()>1 {
                let recipients:Vec<_>=self.members.iter().filter(|m|Some(m.id.as_str())!=turn.member())
                    .map(|m|m.name.as_str()).collect();
                control["input_schema"]["properties"]["members"]["items"]["enum"]=json!(recipients);
            }
            if let Some(items) = definitions.as_array_mut() {
                items.push(control)
            }
        }
        (system, definitions)
    }
}

#[derive(Default)]
pub(super) struct Attempt {
    // Retries reuse the markers and retention revision of the same messages.
    projection: fold::Projection,
    pub messages: Vec<Value>,
    pub exhausted: bool,
    pub(super) recovery: recovery::Recovery,
    pub experiment: String,
    pub next_board: Option<board::Board>,
    pub resumed_work: Option<String>,
    pub ticket: Option<String>,
    pub front: Option<tokio::sync::OwnedMutexGuard<()>>,
    pub cursor: i64,
    pub ack: Option<i64>,
    incoming: Vec<i64>,
    pub reviews: u8,
    pub trace: Vec<Value>,
}
impl Attempt {
    fn correct(&mut self, corrections: &mut usize, err: &str) -> Result<(), RpcError> {
        if *corrections == 4 {
            self.exhausted = true;
            return Err(failed(format!("protocol_corrections_exhausted: {err}")));
        }
        *corrections += 1;
        Ok(())
    }

    // No work admission, activity start, progress or public message. Report a
    // paired result for every tool_use, including skipped siblings in the batch.
    fn refuse_batch(
        &mut self,
        turn: &Turn,
        cfg: &Config,
        reply: &Reply,
        calls: &[Value],
        defs: &Value,
    ) -> Result<(), RpcError> {
        turn.check()?;
        let closing = self.recovery.closing;
        let grant = json!([turn.work_execution, digest(defs)]);
        work::proof::refused(turn,calls)?;
        let publish=calls.iter().find(|v|work::dispatch::is_publish(v));
        work::dispatch::mixed_claim(turn,calls);
        let multiple=work::dispatch::multiple_claims(calls);
        let mixed_publish=publish.is_some() && calls.len()>1 && turn.mode()=="owner";
        let mut occurrences=std::collections::HashMap::new();
        for p in calls.iter().filter(|p|work::dispatch::is_publish(p)) {
            work::dispatch::reject_at(turn,&p["input"],if mixed_publish { work::dispatch::MIXED } else {"preflight"},&mut occurrences);
        }
        let errors: Vec<_> = calls.iter().map(|call| {
            let offered = defs.as_array().is_some_and(|items| {
                items.iter().any(|d| d["name"] == call["name"])
            });
            let name = call["name"].as_str().unwrap_or_default();
            let held_ungranted = if !offered
                && turn.work_execution.is_none()
                && !closing
                && turn.delegated_by.is_none()
                && work::has_template_tool(turn, cfg, name)
            {
                work::held_active_id(turn).ok().flatten()
            } else {
                None
            };
            let reason: std::borrow::Cow<'_, str> = if let Some(problem) = call["preflightError"].as_str() {
                std::borrow::Cow::Borrowed(problem)
            } else if !call["input"].is_object() {
                std::borrow::Cow::Borrowed("工具参数需要对象，本次操作未执行。")
            } else if calls.len()>1 && name=="group_work" && call["input"]["action"]=="claim" {
                if !offered { std::borrow::Cow::Borrowed("当前工具不可用。") }
                else if !call["input"]["id"].as_str().is_some_and(|id|!id.trim().is_empty()) { std::borrow::Cow::Borrowed("认领需要工作 id。") }
                else if multiple { std::borrow::Cow::Borrowed(work::dispatch::ONE_CLAIM) }
                else { std::borrow::Cow::Borrowed(work::dispatch::SEPARATE_CLAIM) }
            } else if mixed_publish && work::dispatch::is_publish(call) {
                if turn.dispatch.lock().unwrap().publish_disabled { std::borrow::Cow::Borrowed(work::dispatch::hint(turn)) } else { std::borrow::Cow::Borrowed(work::dispatch::MIXED) }
            } else if mixed_publish && matches!(name,"group_send"|"group_route") {
                std::borrow::Cow::Borrowed("同批发布被拒，消息未发送，未安排接手。")
            } else if work::dispatch::pending(turn) && matches!(name,"group_send"|"group_route"|"group_react") {
                std::borrow::Cow::Borrowed(work::dispatch::hint(turn))
            } else if !offered {
                if let Some(wid) = held_ungranted {
                    std::borrow::Cow::Owned(work::held_ungranted_hint(turn, &wid))
                } else {
                    std::borrow::Cow::Borrowed("当前工具不可用，本次操作未执行。可换用可用工具或说明限制。")
                }
            } else if self.recovery.uncertain(name, &call["input"]) {
                std::borrow::Cow::Borrowed("原操作结果未知，不能重复提交，请先核对原记录。")
            } else {
                std::borrow::Cow::Borrowed("同批有不符合要求的调用，本次操作未执行。")
            };
            let denied = !offered || call.get("preflightError").is_some() || !call["input"].is_object()
                || self.recovery.uncertain(name, &call["input"]) || name=="group_work";
            // Keep the rejected original private, but send a valid tool_use shape back.
            let mut data=json!({"name":name,"id":call["id"],"input":call["input"],"notExecuted":true,"denied":denied,
                "toolName":call["name"],"runId":turn.run_id,"status":"error","result":reason.as_ref(),"resultPreview":reason.as_ref()});
            crate::native::mcp::redact_call(&mut data);
            data
        }).collect();
        let malformed_outcome = json!("malformed_tool_input");
        self.recovery.batch(&grant, errors.iter().zip(calls).filter_map(|(error,raw)| {
            let name = error["name"].as_str()?;
            if error["denied"] != true || matches!(name, "group_react" | "group_route") { return None; }
            let listed = defs.as_array()?.iter().any(|d| d["name"] == name);
            let malformed = raw.get("malformed_input_error").is_some();
            let input = if listed && !malformed { &raw["input"] } else { &Value::Null };
            let outcome = if malformed { &malformed_outcome } else { &error["result"] };
            Some((name, input, outcome, true))
        }));
        if publish.is_some() && calls.iter().all(|v|work::dispatch::is_publish(v) ||
            matches!(v["name"].as_str(),Some("group_send"|"group_route"|"group_react"))) {
            work::dispatch::resume_active(turn,&mut self.recovery.closing);
        }
        for error in &errors { history::event(turn,"tool.refused",error)?; }
        let row = ledger::assistant(turn, reply, true, &errors)?;
        self.messages.extend(render_row(turn, cfg, &row)?);
        turn.event("assistant.message", row);
        if closing { return Err(failed(recovery::BLOCKED)); }
        Ok(())
    }

    pub async fn enter(&mut self, floor: &Arc<AsyncMutex<()>>, phase: &str) {
        self.front = Some(floor.clone().lock_owned().await);
        self.trace
            .push(json!({"front":phase,"at":chrono::Utc::now().timestamp_micros()}));
    }
    async fn claim_work(&mut self, turn: &Turn, call: &Value) -> RpcResult {
        if self.front.is_none() {
            return Err(invalid("已在后台"));
        }
        let desc = required(&call["input"], "description")?.trim();
        if desc.is_empty() {
            return Err(invalid("请说明工作内容"));
        }
        let mut chain = turn.state.chain.lock().await;
        turn.check()?;
        let reply = Reply {
            text: format!("【认领】{desc}"),
            ..Default::default()
        };
        let seq = chain.publish(turn, &reply, true).await?;
        self.trace
            .push(json!({"claim":seq,"at":chrono::Utc::now().timestamp_micros()}));
        self.front.take();
        Ok(
            json!({"ok":true,"content":"声明已公开，你已转入后台，继续执行。完成后用 group_react 汇报。"}),
        )
    }

    pub fn coordinated(&self) -> bool {
        matches!(
            self.experiment.as_str(),
            "V" | "I" | "C" | "D" | "S" | "T" | "P"
        )
    }
    pub fn refresh(
        &mut self,
        turn: &Turn,
        cfg: &Config,
        draft: Option<&str>,
    ) -> Result<bool, RpcError> {
        let mut full = turn.clone();
        full.lease["visibilitySeq"] = Value::Null;
        let rows = history(&full, &*db(&turn.core)?)?;
        let old = self.cursor;
        for row in rows {
            let seq = row["seq"].as_i64().unwrap_or(0);
            if seq > old && row["visibility"] == "public" && row["author"] != turn.lease["memberId"]
            {
                if matches!(self.experiment.as_str(), "D" | "S" | "T" | "P")
                    && row["author"].is_null()
                    && row["attachmentAuthor"].is_null()
                    && row["role"] == "user"
                {
                    self.incoming.push(seq);
                    self.messages.push(json!({"role":"user","content":format!("下一条新增用户消息编号 {seq}。仅当你在公开消息中完整回答它时在 group_react 附 answered_seq={seq}。")}));
                }
                self.messages.extend(render_row(&full, cfg, &row)?);
                self.cursor = self.cursor.max(seq);
            }
        }
        if old == self.cursor {
            return Ok(false);
        }
        self.trace
            .push(json!({"from":old,"to":self.cursor,"review":draft.is_some()}));
        if let Some(text) = draft {
            if self.reviews >= 2 {
                return Err(failed("free_trial_undelivered_conflict"));
            }
            self.reviews += 1;
            self.messages.push(json!({"role":"user","content":format!("上条候选尚未公开。根据最新群消息复核，避免重复或过时，保留独有证据。仅调用 group_react，必要时修改或沉默，点名仍须答。未发送草稿：{text}")}));
        }
        Ok(true)
    }

    // The scheduler verifies the original lease verbatim at publication and completion.
    pub fn resume_work(&mut self, turn: &Turn, mut link: Value) -> Result<(), RpcError> {
        let id = required(&link, "id")?.to_owned();
        link.as_object_mut().ok_or_else(|| invalid("work_unavailable"))?.remove("from");
        work::resume(turn, &link)?;
        self.resumed_work = Some(id);
        Ok(())
    }

    pub fn new(resume: Option<Vec<Value>>) -> Self {
        Self {
            messages: resume.unwrap_or_default(),
            ..Default::default()
        }
    }
}

pub(super) struct Output {
    pub reply: Reply,
    pub(super) calls: Vec<Value>,
    // Kept separate so even a mixed response cannot dispatch a partial batch.
    pub(super) refused: Vec<Value>,
    pub reason: String,
}

pub(super) fn control_name(turn: &Turn) -> &'static str {
    if turn.mode() == "owner" {
        "group_route"
    } else {
        "group_react"
    }
}

// An end-of-turn signal only closes an optional contribution. A pending
// question or assignment is never discharged by an empty assistant packet.
pub(super) fn optional_end(turn:&Turn) -> Result<bool,RpcError> {
    if turn.mode()!="reaction" || turn.lease["forced"]==true || turn.lease["source"]!="reaction"
        || turn.lease["assignmentSeq"].is_number() || turn.lease["offeredWork"].is_object()
        || work::FOLLOWUP_KEYS.iter().any(|key| turn.lease[*key].is_array())
        || turn.lease["privateNotice"]==true || turn.delegated_by.is_some()
        || work::snapshot(turn)?.is_some() {return Ok(false)}
    let c=db(&turn.core)?;
    Ok(c.query_row("SELECT (SELECT count(*) FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL)>1
        AND NOT EXISTS(SELECT 1 FROM group_work WHERE sid=?1 AND request_id=?2 AND state IN ('open','submitted','proposed','stopping'))",
        params![turn.sid,turn.lease["requestId"].as_str()],|r|r.get(0))?)
}

// Only a usable response from the active member turn acknowledges delivery.
pub(super) fn confirm_response(
    turn: &Turn,
    projection: &fold::Projection,
    reviews: u8,
    closing: bool,
    response: Result<Output, RpcError>,
) -> Result<Output, RpcError> {
    let output = response?;
    turn.check()?;
    if output.calls.is_empty()
        && output.refused.is_empty()
        && output.reply.text.trim().is_empty()
        && (output.reason != "end_turn" || (!closing && turn.mode() != "ordinary" && !optional_end(turn)?))
    {
        return Err(failed(format!(
            "模型响应没有可识别的正文或工具调用，stop_reason={}",
            output.reason
        )));
    }
    if reviews > 0 && output.calls.iter().any(|c| c["name"] != control_name(turn)) {
        return Err(failed("review_tools_denied"));
    }
    projection.check(turn)?;
    projection.activate(turn)?;
    Ok(output)
}

/// Waits for one gateway slot, then re-validates revocable access.
///
/// 审查发现 5：等待容量期间被跳过/取消，或获得名额后授权已过期，都发生在真正发
/// 请求之前，不得计入 `gatewayAttempts`。
pub(super) async fn reserve_slot(
    turn: &Turn,
    slots: Arc<tokio::sync::Semaphore>,
) -> Result<tokio::sync::OwnedSemaphorePermit, RpcError> {
    let mut stop = turn.stop.clone();
    turn.check()?;
    let permit = tokio::select! {
        biased;
        _ = stop.changed() => return Err(failed("cancelled")),
        permit = slots.acquire_owned() => permit.map_err(|_| failed("gateway is shutting down"))?,
    };
    // A delegation, member or work grant can expire while we await capacity.
    turn.validate(&*db(&turn.core)?)?;
    Ok(permit)
}

async fn reserve_gateway(turn: &Turn, gateway: &Gateway) -> Result<crate::gateway::GatewayReservation, RpcError> {
    let permit = reserve_slot(turn, gateway.slots()).await?;
    Ok(gateway.reservation(permit))
}

fn dispatch_counter(turn: &Turn) -> Option<Box<dyn FnOnce() -> bool + Send>> {
    turn.running.as_ref()?;
    let turn = turn.clone();
    Some(Box::new(move || {
        if turn.cancelled() {
            return false;
        }
        turn.step_request();
        true
    }))
}

pub(super) const CACHE_MISS_STORM_STOPPED: &str = "cache_miss_storm_stopped";

#[derive(Default)]
struct CacheGuard {
    consecutive_low_hit: u32,
    cache_reported_requests: u64,
    cumulative_non_hit_tokens: i64,
    cumulative_cache_read_tokens: i64,
    cumulative_total_tokens: i64,
}

impl CacheGuard {
    /// Observes one completed main/tool attempt. Non-caching local models
    /// (`cacheHitRatio == null` and no `unexpected_mutation`) never increment
    /// any counter and are 100% immune to false positives.
    fn observe(
        &mut self,
        window: i64,
        record_data: &Value,
    ) -> (Option<Value>, bool) {
        let est = record_data["budget"]["localInputTokens"]
            .as_i64()
            .or_else(|| record_data["budget"]["inputTokens"].as_i64())
            .unwrap_or(0);
        let large_context =
            window > 0 && i128::from(est) * 100 > i128::from(window) * 5;
        let cache_ratio = record_data["cacheMetrics"]["cacheHitRatio"].as_f64();
        let unexpected_mutation =
            record_data["prefixChangeReason"].as_str() == Some("unexpected_mutation");

        if cache_ratio.is_some() {
            let uncached = record_data["cacheMetrics"]["uncachedInputTokens"]
                .as_i64()
                .unwrap_or(0)
                .max(0);
            let created = record_data["cacheMetrics"]["cacheCreationInputTokens"]
                .as_i64()
                .unwrap_or(0)
                .max(0);
            let read = record_data["cacheMetrics"]["cacheReadInputTokens"]
                .as_i64()
                .unwrap_or(0)
                .max(0);
            let non_hit = uncached.saturating_add(created);
            let total = non_hit.saturating_add(read);
            self.cache_reported_requests += 1;
            self.cumulative_non_hit_tokens =
                self.cumulative_non_hit_tokens.saturating_add(non_hit);
            self.cumulative_cache_read_tokens =
                self.cumulative_cache_read_tokens.saturating_add(read);
            self.cumulative_total_tokens =
                self.cumulative_total_tokens.saturating_add(total);
        }

        if large_context && (cache_ratio.is_some_and(|r| r < 0.20) || unexpected_mutation) {
            self.consecutive_low_hit += 1;
        } else if cache_ratio.is_some() {
            self.consecutive_low_hit = 0;
        }

        let overall_ratio = if self.cumulative_total_tokens > 0 {
            Some(
                (self.cumulative_cache_read_tokens as f64
                    / self.cumulative_total_tokens as f64)
                    .clamp(0.0, 1.0),
            )
        } else {
            None
        };
        let storm_threshold = i128::from(window).saturating_mul(30);
        let storm = self.cache_reported_requests > 0
            && window > 0
            && i128::from(self.cumulative_non_hit_tokens) > storm_threshold
            && overall_ratio.is_some_and(|r| r < 0.30);

        if storm || self.consecutive_low_hit >= 3 || (large_context && unexpected_mutation) {
            let kind = if storm {
                CACHE_MISS_STORM_STOPPED
            } else if unexpected_mutation {
                "unexpected_prefix_mutation"
            } else {
                "low_cache_hit_streak"
            };
            let anomaly = json!({
                "kind": kind,
                "consecutiveLowHit": self.consecutive_low_hit,
                "lastCacheHitRatio": cache_ratio,
                "overallCacheHitRatio": overall_ratio,
                "cumulativeUncachedInputTokens": self.cumulative_non_hit_tokens,
                "windowTokens": window,
                "prefixChangeReason": record_data["prefixChangeReason"],
                "stopped": storm,
            });
            return (Some(anomaly), storm);
        }
        (None, false)
    }
}

fn cache_scope_user_id(turn: &Turn) -> String {
    let hash = digest(&json!([
        &turn.core.profile,
        &turn.sid,
        turn.member().unwrap_or("single")
    ]));
    format!("aliasagent-{}", &hash[..24])
}

pub(super) async fn request(
    turn: &Turn,
    cfg: &Config,
    system: &str,
    messages: &[Value],
    definitions: &Value,
    record: &mut usage::Record,
    validate_source: impl FnOnce() -> Result<(), RpcError>,
) -> Result<Output, RpcError> {
    let summary = !record.main;
    if record.data["prefixHash"].is_null() {
        record.data["prefixHash"] = json!(usage::prefix_hash(definitions, system));
    }
    let sensitive=definitions.as_array().into_iter().flatten()
        .any(|d|d["name"].as_str().is_some_and(crate::native::mcp::registration_name));
    let mut registration=false;
    let mut usage = Value::Null;
    let result = async {
        turn.check()?;
        let mut stop = turn.stop.clone();
        let path = turn.core.sidecar.clone();
        let gateway = Gateway::open(&path)
            .map_err(|err| failed(format!("model gateway {}: {err}", path.display())))?;
        let slot = reserve_gateway(turn, &gateway).await?;
        if summary && record.data["purpose"] != "seam" {
            fold::verify_summary_route(turn, cfg)?;
        }
        validate_source()?;
        let (outgoing_messages, origin) = {
            recall::check_upload(turn, messages)?;
            let outgoing = media::outgoing_to(turn, cfg, messages).inspect_err(|_| {
                record.data["stage"] = json!("media_preflight");
                record.data["videoDeliveries"] = json!(media::attempted(messages));
            })?;
            if !outgoing.1.is_empty() {
                record.media_dispatch(turn, outgoing.1)?;
            }
            let dispatch = history::Origin::turn(turn, &record.id);
            if sensitive {
                dispatch.restrict(&turn.core)?;
            }
            dispatch.put(&*db(&turn.core)?, "dispatch", None, &serde_json::to_vec(&json!({
                "purpose":record.data["purpose"],"mode":turn.mode(),"triggerSeq":turn.lease["triggerSeq"],
                "workExecution":turn.work_execution,"model":cfg.model,"tools":definitions,
                "clientSendId":turn.task(),"retryOf":record.data["retryOf"],
                "projection":media::snapshot(messages),"budget":record.data["budget"]
            }))?)?;
            (outgoing.0, dispatch)
        };
        let mut stream = slot.start_recorded(GatewayRequest {
            api_key: cfg.provider["api_key"].as_str().unwrap_or_default().into(),
            base_url: cfg.provider["base_url"].as_str().map(str::to_owned),
            model: cfg.model.clone(),
            system_prompt: Some(system.to_string()),
            messages_json: outgoing_messages,
            max_tokens: record.data["budget"]["requestedMaxTokens"].as_i64(),
            tools_json: Some(definitions.to_string()),
            thinking_mode: Some(if summary {
                "summary".into()
            } else {
                cfg.thinking.clone()
            }),
            thinking_effort: Some(if summary {
                String::new()
            } else {
                cfg.effort.clone()
            }),
            user_id: Some(cache_scope_user_id(turn)),
        },origin.writer(&turn.core), dispatch_counter(turn))?;
        let mut response = Response::for_config(cfg);
        let mut watch = turn.core.health.watch();
        let period = std::time::Duration::from_millis(turn.core.health.heartbeat_ms);
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let result = loop {
            let ev = tokio::select! {biased;
                _=stop.changed()=>{stream.cancel();break Err(failed("cancelled"))}
                ev=stream.next()=>ev,
                _=tick.tick()=>{
                    let purpose=if summary {"摘要"} else if turn.member().is_some() {"反应轮"} else {"主轮"};
                    if let Some(warn)=watch.warning(cfg.template["provider"].as_str().unwrap_or("?"),&cfg.model,purpose){
                        eprintln!("{warn}");
                    }
                    continue
                }
            };
            let Some(ev) = ev else {
                break Err(failed("gateway_missing_terminal"));
            };
            if matches!(&ev,GatewayEvent::Done{..}|GatewayEvent::Uploaded{..}|GatewayEvent::ToolCall{..}) {
                let kind=match &ev{GatewayEvent::Uploaded{..}=>"uploaded", GatewayEvent::Done{..}=>"terminal",_=>"tool.requested"};
                let parsed=if let GatewayEvent::ToolCall{json}=&ev{serde_json::from_str::<Value>(json).ok()}else{None};
                if parsed.as_ref().is_some_and(|v|v["name"].as_str().is_some_and(crate::native::mcp::registration_name)){
                    registration=true;
                    origin.restrict(&turn.core)?;
                }
                origin.put(&*db(&turn.core)?,kind,parsed.as_ref().and_then(|v|v["id"].as_str()),&serde_json::to_vec(&ev)?)?;
            }
            if let GatewayEvent::Uploaded{sha256,bytes}=ev {
                if !summary {
                    let offered:Vec<_>=definitions.as_array().into_iter().flatten()
                        .filter_map(|d|d["name"].as_str()).filter(|n|n.starts_with("mcp_"))
                        .map(|name|json!({"tool":name,"generation":cfg.template["_mcpSources"][name][1]})).collect();
                    if !offered.is_empty(){record.data["mcpTools"]=json!(offered);}
                    if let Some(reviews)=turn.review_versions.lock().unwrap().as_ref()
                        && !reviews.is_empty(){
                        record.data["workReviews"]=json!(reviews);
                    }
                    let delivered=participation::uploaded(turn,messages,false)?;
                    if !delivered.is_empty(){record.data["participationEvents"]=json!(delivered);}
                }
                record.uploaded(turn,sha256,bytes);
                record.ensure_saved()?;
                if !summary {capture(turn,cfg,system,messages,definitions,record)?;}
                continue;
            }
            if let GatewayEvent::Done{usage:raw,code,stop_reason,..}=&ev{
                record.data["stopReason"] = json!(stop_reason);
                usage=raw.clone();
                record.data["gatewayCode"]=json!(code);
            }
            watch.note(match &ev {
                GatewayEvent::Uploaded{..}=>unreachable!(),
                GatewayEvent::Chunk { text } => text.len(),
                GatewayEvent::Thinking { json } | GatewayEvent::ToolCall { json } => json.len(),
                GatewayEvent::Done { .. } => 0,
            });
            if summary && matches!(ev, GatewayEvent::ToolCall { .. }) {
                record.data["stage"] = json!("forbidden_tool");
            }
            match response.ingest(turn, definitions, summary, ev) {
                Ok(Some(output)) => break Ok(output),
                Err(err) => break Err(err),
                Ok(None) => {}
            }
        };
        if result.is_err() && !summary && turn.member().is_none() {
            // Announced positions precede execution. A failed request must not
            // leave those cards running or insert a partial response into history.
            let n = response.announced_single.min(response.calls.len());
            settle_unstarted(turn, &mut response.calls[..n])?;
        } else if let Ok(ref output) = result
            && !output.refused.is_empty()
            && !summary
            && turn.member().is_none()
            && response.announced_single > 0
        {
            // A later malformed call in the same single-chat batch refused the
            // whole batch; settle earlier pre-announced cards so none stay "executing".
            let n = response.announced_single.min(output.refused.len());
            for call in &output.refused[..n] {
                let mut settled = call.clone();
                settled["toolName"] = settled["name"].clone();
                deliver(turn, settled, Err(failed("同批有不符合要求的调用，本次操作未执行。")))?;
            }
        }
        result
    }.await;
    let state = match &result {
        Ok(_) => "completed",
        Err(_) if turn.cancelled() => "cancelled",
        Err(e) if fold::overflow(&e.message) => "overflow",
        Err(_) => "failed",
    };
    record.finish(turn, state, &usage);
    if sensitive && result.is_ok() && !registration{
        db(&turn.core)?.execute("DELETE FROM history_restricted WHERE sid=? AND owner=? AND attempt=?",
            params![turn.sid,turn.member().unwrap_or(""),record.id])?;
    }
    record.ensure_saved()?;
    history::Origin::turn(turn,&record.id).put(&*db(&turn.core)?,"finished",None,
        &serde_json::to_vec(&json!({"state":state,"error":result.as_ref().err().map(|e|&e.message)}))?)?;
    result
}

fn settle_unstarted(turn: &Turn, calls: &mut [Value]) -> Result<Vec<Value>, RpcError> {
    let reason = if turn.cancelled() {
        "cancelled"
    } else {
        "模型响应中断，工具未执行"
    };
    calls
        .iter_mut()
        .map(|call| {
            call["toolName"] = call["name"].clone();
            deliver(turn, call.take(), Err(failed(reason)))
        })
        .collect()
}

#[derive(Default)]
struct Response {
    reply: Reply,
    parts: display::Parts,
    calls: Vec<Value>,
    thinking: Vec<Value>,
    ids: HashSet<String>,
    outside_catalog: bool,
    announced_single: usize,
    provider_label: String,
    model_name: String,
}

impl Response {
    fn for_config(cfg: &Config) -> Self {
        Self {
            provider_label: cfg.template["provider"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_owned(),
            model_name: cfg.model.trim().to_owned(),
            ..Default::default()
        }
    }

    fn ingest(
        &mut self,
        turn: &Turn,
        definitions: &Value,
        summary: bool,
        ev: GatewayEvent,
    ) -> Result<Option<Output>, RpcError> {
        let Self {
            reply,
            parts,
            calls,
            thinking,
            ids,
            outside_catalog,
            announced_single,
            provider_label,
            model_name,
        } = self;
        match ev {
            GatewayEvent::Uploaded { .. } => return Ok(None),
            GatewayEvent::Chunk { text } => {
                if !summary {
                    parts.chunk(turn, "request", &text)
                }
                reply.text.push_str(&text);
            }
            GatewayEvent::Thinking { json } if !summary => {
                let mut block: Value = serde_json::from_str(&json)?;
                let index = block["index"].as_u64().unwrap_or(0) as usize;
                match block["type"].as_str() {
                    Some("thinking_delta") => parts.thinking(
                        turn,
                        &index.to_string(),
                        index,
                        block["delta"].as_str().unwrap_or_default(),
                        &Value::Null,
                        true,
                    ),
                    Some("thinking") => {
                        parts.thinking(
                            turn,
                            &index.to_string(),
                            index,
                            block["thinking"].as_str().unwrap_or_default(),
                            &block["signature"],
                            false,
                        );
                        block.as_object_mut().unwrap().remove("index");
                        thinking.push(block);
                    }
                    _ => {}
                }
            }
            GatewayEvent::Thinking { .. } => {}
            GatewayEvent::ToolCall { json } => {
                let mut call: Value = serde_json::from_str(&json)?;
                let id = required(&call, "id")?;
                let name = required(&call, "name")?;
                if !ids.insert(id.to_owned()) {
                    return Err(failed(format!("工具调用标识重复 {name}")));
                }
                let malformed = call["malformed_input_error"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if let Some(brief) = malformed {
                    if summary {
                        return Err(failed(format!("未授权的工具调用 {name}")));
                    }
                    call["preflightError"] = json!(format!(
                        "工具参数 JSON 语法错误，本次操作未执行。请检查括号、引号或转义后修正参数并重新调用。（{brief}）"
                    ));
                    *outside_catalog = true;
                } else if !call["input"].is_object() || !definitions.as_array().is_some_and(|defs| defs.iter().any(|d| d["name"] == name)) {
                    if summary || turn.member().is_none() || turn.delegated_by.is_some() {
                        return Err(failed(format!("未授权的工具调用 {name}")));
                    }
                    // Drain the stream for its real terminal status and usage.
                    // The definitions belong to THIS request, never a later grant.
                    *outside_catalog = true;
                }
                if !summary && !*outside_catalog && turn.member().is_none() {
                    ledger::record_tool(turn, &call, "executing")?;
                    *announced_single += 1;
                }
                calls.push(call);
            }
            GatewayEvent::Done {
                code,
                error,
                stop_reason,
                input_tokens,
                output_tokens,
                ..
            } => {
                if !summary && crate::execution::truncated(&stop_reason) {
                    return Err(failed(format!(
                        "模型输出达到长度限制，回复未完成。本次回复中的工具未执行，可缩小任务范围后重试。({stop_reason})"
                    )));
                }
                if code != 0 {
                    let prefix = match (provider_label.as_str(), model_name.as_str()) {
                        (p, m) if !p.is_empty() && !m.is_empty() => format!("[{p} / {m}] "),
                        (p, _) if !p.is_empty() => format!("[{p}] "),
                        (_, m) if !m.is_empty() => format!("[{m}] "),
                        _ => String::new(),
                    };
                    return Err(failed(format!(
                        "{prefix}gateway code={code} stop={stop_reason}: {error}"
                    )));
                }
                reply.input = i64::from(input_tokens);
                reply.output = i64::from(output_tokens);
                reply.parts = std::mem::take(parts).finish();
                if !thinking.is_empty() {
                    reply.thinking = Value::Array(std::mem::take(thinking))
                }
                let refused = if *outside_catalog { std::mem::take(calls) } else { Vec::new() };
                return Ok(Some(Output {
                    reply: std::mem::take(reply),
                    refused,
                    calls: std::mem::take(calls),
                    reason: stop_reason,
                }));
            }
        }
        Ok(None)
    }
}

fn normalized(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
pub(super) fn control(
    call: &Value,
    owner: bool,
    members: &[group::Member],
    self_id: &str,
    turn: &Turn,
) -> Result<Reply, String> {
    if work::dispatch::pending(turn) && !work::dispatch::delivery(turn,&call["input"]) {
        return Err(work::dispatch::hint(turn).into());
    }
    if turn.member().is_some() && work::command_pending(turn).map_err(|e|e.message)? {
        return Ok(Reply{pass:true,natural:true,..Default::default()});
    }
    let input = &call["input"];
    let pass=match input.get("pass"){
        Some(Value::Bool(v))=>*v,
        None if owner && input["message"].as_str().is_some_and(|s|!s.trim().is_empty())=>false,
        _=>return Err("pass 必须是布尔值".into()),
    };
    let text = match input["message"].as_str() {
        Some(v) => v.to_owned(),
        None if pass && !owner => String::new(),
        _ => return Err("message 必须是字符串".into()),
    };
    let mut routes = vec![];
    if owner {
        let routes_in = match input.get("members") {
            None if members.len()==1 => &[][..],
            _ => input["members"].as_array().ok_or("members 必须为成员显示名数组")?.as_slice(),
        };
        for entry in routes_in {
            let key = normalized(entry.as_str().ok_or("成员名必须是字符串")?);
            let m = members
                .iter()
                .find(|m| normalized(&m.name) == key && !key.is_empty())
                .ok_or_else(|| format!("成员名「{key}」不在名单中"))?;
            if m.id != self_id && !routes.contains(&m.id) {
                routes.push(m.id.clone())
            }
        }
    }
    let has_single = input.get("continueWork").is_some_and(|v| !v.is_null());
    let has_multi = input.get("continueWorks").is_some_and(|v| !v.is_null());
    if has_single && has_multi {
        return Err("continueWork 与 continueWorks 请二选一".into());
    }
    let mut continuations = Vec::new();
    if has_single || has_multi {
        if !owner || turn.member() != Some(self_id) || turn.delegated_by.is_some() {
            return Err("仅群主可安排续做".into());
        }
        let ids: Vec<String> = if has_single {
            let id = input["continueWork"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("请引用原工作编号")?;
            vec![id.to_owned()]
        } else {
            let arr = input["continueWorks"]
                .as_array()
                .ok_or("continueWorks 必须为工作编号数组")?;
            if arr.is_empty() {
                return Err("continueWorks 不能为空数组".into());
            }
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let id = item
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("continueWorks 每项必须为非空工作编号")?;
                if out.iter().any(|x| x == id) {
                    return Err(format!("continueWorks 含重复工作编号 {id}"));
                }
                out.push(id.to_owned());
            }
            out
        };
        let c = db(&turn.core).map_err(|e| e.message)?;
        turn.validate(&c).map_err(|e| e.message)?;
        let seen = turn.review_versions.lock().unwrap();
        let mut targets: Vec<String> = Vec::with_capacity(ids.len());
        for id in &ids {
            let route = work::link(&c, &turn.sid, self_id, id).map_err(|e| e.message)?;
            if seen.as_ref().and_then(|v| v.get(id)).map(|v| v.0) != route["version"].as_i64() {
                return Err("工作已变化，请查看最新工作列表".into());
            }
            let target = route["runner"].as_str().unwrap().to_owned();
            if !members.iter().any(|m| m.id == target) {
                return Err("续做只能安排给原负责人".into());
            }
            if targets.iter().any(|t| t == &target) {
                return Err("同一成员一次只能续做一项工作".into());
            }
            targets.push(target);
            continuations.push(route);
        }
        let includes_owner = targets.iter().any(|t| t == self_id);
        if has_single {
            let target = &targets[0];
            if routes.iter().any(|r| r != target) {
                return Err("续做只能安排给原负责人".into());
            }
            routes = vec![target.clone()];
        } else if includes_owner {
            if targets.len() > 1 || routes.iter().any(|r| r != self_id) {
                return Err("群主续做自己的工作不能与其他成员或工作混传".into());
            }
            routes = vec![self_id.to_owned()];
        } else {
            for target in targets {
                if !routes.contains(&target) {
                    routes.push(target);
                }
            }
        }
    }
    let mut attachments = vec![];
    if !pass && !input["attachment_ids"].is_null() {
        for item in input["attachment_ids"]
            .as_array()
            .ok_or("attachment_ids 必须为数组")?
        {
            let id = item.as_str().ok_or("附件标识必须是字符串")?;
            if !super::super::resources::owns(&turn.core, &turn.sid, turn.member(), id) {
                return Err("附件必须来自当前成员的生成结果".into());
            }
            if !attachments.iter().any(|v| v == id) {
                attachments.push(id.to_owned())
            }
        }
    }
    Ok(Reply {
        natural: continuations.is_empty() && owner && input.get("members").is_none(),
        continuations,
        presentation: presentation::detail(turn,call,"reply"),
        text,
        pass,
        routes,
        attachments,
        ..Reply::default()
    })
}

pub(super) fn body(output: &Value) -> String {
    if let Some(text) = output.as_str() {
        return text.into();
    }
    if output["ok"] == false || output["error"].is_string() {
        return output.to_string();
    }
    if let Some(s) = output["content"].as_str() {
        if let Some(note) = output["notice"].as_str().filter(|n| !n.trim().is_empty()) {
            return format!("{s}\n{note}");
        }
        return s.into();
    }
    if output.get("job_id").is_some() {
        return output.to_string();
    }
    if let Some(stdout) = output["stdout"].as_str() {
        let mut text = stdout.to_owned();
        if let Some(stderr) = output["stderr"].as_str().filter(|s| !s.is_empty()) {
            text.push_str(&format!("\n[stderr]\n{stderr}"))
        }
        if output["timed_out"] == true {
            text.push_str(&format!("\n[timed out after {}ms]", output["duration_ms"]))
        }
        if let Some(code) = output["exit_code"].as_i64().filter(|n| *n != 0) {
            text.push_str(&format!("\n[exit code: {code}]"))
        }
        if let Some(spill) = output.get("spill") {
            text.push_str(&format!("\n[spill refs: {spill}]"))
        }
        if text.trim().is_empty() {
            return "(no output)".into();
        }
        return text;
    }
    output.to_string()
}

fn delegate(
    turn: Turn,
    cfg: Config,
    input: Value,
) -> futures_util::future::BoxFuture<'static, RpcResult> {
    Box::pin(async move {
        if cfg.child {
            return Err(invalid("子 Agent 不可继续委派"));
        }
        let task = required(&input, "task")?;
        let name = opt(&input, "agent_type")?.unwrap_or(&cfg.template_name);
        store::load_template(&turn.core, name)?;
        let child = new_id();
        db(&turn.core)?.execute("INSERT INTO sessions(id,title,agent_type,parent_session_id,workspace,created_at,updated_at)
        VALUES(?1,'子 Agent 运行',?2,?3,?4,?5,?5)",params![child,name,turn.sid,cfg.workspace.to_string_lossy(),now_ms()])?;
        let child_cfg = match Config::load(&turn.core, &child, None) {
            Ok(c) => c,
            Err(e) => {
                db(&turn.core)?.execute("DELETE FROM sessions WHERE id=?1", [&child])?;
                return Err(e);
            }
        };
        let mut child_turn = Turn::begin(&turn.core, &child, json!({"child":true}))?;
        child_turn.stop = turn.stop.clone();
        if turn.member().is_some() {
            child_turn.delegated_by = Some(Arc::new(turn.clone()));
        }
        let result = Box::pin(send_single(&child_turn, &child_cfg, task, &[], None)).await;
        child_turn.finish();
        forget(&child);
        let answer = result?;
        Ok(
            json!({"ok":answer["status"]=="completed","child_session_id":child,"agent_type":name,"model":child_cfg.model,
        "result":answer["finalText"],"error":answer["error"],"metering":answer["metering"]}),
        )
    })
}

pub(super) async fn tool(turn: &Turn, cfg: &Config, call: &Value) -> RpcResult {
    let name = required(call, "name")?;
    if name == "read_tool_result" {
        return continuation::read(turn,cfg,call);
    }
    if !cfg.names.iter().any(|allowed| allowed == super::super::mcp::capability(name)) {
        return Err(invalid("工具不在本轮允许范围"));
    }
    turn.check()?;
    if turn.member().is_none() && turn.delegated_by.is_none() {
        return dispatch(turn, cfg, call).await;
    }
    let cfg = cfg.clone();
    let call = call.clone();
    committed(turn, move |task| async move {
        // Transport item IDs need not equal the bridge RPC ID. Own a single
        // durable call even when the external waiter disconnects mid-command.
        if call["name"] == "run_command" && task.member().is_some() && cfg.external() {
            let mut call = call;
            call["id"] = json!(new_id());
            call["runId"] = json!(task.run_id);
            ledger::record_tool(&task, &call, "executing")?;
            let outcome = admitted_tool(task.clone(), cfg, call.clone()).await;
            let delivered = deliver(&task, call, outcome.clone())?;
            let row = ledger::assistant(&task, &Reply::default(), true, &[delivered])?;
            task.event("assistant.message", row);
            outcome
        } else {
            admitted_tool(task, cfg, call).await
        }
    })
    .await
}

// Dropping a UI waiter must not cancel an admitted write. An explicit turn
// stop, however, must be able to abandon a slow response without replaying it.
async fn wait_for_tool(turn: &Turn, name: &str, operation: impl std::future::Future<Output = RpcResult>) -> RpcResult {
    if name != "generate_image" && name != "generate_video" && !name.starts_with("mcp_") {
        return operation.await;
    }
    turn.check()?;
    let mut stop = turn.stop.clone();
    tokio::select! {biased;
        _ = stop.changed() => {
            if name == "generate_image" || name == "generate_video" {
                Ok(json!({"ok":false,"unknown":true,"cancelled":true,
                    "error": if name == "generate_video" {
                        "已停止等待视频生成，上游结果未知，可能已计费，请只用 video_status 查证原作业，请勿自动重新提交。"
                    } else {
                        "已停止等待生图，上游结果未知，可能已计费，请勿自动重新生成。"
                    }}))
            } else {
                Ok(json!({"ok":false,"unknown":true,"cancelled":true,
                    "error":"已停止等待 MCP，请核对原操作的结果，避免重复执行。"}))
            }
        },
        result = operation => result,
    }
}

#[tokio::test]
async fn picture_and_mcp_stop_only_abandon_the_wait() {
    let fixture = crate::native::chat::tests::SingleDisplay::new().await;
    for name in ["generate_image", "generate_video", "mcp__demo__example", "mcp_register"] {
        let mut task = fixture.turn.clone();
        let (cancel, stop) = tokio::sync::watch::channel(false);
        task.stop = stop;
        let result = wait_for_tool(&task, name, async {
            cancel.send_replace(true);
            std::future::pending().await
        }).await.unwrap();
        assert_eq!(result["cancelled"], true);
        if matches!(name,"generate_image"|"generate_video") {
            assert_eq!(result["unknown"], true);
            assert!(result["error"].as_str().unwrap().contains("可能已计费"));
        }
    }
}

pub(super) fn video_authorized(task:&Turn,cfg:&Config,name:&str)->bool{
    if task.member().is_none() || task.delegated_by.is_some() || work::recheck(task,name).is_err(){return false}
    Config::load(&task.core,&task.sid,task.member()).is_ok_and(|live|{
        live.names.iter().any(|n|n==name) && live.template_name==cfg.template_name &&
        live.template["provider"]==cfg.template["provider"] && live.model==cfg.model &&
        live.template["video_generation_model"]==cfg.template["video_generation_model"]
    })
}
async fn admitted_tool(mut task: Turn, cfg: Config, call: Value) -> RpcResult {
    let tool_name=required(&call,"name")?;
    let attachment = media::eligible(&task, &cfg, &call)?;
    let check_live=|task:&Turn| -> Result<(),RpcError> {
        if task.member().is_none() || tool_name.starts_with("mcp__") {return Ok(())}
        let current=Config::load(&task.core,&task.sid,task.member())?;
        if !current.names.iter().any(|v|v==super::super::mcp::capability(tool_name)) || current.template_name!=cfg.template_name {
            return Err(invalid("成员工具授权已变更"));
        }
        Ok(())
    };
    if task.auto_ticket.is_some() && task.delegated_by.is_none() {
        check_live(&task)?;
        work::automatic::prepare(&mut task,&call,attachment)?;
    }
    let principal = task.delegated_by.as_deref().unwrap_or(&task);
    let admission = work::admit_scoped(principal, &call, attachment)?;
    if let Err(err)=check_live(&task) {
        admission.finish(false)?;
        return Err(err);
    }
    if call["name"]=="generate_video" {
        if task.member().is_none() || task.task().is_none() || task.delegated_by.is_some(){
            admission.finish(false)?;
            return Err(invalid("视频生成需要原群成员及可信发送记录"));
        }
        let mut template=cfg.template.clone();
        template["_requestId"]=json!(task.task());
        template["_videoRun"]=json!(task.run_id);
        template["_videoExecution"]=json!(task.work_execution);
        let check=||video_authorized(&task,&cfg,"generate_video");
        let launched_at = now_ms();
        let result=wait_for_tool(&task,"generate_video",crate::native::video_jobs::generate(
            &task.core,&task.sid,task.member().unwrap(),&template,required(&call,"id")?,&call["input"],check
        )).await;
        if result.as_ref().is_err() || result.as_ref().is_ok_and(|v|v["cancelled"]==true) {
            let _=crate::native::video_jobs::abandoned(&task.core,&task.sid,task.task().unwrap(),required(&call,"id")?,&task.run_id);
        }
        if let Ok(v)=&result && v["status"]==crate::native::video_jobs::ACCEPTED {
            group::watch_video(task,admission,required(v,"job_id")?.to_string(),cfg,launched_at).await?;
        }else{
            admission.settle(work::proof::outcome("generate_video",&result),None,work::proof::artifact("generate_video",&result))?;
        }
        return result;
    }
    if call["name"] == "run_command" {
        let mut cfg = cfg;
        let id = new_id();
        cfg.template["_job"] = json!(id);
        let scope = principal.work_execution.clone().unwrap_or_default();
        cfg.template["_jobScope"] = json!(scope);
        let launched_at = now_ms();
        let mut result = {
            let dispatch = dispatch(&task, &cfg, &call);
            tokio::pin!(dispatch);
            let mut previous = Value::Null;
            loop {
                tokio::select! {
                    value = &mut dispatch => break value,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(125)) => {
                        let stop = work::recheck(principal,"run_command").is_err();
                        if let Ok(row) = tools::observe_command(&task.core,&task.sid,task.member(),&id,&scope,stop).await
                            && row["status"] == "running" {
                            let preview = json!({"stdout":row["stdout"],"stderr":row["stderr"]});
                            if preview != previous {
                                task.event("command.progress",json!({"id":call["id"],"runId":task.run_id,
                                    "jobId":id,"stdout":preview["stdout"],"stderr":preview["stderr"]}));
                                previous = preview;
                            }
                        }
                    }
                }
            }
        };
        if result.as_ref().is_ok_and(|v| v["status"]=="running") {
            if task.member().is_some() && task.delegated_by.is_none() {
                group::watch_job(task,admission,id,required(&call,"id")?.to_string(),scope,
                    launched_at,result.as_ref().unwrap()).await;
                return result;
            }
            // A legacy delegated session has no independent group scheduler.
            loop {
                let stop = work::recheck(principal,"run_command").is_err();
                result = tools::observe_command(&task.core,&task.sid,task.member(),&id,&scope,stop).await;
                if !result.as_ref().is_ok_and(|v|v["status"]=="running"){break}
                tokio::time::sleep(std::time::Duration::from_millis(125)).await;
            }
        }
        admission.finish(result.as_ref().is_ok_and(|v|v["ok"]==true && v["status"]!="killed" && v["exit_code"]==0))?;
        return result;
    }
    let name = required(&call, "name")?;
    let mut recorded = None;
    let mut result = if matches!(super::super::mcp::capability(name), "mcp_register" | "mcp_unregister" | "mcp_list") {
        wait_for_tool(&task, name, super::super::mcp::manage_recorded(&task.core, name, &call["input"],
            |conn| work::recheck_locked(principal, super::super::mcp::capability(name), conn), &mut recorded)).await
    } else if let Some(binding) = &admission.binding {
        let principal = principal.clone();
        let key = binding.clone();
        wait_for_tool(&task, name, super::super::mcp::call(
            &task.core,
            required(&call, "name")?,
            &call["input"],
            Some(binding),
            &cfg.template["_mcpSources"][required(&call, "name")?],
            Some(Box::new(move || work::recheck(&principal, &key).is_ok())),
        ))
        .await
    } else {
        dispatch(&task, &cfg, &call).await
    };
    if name=="generate_image" && let Some(exec)=&task.work_execution
        && let Ok(v)=&result && let Some(id)=v["attachment_id"].as_str() {
        db(&task.core)?.execute("INSERT OR IGNORE INTO automatic_artifacts(execution,attachment)
            SELECT execution,? FROM automatic_work WHERE execution=?",params![id,exec])?;
    }
    let generation=if name.starts_with("mcp__"){
        cfg.template["_mcpSources"][name][1].as_str().map(str::to_owned)
    } else {recorded};
    let observed=if admission.binding.is_some() {
        result.as_mut().ok().and_then(Value::as_object_mut).and_then(|o|o.remove("_observedRead"))
    } else { None };
    let artifact=work::proof::artifact(name,&result);
    admission.settle_with_reads(work::proof::outcome(name,&result),generation.as_deref(),artifact,
        observed.as_ref().map(|r|(name,r)))?;
    result
}

async fn dispatch(turn: &Turn, cfg: &Config, call: &Value) -> RpcResult {
    let name = required(call, "name")?;
    if matches!(super::super::mcp::capability(name), "mcp_register" | "mcp_unregister" | "mcp_list") {
        return wait_for_tool(turn, name, super::super::mcp::manage(&turn.core,name,&call["input"],|_|Ok(()))).await;
    }
    if matches!(name,"video_status"|"video_cancel") && !video_authorized(turn,cfg,name){
        return Err(invalid("视频操作权限已变化，请重新查看"));
    }
    if name == "read_context_source" {
        return recall::tool(
            turn,
            required(call, "id")?,
            &call["input"],
            call["sourceBudgetBytes"].as_u64().unwrap_or(0) as usize,
        );
    }
    if matches!(
        name,
        "group_create_child"
            | "group_external_send"
            | "group_external_read"
            | "group_external_decide"
            | "group_workspace_status"
            | "group_workspace_merge"
            | "group_workspace_reclaim"
    ) {
        return cross::tool(turn, call).await;
    }
    if matches!(name,"read_video"|"video_overview"|"read_video_frames"|"audio_edit"|"audio_export"|"audio_preview"|"music_notes"|"music_parts"|"music_midi"|"music_compose_midi"|"music_overview"|"read_music_section"|"compare_music"|"audio_overview"|"read_audio_section"|"read_audio"){
        return media::tool(turn,cfg,call).await;
    }
    if name == "read_image" {
        if !media::pictures(cfg) {
            return Err(invalid("当前模型未声明图片输入能力"));
        }
        let path = required(&call["input"], "path")?;
        if let Some(id) = path.strip_prefix("attachment:") {
            if turn.member().is_some() { media::guard_call(turn,cfg,call)?; }
            let image = projection::visible_image(turn, id)?;
            if turn.member().is_some() { media::guard_call(turn,cfg,call)?; }
            return Ok(
                json!({"ok":true,"content":format!("已读取图片 {path}"),"image":{"path":path},"readImageBlock":image}),
            );
        }
    }
    if name == "spawn_subagent" {
        let cfg = cfg.clone();
        let args = call["input"].clone();
        return committed(turn, move |turn| delegate(turn, cfg, args)).await;
    }
    let mut template = cfg.template.clone();
    if name.starts_with("job_") {
        let principal = turn.delegated_by.as_deref().unwrap_or(turn);
        if principal.member().is_some() {
            work::recheck(principal, name)?;
        }
        template["_jobScope"] = json!(principal.work_execution.as_deref().unwrap_or(""));
    }
    if name == "generate_image" {
        template["_requestId"] = json!(turn.lease["requestId"].as_str().unwrap_or(&turn.run_id));
    }
    if name == "read_spill" {
        template["_maxSpillBytes"] = json!(continuation::per_call_budget(cfg));
    }
    if matches!(name, "write_file" | "edit_file")
        && let Some(patterns) = cfg.writable_paths.as_deref()
    {
        let target_path = call["input"]["path"].as_str().unwrap_or("");
        if let Err(reason) = store::check_writable_path(&cfg.workspace, target_path, patterns) {
            return Ok(json!({"ok": false, "error": reason}));
        }
    }
    let id = required(call, "id")?;
    if READ_ONLY.contains(&name) {
        let mut stop = turn.stop.clone();
        tokio::select! {biased;
            _=stop.changed()=>Err(failed("cancelled")),
            res=tools::execute_scoped(&turn.core,&cfg.workspace,&turn.sid,turn.member(),&template,id,name,&call["input"])=>res
        }
    } else {
        let workspace = cfg.workspace.clone();
        let call = call.clone();
        let external = cfg.external();
        committed(turn, move |task| async move {
            let call_id = required(&call, "id")?;
            let name = required(&call, "name")?;
            if name == "job_kill" && task.member().is_some() {
                group::request_member_stop(&task, required(&call["input"], "job_id")?).await?;
            }
            let result = wait_for_tool(&task, name, tools::execute_scoped(
                &task.core,
                &workspace,
                &task.sid,
                task.member(),
                &template,
                call_id,
                name,
                &call["input"],
            ))
            .await;
            // Cancellation can tear down the external stream before its
            // mcpToolCall item arrives. Keep the completed effect as evidence.
            if external && task.cancelled() && !(name == "run_command" && task.member().is_some()) {
                ledger::record_tool(&task, &call, "executing")?;
                let completed = deliver(&task, call, result.clone())?;
                let row = ledger::assistant(
                    &task,
                    &Reply::default(),
                    task.member().is_some(),
                    &[completed],
                )?;
                task.event("assistant.message", row);
            }
            result
        })
        .await
    }
}

// Keep the existing error code and message. The structured marker survives
// nested committed() calls without classifying errors by their display text.
fn interrupted_tool_error(message: impl Into<String>) -> RpcError {
    failed(message).with_data(json!({"toolInterrupted":true}))
}

pub(super) fn tool_interrupted(outcome: &RpcResult) -> bool {
    outcome.as_ref().is_err_and(|err| {
        err.data.as_ref().is_some_and(|data| data["toolInterrupted"] == true)
    })
}

/// A write that already acquired its commit right must outlive a dropped
/// HTTP/MCP waiter. The final cancellation check precedes the first poll of
/// the write. After that point the actual result determines the tool status.
pub(super) async fn committed<F, Fut>(turn: &Turn, start: F) -> RpcResult
where
    F: FnOnce(Turn) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = RpcResult> + Send + 'static,
{
    let permission = turn
        .effects
        .clone()
        .try_read_owned()
        .map_err(|_| interrupted_tool_error("工具已停止接收请求"))?;
    let task = turn.clone();
    tokio::spawn(async move {
        let _permission = permission;
        task.check()?;
        start(task).await
    })
    .await
    .map_err(|e| interrupted_tool_error(format!("工具任务中断：{e}")))?
}

const READ_ONLY: [&str; 11] = [
    "read_file",
    "list_dir",
    "glob_file",
    "grep_file",
    "find_symbol",
    "read_spill",
    "read_image",
    "get_current_time",
    "web_search",
    "web_fetch",
    "video_status",
];
fn tool_groups(calls: &[Value], limit: usize) -> Vec<(usize, usize)> {
    let read_only = READ_ONLY.into_iter().map(str::to_owned).collect();
    let names = calls
        .iter()
        .map(|c| c["name"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>();
    crate::execution::plan_tool_groups(&names, &read_only, limit)
}

/// 早退轻拉回的固定静态提醒（逐字节恒定，不进入任何静态 system 前缀）。
pub(super) const PREMATURE_STOP_NUDGE: &str = "当前工作回合没有工具调用次数上限，你也尚未释放当前工作。如果还能继续完成修改或验证，请直接继续调用工具；如确实受阻或已完成全部必要工作，请再次调用 group_react 说明具体结果或阻塞原因。";

/// 六重确定性早退轻拉回守卫的输入（宁漏勿误，全部满足才触发）。
pub(super) struct PrematureGuard<'a> {
    pub nudged: bool,
    pub owner: bool,
    pub active_work: bool,
    pub writable: bool,
    pub mutated: bool,
    pub had_error: bool,
    pub pending: bool,
    pub closing: bool,
    pub pass: bool,
    pub text: &'a str,
}

/// 确定性早退判定：只看固定子串，宁漏勿误。
/// （A）显式工具预算/次数上限措辞；或（B）同时出现未完成与留待后续两类措辞。
pub(super) fn looks_like_premature_budget_stop(text: &str) -> bool {
    const BUDGET: [&str; 6] = [
        "工具预算",
        "调用次数上限",
        "工具调用次数",
        "tool call budget",
        "tool budget",
        "tool limit",
    ];
    const UNFINISHED: [&str; 3] = ["尚未完成", "还没完成", "未完成"];
    const LATER: [&str; 4] = ["下一轮", "下轮", "后续轮次", "下一次继续"];
    let lowered = text.to_lowercase();
    if BUDGET
        .iter()
        .any(|needle| lowered.contains(&needle.to_lowercase()))
    {
        return true;
    }
    UNFINISHED.iter().any(|n| text.contains(n)) && LATER.iter().any(|n| text.contains(n))
}

/// 六重确定性早退轻拉回判定：全部条件同时成立才拦。
pub(super) fn premature_stop_guard(g: &PrematureGuard<'_>) -> bool {
    !g.nudged
        && !g.owner
        && g.active_work
        && g.writable
        && !g.mutated
        && !g.had_error
        && !g.pending
        && !g.closing
        && !g.pass
        && looks_like_premature_budget_stop(g.text)
}

/// 本步已成功写盘、起后台命令，或已释放/完成/撤回工单：不再轻拉回。
pub(super) fn mutating_or_release(record: &Value) -> bool {
    match record["name"].as_str() {
        Some("write_file" | "edit_file" | "run_command") => {
            record["status"] == "done" || record["background"] == true
        }
        Some("group_work") => matches!(
            record["input"]["action"].as_str(),
            Some("release" | "complete" | "withdraw")
        ),
        _ => false,
    }
}

/// 控制调用的配对落盘：清空私聊回复正文、追加配对的 tool_use/tool_result 行，
/// 并把控制调用从公开记录里剔除。生产循环与离线回归共用。
pub(super) fn settle_control_rows(
    turn: &Turn,
    cfg: &Config,
    ctl: &str,
    controls: usize,
    reply: &mut Reply,
    saved: &mut Vec<Value>,
    messages: &mut Vec<Value>,
) -> Result<(), RpcError> {
    let private = turn.member().is_some();
    if private && controls > 0 {
        reply.text.clear()
    }
    if controls > 0 && !turn.cancelled() {
        messages.extend(render_row(
            turn,
            cfg,
            &json!({"role":"assistant","toolCalls":saved}),
        )?);
    }
    if controls > 0 {
        saved.retain(|c| c["name"] != ctl);
    }
    Ok(())
}

/// Only an accepted reply ends the step. A nudge must have its tool result
/// queued for the next model request before we report that the step continues.
fn deliver_control(
    turn: &Turn,
    call: Value,
    outcome: ControlOutcome,
    ack: &mut Option<i64>,
    saved: &mut Vec<Value>,
) -> Result<Option<Reply>, RpcError> {
    match outcome {
        ControlOutcome::Accepted { decision, ack: slot } => {
            *ack = slot;
            Ok(Some(decision))
        }
        ControlOutcome::Nudged => {
            saved.push(deliver(turn, call, Err(invalid(PREMATURE_STOP_NUDGE)))?);
            Ok(None)
        }
    }
}

/// 控制调用（group_react / group_route）在生产分支里的两种结局。
pub(super) enum ControlOutcome {
    Accepted { decision: Reply, ack: Option<i64> },
    Nudged,
}

/// 控制调用的落盘与早退轻拉回分支：生产循环与离线回归走同一函数。
/// 守卫的全部输入都从真实生产对象（Turn / defs / Attempt）推出；被拉回时不写
/// `control.accepted`、不公开半成品，也不碰协议纠偏预算（本函数无预算参数）。
#[allow(clippy::too_many_arguments)]
pub(super) fn settle_control(
    turn: &Turn,
    cfg: &Config,
    defs: &Value,
    attempt: &Attempt,
    call: &Value,
    mut decision: Reply,
    reply: &Reply,
    nudged: &mut bool,
    mutated: bool,
    ack: Option<i64>,
) -> Result<ControlOutcome, RpcError> {
    let writable = defs.as_array().is_some_and(|list| {
        list.iter()
            .any(|d| matches!(d["name"].as_str(), Some("write_file" | "edit_file")))
    });
    if premature_stop_guard(&PrematureGuard {
        nudged: *nudged,
        owner: turn.mode() == "owner",
        active_work: turn.work_execution.is_some(),
        writable,
        mutated,
        had_error: attempt.recovery.had_error,
        pending: attempt.recovery.pending,
        closing: attempt.recovery.closing,
        pass: decision.pass,
        text: &decision.text,
    }) {
        *nudged = true;
        history::event(
            turn,
            "premature_stop_nudged",
            &json!({"callId": call["id"], "workExecution": turn.work_execution}),
        )?;
        return Ok(ControlOutcome::Nudged);
    }
    history::event(turn,"control.accepted",&json!({"id":call["id"],"input":call["input"],
        "name":call["name"],"pass":decision.pass,"text":decision.text,
        "routes":decision.routes,"thinking":reply.thinking}))?;
    ledger::record_tool(turn, call, "done")?;
    decision.input = reply.input;
    decision.output = reply.output;
    projection::link_images(turn, cfg, &mut decision);
    Ok(ControlOutcome::Accepted { decision, ack })
}

pub(super) fn deliver(turn: &Turn, call: Value, output: RpcResult) -> RpcResult {
    let value=match &output { Ok(r)=>r.clone(),Err(e)=>json!({"ok":false,"error":e.message}) };
    if value["spill"].is_object(){history::command(turn,required(&call,"id")?,&value)?;}
    history::event(turn,"tool.output",&json!({"id":call["id"],"name":call["name"],"result":value}))?;
    deliver_stored(turn,call,output)
}
fn deliver_stored(turn:&Turn,mut call:Value,output:RpcResult)->RpcResult{
    super::super::mcp::redact_call(&mut call);
    let cancelled = output.as_ref().is_err_and(|err| err.message == "cancelled");
    let value = output.unwrap_or_else(|err| json!({"ok":false,"error":err.message}));
    let status = if cancelled || value["cancelled"] == true || (call["name"] == "run_command" && value["status"] == "killed") {
        "cancelled"
    } else if value["ok"] == false || value["error"].is_string() {
        "error"
    } else {
        "done"
    };
    let text = if call["name"] == "spawn_subagent" && value["ok"] == true {
        for (key, source) in [
            ("childSessionId", "child_session_id"),
            ("childAgentType", "agent_type"),
            ("childModel", "model"),
            ("childMetering", "metering"),
        ] {
            call[key] = value[source].clone();
        }
        value["result"].as_str().unwrap_or_default().to_string()
    } else {
        body(&value)
    };
    call["resultPreview"] = json!(if text.chars().count() > 300 {
        text.chars().take(300).collect::<String>() + "..."
    } else {
        text.clone()
    });
    if let Some(info)=value.get("audioRead"){call["audioRead"]=info.clone();}
    if let Some(info)=value.get("videoRead"){call["videoRead"]=info.clone();}
    if value["unknown"] == true || value["status"] == "unknown" {
        call["uncertainOutcome"] = json!({"unknown":true});
    }
    call["result"] = json!(text);
    call["status"] = json!(status);
    if !value["hunks"].is_null() {
        call["hunks"] = value["hunks"].clone();
    } else if let Some(reason) = value["hunks_omitted"].as_str() {
        call["hunksOmitted"] = json!(reason);
    }
    if call["name"] == "read_image"
        && let Some(path) = value["image"]["path"].as_str()
    {
        let reference=digest(&json!([turn.run_id,turn.response_id,call["id"],path]));
        let block=if value["readImageBlock"].is_object(){value["readImageBlock"].clone()}else{
            projection::result_image_for_file_verified(turn,path,&value["image"])?
        };
        history::material(&*db(&turn.core)?,&turn.sid,turn.member().unwrap_or(""),&reference,&block)?;
        call["image"] = json!({"path":path,"version":reference});
    }
    if matches!(call["name"].as_str(),Some("generate_video"|"video_status"|"video_cancel")) && value["job_id"].is_string(){
        call["videoJobId"]=value["job_id"].clone();
        if call["name"]=="generate_video" && value["status"]=="accepted" {call["background"]=json!(true);}
    }
    if value["status"] == "running" && call["name"] == "run_command" {
        call["jobId"] = value["job_id"].clone();
        call["background"]=json!(true);
        call["status"] = json!("executing");
        turn.event("command.progress",json!({"id":call["id"],"runId":turn.run_id,
            "jobId":value["job_id"],"stdout":value["stdout"],"stderr":value["stderr"],"background":true}));
    } else {
        ledger::record_tool(turn, &call, status)?;
    }
    Ok(call)
}

fn capture(
    turn: &Turn,
    cfg: &Config,
    system: &str,
    messages: &[Value],
    defs: &Value,
    record: &usage::Record,
) -> Result<(),RpcError> {
    let budget = &record.data["budget"];
    let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let safe=media::snapshot(messages);
    let messages=&safe;
    let snapshot = json!({"attemptId":record.id,"sessionId":turn.sid,"model":cfg.model,"system":system,"messages":messages,"videoDeliveries":record.data["videoDeliveries"],"tools":defs.to_string(),"agentType":cfg.template_name,
        "thinkingMode":cfg.thinking,"thinkingEffort":cfg.effort,"capturedAt":stamp,"windowTokens":cfg.window,
        "breakdown":{"level1Tokens":budget["level1"],"level2Tokens":budget["level2"],"rawTokens":budget["raw"],
        "fixedOverheadTokens":budget["systemTokens"].as_i64().unwrap_or(0)+budget["toolTokens"].as_i64().unwrap_or(0),
        "windowTokens":cfg.window,"usedTokens":budget["localInputTokens"],"conversationTokens":budget["messageTokens"].as_i64().unwrap_or(0)+budget["imageTokens"].as_i64().unwrap_or(0)+budget["videoReserveTokens"].as_i64().unwrap_or(0),
        "videoReserveTokens":budget["videoReserveTokens"],
        "requestedMaxTokens":budget["requestedMaxTokens"],"reservedOutputTokens":budget["reservedOutputTokens"],"estimatedInputTokens":budget["inputTokens"],
        "calibrationTokens":budget["adjustment"],"calibrationSource":budget["decision"],"reason":"pending","actualInputTokens":null,
        "prefixHash":record.data["prefixHash"],"prefixChanged":record.data["prefixChanged"],"prefixChangeReason":record.data["prefixChangeReason"]}});
    history::save_snapshot(turn,&snapshot)?;
    turn.state
        .latest
        .lock()
        .unwrap()
        .insert(turn.member().unwrap_or("").into(), snapshot.clone());
    turn.event("context.snapshot", snapshot);
    Ok(())
}

// This is the only mixed batch with a work operation. Validate the complete
// pair before either query can affect the member's speech cursor.
fn query_pair(turn:&Turn,calls:&[Value])->bool{
    if calls.len()!=2 || turn.member().is_none() || turn.mode()=="ordinary" || turn.speech.is_none()
        || work::dispatch::pending(turn) || calls[0]["id"]==calls[1]["id"]
        || calls.iter().any(|v|!v["id"].as_str().is_some_and(|id|!id.trim().is_empty())) {return false}
    let Some(list)=calls.iter().find(|v|v["name"]=="group_work") else{return false};
    let input=&list["input"];
    input["action"]=="list"
        && input.as_object().is_some_and(|o|o.keys().all(|k|matches!(k.as_str(),"action"|"history")))
        && input.get("history").is_none_or(Value::is_boolean)
        && calls.iter().any(|v|v["name"]=="group_read" && v["input"]==json!({}))
}

fn record_dispatch(turn: &Turn, call: &Value) -> Result<(), RpcError> {
    let mut dispatched=call.clone();
    crate::native::mcp::redact_call(&mut dispatched);
    history::event(turn,"tool.dispatch",&dispatched)
}

fn query_results(turn:&Turn,calls:&[Value])->Result<Vec<Value>,RpcError>{
    turn.check()?;
    if !query_pair(turn,calls){return Err(invalid("invalid_query_pair"))}
    let list=usize::from(calls[0]["name"]!="group_work");
    let read=1-list;
    record_dispatch(turn,&calls[list])?;
    let guard = turn.begin_step_tool("group_work");
    let first=work::manage(turn,&calls[list]);
    guard.finish(&first);
    let ok=first.is_ok();
    let mut saved=vec![Value::Null;2];
    saved[list]=deliver(turn,calls[list].clone(),first)?;
    let ready=if ok { turn.check() }
        else {Err(invalid("工作列表查询失败，未推进群消息位置"))};
    let next=match ready {
        Ok(()) => {
            record_dispatch(turn,&calls[read])?;
            let guard = turn.begin_step_tool("group_read");
            let result = speech::call(turn,&calls[read]);
            guard.finish(&result);
            result
        }
        Err(error) => {
            history::event(turn,"tool.refused",&json!({"id":calls[read]["id"],
                "name":calls[read]["name"],"error":error.message}))?;
            Err(error)
        }
    };
    saved[read]=deliver(turn,calls[read].clone(),next)?;
    Ok(saved)
}

fn refused_catalog(
    turn: &Turn, cfg: &Config, attempt: &Attempt, defs: &Value, calls: &mut [Value],
) -> Result<Option<Value>, RpcError> {
    let closing = attempt.recovery.closing;
    let ctl = control_name(turn);
    // Recheck the live subset without ever adding a grant to this response.
    let mut checked = defs.clone();
    if attempt.reviews == 0 {
        let mut live = turn.clone();
        work::surface(&mut live, cfg, &mut String::new(), &mut checked)?;
        let changed = live.work_execution != turn.work_execution;
        if changed {
            checked.as_array_mut().unwrap().retain(|d| d["name"] == ctl);
        }
    }
    let closing_ids = if closing { work::closing_ids(turn)? } else { Default::default() };
    for call in calls.iter_mut() {
        if let Err(e) = media::preflight(turn, cfg, call) {
            turn.check()?;
            call["preflightError"] = json!(e.message);
        }
    }
    let paired=!closing && query_pair(turn,calls);
    let reject = calls.iter().any(|call| {
        let name = call["name"].as_str().unwrap_or_default();
        call.get("preflightError").is_some()
            || !checked.as_array().is_some_and(|v| v.iter().any(|d| d["name"] == name))
            || attempt.recovery.uncertain(name, &call["input"])
            || (closing && !recovery::closing_action(name, &call["input"], ctl,
                call["input"]["id"].as_str().is_some_and(|id|closing_ids.contains(id))))
            || (!paired && calls.len()>1 && matches!(name, "group_route" | "group_react" | "group_work"))
    });
    Ok(reject.then_some(checked))
}

pub(super) async fn execute(
    turn: &Turn,
    cfg: &Config,
    meter: &mut Meter,
    context: Option<&mut Attempt>,
) -> Result<Reply, RpcError> {
    turn.validate(&*db(&turn.core)?)?;
    let mut configured = cfg.clone();
    let (mut system, mut defs) = cfg.surface(turn);
    super::super::mcp::refresh(&mut configured.names, &mut configured.template, &mut defs);
    let cfg = &configured;
    let mut local = Attempt::default();
    let attempt = context.unwrap_or(&mut local);
    if attempt.coordinated() && cfg.external() {
        return Err(invalid("free_trial_requires_gateway"));
    }
    if matches!(attempt.experiment.as_str(), "D" | "S" | "T" | "P") {
        for d in defs
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .filter(|d| d["name"] == "group_react")
        {
            d["input_schema"]["properties"]["answered_seq"] =
                json!({"type":"integer","description":"本轮已完整答复的增量用户消息编号，可省略"});
        }
    }
    if attempt.experiment == "P" {
        let b = turn.state.chain.lock().await.board(turn)?.clone();
        b.configure(
            &mut system,
            &mut defs,
            turn.mode() == "owner",
            attempt.ticket.is_none(),
        );
    }
    if attempt.experiment == "T" && attempt.reviews == 0 {
        system.push_str("\n当前为前台串行调度，其他成员在等你。普通对话或短操作可直接进行。准备独立承担耗时或可分工的工作时，建议先单独调用 claim_work 公开说明自己承担的部分，其他成员即可开始，你会继续在后台工作。留意已认领内容，避免重复。该工具不结束本轮，不锁文件。最终用 group_react 汇报。");
        defs.as_array_mut().unwrap().push(json!({"name":"claim_work","description":"公开认领工作并转入后台，允许其他成员并行。每次运行限一次。","input_schema":{"type":"object","properties":{"description":{"type":"string"}},"required":["description"]}}));
    }
    let base_system = system.clone();
    let mut candidates = defs.clone();
    if turn.member().is_some() {
        work::configure(turn, &mut system, &mut defs)?;
        work::describe_access(turn, cfg, &mut defs)?;
        if turn.speech.is_some() {
            speech::configure(&mut system, &mut defs);
        }
    }
    if defs.as_array().is_some_and(|v|!v.is_empty()) {
        defs.as_array_mut().unwrap().push(continuation::definition());
    }
    if attempt.reviews > 0 {
        defs.as_array_mut()
            .unwrap()
            .retain(|d| d["name"] == "group_react");
    }
    if cfg.external() {
        if turn.delegated_by.is_some() {
            return Err(invalid(
                "group_work_runner_incompatible: 外部运行器未提供可强制的工具限制，已拒绝启动",
            ));
        }
        // Keep the candidate catalog in the bridge for the next refresh.
        work::surface(&mut turn.clone(),cfg,&mut system,&mut defs.clone())?;
        if let Some(work_note) = work::snapshot_for_turn(turn)? {
            system.push('\n');
            system.push_str(&work_note);
        }
        if turn.speech.is_some()
            && let Some(roster_note) = participation::roster_text(turn)?
        {
            system.push('\n');
            system.push_str(&roster_note);
        }
        if turn.mode() != "ordinary" && turn.lease["forced"] == true {
            system.push('\n');
            system.push_str(group_prompts::forced_notice());
        }
        let notices=participation::take(turn)?;
        for notice in &notices { system.push_str(notice); }
        let result = external::execute(turn, cfg, meter, attempt, &system, &defs).await;
        if result.is_ok(){participation::uploaded(turn,&[],true)?;}
        let _drained = turn.effects.write().await;
        turn.check()?;
        let mut reply = result?;
        projection::link_images(turn, cfg, &mut reply);
        return Ok(reply);
    }
    let mut first_scope=turn.clone();
    if attempt.reviews==0 {
        work::surface(&mut first_scope, cfg, &mut system, &mut defs)?;
    }
    if attempt.messages.is_empty() {
        attempt.projection = fold::project(turn, cfg, &system, &defs, false).await?;
        attempt.messages = std::mem::take(&mut attempt.projection.messages);
    }
    let mut corrections = 0;
    // 早退轻拉回：每步硬限 1 次，独立于 4 次协议纠偏预算。
    let mut premature_stop_nudged = false;
    // 本步是否已发生成功的写盘/命令或工单释放/完成/撤回：发生后就绝不强拉。
    let mut had_mutating_or_release = false;
    // Layer 4：上游明确 HTTP 400/413/422 超窗步内自救，每步硬限最多 1 次。
    let mut overflow_recovered = false;


    let mut previous_corrections = 0;
    let mut first = true;

    let mut mcp_digest = digest(&json!([
        &configured.template["_mcpSources"],
        super::super::mcp::bindings()
    ]));
    let mut cache_guard = CacheGuard::default();
    loop {
        let initial = std::mem::take(&mut first);
        turn.check()?;
        let mut scoped = first_scope.clone();
        if !initial && attempt.reviews == 0 {
            let next_mcp = digest(&json!([
                &configured.template["_mcpSources"],
                super::super::mcp::bindings()
            ]));
            if next_mcp != mcp_digest {
                super::super::mcp::refresh(&mut configured.names, &mut configured.template, &mut candidates);
                mcp_digest = digest(&json!([
                    &configured.template["_mcpSources"],
                    super::super::mcp::bindings()
                ]));
            }
            defs = candidates.clone();
            system = base_system.clone();
            if turn.member().is_some() {
                work::configure(turn, &mut system, &mut defs)?;
                work::describe_access(turn, &configured, &mut defs)?;
                if turn.speech.is_some() {
                    speech::configure(&mut system, &mut defs);
                }
                work::surface(&mut scoped,&configured,&mut system,&mut defs)?;
            }
            if defs.as_array().is_some_and(|v|!v.is_empty()){
                defs.as_array_mut().unwrap().push(continuation::definition());
            }
        }
        let cfg = &configured;
        if matches!(
            attempt.experiment.as_str(),
            "I" | "C" | "D" | "S" | "T" | "P"
        ) && (meter.requests > 0 || attempt.front.is_some())
            && attempt.reviews == 0
        {
            attempt.refresh(turn, cfg, None)?;
        }
        let closing = attempt.recovery.closing;
        if work::dispatch::stopped(turn) || (closing && work::dispatch::pending(turn)) {
            return Ok(Reply{pass:true,natural:true,..Default::default()});
        }
        if closing {
            if work::command_pending(&scoped)? {
                return Ok(Reply { pass: true, natural: true, ..Default::default() });
            }
            recovery::restrict(&mut defs, control_name(&scoped), !work::closing_ids(&scoped)?.is_empty());
        }
        let purpose = if corrections > previous_corrections || attempt.reviews > 0 {
            "correction"
        } else if attempt.messages.last().is_some_and(|m| {
            m["content"]
                .as_array()
                .is_some_and(|a| a.iter().any(|b| b["type"] == "tool_result"))
        }) {
            "tool"
        } else {
            "main"
        };
        previous_corrections = corrections;
        // Bind every call in this model response before dispatch. A stale response
        // cannot acquire a newer grant just because the member now has one.
        let turn = &scoped;
        if initial && attempt.reviews==0 && meter.requests==0 {
            media::initial(turn,cfg,&mut attempt.messages)?;
        }
        let notices = if turn.member().is_some() && turn.delegated_by.is_none() {
            group::attach_notices(turn, &mut attempt.messages).await
        } else {
            vec![]
        };
        for notice in participation::take(turn)?
            .into_iter()
            .chain(if attempt.reviews == 0 {
                work::step_notices(turn)?
            } else {
                vec![]
            })
        {
            let block=json!({"type":"text","text":notice});
            if let Some(end)=attempt.messages.last_mut().filter(|m|m["role"]=="user" && m["content"].is_array()){
                end["content"].as_array_mut().unwrap().push(block);
            } else { attempt.messages.push(json!({"role":"user","content":[block]})); }
        }
        media::attach_results(turn,&mut attempt.messages);
        media::fit_media(cfg, &system, &defs, &mut attempt.messages)?;
        // Layer 3: Mid-turn dynamic foreground compaction BEFORE final `fit()` rejection.
        if purpose == "tool" {
            let pre = attempt
                .projection
                .precheck(turn, cfg, &system, &attempt.messages, &defs, purpose)?;
            if pre["shouldCompact"] == true {
                let _ = fold::compact_mid_turn(
                    turn,
                    cfg,
                    &system,
                    &defs,
                    false,
                    &mut attempt.projection,
                    &mut attempt.messages,
                )
                .await?;
            }
        }
        let mut budget = attempt.projection.fit(
            turn,
            cfg,
            &system,
            &mut attempt.messages,
            &defs,
            None,
            purpose,
            None,
        )?;

        let mut record = usage::Record::begin_with_prefix(
            turn,
            cfg,
            purpose,
            &budget,
            None,
            usage::PrefixInput {
                system: &system,
                defs: &defs,
                closing,
                reviews: attempt.reviews,
            },
        )?;
        let before_bytes = serde_json::to_vec(&attempt.messages)?.len();
        let mut response = request(
            turn,
            cfg,
            &system,
            &attempt.messages,
            &defs,
            &mut record,
            || attempt.projection.check(turn),
        )
        .await;
        // Layer 4: Max 1 mid-turn self-recovery per step on explicit HTTP 400/413/422 overflow.
        // Delay `media::release()` until after the retry decision so pending media blocks survive.
        if !overflow_recovered
            && let Err(ref err) = response
            && fold::overflow(&err.message)
        {
            overflow_recovered = true;
            let first_id = record.id.clone();
            if fold::compact_mid_turn(
                turn,
                cfg,
                &system,
                &defs,
                true,
                &mut attempt.projection,
                &mut attempt.messages,
            )
            .await?
            {
                let after_bytes = serde_json::to_vec(&attempt.messages)?.len();
                if after_bytes < before_bytes
                    && let Ok(retry_budget) = attempt.projection.fit(
                        turn,
                        cfg,
                        &system,
                        &mut attempt.messages,
                        &defs,
                        None,
                        purpose,
                        Some(&first_id),
                    )
                {
                    let mut retry_record = usage::Record::begin_with_prefix(
                        turn,
                        cfg,
                        purpose,
                        &retry_budget,
                        Some(&first_id),
                        usage::PrefixInput {
                            system: &system,
                            defs: &defs,
                            closing,
                            reviews: attempt.reviews,
                        },
                    )?;
                    response = request(
                        turn,
                        cfg,
                        &system,
                        &attempt.messages,
                        &defs,
                        &mut retry_record,
                        || attempt.projection.check(turn),
                    )
                    .await;
                    budget = retry_budget;
                    record = retry_record;
                }
            }
        }
        media::release(&mut attempt.messages);

        let Output {
            mut reply,
            mut calls,
            mut refused,
            reason,
        } = match confirm_response(turn, &attempt.projection, attempt.reviews, closing, response) {
            Ok(o) => o,
            Err(e) => return Err(e),
        };
        let (cache_anomaly, cache_storm_stopped) = cache_guard.observe(cfg.window, &record.data);
        if let Some(anomaly) = cache_anomaly {
            record.record_cache_anomaly(turn, anomaly);
        }
        scoped.response_id = Some(record.id);
        let turn = &scoped;
        group::acknowledge_notices(turn, &notices, &attempt.messages).await;

        meter.input += reply.input;
        meter.output += reply.output;
        meter.requests += 1;
        meter.tools += (calls.len() + refused.len()) as i64;
        turn.event("agent.metering", meter.json());
        if cache_storm_stopped {
            return Err(failed(CACHE_MISS_STORM_STOPPED));
        }
        let structured = turn.mode() != "ordinary";
        let ctl = control_name(turn);
        let mut checked = None;
        if structured && !calls.is_empty() {
            checked = refused_catalog(turn, cfg, attempt, &defs, &mut calls)?;
            if checked.is_some() { refused = std::mem::take(&mut calls); }
        }
        if !refused.is_empty() {
            let invalid_submission = refused.iter().any(|c| matches!(c["name"].as_str(),Some("group_route"|"group_react")));
            attempt.refuse_batch(turn, cfg, &reply, &refused, checked.as_ref().unwrap_or(&defs))?;
            if invalid_submission && !work::dispatch::pending(turn) {
                let hint=if defs.as_array().is_some_and(|d|d.iter().any(|v|v["name"]==ctl)){
                    "请单独使用本轮发言工具提交有效答复"
                }else{
                    "请先用 group_work 处理当前工作"
                };
                let corrected = attempt.correct(&mut corrections,hint);
                if corrected.is_ok() {
                    turn.step_correction(hint);
                }
                corrected?;
            }
            continue;
        }
        if calls.is_empty() && reason=="end_turn" && reply.text.trim().is_empty() && work::dispatch::silent(turn)? {
            return Ok(Reply{pass:true,natural:true,..Default::default()});
        }
        if closing && calls.is_empty() {
            if !structured && (!reply.text.trim().is_empty() || !reply.attachments.is_empty()) {
                projection::link_images(turn, cfg, &mut reply);
                return Ok(reply);
            }
            if optional_end(turn)? {
                return Ok(Reply { pass: true, natural: true, ..Default::default() });
            }
            return Err(failed(recovery::BLOCKED));
        }
        if calls.is_empty() && !structured {
            projection::link_images(turn, cfg, &mut reply);
            return Ok(reply);
        }
        if calls.is_empty() && reason=="end_turn" && reply.text.trim().is_empty()
            && corrections==0 && !attempt.recovery.pending && attempt.experiment.is_empty() && optional_end(turn)? {
            return Ok(Reply{pass:true,natural:true,..Default::default()});
        }
        // Retain only step-local inputs for recovery. Neither the successful
        // delivery nor replayed history may carry registration parameters.
        let registration_inputs: Vec<_>=calls.iter().map(|call|
            call["name"].as_str().is_some_and(super::super::mcp::registration_name)
                .then(||call["input"].clone())).collect();
        let controls = calls.iter().filter(|c| c["name"] == ctl).count();
        let mixed = calls.len() > 1;
        let mut saved = vec![];
        let mut correction = None;
        if structured && query_pair(turn,&calls) {
            for call in &mut calls {
                call["toolName"]=call["name"].clone();
                continuation::stamp(call,cfg);
                call["runId"]=json!(turn.run_id);
                ledger::record_tool(turn,call,"executing")?;
            }
            saved=query_results(turn,&calls)?;
            calls.clear();
        }
        for (start, end) in tool_groups(
            &calls,
            if attempt.experiment.is_empty() {
                cfg.parallel_max
            } else {
                1
            },
        ) {
            if turn.cancelled() {
                if turn.member().is_none() {
                    saved.extend(settle_unstarted(turn, &mut calls[start..])?);
                }
                break;
            }
            for call in &mut calls[start..end] {
                call["toolName"] = call["name"].clone();
                continuation::stamp(call,cfg);
                if turn.member().is_some() {
                    call["runId"] = json!(turn.run_id);
                    ledger::record_tool(turn, call, "executing")?;
                }
            }
            if end - start > 1 {
                run_parallel_readonly(turn, cfg, &mut calls[start..end], &mut saved).await?;
                continue;
            }
            let mut call = calls[start].take();
            if matches!(call["name"].as_str(),Some("read_video_frames"|"video_overview"|"read_video"|"read_audio")){
                media::remaining(cfg,&system,&defs,&attempt.messages,&mut call)?;
            }
            if call["name"]=="read_tool_result" {
                let left=cfg.window.saturating_sub(budget["inputTokens"].as_i64().unwrap_or(cfg.window))
                    .saturating_sub(budget["reservedOutputTokens"].as_i64().unwrap_or_default());
                let cap = continuation::per_call_budget(cfg) as i64;
                call["pageBytes"]=json!(left.saturating_sub(256).min(cap).max(1));
            }
            if call["name"] == "read_context_source" {
                let left = cfg
                    .window
                    .saturating_sub(budget["inputTokens"].as_i64().unwrap_or(cfg.window))
                    .saturating_sub(budget["reservedOutputTokens"].as_i64().unwrap_or_default())
                    .saturating_sub(256)
                    .max(0);
                let cap = continuation::per_call_budget(cfg) as i64;
                call["sourceBudgetBytes"] = json!(left.min(8192).min(cap));
            }
            let is_control = structured && call["name"] == ctl;
            record_dispatch(turn,&call)?;
            let guard = (!is_control).then(|| turn.begin_step_tool(call["name"].as_str().unwrap_or_default()));
            let output = if turn.speech.is_some()
                && matches!(call["name"].as_str(), Some("group_send" | "group_read"))
            {
                speech::call(turn, &call)
            } else if turn.member().is_some() && call["name"] == "group_work" {
                work::dispatch_work(turn, &call, mixed)
            } else if matches!(attempt.experiment.as_str(), "T" | "P")
                && call["name"] == "claim_work"
            {
                if mixed {
                    Err(invalid("请单独调用 claim_work"))
                } else {
                    let result = if attempt.experiment == "P" {
                        attempt.claim_ticket(turn, &call["input"]).await
                    } else {
                        attempt.claim_work(turn, &call).await
                    };
                    if result.is_ok() {
                        defs.as_array_mut()
                            .unwrap()
                            .retain(|d| d["name"] != "claim_work");
                        candidates.as_array_mut().unwrap().retain(|d|d["name"]!="claim_work");
                    }
                    result
                }
            } else if is_control {
                let decision = if controls != 1 || mixed {
                    Err(format!("请单独调用一次 {ctl}"))
                } else {
                    control(
                        &call,
                        turn.mode() == "owner",
                        &cfg.members,
                        turn.member().unwrap_or(""),
                        turn,
                    )
                };
                let decision = if attempt.experiment == "P" {
                    let b = turn.state.chain.lock().await.board(turn)?.clone();
                    attempt.next_board = None;
                    decision.and_then(|mut reply| {
                        let mut next = b;
                        next.plan(
                            &call["input"],
                            turn.mode() == "owner",
                            turn.member().unwrap(),
                            &mut reply,
                            &cfg.members,
                            attempt.ticket.as_deref(),
                        )?;
                        if !reply.pass {
                            attempt.next_board = Some(next);
                        }
                        Ok(reply)
                    })
                } else {
                    decision
                };
                let decision = if closing || attempt.recovery.pending {
                    decision.and_then(|reply| recovery::validate_close(turn, reply))
                } else { decision };
                match decision {
                    Ok(decision) => {
                        let ack = call["input"]["answered_seq"].as_i64().filter(|seq| {
                            matches!(attempt.experiment.as_str(), "D" | "S" | "T" | "P")
                                && !decision.pass
                                && attempt.incoming.contains(seq)
                        });
                        let outcome = settle_control(
                            turn,
                            cfg,
                            &defs,
                            attempt,
                            &call,
                            decision,
                            &reply,
                            &mut premature_stop_nudged,
                            had_mutating_or_release,
                            ack,
                        )?;
                        if let Some(accepted) =
                            deliver_control(turn, call, outcome, &mut attempt.ack, &mut saved)?
                        {
                            return Ok(accepted);
                        }
                        // The queued nudge goes through settle_control_rows below.
                        continue;
                    }
                    Err(reason) => {
                        correction = Some(reason.clone());
                        Err(invalid(reason))
                    }
                }
            } else {
                if attempt.experiment.is_empty() {
                    tool(turn, cfg, &call).await
                } else {
                    let key = call["input"]["path"].as_str().unwrap_or("");
                    let claim = attempt.experiment == "C"
                        && call["name"] == "read_file"
                        && key.starts_with("job-");
                    let permit = if claim {
                        turn.state.chain.lock().await.reserve(turn, key)
                    } else {
                        Ok(())
                    };
                    let began = chrono::Utc::now().timestamp_micros();
                    let executed = permit.is_ok();
                    let result = match permit {
                        Err(e) => Err(e),
                        Ok(()) => tool(turn, cfg, &call).await,
                    };
                    let ok = result.as_ref().is_ok_and(|v| v["ok"] != false);
                    if claim && executed && !ok {
                        turn.state.chain.lock().await.release_failed(turn, key);
                    }
                    attempt.trace.push(json!({"start":began,"end":chrono::Utc::now().timestamp_micros(),"tool":call["name"],"executed":executed,"ok":ok,"path":if super::super::mcp::registration_name(call["name"].as_str().unwrap_or("")){&Value::Null}else{&call["input"]["path"]}}));
                    result
                }
            };
            if let Some(guard) = guard {
                guard.finish(&output);
            }
            saved.push(deliver(turn, call, output)?);
            // 本步已成功写盘/起后台命令，或已释放/完成/撤回工单：不再轻拉回。
            if saved.last().is_some_and(mutating_or_release) {
                had_mutating_or_release = true;
            }
        }
        if structured && controls == 0 && !saved.is_empty() {
            let grant = json!([turn.work_execution, digest(&defs)]);
            attempt.recovery.batch(&grant, saved.iter().enumerate().map(|(index,record)| {
                let name = record["name"].as_str().unwrap_or_default();
                let outcome = record.get("uncertainOutcome").unwrap_or(&record["result"]);
                let input=registration_inputs.get(index).and_then(Option::as_ref).unwrap_or(&record["input"]);
                (name, input, outcome, record["status"] == "error")
            }));
        }
        if !saved.is_empty() && saved.iter().all(work::dispatch::is_publish){
            work::dispatch::resume_active(turn,&mut attempt.recovery.closing);
        }
        if saved.is_empty() {
            correction = Some(format!("missing_{ctl}"));
            let hint=if work::dispatch::pending(turn) {work::dispatch::hint(turn).into()}
            else if defs.as_array().is_some_and(|d|d.iter().any(|v|v["name"]==ctl)){
                format!("请以 {ctl} 收尾。")
            }else{
                "请用 group_work 处理当前工作。".to_owned()
            };
            attempt.messages.push(json!({"role":"user","content":hint}));
        } else {
            settle_control_rows(
                turn,
                cfg,
                ctl,
                controls,
                &mut reply,
                &mut saved,
                &mut attempt.messages,
            )?;
            if !saved.is_empty() {
                let private = turn.member().is_some();
                let row = ledger::assistant(turn, &reply, private, &saved)?;
                if controls == 0 && !turn.cancelled() {
                    attempt.messages.extend(render_row(turn, cfg, &row)?);
                }
                turn.event("assistant.message", row);
                if turn.member().is_some() && turn.delegated_by.is_none()
                    && correction.is_none() && attempt.experiment.is_empty()
                    && !turn.cancelled() && saved.iter().any(|v| v["background"]==true) {
                    // The watcher holds the request and owns the next wake. There
                    // is no model decision to make until a terminal result exists.
                    return Ok(Reply{pass:true,natural:true,..Default::default()});
                }
            }
        }
        turn.check()?;
        if closing {
            if saved.len() == 1 && saved[0]["name"] == "group_work" && saved[0]["status"]=="done" {
                continue;
            }
            return Err(failed(recovery::BLOCKED));
        }
        if let Some(err) = correction {
            let corrected = attempt.correct(&mut corrections,&err);
            if corrected.is_ok() {
                turn.step_correction(&err);
            }
            corrected?;
        }
    }
}

async fn run_parallel_readonly(
    turn: &Turn,
    cfg: &Config,
    calls: &mut [Value],
    saved: &mut Vec<Value>,
) -> Result<(), RpcError> {
    let outputs = futures_util::future::join_all(calls.iter().map(|call| async {
        record_dispatch(turn, call)?;
        let guard = turn.begin_step_tool(required(call, "name")?);
        let result = tool(turn, cfg, call).await;
        guard.finish(&result);
        let value = match &result {
            Ok(r) => r.clone(),
            Err(e) => json!({"ok":false,"error":e.message}),
        };
        if value["spill"].is_object() {
            let turn_cloned = turn.clone();
            let call_id = required(call, "id")?.to_owned();
            let val_cloned = value.clone();
            tokio::task::spawn_blocking(move || history::command(&turn_cloned, &call_id, &val_cloned))
                .await
                .map_err(|_| failed("保存工具输出原件失败"))??;
        }
        history::event(
            turn,
            "tool.output",
            &json!({"id":call["id"],"name":call["name"],"result":value}),
        )?;
        Ok::<_, RpcError>(result)
    }))
    .await;
    let mut first_err: Option<RpcError> = None;
    for (call, output) in calls.iter_mut().zip(outputs) {
        match output {
            Ok(res) => match deliver_stored(turn, call.take(), res) {
                Ok(stored) => saved.push(stored),
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            },
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::SingleDisplay;

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn external_files_through_group_grant_and_history() {
        use crate::native::chat::tests::{Scratch, publish_then_claim, tracked_group, work_turn};
        let scratch = Scratch::new();
        let mut core = crate::native::fixture::core(&scratch.0);
        core.sidecar = PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] =
            json!(["read_file","write_file","edit_file","read_image"]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        let b = work_turn(&core, &sid, "B");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let path = scratch.0.join("交付记录.md");
        assert!(!path.starts_with(&cfg.workspace));
        std::fs::write(scratch.0.join("原图.png"),
            include_bytes!("../../../../../sidecar/test/fixtures/images/tiny.png")).unwrap();
        let write = json!({"path":path,"content":"before"});
        for (id, name, input, expected) in [
            ("refused","write_file",write.clone(),"execution_permission_required"),
            ("write","write_file",write,"finished"),
            ("read","read_file",json!({"path":"../交付记录.md"}),"exempt"),
            ("edit","edit_file",json!({"path":path,"edits":[{"old_text":"before","new_text":"after"}]}),"finished"),
            ("image","read_image",json!({"path":"../原图.png"}),"finished"),
        ] {
            if id == "write" {
                publish_then_claim(&a,"take","核对本地文件");
                a.work_execution = work::snapshot(&a).unwrap();
            }
            let call = json!({"id":id,"runId":a.run_id,"name":name,"input":input});
            ledger::record_tool(&a,&call,"executing").unwrap();
            let result = tool(&a,&cfg,&call).await;
            if id == "refused" {
                assert!(result.as_ref().unwrap_err().message.contains(expected));
                assert!(!path.exists());
            } else {
                let v = result.as_ref().unwrap();
                assert_eq!(v["ok"],true,"{id}: {v}");
            }
            let saved = deliver(&a,call,result).unwrap();
            ledger::assistant(&a,&Reply::default(),true,&[saved]).unwrap();
            let decision:String = db(&core).unwrap().query_row(
                "SELECT decision FROM work_audit WHERE sid=? AND call_id=?",
                params![sid,id], |r| r.get(0)).unwrap();
            assert_eq!(decision,expected,"{id}");
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(),"after");
        let rows = history(&a,&db(&core).unwrap()).unwrap();
        let projection:Vec<_> = rows.iter().flat_map(|row|render_row(&a,&cfg,row).unwrap()).collect();
        assert!(projection.iter().any(|m|m["content"][0]["tool_use_id"]=="image"
            && m["content"][0]["content"][1]["type"]=="image"));
        assert!(projection.iter().any(|m|m["content"][0]["tool_use_id"]=="read"
            && m["content"][0]["content"].as_str().unwrap().contains("before")));
        let other = history(&b,&db(&core).unwrap()).unwrap();
        assert!(other.iter().all(|row|row["toolCalls"].as_array().is_none_or(Vec::is_empty)));
        a.finish();
        b.finish();
        crate::native::tools::contexts::stop(&core).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_COMMAND_DLL"]
    async fn failed_read_preserves_sibling_success_and_order_in_next_request() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let mut core = crate::native::fixture::core(&scratch.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap().into();
        let sid = tracked_group(&core);
        let turn = work_turn(&core,&sid,"A");
        let cfg = Config::load(&core,&sid,Some("A")).unwrap();
        std::fs::create_dir_all(&cfg.workspace).unwrap();
        std::fs::write(cfg.workspace.join("found.txt"), "present text").unwrap();
        let calls = ["missing.txt","found.txt"].map(|path| json!({"name":"read_file","input":{"path":path},"id":path}));
        let results = futures_util::future::join_all(calls.iter().map(|c| tool(&turn,&cfg,c))).await;
        let saved = calls.into_iter().zip(results).map(|(call,result)| deliver(&turn,call,result).unwrap()).collect::<Vec<_>>();
        let row = ledger::assistant(&turn,&Reply::default(),true,&saved).unwrap();
        let messages = render_row(&turn,&cfg,&row).unwrap();
        let results = &messages.last().unwrap()["content"];
        assert_eq!(results[0]["tool_use_id"], "missing.txt");
        assert_eq!(results[0]["is_error"],true);
        assert_eq!(results[1]["tool_use_id"], "found.txt");
        assert_eq!(results[1]["is_error"],false);
        assert!(results[1].to_string().contains("present text"));
        turn.finish();
        crate::native::tools::contexts::stop(&core).await.unwrap();
        forget(&sid);
    }

    #[tokio::test]
    async fn unavailable_template_tool_is_rejected_unless_excluded_by_subset() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let mut cfg = store::load_config(&turn.core).unwrap();
        cfg["agent_types"]["general"]["tools"] = json!(["read_file", "missing_tool_for_test"]);
        std::fs::write(&turn.core.config, cfg.to_string()).unwrap();
        *turn.core.config_guard.lock().unwrap() = None;
        let err = Config::load(&turn.core, &turn.sid, None).err().unwrap();
        assert!(err.message.contains("missing_tool_for_test"));
        db(&turn.core)
            .unwrap()
            .execute(
                "UPDATE sessions SET overrides_json=?1 WHERE id=?2",
                params![json!({"toolsSubset":["read_file"]}).to_string(), turn.sid],
            )
            .unwrap();
        let resolved = Config::load(&turn.core, &turn.sid, None).unwrap();
        assert_eq!(resolved.names, ["read_file", "load_skill"]);
        turn.finish();
        forget(&turn.sid);
    }

    #[tokio::test]
    async fn free_trial_review_bound_and_no_repeated_increment() {
        let fixture = SingleDisplay::new().await;
        let mut turn = fixture.turn.clone();
        let cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
        turn.lease = json!({"memberId":"observer"});
        let mut a = Attempt::default();
        assert!(a.refresh(&turn, &cfg, Some("draft")).unwrap());
        let before = a.messages.len();
        assert!(!a.refresh(&turn, &cfg, Some("draft")).unwrap());
        assert_eq!(a.messages.len(), before);
        for i in 2..=3 {
            ledger::accept(
                &turn.core,
                &turn.sid,
                Some("new"),
                &[],
                false,
                None,
                ledger::Target::Single(&new_id()),
            )
            .unwrap();
            let res = a.refresh(&turn, &cfg, Some("draft"));
            if i == 2 {
                assert!(res.unwrap());
            } else {
                assert_eq!(res.unwrap_err().message, "free_trial_undelivered_conflict");
            }
        }
        assert_eq!(a.reviews, 2);
        fixture.turn.finish();
        forget(&turn.sid);
    }

    #[tokio::test]
    async fn catalog_output_tracks_target_forecast_and_retry() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let mut cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
        cfg.model = "deepseek/deepseek-flash".into();
        cfg.window = 1_048_576;
        cfg.provider = json!({"base_url":"https://gateway.invalid","models":[
            {"id":"other","max_output_tokens":7},
            {"id":cfg.model,"max_output_tokens":393216}
        ]});
        for mode in ["adaptive", "disabled"] {
            cfg.thinking = mode.into();
            let mut history = vec![json!({"role":"user","content":"test"})];
            let b = fold::Projection::default().fit(turn, &cfg, "", &mut history, &json!([]), None, "main", None).unwrap();
            assert_eq!(b["requestedMaxTokens"], 393216);
            assert_eq!(b["reservedOutputTokens"], 52429);
        }
        cfg.window = 8192;
        let mut budget = json!({"inputTokens":7783,"reservedOutputTokens":410,"fits":false,"excessTokens":1});
        cfg.resolve_output(&mut budget, false);
        assert_eq!(budget["requestedMaxTokens"], 409);
        assert_eq!(budget["reservedOutputTokens"], 409);
        assert_eq!(budget["fits"], true);
        budget["inputTokens"] = json!(7000);
        cfg.resolve_output(&mut budget, false);
        assert_eq!(budget["requestedMaxTokens"], 1192);
        cfg.resolve_output(&mut budget, true);
        assert!(budget["requestedMaxTokens"].is_null());
        cfg.model = "other".into();
        cfg.resolve_output(&mut budget, false);
        assert_eq!(budget["requestedMaxTokens"], 7);
        cfg.model = "absent".into();
        cfg.resolve_output(&mut budget, false);
        assert!(budget["requestedMaxTokens"].is_null());
        for url in ["", "https://api.anthropic.com/"] {
            cfg.provider["base_url"] = json!(url);
            for summary in [true, false] {
                cfg.resolve_output(&mut budget, summary);
                assert_eq!(budget["requestedMaxTokens"], 1192);
            }
        }
        fixture.turn.finish();
        forget(&turn.sid);
    }

    #[test]
    fn summary_output_limit_learning_and_predicate_scoping() {
        let proxy_provider = json!({
            "base_url": "http://127.0.0.1:43425/",
            "models": [
                {"id": "kimi/kimi-for-coding-highspeed", "max_output_tokens": 32768},
                {"id": "deepseek/deepseek-flash", "max_output_tokens": 8192}
            ]
        });
        assert!(!summary_output_limit_required(&proxy_provider, "kimi/kimi-for-coding-highspeed"));
        assert!(!summary_output_limit_required(&proxy_provider, "deepseek/deepseek-flash"));

        // Learn Kimi on magpie proxy: only Kimi requires max_tokens, sibling DeepSeek stays omitted
        remember_summary_output_limit(&proxy_provider, "kimi/kimi-for-coding-highspeed");
        assert!(summary_output_limit_required(&proxy_provider, "kimi/kimi-for-coding-highspeed"));
        assert!(!summary_output_limit_required(&proxy_provider, "deepseek/deepseek-flash"));

        // Predicate checks: raw Kimi 400 + redacted private_request_diagnostic -> true
        let kimi_raw = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Kimi Code: Invalid request Error"}}"#;
        assert!(should_retry_summary_with_output_limit(
            Some(400),
            Some(kimi_raw),
            "API returned HTTP 400 — unknown: 未提供可识别的拒绝原因 [gateway x]"
        ));
        assert!(should_retry_summary_with_output_limit(
            Some(400),
            None,
            "API returned HTTP 400 — parameter: 请核对模型参数和工具定义 [gateway x]"
        ));
        // Context overflow, tool_pair, media, messages, and non-400 MUST NOT retry
        assert!(!should_retry_summary_with_output_limit(
            Some(400),
            Some(r#"{"error":{"type":"invalid_request_error","message":"prompt is too long: 300000 tokens"}}"#),
            "API returned HTTP 400 — context_length_exceeded: 超过上限"
        ));
        assert!(!should_retry_summary_with_output_limit(
            Some(400),
            None,
            "API returned HTTP 400 — tool_pair: 缺少工具返回"
        ));
        assert!(!should_retry_summary_with_output_limit(
            Some(401),
            Some(kimi_raw),
            "API returned HTTP 401 — authentication_error"
        ));
        assert!(!should_retry_summary_with_output_limit(
            Some(500),
            Some(kimi_raw),
            "API returned HTTP 500 — server_error"
        ));
    }

    #[tokio::test]
    async fn attempt_http_response_decodes_lz4_compressed_error_body() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let origin = history::Origin::turn(&turn, "att-lz4");
        let verbose_overflow = format!(
            "{{\"type\":\"error\",\"error\":{{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: {}\"}}}}",
            "x".repeat(1200)
        );
        {
            let conn = db(&core).unwrap();
            origin.put(&conn, "response", None, verbose_overflow.as_bytes()).unwrap();
            origin.put(&conn, "http.status", None, b"400").unwrap();
            let codec: String = conn
                .query_row(
                    "SELECT b.codec FROM history_events h JOIN history_bytes b ON h.payload=b.id
                     WHERE h.attempt_id='att-lz4' AND h.kind='response'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(codec.contains("lz4"), "expected lz4 codec for >512B response, got {codec}");
            let (status, raw) = attempt_http_response(&conn, &sid, "A", "att-lz4");
            assert_eq!(status, Some(400));
            assert_eq!(raw.as_deref(), Some(verbose_overflow.as_str()));
            assert!(!should_retry_summary_with_output_limit(
                status,
                raw.as_deref(),
                "API returned HTTP 400 — unknown: 未提供可识别的拒绝原因 [gateway x]"
            ));
        }
        turn.finish();
    }

    #[tokio::test]
    async fn incomplete_tool_response_is_never_dispatched() {
        let fixture = SingleDisplay::new().await;
        let mut turn = fixture.turn.clone();
        turn.lease = json!({"memberId":"observer"});
        let defs = json!([{"name":"read_file"}]);
        let mut response = Response::default();
        for i in 0..1025 {
            let call = json!({"id":format!("{}-{i}", "x".repeat(513)), "name":"read_file","input":{}});
            assert!(response.ingest(&turn, &defs, false, GatewayEvent::ToolCall { json:call.to_string() }).unwrap().is_none());
        }
        for reason in ["length", "max_tokens", "model_context_window_exceeded", "max_output_tokens"] {
            let mut end = done();
            if let GatewayEvent::Done { stop_reason, .. } = &mut end {
                *stop_reason = reason.into();
            }
            let err = response.ingest(&turn, &defs, false, end).err().unwrap();
            assert!(err.message.contains("未执行"));
            assert_eq!(response.calls.len(), 1025);
        }
        fixture.turn.finish();
        forget(&turn.sid);
    }

    #[test]
    fn file_read_notices_reach_model() {
        let note = "read_file offset=2001";
        assert_eq!(body(&json!({"content":"text","notice":note})), format!("text\n{note}"));
        assert!(body(&json!({"content":"","notice":note})).ends_with(note));
        assert_eq!(body(&json!({"content":"all"})), "all");
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
    async fn catalog_budget_crosses_fifty_tool_rounds_then_stops_before_truncated_call() {
        let mut fixture = SingleDisplay::new().await;
        let turn = &mut fixture.turn;
        turn.core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap().into();
        turn.core.peers.lock().unwrap().clear();
        let mut cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
        cfg.workspace = turn.core.root.clone();
        std::fs::write(cfg.workspace.join("qa.txt"), "fixture file contents").unwrap();
        cfg.names = vec!["read_file".into()];
        let (url, server) = crate::gateway::tests::sequence("long-tool-run", false, 52, None).await;
        cfg.provider = json!({"base_url":url,"api_key":"synthetic-gateway-test",
            "models":[{"id":"long-tool-run","max_output_tokens":393216}]});
        cfg.model = "long-tool-run".into();
        cfg.thinking = "adaptive".into();
        cfg.effort = "max".into();
        cfg.window = 1048576;
        let mut meter = Meter::default();
        let err = execute(turn, &cfg, &mut meter, None).await.err().unwrap();
        assert!(err.message.contains("未执行"), "{}", err.message);
        server.await.unwrap();
        assert_eq!(meter.tools, 51);
        // This fixture is an internal session. The public usage RPC is group-scoped.
        let (status, raw): (String, String) = db(&turn.core).unwrap().query_row(
            "SELECT status,record FROM gateway_attempts WHERE session_id=? ORDER BY ordinal DESC LIMIT 1",
            [&turn.sid], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let record: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(status, "failed");
        assert_eq!(record["stopReason"], "max_tokens");
        assert_eq!(record["budget"]["requestedMaxTokens"], 393216);
        assert_eq!(record["counts"]["output_tokens"], 16000);
        turn.finish();
        forget(&turn.sid);
    }

    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
    async fn unavailable_group_tool_recovers_on_wire_or_stops_without_replay() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        for label in ["recover-tools", "blocked-tools", "empty-close"] {
            let scratch = Scratch::new();
            let mut core = crate::native::fixture::core(&scratch.0);
            core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap().into();
            let sid = tracked_group(&core);
            let mut turn = work_turn(&core, &sid, "A");
            turn.lease["mode"] = json!("owner");
            let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
            let (url, server) = crate::gateway::tests::sequence(label, false, 3, None).await;
            cfg.provider = json!({"base_url":url,"api_key":"synthetic-gateway-test","models":[{"id":label}]});
            cfg.model = label.into();
            cfg.window = 1048576;
            let mut meter = Meter::default();
            let mut attempt = Attempt::default();
            let result = execute(&turn, &cfg, &mut meter, Some(&mut attempt)).await;
            if label == "recover-tools" {
                assert_eq!(result.unwrap().text, "当前无法确认。");
            } else {
                assert_eq!(result.err().unwrap().message, recovery::BLOCKED);
            }
            server.await.unwrap();
            assert_eq!(meter.requests, 3);
            assert!(!attempt.exhausted);
            assert_eq!(db(&core).unwrap().query_row("SELECT count(*) FROM work_audit WHERE sid=?",
                [&sid], |r| r.get::<_,i64>(0)).unwrap(), 0);
            turn.finish();
            forget(&sid);
        }
    }

    #[tokio::test]
    async fn premature_stop_guard_is_bounded_and_pairs_its_tool_result() {
        let base = PrematureGuard {
            nudged: false, owner: false, active_work: true, writable: true, mutated: false,
            had_error: false, pending: false, closing: false, pass: false,
            text: "工具预算有限，修改尚未完成，下一轮继续",
        };
        assert!(premature_stop_guard(&base));
        // 六重条件任一不满足都不得拦（含二次提交无条件放行、审查员与已动手/已报错成员）。
        assert!(!premature_stop_guard(&PrematureGuard { nudged: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { owner: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { active_work: false, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { writable: false, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { mutated: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { had_error: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { pending: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { closing: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { pass: true, ..base }));
        assert!(!premature_stop_guard(&PrematureGuard { text: "正在实现，稍后交卷", ..base }));
        // 子串判定：A 类预算措辞直接命中；B 类必须“未完成 + 留待后续”同时出现。
        for hit in [
            "工具预算只剩 2 次，我先汇报进展",
            "调用次数上限可能是 3",
            "工具调用次数有限，下轮再做",
            "I likely have ~2-4 tool calls, tool budget is tight",
            "尚未完成，下一轮继续",
            "还没完成，下轮继续",
            "部分项未完成，后续轮次补齐",
            "未完成，下一次继续",
        ] {
            assert!(looks_like_premature_budget_stop(hit), "{hit}");
        }
        for miss in ["尚未完成，需要确认权限", "下一轮再回复", "已完成全部修改并通过自测"] {
            assert!(!looks_like_premature_budget_stop(miss), "{miss}");
        }
        // 触发后按配对 tool_result 返回（不公开半成品、不改静态前缀）。
        let (_scratch, _core, sid, turn, cfg, defs, _job) = nudged_negative_fixture(None);
        let call = json!({"id":"c1","name":"group_react","input":{"pass":false,"message":base.text}});
        let mut nudged = false;
        let outcome = settle_control(&turn, &cfg, &defs, &Attempt::default(), &call,
            Reply { text: base.text.into(), ..Default::default() }, &Reply::default(),
            &mut nudged, false, None).unwrap();
        let mut saved = vec![];
        assert!(deliver_control(&turn, call, outcome, &mut None, &mut saved).unwrap().is_none());
        let record = saved.pop().unwrap();
        assert_eq!(record["status"], "error");
        assert_eq!(record["name"], "group_react");
        let rows = render_row(&turn, &cfg, &json!({"role":"assistant","toolCalls":[record]})).unwrap();
        let blocks: Vec<Value> = rows
            .iter()
            .flat_map(|r| r["content"].as_array().cloned().unwrap_or_default())
            .collect();
        let tool_use = blocks.iter().find(|b| b["type"] == "tool_use").expect("tool_use");
        let result = blocks.iter().find(|b| b["type"] == "tool_result").expect("tool_result");
        assert_eq!(result["tool_use_id"], tool_use["id"]);
        assert_eq!(result["is_error"], true);
        assert!(result["content"].to_string().contains("没有工具调用次数上限"));
        assert_eq!(rows[0]["role"], "assistant");
        assert_eq!(rows[1]["role"], "user");
        assert_eq!(rows.len(), 2);
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn settle_control_allows_recovery_owner_idle_and_normal_replies() {
        use crate::native::chat::tests::work_turn;
        let (_scratch, core, sid, mut turn, cfg, defs, _job) = nudged_negative_fixture(None);
        let stop = "工具预算有限，修改尚未完成，下一轮继续";
        let accept = |turn: &Turn, cfg: &Config, id: &str, text: &str, attempt: &Attempt| {
            let call = json!({"id":id,"name":"group_react","runId":turn.run_id,
                "input":{"pass":false,"message":text}});
            let mut nudged = false;
            let outcome = settle_control(turn, cfg, &defs, attempt, &call,
                Reply { text: text.into(), ..Default::default() }, &Reply::default(),
                &mut nudged, false, None).unwrap();
            assert!(matches!(outcome, ControlOutcome::Accepted { .. }), "{id}");
            assert!(!nudged);
        };
        let mut errored = Attempt::default();
        errored.recovery.had_error = true;
        accept(&turn, &cfg, "had-error", stop, &errored);
        let mut closing = Attempt::default();
        closing.recovery.closing = true;
        accept(&turn, &cfg, "closing", stop, &closing);
        let mut pending = Attempt::default();
        pending.recovery.pending = true;
        accept(&turn, &cfg, "pending", stop, &pending);
        let attempt = Attempt::default();
        accept(&turn, &cfg, "normal", "正在实现，稍后交卷", &attempt);
        turn.lease["mode"] = json!("owner");
        accept(&turn, &cfg, "owner", stop, &attempt);
        let idle = work_turn(&core, &sid, "A");
        let cfg_idle = Config::load(&core, &sid, Some("A")).unwrap();
        assert!(idle.work_execution.is_none());
        accept(&idle, &cfg_idle, "idle", stop, &attempt);
        idle.finish();
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn group_view_serves_each_members_own_snapshot_and_current_digest() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        for (id, note) in [("A", "甲备注：长任务里容易自己先收尾"), ("B", "乙备注：派工请写清验收")] {
            let raw = json!({"peerNotes": note}).to_string();
            db(&core)
                .unwrap()
                .execute(
                    "UPDATE group_members SET overrides_json=? WHERE id=? AND group_session_id=?",
                    [raw.as_str(), id, sid.as_str()],
                )
                .unwrap();
        }
        let mut hashes = std::collections::BTreeSet::new();
        let mut attempts = std::collections::BTreeSet::new();
        for (id, own, other) in [
            ("A", "甲备注：长任务里容易自己先收尾", "乙备注：派工请写清验收"),
            ("B", "乙备注：派工请写清验收", "甲备注：长任务里容易自己先收尾"),
        ] {
            let mut turn = work_turn(&core, &sid, id);
            turn.lease["mode"] = json!("member");
            turn.lease["stepId"] = json!(format!("step-{id}"));
            let cfg = Config::load(&core, &sid, Some(id)).unwrap();
            let (mut system, mut defs) = cfg.surface(&turn);
            work::configure(&turn, &mut system, &mut defs).unwrap();
            // 真实装配 → 真实快照保存路径（capture / history::save_snapshot）。
            let record = usage::Record::begin_with_prefix(
                &turn,
                &cfg,
                "main",
                &json!({"localInputTokens": 100}),
                None,
                usage::PrefixInput { system: &system, defs: &defs, closing: false, reviews: 0 },
            )
            .unwrap();
            capture(&turn, &cfg, &system, &[], &defs, &record).unwrap();
            let attempt = record.id.clone();
            attempts.insert(attempt.clone());
            let seen = store::handle(
                &core,
                "group.view",
                &json!({"groupId": sid, "memberId": id, "attemptId": attempt}),
            )
            .await
            .unwrap()
            .unwrap();
            let saved_system = seen["snapshot"]["system"].as_str().unwrap_or("");
            assert!(!saved_system.is_empty(), "{id} 的快照缺 system");
            assert!(saved_system.contains(other), "{id} 的快照未含对方备注：{saved_system}");
            assert!(!saved_system.contains(own), "{id} 的快照泄露了自己的备注：{saved_system}");
            // 当前层摘要按成员各自计算：与逐层检查一致，且两人不同。
            let inspect = store::prompt_diagnostics(
                &core,
                "prompt.layers.inspect",
                &json!({"groupId": sid, "memberId": id}),
                None,
            )
            .unwrap();
            assert_eq!(seen["promptLayersHash"], inspect["promptLayersHash"], "{id}");
            hashes.insert(seen["promptLayersHash"].as_str().unwrap().to_owned());
            turn.finish();
        }
        // 两人的快照 attemptId 互不相同，当前 L4 摘要也因备注不同而不同。
        assert_eq!(attempts.len(), 2);
        assert_eq!(hashes.len(), 2, "{hashes:?}");
        forget(&sid);
    }

    #[tokio::test]
    async fn nudged_stop_pairs_through_production_rows_and_never_spends_corrections() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_call, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        let presets = store::role_presets();
        let tools = |name: &str| {
            presets.as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["tools"].clone()
        };
        let reviewer = tools("dev-reviewer");
        let writable = tools("dev-coder");
        settings["agent_types"]["general"]["tools"] = writable.clone();
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        let set_tools = |id: &str, tools: Value| {
            let raw = json!({"toolsSubset": tools}).to_string();
            db(&core)
                .unwrap()
                .execute(
                    "UPDATE group_members SET overrides_json=? WHERE id=? AND group_session_id=?",
                    [raw.as_str(), id, sid.as_str()],
                )
                .unwrap();
        };
        let stop = "工具预算有限，修改尚未完成，下一轮继续";
        let catalog = |t: &mut Turn, cfg: &Config| -> Value {
            let (mut system, mut defs) = cfg.surface(t);
            work::configure(t, &mut system, &mut defs).unwrap();
            work::surface(t, cfg, &mut system, &mut defs).unwrap();
            defs
        };
        let tool_names = |defs: &Value| -> std::collections::BTreeSet<String> {
            defs.as_array()
                .unwrap()
                .iter()
                .filter_map(|d| d["name"].as_str().map(str::to_owned))
                .collect()
        };
        let call = |id: &str| {
            json!({"id":id,"name":"group_react","toolName":"group_react",
                "input":{"pass":false,"message":stop}})
        };
        let events = |run: &str, kind: &str| -> i64 {
            db(&core)
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM history_events WHERE session_id=? AND run_id=? AND kind=?",
                    [sid.as_str(), run, kind],
                    |r| r.get(0),
                )
                .unwrap()
        };
        set_tools("A", reviewer);
        set_tools("B", writable.clone());
        // 所有者一次性发布三份工单：A 审查员集、A 可写预算步、B 可写完整步。
        let jobs = {
            let mut owner = work_turn(&core, &sid, "A");
            owner.lease["mode"] = json!("owner");
            owner.lease["stepId"] = json!("owner-publish");
            let jobs = work_call(&owner, "pub-2", json!({"action":"publish","tasks":[{"title":"a-review"},{"title":"a-budget"},{"title":"b-full"}]})).unwrap();
            owner.finish();
            jobs
        };
        let job_review = jobs[0]["id"].as_str().unwrap().to_owned();
        let job_budget = jobs[1]["id"].as_str().unwrap().to_owned();
        let job_b = jobs[2]["id"].as_str().unwrap().to_owned();
        // 1) A 用真实审查员工具集（无 write_file/edit_file）在同一轮认领并交卷：不拉回。
        {
            let mut a = work_turn(&core, &sid, "A");
            a.lease["mode"] = json!("member");
            a.lease["stepId"] = json!("step-reviewer");
            work_call(&a, "claim-a", json!({"action":"claim","id":job_review})).unwrap();
            let cfg = Config::load(&core, &sid, Some("A")).unwrap();
            let defs = catalog(&mut a, &cfg);
            assert!(a.work_execution.is_some());
            let names = tool_names(&defs);
            assert!(
                !names.contains("write_file") && !names.contains("edit_file"),
                "{names:?}"
            );
            assert!(names.contains("run_command") && names.contains("read_spill"), "{names:?}");
            let mut flag = false;
            let reply = Reply { text: stop.into(), ..Default::default() };
            let outcome = settle_control(&a, &cfg, &defs, &Attempt::default(), &call("rev-1"),
                reply, &Reply { text: stop.into(), ..Default::default() }, &mut flag, false, None).unwrap();
            assert!(matches!(outcome, ControlOutcome::Accepted { .. }));
            assert!(!flag);
            assert_eq!(events(&a.run_id.clone(), "premature_stop_nudged"), 0);
            // 释放审查工单，腾出该成员的活跃工单名额给后面的预算步。
            work_call(&a, "rel-review", json!({"action":"release","id":job_review})).unwrap();
            a.finish();
        }
        // 2) 满预算的独立步骤（A 取可写工具集并在同一轮认领）：拉回不耗协议纠偏预算，也不置 exhausted。
        set_tools("A", writable.clone());
        {
            let mut a = work_turn(&core, &sid, "A");
            a.lease["mode"] = json!("member");
            a.lease["stepId"] = json!("step-budget");
            let claim = work_call(&a, "claim-budget", json!({"action":"claim","id":job_budget})).unwrap();
            assert!(claim["unlockedTools"].as_array().is_some());
            let cfg = Config::load(&core, &sid, Some("A")).unwrap();
            let defs = catalog(&mut a, &cfg);
            let names = tool_names(&defs);
            assert!(
                names.contains("write_file") && names.contains("edit_file"),
                "names={names:?}"
            );
            let mut full = Attempt::default();
            let mut budget = 0usize;
            for _ in 0..4 {
                full.correct(&mut budget, "hint").unwrap();
            }
            assert_eq!(budget, 4);
            let mut flag = false;
            let reply = Reply { text: stop.into(), ..Default::default() };
            let outcome = settle_control(&a, &cfg, &defs, &full, &call("budget-1"),
                reply, &Reply { text: stop.into(), ..Default::default() }, &mut flag, false, None).unwrap();
            assert!(matches!(outcome, ControlOutcome::Nudged));
            assert_eq!(budget, 4, "拉回不得消耗协议纠偏预算");
            assert!(!full.exhausted);
            let run = a.run_id.clone();
            assert_eq!(events(&run, "premature_stop_nudged"), 1);
            assert_eq!(events(&run, "control.accepted"), 0);
            a.finish();
        }
        // 3) B 在同一轮认领并走完整一步：Nudged → deliver(Err) → settle_control_rows 得到配对结果。
        let mut b = work_turn(&core, &sid, "B");
        b.lease["mode"] = json!("member");
        b.lease["stepId"] = json!("step-b");
        work_call(&b, "claim-b", json!({"action":"claim","id":job_b})).unwrap();
        let cfg_b = Config::load(&core, &sid, Some("B")).unwrap();
        let defs_b = catalog(&mut b, &cfg_b);
        assert!(b.work_execution.is_some());
        let names_b = tool_names(&defs_b);
        assert!(names_b.contains("write_file") && names_b.contains("edit_file"), "{names_b:?}");
        let attempt = Attempt::default();
        let mut nudged = false;
        let mut messages: Vec<Value> = vec![];
        let mut saved: Vec<Value> = vec![];
        let mut reply_b = Reply { text: stop.into(), ..Default::default() };
        let outcome = settle_control(&b, &cfg_b, &defs_b, &attempt, &call("ctl-1"),
            Reply { text: stop.into(), ..Default::default() }, &reply_b, &mut nudged, false, None).unwrap();
        assert!(matches!(outcome, ControlOutcome::Nudged));
        let mut ack_slot = None;
        let result = deliver_control(&b, call("ctl-1"), outcome, &mut ack_slot, &mut saved).unwrap();
        assert!(result.is_none(), "a nudge must continue this step");
        assert!(ack_slot.is_none());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0]["status"], "error");
        settle_control_rows(&b, &cfg_b, "group_react", 1, &mut reply_b, &mut saved, &mut messages).unwrap();
        assert!(saved.is_empty(), "控制调用不得留作公开记录");
        assert!(reply_b.text.is_empty(), "私聊回复正文被清空");
        assert_eq!(messages.len(), 2);
        let blocks: Vec<Value> = messages
            .iter()
            .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
            .collect();
        let tool_use = blocks.iter().find(|v| v["type"] == "tool_use").expect("tool_use");
        let result = blocks.iter().find(|v| v["type"] == "tool_result").expect("tool_result");
        assert_eq!(result["tool_use_id"], tool_use["id"]);
        assert_eq!(result["is_error"], true);
        assert!(result["content"].to_string().contains("没有工具调用次数上限"));
        let run_b = b.run_id.clone();
        assert_eq!(events(&run_b, "premature_stop_nudged"), 1, "同一步只记一次事件");
        assert_eq!(events(&run_b, "control.accepted"), 0);
        // 同一标记不重置：再次提交即放行并落 control.accepted。
        let outcome = settle_control(&b, &cfg_b, &defs_b, &attempt, &call("ctl-2"),
            Reply { text: stop.into(), ..Default::default() }, &Reply { text: stop.into(), ..Default::default() },
            &mut nudged, false, Some(3)).unwrap();
        let accepted = deliver_control(&b, call("ctl-2"), outcome, &mut ack_slot, &mut saved)
            .unwrap().expect("二次提交必须放行");
        assert_eq!(accepted.text, stop);
        assert_eq!(ack_slot, Some(3));
        assert!(saved.is_empty());
        assert_eq!(events(&run_b, "premature_stop_nudged"), 1);
        assert_eq!(events(&run_b, "control.accepted"), 1);
        b.finish();
        forget(&sid);
    }

    fn nudged_negative_fixture(dll: Option<PathBuf>) -> (
        crate::native::chat::tests::Scratch,
        Core,
        String,
        Turn,
        Config,
        Value,
        String,
    ) {
        use crate::native::chat::tests::{Scratch, publish_input, tracked_group, work_call, work_turn};
        let scratch = Scratch::new();
        let mut core = crate::native::fixture::core(&scratch.0);
        if let Some(path) = dll {
            core.sidecar = path.canonicalize().unwrap();
        }
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] = json!([
            "read_file", "write_file", "edit_file", "list_dir", "run_command", "read_spill", "load_skill"
        ]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        let job = {
            let mut owner = work_turn(&core, &sid, "A");
            owner.lease["mode"] = json!("owner");
            owner.lease["stepId"] = json!("owner-pub");
            let jobs = work_call(&owner, "pub-neg", publish_input("neg")).unwrap();
            owner.finish();
            jobs[0]["id"].as_str().unwrap().to_owned()
        };
        let mut b = work_turn(&core, &sid, "B");
        b.lease["mode"] = json!("member");
        b.lease["stepId"] = json!("step-neg");
        let claim = work_call(&b, "claim-neg", json!({"action":"claim","id":job})).unwrap();
        assert!(claim["executionId"].is_string(), "{claim}");
        let cfg = Config::load(&core, &sid, Some("B")).unwrap();
        let (mut system, mut defs) = cfg.surface(&b);
        work::configure(&b, &mut system, &mut defs).unwrap();
        work::surface(&mut b, &cfg, &mut system, &mut defs).unwrap();
        (scratch, core, sid, b, cfg, defs, job)
    }

    async fn check_no_nudge_after(name: &str) {
        let dll = std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").map(PathBuf::from);
        let native = dll.is_some();
        let (_scratch, core, sid, turn, cfg, defs, job) = nudged_negative_fixture(dll);
        let offered = |n: &str| defs.as_array().unwrap().iter().any(|d| d["name"] == n);
        assert!(turn.work_execution.is_some() && offered("write_file") && offered(name));
        let input = match name {
            "write_file" => json!({"path":"probe.txt","content":"hello"}),
            "run_command" => json!({"command":"echo hi"}),
            "group_work" => json!({"action":"release","id":job}),
            _ => unreachable!(),
        };
        let call = json!({"id":"operation","runId":turn.run_id,"name":name,"toolName":name,"input":input});
        ledger::record_tool(&turn, &call, "executing").unwrap();
        let result = if name == "group_work" {
            let out = work::manage(&turn, &call).unwrap();
            let response: Value = serde_json::from_str(out["content"].as_str().unwrap()).unwrap();
            assert_eq!(response["state"], "open", "{response}");
            assert!(work::snapshot(&turn).unwrap().is_none());
            Ok(out)
        } else if native {
            tool(&turn, &cfg, &call).await
        } else {
            // Exercise admission and delivery without requiring a locally built sidecar.
            let admission = work::admit(&turn, &call).unwrap();
            let out = if name == "write_file" {
                let result = std::fs::write(cfg.workspace.join("probe.txt"), "hello");
                json!({"ok":result.is_ok()})
            } else {
                #[cfg(windows)]
                let output = std::process::Command::new("cmd.exe").args(["/D","/C","echo hi"]).output().unwrap();
                #[cfg(not(windows))]
                let output = std::process::Command::new("echo").arg("hi").output().unwrap();
                json!({"ok":output.status.success(),"exit_code":output.status.code(),
                    "stdout":String::from_utf8(output.stdout).unwrap()})
            };
            admission.finish(out["ok"] == true).unwrap();
            Ok(out)
        };
        // Delivery reads the command spill before the native context disposes it.
        let record = deliver(&turn, call, result.clone());
        if native {
            crate::native::tools::contexts::stop(&core).await.unwrap();
        }
        let value = result.unwrap();
        assert_eq!(value["ok"], true, "{value}");
        if name == "write_file" {
            let contents = std::fs::read_to_string(cfg.workspace.join("probe.txt")).unwrap();
            assert_eq!(contents, "hello");
            eprintln!("write_file native={native} probe.txt={contents}");
        } else if name == "run_command" {
            assert_eq!(value["exit_code"], 0, "{value}");
            assert_eq!(value["stdout"].as_str().unwrap().trim(), "hi");
            eprintln!("run_command native={native} stdout={} exit={}", value["stdout"], value["exit_code"]);
        }
        let record = record.unwrap();
        assert_eq!(record["status"], "done", "{record}");
        let mutated = mutating_or_release(&record);
        assert!(mutated, "{record}");
        let stop = "工具预算有限，修改尚未完成，下一轮继续";
        let react = json!({"id":"stop","name":"group_react","input":{"pass":false,"message":stop}});
        let mut nudged = false;
        let outcome = settle_control(&turn, &cfg, &defs, &Attempt::default(), &react,
            Reply { text: stop.into(), ..Default::default() }, &Reply::default(),
            &mut nudged, mutated, None).unwrap();
        assert!(matches!(outcome, ControlOutcome::Accepted { .. }) && !nudged);
        let count: i64 = db(&core).unwrap().query_row(
            "SELECT count(*) FROM history_events WHERE session_id=? AND kind='premature_stop_nudged'",
            [&sid], |r| r.get(0)).unwrap();
        assert_eq!(count, 0);
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn write_stops_nudge() {
        check_no_nudge_after("write_file").await;
    }

    #[tokio::test]
    async fn command_stops_nudge() {
        check_no_nudge_after("run_command").await;
    }

    #[tokio::test]
    async fn release_stops_nudge() {
        check_no_nudge_after("group_work").await;
    }

    fn done() -> GatewayEvent {
        GatewayEvent::Done {
            code: 0,
            error: String::new(),
            stop_reason: "end_turn".into(),
            input_tokens: 1,
            output_tokens: 2,
            usage: Value::Null,
        }
    }

    #[tokio::test]
    async fn inaccessible_media_stops_sibling_speech_before_dispatch() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core,&sid,"A");
        turn.lease["mode"] = json!("owner");
        let cfg = Config::load(&core,&sid,Some("A")).unwrap();
        let mut defs = json!([{"name":"audio_overview"},{"name":"group_send"}]);
        work::surface(&mut turn, &cfg, &mut String::new(), &mut defs).unwrap();
        assert_eq!(defs.as_array().unwrap().len(),2);
        let mut calls = [
            json!({"id":"speech","name":"group_send","input":{"message":"不可公开"}}),
            json!({"id":"media","name":"audio_overview","input":{"audio_id":"vid_not_visible"}}),
        ];
        let mut attempt = Attempt::default();
        let checked = refused_catalog(&turn,&cfg,&attempt,&defs,&mut calls).unwrap().unwrap();
        assert!(calls[1]["preflightError"].is_string());
        attempt.refuse_batch(&turn,&cfg,&Reply::default(),&calls,&checked).unwrap();
        let results = &attempt.messages.last().unwrap()["content"];
        assert_eq!(results[0]["tool_use_id"],"speech");
        assert_eq!(results[1]["tool_use_id"],"media");
        assert!(results.as_array().unwrap().iter().all(|v|v["is_error"]==true));
        let c = db(&core).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM messages WHERE session_id=? AND visibility='public' AND author='A'",
            [&sid],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(c.query_row("SELECT count(*) FROM group_activities WHERE group_id=?",[&sid],
            |r|r.get::<_,i64>(0)).unwrap(),0);
        drop(c);
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn unavailable_group_tool_is_refused_privately_before_any_dispatch() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["mode"] = json!("owner");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let mut defs = json!([{"name":"group_route"},{"name":"load_skill"}]);
        let mut system = String::new();
        work::surface(&mut turn, &cfg, &mut system, &mut defs).unwrap();
        assert!(!system.contains("load_skill"));
        assert_eq!(defs, json!([{"name":"group_route"}]));

        let receive = |r: &mut Response, id: &str, name: &str, input: Value| {
            let json=json!({"name":name,"id":id,"input":input}).to_string();
            r.ingest(&turn,&defs,false,GatewayEvent::ToolCall{json})
        };
        let mut attempt = Attempt::default();
        for mixed in [false, true] {
            let mut r = Response::default();
            if mixed {
                receive(&mut r,"early","group_route",json!({"pass":false,"message":"premature"})).unwrap();
            }
            receive(&mut r,"locked","load_skill",json!({"name":"audio"})).unwrap();
            let output = r.ingest(&turn,&defs,false,done()).unwrap().unwrap();
            assert!(output.calls.is_empty());
            assert_eq!(output.refused.len(),if mixed {2}else{1});
            assert_eq!(output.reply.output,2);
            attempt.refuse_batch(&turn, &cfg, &output.reply, &output.refused, &defs).unwrap();
            assert_eq!(attempt.recovery.closing, mixed);
            let results = &attempt.messages.last().unwrap()["content"];
            assert_eq!(results.as_array().unwrap().len(),output.refused.len());
            for (i,refused) in output.refused.iter().enumerate() {
                assert_eq!(results[i]["tool_use_id"],refused["id"]);
                assert_eq!(results[i]["is_error"],true);
            }
        }
        assert!(work::snapshot(&turn).unwrap().is_none());
        let count = |visibility: &str| db(&core).unwrap().query_row(
            "SELECT count(*) FROM messages WHERE session_id=? AND author='A' AND visibility=?",
            params![sid,visibility],|row|row.get::<_,i64>(0)).unwrap();
        for pass in [false,true] {
            assert!(recovery::validate_close(&turn, Reply { pass, text: " ".into(), ..Default::default() }).is_err());
        }
        assert!(recovery::validate_close(&turn, Reply { pass:true, routes:vec!["B".into()], ..Default::default() }).is_ok());
        assert_eq!(count("public"),0);
        assert_eq!(count("private-to-author"),2);
        let mut next=Response::default();
        receive(&mut next,"answer","group_route",json!({"pass":false,"message":"你好","members":[]})).unwrap();
        let ok=next.ingest(&turn,&defs,false,done()).unwrap().unwrap();
        assert!(ok.refused.is_empty());
        let reply=control(&ok.calls[0],true,&cfg.members,"A",&turn).unwrap();
        ledger::assistant(&turn,&reply,false,&[]).unwrap();
        assert_eq!(count("public"),1);

        let mut malformed=Response::default();
        receive(&mut malformed,"x","load_skill",json!([])).unwrap();
        assert_eq!(malformed.ingest(&turn,&defs,false,done()).unwrap().unwrap().refused.len(),1);
        let mut duplicate=Response::default();
        receive(&mut duplicate,"x","load_skill",json!({})).unwrap();
        assert!(receive(&mut duplicate,"x","group_route",json!({})).is_err());
        let mut truncated=Response::default();
        receive(&mut truncated,"x","load_skill",json!({})).unwrap();
        let mut end=done();
        if let GatewayEvent::Done{stop_reason,..}=&mut end {*stop_reason="max_tokens".into();}
        assert!(truncated.ingest(&turn,&defs,false,end).is_err());
        // The first refusal still gets a tool-result round when prior
        // delivery errors have already consumed the correction budget.
        let mut last = Attempt::default();
        let mut used = 3;
        last.correct(&mut used, "prior").unwrap();
        let mut r = Response::default();
        receive(&mut r, "not-listed", "load_skill", json!({})).unwrap();
        let output = r.ingest(&turn, &defs, false, done()).unwrap().unwrap();
        last.refuse_batch(&turn, &cfg, &output.reply, &output.refused, &defs).unwrap();
        assert!(!last.exhausted);
        assert_eq!(used, 4);
        assert!(last.messages.last().unwrap()["content"][0]["is_error"] == true);
        let mut r = Response::default();
        receive(&mut r, "not-listed-again", "load_skill", json!({})).unwrap();
        let output = r.ingest(&turn, &defs, false, done()).unwrap().unwrap();
        last.refuse_batch(&turn, &cfg, &output.reply, &output.refused, &defs).unwrap();
        assert!(last.recovery.closing);
        let err = last.refuse_batch(&turn, &cfg, &output.reply, &output.refused, &defs).unwrap_err();
        assert_eq!(err.message, recovery::BLOCKED);
        assert!(!last.exhausted);
        assert_eq!(count("public"), 1);
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn linked_image_is_rewritten_in_saved_text_parts_only_once() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let mut cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
        cfg.workspace = turn.core.root.clone();
        std::fs::write(
            cfg.workspace.join("sample.gif"),
            b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3b",
        )
        .unwrap();
        let mut parts = display::Parts::default();
        parts.thinking(
            turn,
            "idea",
            0,
            "[example](sample.gif)",
            &Value::Null,
            false,
        );
        parts.chunk(turn, "intro", "[intro](sample.gif)");
        parts.chunk(turn, "answer", "[answer](sample.gif)");
        let mut reply = Reply {
            text: "[answer](sample.gif)".into(),
            parts: parts.finish(),
            ..Reply::default()
        };
        projection::link_images(turn, &cfg, &mut reply);
        assert_eq!(reply.attachments.len(), 1);
        let id = &reply.attachments[0];
        let saved = ledger::assistant(turn, &reply, false, &[]).unwrap();
        assert_eq!(saved["content"], format!("![answer](attachment:{id})"));
        assert_eq!(saved["attachment_ids"], json!([id]));
        assert_eq!(saved["displayParts"][0]["text"], "[example](sample.gif)");
        assert_eq!(
            saved["displayParts"][1]["text"],
            format!("![intro](attachment:{id})")
        );
        assert_eq!(saved["displayParts"][2]["text"], saved["content"]);
        turn.finish();
        forget(&turn.sid);
    }

    #[tokio::test]
    async fn cancelled_unstarted_gateway_tools_keep_announced_display_ids() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let mut response = Response::default();
        response
            .ingest(
                turn,
                &json!([{"name":"read_file"}]),
                false,
                GatewayEvent::ToolCall {
                    json: json!({"id":"pending","name":"read_file","input":{}}).to_string(),
                },
            )
            .unwrap();
        turn.state.active.lock().unwrap()[""].send(true).unwrap();
        let calls = settle_unstarted(turn, &mut response.calls).unwrap();
        assert_eq!(calls[0]["status"], "cancelled");
        turn.event(
            "assistant.message",
            ledger::assistant(turn, &Reply::default(), false, &calls).unwrap(),
        );
        fixture.verify(&["pending"], 0).await;
    }

    #[tokio::test]
    async fn gateway_display_parts_survive_tool_rounds_and_paged_reopen() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let defs = json!([{"name":"read_file"}]);
        let mut first = Response::default();
        for ev in [
            GatewayEvent::Thinking {
                json: json!({"type":"thinking_delta","index":0,"delta":"思"}).to_string(),
            },
            GatewayEvent::Thinking {
                json:
                    json!({"type":"thinking","index":0,"thinking":"思考","signature":"signature"})
                        .to_string(),
            },
            GatewayEvent::Chunk { text: "A".into() },
            GatewayEvent::Chunk { text: "a".into() },
            GatewayEvent::ToolCall {
                json: json!({"name":"read_file","id":"t0","input":{}}).to_string(),
            },
            GatewayEvent::Chunk { text: "B".into() },
            GatewayEvent::ToolCall {
                json: json!({"name":"read_file","id":"t1","input":{}}).to_string(),
            },
        ] {
            assert!(first.ingest(turn, &defs, false, ev).unwrap().is_none());
        }
        let output = first.ingest(turn, &defs, false, done()).unwrap().unwrap();
        assert_eq!(output.reply.text, "AaB");
        assert_eq!(output.reply.thinking[0]["signature"], "signature");
        let calls = output
            .calls
            .into_iter()
            .map(|call| deliver(turn, call, Ok(json!({"result":"x".repeat(1200)}))).unwrap())
            .collect::<Vec<_>>();
        let row = ledger::assistant(turn, &output.reply, false, &calls).unwrap();
        turn.event("assistant.message", row);

        let mut second = Response::default();
        second
            .ingest(
                turn,
                &defs,
                false,
                GatewayEvent::Thinking {
                    json: json!({"type":"thinking","index":0,"thinking":"再次思考"}).to_string(),
                },
            )
            .unwrap();
        second
            .ingest(turn, &defs, false, GatewayEvent::Chunk { text: "C".into() })
            .unwrap();
        let reply = second
            .ingest(turn, &defs, false, done())
            .unwrap()
            .unwrap()
            .reply;
        turn.event(
            "assistant.message",
            ledger::assistant(turn, &reply, false, &[]).unwrap(),
        );
        fixture
            .verify(&["思考", "Aa", "t0", "B", "t1", "再次思考", "C"], 1)
            .await;
    }
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;
    use crate::native::chat::tests::{Scratch, publish_input, tracked_group, work_call, work_turn};

    fn catalog(t: &mut Turn, cfg: &Config) -> Value {
        let (mut system, mut defs) = cfg.surface(t);
        work::configure(t, &mut system, &mut defs).unwrap();
        work::surface(t, cfg, &mut system, &mut defs).unwrap();
        defs
    }

    #[tokio::test]
    async fn work_catalog_describes_only_the_members_own_locked_cross_group_capabilities() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"]=json!(["group_create_child","group_external_send","group_external_read","group_external_decide","spawn_subagent"]);
        std::fs::write(&core.config,settings.to_string()).unwrap();
        let mut t=work_turn(&core,&sid,"B");
        t.lease["mode"]=json!("member");
        let cfg=Config::load(&core,&sid,Some("B")).unwrap();
        for (subset,create,send) in [
            (json!(["group_create_child"]),true,false),
            (json!(["group_external_send"]),false,true),
            (json!(["spawn_subagent"]),false,false),
            (json!(["group_external_read","group_external_decide"]),false,false),
            (json!(["group_external_send","group_create_child"]),true,true),
        ] {
            db(&core).unwrap().execute("UPDATE group_members SET overrides_json=? WHERE id='B'",
                [json!({"toolsSubset":subset}).to_string()]).unwrap();
            let defs=catalog(&mut t,&cfg);
            let defs=defs.as_array().unwrap();
            let desc=defs.iter().find(|d|d["name"]=="group_work").unwrap()["description"].as_str().unwrap();
            assert_eq!(desc.contains("创建子群"),create,"{desc}");
            assert_eq!(desc.contains("跨群发送"),send,"{desc}");
            assert_eq!(desc.contains("跨群读取"),subset.as_array().unwrap().contains(&json!("group_external_read")));
            assert_eq!(desc.contains("跨群处理工作"),subset.as_array().unwrap().contains(&json!("group_external_decide")));
            assert!(!defs.iter().any(|d| d["name"]=="group_create_child" || d["name"]=="group_external_send"));
        }
        t.delegated_by=Some(std::sync::Arc::new(t.clone()));
        let delegated=catalog(&mut t,&cfg).to_string();
        assert!(!delegated.contains("创建子群") && !delegated.contains("跨群发送"));
        t.finish();
        let mut t=work_turn(&core,&sid,"B");
        t.lease["mode"]=json!("member");
        let cfg=Config::load(&core,&sid,Some("B")).unwrap();
        let owner=work_turn(&core,&sid,"A");
        let jobs=work_call(&owner,"post",publish_input("查阅")).unwrap();
        work_call(&t,"take",json!({"action":"claim","id":jobs[0]["id"]})).unwrap();
        let active=catalog(&mut t,&cfg);
        for name in ["group_create_child","group_external_send"] {
            assert!(active.as_array().unwrap().iter().any(|d|d["name"]==name));
        }
        assert!(!active.as_array().unwrap().iter().any(|d|d["name"]=="group_external_read"));
    }

    #[tokio::test]
    async fn route_options_and_command_labels_follow_live_grants() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] = json!(["read_file","run_command"]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        let mut owner = work_turn(&core, &sid, "A");
        owner.lease["mode"] = json!("owner");
        let mut member = work_turn(&core, &sid, "B");
        member.lease["mode"] = json!("member");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let other = Config::load(&core, &sid, Some("B")).unwrap();
        let options = |turn: &mut Turn| {
            let defs = catalog(turn, &cfg);
            let route = defs.as_array().unwrap().iter().find(|t| t["name"]=="group_route").unwrap();
            route["input_schema"]["properties"]["continueWork"]["enum"].clone()
        };
        let member_tools = |turn: &mut Turn| {
            let (mut system, mut defs) = other.surface(turn);
            work::configure(turn, &mut system, &mut defs).unwrap();
            work::describe_access(turn, &other, &mut defs).unwrap();
            work::surface(turn, &other, &mut system, &mut defs).unwrap();
            defs
        };
        let jobs = work_call(&owner, "post", publish_input("核对文件")).unwrap();
        let id = &jobs[0]["id"];
        assert!(options(&mut owner).is_null());
        let locked = member_tools(&mut member);
        assert!(locked.as_array().unwrap().iter().all(|d| d["name"] != "run_command"));
        assert!(other.names.iter().any(|n| n == "run_command"), "{:?}", other.names);
        assert!(locked.to_string().contains("认领后可执行命令"), "{:?}",
            locked.as_array().unwrap().iter().find(|d| d["name"] == "group_work"));
        work_call(&member, "take", json!({"action":"claim","id":id})).unwrap();
        let active = member_tools(&mut member);
        assert!(active.as_array().unwrap().iter().any(|d| d["name"]=="run_command"
            && d["description"].as_str().unwrap().starts_with("【本次工作已授权】")));
        // `group_route.continueWork` stays static `type: "string"` (no dynamic `enum`)
        // so peer work transitions never mutate the owner's tool schema prefix.
        assert!(options(&mut owner).is_null());
        work::close_request(&db(&core).unwrap(), &sid, "request", "all_passed").unwrap();
        assert!(options(&mut owner).is_null());
        let talk = json!({"name":"group_route","input":{"message":"问一下","members":["B"]}});
        assert!(control(&talk, true, &cfg.members, "A", &owner).unwrap().continuations.is_empty());
        assert!(work::snapshot(&member).unwrap().is_none());
    }

    #[tokio::test]
    async fn locked_mcp_capabilities_disclosed_only_when_configured_and_without_leaking_tools() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let mut settings = store::load_config(&core).unwrap();
        let prov = settings["agent_types"]["general"]["provider"].clone();
        let mdl = settings["agent_types"]["general"]["model"].clone();
        settings["agent_types"]["mcp_only"] = json!({
            "provider": prov,
            "model": mdl,
            "tools": ["mcp_register", "mcp_list"]
        });
        settings["agent_types"]["plain_only"] = json!({
            "provider": settings["agent_types"]["general"]["provider"].clone(),
            "model": settings["agent_types"]["general"]["model"].clone(),
            "tools": ["write_file"]
        });
        std::fs::write(&core.config, settings.to_string()).unwrap();

        let solo_mcp = store::handle(
            &core,
            "group.create",
            &json!({
                "title": "solo-mcp",
                "owner": {"name": "小周", "templateName": "mcp_only"},
                "members": []
            }),
        )
        .await
        .unwrap()
        .unwrap();
        let sid = solo_mcp["group"]["id"].as_str().unwrap().to_owned();
        let owner_id = solo_mcp["group"]["ownerMemberId"].as_str().unwrap().to_owned();
        let receipt = Receipt {
            client: "task".into(),
            fingerprint: "sample".into(),
            kind: "group",
        };
        ledger::accept(&core, &sid, Some("request"), &[], false, Some(&receipt), ledger::Target::Group).unwrap();
        let mut turn = work_turn(&core, &sid, &owner_id);
        turn.lease["mode"] = json!("owner");
        let cfg = Config::load(&core, &sid, Some(&owner_id)).unwrap();
        let (mut sys1, mut defs1) = cfg.surface(&turn);
        work::configure(&turn, &mut sys1, &mut defs1).unwrap();
        work::describe_access(&turn, &cfg, &mut defs1).unwrap();
        work::surface(&mut turn, &cfg, &mut sys1, &mut defs1).unwrap();
        let arr1 = defs1.as_array().unwrap();
        // Gated MCP tools MUST remain hidden before claim.
        assert!(arr1.iter().all(|d| !matches!(
            d["name"].as_str(),
            Some("mcp_register_stdio" | "mcp_register_http" | "mcp_list")
        )));
        let gw1 = arr1.iter().find(|d| d["name"] == "group_work").unwrap();
        let desc1 = gw1["description"].as_str().unwrap();
        assert!(desc1.contains("接入或管理本机/远程 MCP 服务"), "{desc1}");
        assert!(desc1.contains("查询 MCP 服务状态"), "{desc1}");
        assert!(desc1.contains("请先 publish 工作并结束本步"), "{desc1}");
        assert!(!desc1.contains("mcp_register_stdio"), "{desc1}");

        // After publishing in Step 1, prefix `(system, defs)` stays byte-identical
        // to preserve KV cache, while trailing `step_notices` instructs ending the step.
        work_call(&turn, "pub1", publish_input("接入本地文件服务")).unwrap();
        let (mut sys2, mut defs2) = cfg.surface(&turn);
        work::configure(&turn, &mut sys2, &mut defs2).unwrap();
        work::describe_access(&turn, &cfg, &mut defs2).unwrap();
        work::surface(&mut turn, &cfg, &mut sys2, &mut defs2).unwrap();
        assert_eq!(sys2, sys1);
        assert_eq!(defs2, defs1);
        let notices = work::step_notices(&turn).unwrap();
        assert!(notices.iter().any(|n| n.contains("本步骤已发布工作，同一步不能认领")), "{notices:?}");
        let desc2 = defs2.as_array().unwrap().iter().find(|d| d["name"] == "group_work").unwrap()["description"].as_str().unwrap();
        assert!(desc2.contains("接入或管理本机/远程 MCP 服务"), "{desc2}");

        // A member without MCP capabilities MUST NOT see any MCP capability disclosure.
        let solo_plain = store::handle(
            &core,
            "group.create",
            &json!({
                "title": "solo-plain",
                "owner": {"name": "小李", "templateName": "plain_only"},
                "members": []
            }),
        )
        .await
        .unwrap()
        .unwrap();
        let pid = solo_plain["group"]["id"].as_str().unwrap().to_owned();
        let powner = solo_plain["group"]["ownerMemberId"].as_str().unwrap().to_owned();
        let mut pturn = work_turn(&core, &pid, &powner);
        pturn.lease["mode"] = json!("owner");
        let pcfg = Config::load(&core, &pid, Some(&powner)).unwrap();
        let (mut psys, mut pdefs) = pcfg.surface(&pturn);
        work::configure(&pturn, &mut psys, &mut pdefs).unwrap();
        work::describe_access(&pturn, &pcfg, &mut pdefs).unwrap();
        work::surface(&mut pturn, &pcfg, &mut psys, &mut pdefs).unwrap();
        let pdesc = pdefs.as_array().unwrap().iter().find(|d| d["name"] == "group_work").unwrap()["description"].as_str().unwrap();
        assert!(!pdesc.contains("MCP"), "{pdesc}");
    }

    #[tokio::test]
    async fn web_fetch_is_directly_usable_in_solo_auto_work_and_disclosed_before_claim_in_group() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let mut settings = store::load_config(&core).unwrap();
        let prov = settings["agent_types"]["general"]["provider"].clone();
        let mdl = settings["agent_types"]["general"]["model"].clone();
        settings["agent_types"]["fetcher"] = json!({
            "provider": prov,
            "model": mdl,
            "tools": ["web_fetch"]
        });
        std::fs::write(&core.config, settings.to_string()).unwrap();

        // 1. Solo direct request: web_fetch enters automatic solo work surface directly; web_search stays absent.
        let solo = store::handle(
            &core,
            "group.create",
            &json!({
                "title": "solo-fetch",
                "owner": {"name": "小李", "templateName": "fetcher"},
                "members": []
            }),
        )
        .await
        .unwrap()
        .unwrap();
        let sid = solo["group"]["id"].as_str().unwrap().to_owned();
        let owner_id = solo["group"]["ownerMemberId"].as_str().unwrap().to_owned();
        let receipt = Receipt {
            client: "task".into(),
            fingerprint: "sample".into(),
            kind: "group",
        };
        ledger::accept(&core, &sid, Some("request"), &[], false, Some(&receipt), ledger::Target::Group).unwrap();
        let mut turn = work_turn(&core, &sid, &owner_id);
        turn.direct_owner = true;
        let floor = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        turn.speech = Some(std::sync::Arc::new(speech::Speech::new(
            floor.clone(),
            speech::reserve(floor).await,
            0,
        )));
        let cfg = Config::load(&core, &sid, Some(&owner_id)).unwrap();
        let (mut sys, mut defs) = cfg.surface(&turn);
        work::configure(&turn, &mut sys, &mut defs).unwrap();
        work::describe_access(&turn, &cfg, &mut defs).unwrap();
        work::surface(&mut turn, &cfg, &mut sys, &mut defs).unwrap();
        let arr = defs.as_array().unwrap();
        assert!(arr.iter().any(|d| d["name"] == "web_fetch"), "{arr:?}");
        assert!(arr.iter().all(|d| d["name"] != "web_search"), "{arr:?}");

        // 2. Multi-member group before claim: web_fetch stays gated, group_work discloses "读取网页".
        let multi = store::handle(
            &core,
            "group.create",
            &json!({
                "title": "multi-fetch",
                "clientRequestId": "multi-fetch-req",
                "owner": {"name": "群主", "templateName": "general"},
                "members": [{"name": "小李", "templateName": "fetcher"}]
            }),
        )
        .await
        .unwrap()
        .unwrap();
        let msid = multi["group"]["id"].as_str().unwrap().to_owned();
        let mid = multi["group"]["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "小李")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut mturn = work_turn(&core, &msid, &mid);
        mturn.lease["mode"] = json!("member");
        let mcfg = Config::load(&core, &msid, Some(&mid)).unwrap();
        let (mut msys, mut mdefs) = mcfg.surface(&mturn);
        work::configure(&mturn, &mut msys, &mut mdefs).unwrap();
        work::describe_access(&mturn, &mcfg, &mut mdefs).unwrap();
        work::surface(&mut mturn, &mcfg, &mut msys, &mut mdefs).unwrap();
        let marr = mdefs.as_array().unwrap();
        assert!(marr.iter().all(|d| d["name"] != "web_fetch"), "{marr:?}");
        let desc = marr
            .iter()
            .find(|d| d["name"] == "group_work")
            .unwrap()["description"]
            .as_str()
            .unwrap();
        assert!(desc.contains("读取网页"), "{desc}");
        assert!(!desc.contains("网页搜索"), "{desc}");
    }

    #[tokio::test]
    async fn paired_query_does_not_advance_after_query_or_dispatch_failure() {
        let root=Scratch::new();
        let core=crate::native::fixture::core(&root.0);
        let sid=tracked_group(&core);
        let mut t=work_turn(&core,&sid,"A");
        t.lease["mode"]=json!("owner");
        let floor=std::sync::Arc::new(tokio::sync::Mutex::new(()));
        t.speech=Some(std::sync::Arc::new(speech::Speech::new(floor.clone(),speech::reserve(floor).await,0)));
        let msg=ledger::progress(&t,"unread".into(),Value::Null).unwrap();
        let pair=||[json!({"name":"group_read","input":{},"id":new_id()}),
            json!({"name":"group_work","input":{"action":"list"},"id":new_id()})];
        let calls=pair();
        db(&core).unwrap().execute_batch("CREATE TEMP VIEW group_work AS SELECT 1 AS unavailable;").unwrap();
        let errors=query_results(&t,&calls).unwrap();
        assert!(errors.iter().all(|v|v["status"]=="error"));
        db(&core).unwrap().execute_batch("DROP VIEW temp.group_work;").unwrap();
        let page=history::read(&core,&json!({"sessionId":sid,"memberId":"A"})).unwrap();
        let events=page["events"].as_array().unwrap();
        assert!(events.iter().any(|e|e["callId"]==calls[0]["id"] && e["kind"]=="tool.refused"));
        assert!(!events.iter().any(|e|e["callId"]==calls[0]["id"] && e["kind"]=="tool.dispatch"));
        db(&core).unwrap().execute_batch("CREATE TEMP TRIGGER reject_read BEFORE INSERT ON history_events
            WHEN NEW.kind='tool.dispatch' AND (SELECT count(*) FROM history_events WHERE kind='tool.dispatch')=2
            BEGIN SELECT RAISE(ABORT,'dispatch rejected'); END;").unwrap();
        let next=pair();
        assert!(query_results(&t,&next).is_err());
        db(&core).unwrap().execute_batch("DROP TRIGGER reject_read;").unwrap();
        let page=history::read(&core,&json!({"sessionId":sid,"memberId":"A"})).unwrap();
        let events=page["events"].as_array().unwrap();
        assert!(events.iter().any(|e|e["callId"]==next[1]["id"] && e["kind"]=="tool.result"));
        assert!(!events.iter().any(|e|e["callId"]==next[0]["id"]));
        let replay=speech::call(&t,&pair()[0]).unwrap();
        let body:Value=serde_json::from_str(replay["content"].as_str().unwrap()).unwrap();
        assert_eq!(body["messages"].as_array().unwrap().last().unwrap()["seq"],msg["seq"]);
        t.finish();
    }

    #[tokio::test]
    async fn owner_omitted_pass_and_read_pair_are_narrow_exceptions() {
        let scratch=Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let mut t=work_turn(&core,&sid,"A");
        t.lease["mode"]=json!("owner");
        t.lease["stepId"] = json!("query");
        t.lease["attemptId"] = json!("pair");
        t.running = group::RunningStep::register(&core, &sid, &t).unwrap();
        let cfg=Config::load(&core,&sid,Some("A")).unwrap();
        let solo=&cfg.members[..1];
        let call = json!({"name":"group_route","input":{"message":"这是结果"}});
        let reply = control(&call, true, solo, "A", &t).unwrap();
        assert!(!reply.pass);
        assert_eq!(reply.text, call["input"]["message"]);
        assert!(call["input"].get("pass").is_none());
        assert!(control(&call, false, solo, "A", &t).is_err());
        for bad in [json!({"message":"  "}),json!({"pass":null,"message":"ok"}),json!({"pass":0,"message":"hello"}),json!({"message":"text","attachment_ids":["missing"]})]{
            assert!(control(&json!({"input":bad}),true,solo,"A",&t).is_err());
        }
        assert!(control(&json!({"input":{"pass":true,"message":"ignored"}}),true,solo,"A",&t).unwrap().pass);
        let floor=std::sync::Arc::new(tokio::sync::Mutex::new(()));
        t.speech=Some(std::sync::Arc::new(speech::Speech::new(floor.clone(),speech::reserve(floor).await,0)));
        let mut defs=catalog(&mut t,&cfg);
        speech::configure(&mut String::new(),&mut defs);
        for reverse in [false,true]{
            let msg=ledger::progress(&t,format!("next {reverse}"),Value::Null).unwrap();
            let mut pair=vec![json!({"name":"group_work","input":{"action":"list"},"id":new_id()}),
                json!({"name":"group_read","input":{},"id":new_id()})];
            for (idx,key,val) in [(1,"input",json!({"invalid":1})),(0,"input",json!({"action":"claim","id":"x"})),
                (0,"input",json!({"action":"list","history":2})),(0,"id",pair[1]["id"].clone())]{
                let mut bad=pair.clone();
                bad[idx][key]=val;
                assert!(refused_catalog(&t,&cfg,&Attempt::default(),&defs,&mut bad).unwrap().is_some());
                assert!(query_results(&t,&bad).is_err());
            }
            if reverse {pair.reverse()}
            assert!(refused_catalog(&t,&cfg,&Attempt::default(),&defs,&mut pair).unwrap().is_none());
            let results=query_results(&t,&pair).unwrap();
            let progress = t.running.as_ref().unwrap().progress(true);
            assert_eq!(progress["toolCallsCompleted"], if reverse { 4 } else { 2 });
            assert_eq!(progress["progressSeq"], if reverse { 8 } else { 4 });
            assert!(progress["activeTool"].is_null());
            assert_eq!(results.len(),2);
            let page=history::read(&core,&json!({"sessionId":sid,"memberId":"A","limit":100})).unwrap();
            assert_eq!(page["unresolved"],0);
            let executed=page["events"].as_array().unwrap().iter()
                .filter(|e|pair.iter().any(|call|call["id"]==e["callId"]))
                .map(|e|(&e["kind"],&e["callId"])).collect::<Vec<_>>();
            let list=&pair[usize::from(reverse)]["id"];
            let read=&pair[usize::from(!reverse)]["id"];
            assert_eq!(json!(executed),json!([
                ["tool.dispatch",list],["tool.output",list],["tool.result",list],
                ["tool.dispatch",read],["tool.output",read],["tool.result",read]
            ]));
            for (row,call) in results.iter().zip(&pair) {
                assert_eq!(row["id"],call["id"]);
                assert_eq!(row["status"],"done");
            }
            let read=&results[usize::from(!reverse)];
            let v:Value=serde_json::from_str(read["result"].as_str().unwrap()).unwrap();
            assert_eq!(v["cursor"],msg["seq"]);
            assert_eq!(v["messages"].as_array().unwrap().last().unwrap()["message"],msg["content"]);
            let replay=speech::call(&t,&pair[usize::from(!reverse)]).unwrap();
            assert_eq!(replay["content"],read["result"]);
        }
        t.finish();
    }

    #[tokio::test]
    async fn interrupted_committed_task_clears_tool_without_counting_business_failure_twice() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["stepId"] = json!("interrupted");
        turn.lease["attemptId"] = json!("attempt");
        turn.running = group::RunningStep::register(&core, &sid, &turn).unwrap();
        let step = turn.running.as_ref().unwrap();
        let guard = turn.begin_step_tool("read_file");
        let interrupted = committed(&turn, |task| async move {
            committed(&task, |_| async { panic!("injected tool interruption") }).await
        }).await;
        assert!(tool_interrupted(&interrupted));
        assert!(!turn.cancelled());
        guard.finish(&interrupted);
        let progress = step.progress(true);
        assert!(progress["activeTool"].is_null());
        assert_eq!(progress["progressSeq"], 2);
        assert_eq!(progress["toolCallsCompleted"], 0);

        // A business error with identical wording cannot forge the internal marker.
        let message = interrupted.unwrap_err().message;
        let guard = turn.begin_step_tool("read_file");
        let returned = committed(&turn, |_| async move { Err(failed(message)) }).await;
        guard.finish(&returned);
        assert_eq!(step.progress(true)["toolCallsCompleted"], 1);
        turn.finish();
    }

    #[tokio::test]
    async fn parallel_readonly_batch_partial_failure_leaves_zero_unresolved_for_siblings() {
        let root = Scratch::new();
        let core = crate::native::fixture::core(&root.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["stepId"] = json!("parallel");
        turn.lease["attemptId"] = json!("batch");
        turn.running = group::RunningStep::register(&core, &sid, &turn).unwrap();
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let mut calls = [
            json!({"id":"par-fail-1","name":"get_current_time","toolName":"get_current_time","input":{},"runId":turn.run_id}),
            json!({"id":"par-ok-2","name":"get_current_time","toolName":"get_current_time","input":{},"runId":turn.run_id}),
        ];
        // Abort tool.output persistence ONLY for the first sibling; second sibling still completes and delivers its tool.result.
        db(&core).unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_first_output BEFORE INSERT ON history_events
             WHEN NEW.kind='tool.output' AND NEW.call_id='par-fail-1'
             BEGIN SELECT RAISE(ABORT, 'simulated first sibling failure'); END;"
        ).unwrap();
        let mut saved = vec![];
        let err = run_parallel_readonly(&turn, &cfg, &mut calls, &mut saved).await.unwrap_err();
        assert!(err.message.contains("simulated first sibling failure"));
        let progress = turn.running.as_ref().unwrap().progress(true);
        assert_eq!(progress["progressSeq"], 4);
        assert_eq!(progress["toolCallsCompleted"], 2);
        assert!(progress["activeTool"].is_null());
        db(&core).unwrap().execute_batch("DROP TRIGGER fail_first_output;").unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0]["id"], "par-ok-2");
        let page = history::read(&core, &json!({"sessionId":sid,"memberId":"A","limit":100})).unwrap();
        let events = page["events"].as_array().unwrap();
        assert!(events.iter().any(|e| e["callId"] == "par-ok-2" && e["kind"] == "tool.result"));
        // Only the deliberately aborted par-fail-1 remains unresolved; executed sibling par-ok-2 was NOT skipped.
        assert_eq!(page["unresolved"], 1);
        turn.finish();
    }

    #[tokio::test]
    async fn dispatch_rejected_publish_is_not_cleared_by_empty_list_or_route() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        a.lease["mode"] = json!("owner");
        a.lease["stepId"] = json!("owner1");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let defs = catalog(&mut a, &cfg);
        assert!(defs.to_string().contains("inviteMember"));
        let mut proposal = publish_input("读取");
        proposal["tasks"][0]["requiredResults"] = json!([{"tool":"group_work","target":"desk24q"},{"tool":"read_text_file","target":"delivery.txt"}]);
        let mut batch = vec![
            json!({"id":"p","name":"group_work","input":proposal}),
            json!({"id":"s","name":"group_send","input":{"message":"接手","notifyParticipantId":"B"}}),
        ];
        let checked = refused_catalog(&a, &cfg, &Attempt::default(), &defs, &mut batch)
            .unwrap()
            .unwrap();
        let mut attempt = Attempt::default();
        attempt
            .refuse_batch(&a, &cfg, &Reply::default(), &batch, &checked)
            .unwrap();
        let inputs = json!(attempt.messages).to_string();
        assert!(
            inputs.contains("单独") && inputs.contains("消息未发送"),
            "{inputs}"
        );
        assert_eq!(
            work_call(&a, "check", json!({"action":"list"})).unwrap(),
            json!([])
        );
        let restricted = catalog(&mut a, &cfg);
        assert!(restricted.to_string().contains("end_dispatch"));
        assert!(
            !restricted
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "group_route" || t["name"] == "group_send")
        );
        let route = json!({"input":{"members":["B"],"pass":false,"message":"任务已发布"}});
        assert!(control(&route, true, &cfg.members, "A", &a).is_err());
        assert!(
            speech::call(&a, &batch[1])
                .unwrap_err()
                .message
                .contains("尚未派出")
        );
        assert!(work_call(&a, "wrong", publish_input("其他")).is_err());
        assert!(work_call(&a,"bad",proposal.clone()).is_err());
        proposal["tasks"][0].as_object_mut().unwrap().remove("requiredResults");
        proposal["tasks"][0]["inviteMember"] = json!("B");
        let created = work_call(&a, "ok", proposal.clone()).unwrap();
        assert_eq!(work_call(&a, "ok", proposal).unwrap(), created);
        assert!(!work::dispatch::pending(&a));
        assert!(work::dispatch::silent(&a).unwrap());
        let offers = work::offers(&a).unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0]["invited"], "B");
        let mut b = work_turn(&core, &sid, "B");
        b.lease["offeredWork"] = json!({created[0]["id"].as_str().unwrap():offers[0]["seq"]});
        assert!(work::snapshot(&b).unwrap().is_none());
        assert!(
            work::assignment(&b)
                .unwrap()
                .contains(created[0]["id"].as_str().unwrap())
        );
        assert!(work_call(&a, "self", json!({"action":"claim","id":created[0]["id"]})).is_err());
        a.lease["stepId"] = json!("owner2");
        assert!(work::offers(&a).unwrap()[0]["invited"].is_null());
    }

    #[tokio::test]
    async fn dispatch_mixing_one_target_with_other_operations_does_not_imply_two_targets() {
        for duplicate in [false,true] {
            let scratch=Scratch::new();
            let core=crate::native::fixture::core(&scratch.0);
            let sid=tracked_group(&core);
            let a=work_turn(&core,&sid,"A");
            let mut b=work_turn(&core,&sid,"B");
            b.lease["mode"]=json!("reaction");
            let job=work_call(&a,"publish",publish_input("review")).unwrap()[0].clone();
            let id=job["id"].as_str().unwrap();
            b.lease["offeredWork"][id]=json!(1);
            let claim=json!({"action":"claim","id":id});
            let other=if duplicate {claim.clone()}else{json!({"action":"list"})};
            let mut calls=vec![json!({"name":"group_work","id":"first","input":claim}),json!({"name":"group_work","id":"second","input":other})];
            let cfg=Config::load(&core,&sid,Some("B")).unwrap();
            let defs=catalog(&mut b,&cfg);
            let mut attempt=Attempt::default();
            let checked=refused_catalog(&b,&cfg,&attempt,&defs,&mut calls).unwrap().unwrap();
            attempt.refuse_batch(&b,&cfg,&Reply::default(),&calls,&checked).unwrap();
            let detail=json!(attempt.messages).to_string();
            assert!(detail.contains(work::dispatch::SEPARATE_CLAIM) && !detail.contains("只能接一项"));
            assert!(work::snapshot(&b).unwrap().is_none());
            work_call(&b,"retry",claim).unwrap();
        }
    }

    #[tokio::test]
    async fn dispatch_two_claims_are_refused_then_corrected_or_returned() {
        for take in [true, false] {
            let scratch = Scratch::new();
            let core = crate::native::fixture::core(&scratch.0);
            let sid = tracked_group(&core);
            let a = work_turn(&core, &sid, "A");
            let mut b = work_turn(&core, &sid, "B");
            b.lease["mode"] = json!("reaction");
            let mut input = publish_input("first");
            input["tasks"]
                .as_array_mut()
                .unwrap()
                .push(publish_input("second")["tasks"][0].clone());
            let jobs = work_call(&a, "publish", input).unwrap();
            let mut calls = vec![];
            for j in jobs.as_array().unwrap() {
                let id = j["id"].as_str().unwrap();
                b.lease["offeredWork"][id] = json!(1);
                calls.push(
                    json!({"id":new_id(),"name":"group_work","input":{"action":"claim","id":id}}),
                );
            }
            let cfg = Config::load(&core, &sid, Some("B")).unwrap();
            let defs = catalog(&mut b, &cfg);
            let mut attempt = Attempt::default();
            let checked = refused_catalog(&b, &cfg, &attempt, &defs, &mut calls)
                .unwrap()
                .unwrap();
            attempt
                .refuse_batch(&b, &cfg, &Reply::default(), &calls, &checked)
                .unwrap();
            assert_eq!(
                json!(attempt.messages)
                    .to_string()
                    .matches("只能接一项")
                    .count(),
                2
            );
            assert!(work::snapshot(&b).unwrap().is_none());
            assert!(
                work_call(&b, "list", json!({"action":"list"}))
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|v| v["state"] == "open")
            );
            assert!(work::dispatch::pending(&b));
            assert_eq!(work::dispatch::hint(&b),work::dispatch::ONE_CLAIM);
            assert!(
                !catalog(&mut b, &cfg)
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == "group_react")
            );
            if take {
                work_call(&b, "take", calls[0]["input"].clone()).unwrap();
                assert!(!work::dispatch::pending(&b));
                assert!(work::snapshot(&b).unwrap().is_some());
                assert_eq!(
                    b.rejected_claims.lock().unwrap().as_slice(),
                    [jobs[1]["id"].as_str().unwrap()]
                );
            } else {
                assert!(work::manage(&b,&json!({"id":"bad","input":{"action":"decline","acceptance":null}})).is_err());
                work::manage(&b, &json!({"id":"return","input":{"action":"decline"}})).unwrap();
                assert_eq!(b.rejected_claims.lock().unwrap().len(), 2);
                assert!(work::dispatch::stopped(&b));
                assert!(work::snapshot(&b).unwrap().is_none());
            }
        }
    }

    #[tokio::test]
    async fn dispatch_direct_publication_uses_the_batch_transaction() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        a.lease["mode"] = json!("owner");
        a.lease["stepId"] = json!("owner1");
        let defs = catalog(&mut a, &Config::load(&core, &sid, Some("A")).unwrap());
        let def = defs
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "group_work")
            .unwrap();
        let schema = def.get("input_schema").unwrap_or(&def["inputSchema"]);
        let props = &schema["properties"];
        assert_eq!(props["task"]["required"],json!(["title"]));
        assert_eq!(props["task"], props["tasks"]["items"]);
        assert!(props.get("acceptance").is_none());
        let partial = json!({"action":"publish","task":{"title":"接入并读出文件"}});
        work::dispatch::reject(&a, &partial, work::dispatch::MIXED);
        assert!(work_call(&a,"legacy",json!({"action":"publish","task":{"title":"接入并读出文件","acceptance":"ok"}})).is_err());
        let mut input = publish_input("接入并读出文件")["tasks"][0].clone();
        input["inviteMember"] = json!("B");
        let batch = json!({"action":"publish","tasks":[input]});
        input["action"] = json!("publish");
        let mut mixed = input.clone();
        mixed["tasks"] = batch["tasks"].clone();
        assert!(
            work_call(&a, "mixed", mixed)
                .unwrap_err()
                .message
                .contains("混填")
        );
        let mut other = input.clone();
        other["requiredResults"]=json!([{"tool":"read_file","target":"x"}]);
        assert!(work_call(&a,"other",other).is_err());
        let retry=catalog(&mut a,&Config::load(&core,&sid,Some("A")).unwrap());
        let work=retry.as_array().unwrap().iter().find(|t|t["name"]=="group_work").unwrap();
        let key=&work.get("input_schema").unwrap_or(&work["inputSchema"])["properties"]["correction"]["enum"][0];
        let single = json!({"action":"publish","task":batch["tasks"][0],"correction":key});
        let mut ambiguous = single.clone();
        ambiguous["title"] = json!("额外");
        assert!(
            work_call(&a, "ambiguous", ambiguous)
                .unwrap_err()
                .message
                .contains("混填")
        );
        let mut batch=batch;
        batch["correction"]=key.clone();
        input["correction"]=key.clone();
        let created = work_call(&a, "same", single).unwrap();
        assert_eq!(work_call(&a, "same", input).unwrap(), created);
        assert_eq!(created.as_array().unwrap().len(), 1);
        assert_eq!(work_call(&a, "same", batch).unwrap(), created);
        assert!(!work::dispatch::pending(&a));
        assert_eq!(work::offers(&a).unwrap().len(), 1);

        let mut owner = a.clone();
        owner.lease["stepId"] = json!("owner2");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let defs = catalog(&mut owner, &cfg);
        let mut calls = vec![];
        for id in [created[0]["id"].as_str().unwrap(), "other"] {
            calls.push(
                json!({"id":new_id(),"name":"group_work","input":{"action":"claim","id":id}}),
            );
        }
        let mut attempt = Attempt::default();
        let checked = refused_catalog(&owner, &cfg, &attempt, &defs, &mut calls)
            .unwrap()
            .unwrap();
        attempt
            .refuse_batch(&owner, &cfg, &Reply::default(), &calls, &checked)
            .unwrap();
        let messages = json!(attempt.messages).to_string();
        assert_eq!(messages.matches("一人同时只能接一项").count(),2);
        assert!(work::snapshot(&owner).unwrap().is_none());
    }

    #[tokio::test]
    async fn dispatch_changed_roster_cannot_transfer_an_invitation() {
        for collision in [true, false] {
            let scratch = Scratch::new();
            let core = crate::native::fixture::core(&scratch.0);
            let sid = tracked_group(&core);
            let mut a = work_turn(&core, &sid, "A");
            a.lease["mode"] = json!("owner");
            a.lease["stepId"] = json!("step");
            let cfg = Config::load(&core, &sid, Some("A")).unwrap();
            catalog(&mut a, &cfg);
            if !collision {
                db(&core)
                    .unwrap()
                    .execute("UPDATE group_members SET name='old' WHERE id='B'", [])
                    .unwrap();
            }
            db(&core).unwrap().execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('C',?,' B ','general',2)",[&sid]).unwrap();
            let mut input = publish_input("检查");
            input["tasks"][0]["inviteMember"] = json!("B");
            assert!(
                work_call(&a, "p", input)
                    .unwrap_err()
                    .message
                    .contains("inviteMember")
            );
            assert!(work::offers(&a).unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn dispatch_wrong_publish_does_not_block_an_owned_execution() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        a.lease["mode"] = json!("owner");
        a.lease["stepId"] = json!("first");
        let id = work_call(&a, "p", publish_input("原工作")).unwrap()[0]["id"].clone();
        a.lease["stepId"] = json!("second");
        work_call(&a, "take", json!({"action":"claim","id":id})).unwrap();
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        catalog(&mut a, &cfg);
        assert!(work_call(&a, "bad", publish_input("")).is_err());
        assert!(work::dispatch::pending(&a));
        let surface=catalog(&mut a,&cfg);
        let mut attempt=Attempt::default();
        for _ in 0..2{
            let mut calls=vec![json!({"name":"group_work","id":new_id(),"input":publish_input("新工作")}),
                json!({"name":"group_send","id":new_id(),"input":{"message":"done"}})];
            let refused=refused_catalog(&a,&cfg,&attempt,&surface,&mut calls).unwrap().unwrap();
            attempt.refuse_batch(&a,&cfg,&Reply::default(),&calls,&refused).unwrap();
        }
        assert!(!attempt.recovery.closing);
        assert!(!work::dispatch::stopped(&a));
        assert!(surface.to_string().contains("release"));
        assert!(!surface.as_array().unwrap().iter().any(|t| t["name"]=="group_send"));
        assert!(control(&json!({"input":{"message":"done","members":[],"pass":false}}),true,&cfg.members,"A",&a).is_err());
        work_call(&a,"release",json!({"action":"release","id":id})).unwrap();
    }

    #[tokio::test]
    async fn dispatch_atomic_rejection_preserves_previous_invite_and_no_id_exit() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        a.lease["mode"] = json!("owner");
        a.lease["stepId"] = json!("owner1");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        catalog(&mut a, &cfg);
        let mut task = publish_input("标题");
        task["tasks"][0]["inviteMember"] = json!("B");
        work_call(&a, "first", task.clone()).unwrap();
        let mut bad = task.clone();
        let mut item = task["tasks"][0].clone();
        item["inviteMember"] = json!("external");
        bad["tasks"].as_array_mut().unwrap().push(item);
        assert!(
            work_call(&a, "second", bad)
                .unwrap_err()
                .message
                .contains("tasks[1].inviteMember")
        );
        assert!(work_call(&a, "first", task).is_err());
        assert_eq!(work::offers(&a).unwrap().len(), 1);
        assert_eq!(work::offers(&a).unwrap()[0]["invited"], "B");
        assert!(work::manage(&a,&json!({"id":"bad-end","input":{"action":"end_dispatch","requiredResults":[]}})).is_err());
        work::manage(&a, &json!({"id":"end","input":{"action":"end_dispatch"}})).unwrap();
        assert!(work::dispatch::stopped(&a));
        assert_eq!(work::dispatch::issue(&a), Some("member"));
        assert_eq!(
            db(&core)
                .unwrap()
                .query_row("SELECT COUNT(*) FROM group_work", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn post_claim_unlocked_tools_match_live_surface_for_coder_reviewer_and_readonly() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let coder_tools = json!([
            "read_file", "write_file", "edit_file", "list_dir", "glob_file", "grep_file",
            "get_current_time", "run_command", "read_spill", "job_output", "job_list", "job_kill"
        ]);
        let reviewer_tools = json!([
            "read_file", "list_dir", "glob_file", "grep_file",
            "get_current_time", "run_command", "read_spill", "job_output", "job_list", "job_kill"
        ]);
        let readonly_tools = json!(["read_file", "list_dir"]);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] = coder_tools.clone();
        std::fs::write(&core.config, settings.to_string()).unwrap();

        let tool_names = |defs: &Value| -> std::collections::BTreeSet<String> {
            defs.as_array()
                .unwrap()
                .iter()
                .filter_map(|d| d["name"].as_str().map(str::to_owned))
                .collect()
        };

        // Publish 3 open tasks by owner A
        let mut owner = work_turn(&core, &sid, "A");
        owner.lease["mode"] = json!("owner");
        owner.lease["stepId"] = json!("owner-f2");
        let owner_cfg = Config::load(&core, &sid, Some("A")).unwrap();
        catalog(&mut owner, &owner_cfg);
        let jobs = work_call(
            &owner,
            "pub-f2",
            json!({"action":"publish","tasks":[{"title":"coder-task"},{"title":"reviewer-task"},{"title":"readonly-task"}]}),
        )
        .unwrap();
        let job_coder = jobs[0]["id"].as_str().unwrap().to_owned();
        let job_reviewer = jobs[1]["id"].as_str().unwrap().to_owned();
        let job_readonly = jobs[2]["id"].as_str().unwrap().to_owned();

        // 1) dev-coder: idle omits run_command/write_file/edit_file; claim unlocks them & matches live surface
        let mut b = work_turn(&core, &sid, "B");
        b.lease["mode"] = json!("member");
        b.lease["stepId"] = json!("step-coder");
        let cfg_coder = Config::load(&core, &sid, Some("B")).unwrap();
        let idle_names = tool_names(&catalog(&mut b, &cfg_coder));
        assert!(!idle_names.contains("run_command"));
        assert!(!idle_names.contains("write_file"));
        assert!(!idle_names.contains("edit_file"));

        let claim_call = json!({"action":"claim","id":job_coder});
        let claim_body = work_call(&b, "claim-coder", claim_call.clone()).unwrap();
        let unlocked: Vec<String> = serde_json::from_value(claim_body["unlockedTools"].clone()).unwrap();
        assert!(unlocked.contains(&"run_command".to_owned()), "{unlocked:?}");
        assert!(unlocked.contains(&"write_file".to_owned()), "{unlocked:?}");
        assert!(unlocked.contains(&"edit_file".to_owned()), "{unlocked:?}");
        assert!(unlocked.contains(&"read_spill".to_owned()), "{unlocked:?}");
        assert!(!unlocked.contains(&"read_file".to_owned()), "{unlocked:?}");
        // 认领回执的固定静态续做说明：不含动态计数，重放逐字节一致。
        assert_eq!(claim_body["executionGuidance"], json!(work::EXECUTION_GUIDANCE));
        assert!(claim_body["executionGuidance"]
            .as_str()
            .unwrap()
            .contains("没有单轮工具调用次数上限"));
        assert!(
            !claim_body["executionGuidance"].as_str().unwrap().chars().any(|c| c.is_ascii_digit()),
            "executionGuidance 不得带动态计数：{claim_body}"
        );

        // Exact match against active surface minus idle surface
        let active_names = tool_names(&catalog(&mut b, &cfg_coder));
        let mut expected_diff: Vec<String> = active_names.difference(&idle_names).cloned().collect();
        expected_diff.sort();
        assert_eq!(unlocked, expected_diff);

        // Idempotent replay returns exact same unlockedTools
        let replay_body = work_call(&b, "claim-coder", claim_call).unwrap();
        assert_eq!(replay_body["unlockedTools"], claim_body["unlockedTools"]);
        assert_eq!(replay_body["executionGuidance"], claim_body["executionGuidance"]);
        work_call(&b, "rel-coder", json!({"action":"release","id":job_coder})).unwrap();
        b.finish();

        // 2) dev-reviewer: overrides omit write_file/edit_file -> unlockedTools includes run_command, never write/edit
        db(&core)
            .unwrap()
            .execute(
                "UPDATE group_members SET overrides_json=? WHERE id='B'",
                [json!({"toolsSubset": reviewer_tools}).to_string()],
            )
            .unwrap();
        let mut r = work_turn(&core, &sid, "B");
        r.lease["mode"] = json!("member");
        r.lease["stepId"] = json!("step-reviewer");
        let cfg_rev = Config::load(&core, &sid, Some("B")).unwrap();
        let idle_rev = tool_names(&catalog(&mut r, &cfg_rev));
        assert!(!idle_rev.contains("run_command"));
        let rev_body = work_call(&r, "claim-rev", json!({"action":"claim","id":job_reviewer})).unwrap();
        let rev_unlocked: Vec<String> = serde_json::from_value(rev_body["unlockedTools"].clone()).unwrap();
        assert!(rev_unlocked.contains(&"run_command".to_owned()), "{rev_unlocked:?}");
        assert!(!rev_unlocked.contains(&"write_file".to_owned()), "{rev_unlocked:?}");
        assert!(!rev_unlocked.contains(&"edit_file".to_owned()), "{rev_unlocked:?}");
        let active_rev = tool_names(&catalog(&mut r, &cfg_rev));
        let mut expected_rev: Vec<String> = active_rev.difference(&idle_rev).cloned().collect();
        expected_rev.sort();
        assert_eq!(rev_unlocked, expected_rev);
        assert!(!active_rev.contains("write_file") && !active_rev.contains("edit_file"));
        work_call(&r, "rel-rev", json!({"action":"release","id":job_reviewer})).unwrap();
        r.finish();

        // 3) read-only subset: unlockedTools never includes run_command/write_file/edit_file
        db(&core)
            .unwrap()
            .execute(
                "UPDATE group_members SET overrides_json=? WHERE id='B'",
                [json!({"toolsSubset": readonly_tools}).to_string()],
            )
            .unwrap();
        let mut ro = work_turn(&core, &sid, "B");
        ro.lease["mode"] = json!("member");
        ro.lease["stepId"] = json!("step-readonly");
        let cfg_ro = Config::load(&core, &sid, Some("B")).unwrap();
        let idle_ro = tool_names(&catalog(&mut ro, &cfg_ro));
        let ro_body = work_call(&ro, "claim-ro", json!({"action":"claim","id":job_readonly})).unwrap();
        let ro_unlocked: Vec<String> = serde_json::from_value(ro_body["unlockedTools"].clone()).unwrap();
        assert!(!ro_unlocked.contains(&"run_command".to_owned()));
        assert!(!ro_unlocked.contains(&"write_file".to_owned()));
        assert!(!ro_unlocked.contains(&"edit_file".to_owned()));
        let active_ro = tool_names(&catalog(&mut ro, &cfg_ro));
        let mut expected_ro: Vec<String> = active_ro.difference(&idle_ro).cloned().collect();
        expected_ro.sort();
        assert_eq!(ro_unlocked, expected_ro);
        work_call(&ro, "rel-ro", json!({"action":"release","id":job_readonly})).unwrap();
        ro.finish();
    }

    #[tokio::test]
    async fn stage_n_ten_step_concurrent_work_keeps_prefix_byte_identical_after_claim() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] = json!([
            "read_file", "write_file", "edit_file", "list_dir", "run_command", "read_spill"
        ]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        // 两人带不同的非空同伴备注：B 的 L4 必须含 A 的备注、不含自己的。
        for (id, note) in [("A", "甲备注：长任务里容易自己先收尾"), ("B", "乙备注：派工请写清验收")] {
            let raw = json!({"peerNotes": note}).to_string();
            db(&core)
                .unwrap()
                .execute(
                    "UPDATE group_members SET overrides_json=? WHERE id=? AND group_session_id=?",
                    [raw.as_str(), id, sid.as_str()],
                )
                .unwrap();
        }

        // Owner A publishes initial task for B.
        let mut owner = work_turn(&core, &sid, "A");
        owner.lease["mode"] = json!("owner");
        owner.lease["stepId"] = json!("owner-init");
        let owner_cfg = Config::load(&core, &sid, Some("A")).unwrap();
        catalog(&mut owner, &owner_cfg);
        let jobs = work_call(
            &owner,
            "pub-1",
            json!({"action":"publish","tasks":[{"title":"B's task"}]}),
        )
        .unwrap();
        let job_b = jobs[0]["id"].as_str().unwrap().to_owned();
        owner.finish();

        let build_prefix = |turn: &mut Turn, cfg: &Config| -> (String, Value, String) {
            let (mut system, mut defs) = cfg.surface(turn);
            work::configure(turn, &mut system, &mut defs).unwrap();
            work::describe_access(turn, cfg, &mut defs).unwrap();
            work::surface(turn, cfg, &mut system, &mut defs).unwrap();
            let ph = usage::prefix_hash(&defs, &system);
            (system, defs, ph)
        };

        let mut b = work_turn(&core, &sid, "B");
        b.lease["mode"] = json!("reaction");
        b.lease["stepId"] = json!("step-b");
        let cfg_b = Config::load(&core, &sid, Some("B")).unwrap();
        let notes_block = |system: &str| -> String {
            system
                .split("同伴协作备注")
                .nth(1)
                .and_then(|rest| rest.split("\n\n").next())
                .unwrap_or("")
                .to_owned()
        };

        // Step 0 (idle): records initial prefixHash.
        let (idle_sys, idle_defs, idle_hash) = build_prefix(&mut b, &cfg_b);
        assert!(idle_sys.contains("同伴协作备注"), "{idle_sys}");
        assert!(idle_sys.contains("- A：甲备注：长任务里容易自己先收尾"), "{idle_sys}");
        assert!(!idle_sys.contains("乙备注：派工请写清验收"), "B 不应看到自己的备注：{idle_sys}");
        let r0 = usage::Record::begin_with_prefix(
            &b,
            &cfg_b,
            "main",
            &json!({"localInputTokens": 1000}),
            None,
            usage::PrefixInput {
                system: &idle_sys,
                defs: &idle_defs,
                closing: false,
                reviews: 0,
            },
        )
        .unwrap();
        assert_eq!(r0.data["prefixChanged"], false);
        assert_eq!(r0.data["prefixChangeReason"], "initial");

        // B claims job_b -> unlocks tools -> legitimate auth_state_transition.
        work_call(&b, "claim-b", json!({"action":"claim","id":job_b})).unwrap();
        let (active_sys, active_defs, active_hash) = build_prefix(&mut b, &cfg_b);
        assert_ne!(active_hash, idle_hash);
        let r1 = usage::Record::begin_with_prefix(
            &b,
            &cfg_b,
            "tool",
            &json!({"localInputTokens": 1200}),
            None,
            usage::PrefixInput {
                system: &active_sys,
                defs: &active_defs,
                closing: false,
                reviews: 0,
            },
        )
        .unwrap();
        assert_eq!(r1.data["prefixChanged"], true);
        assert_eq!(r1.data["prefixChangeReason"], "auth_state_transition");
        assert!(active_sys.contains("- A：甲备注：长任务里容易自己先收尾"), "{active_sys}");
        assert!(!active_sys.contains("乙备注：派工请写清验收"), "{active_sys}");
        assert_eq!(notes_block(&idle_sys), notes_block(&active_sys), "认领不得改动 L4 同伴备注段");
        assert!(!active_sys.contains("当前工作（数据）"));
        assert!(!active_sys.contains("\"operations\""));

        // 10 consecutive tool steps with concurrent peer publications/completions & growing audit operations.
        for step in 1..=10 {
            let mut peer = work_turn(&core, &sid, "A");
            peer.lease["mode"] = json!("owner");
            peer.lease["stepId"] = json!(format!("peer-step-{step}"));
            let extra = work_call(
                &peer,
                &format!("peer-pub-{step}"),
                json!({"action":"publish","tasks":[{"title":format!("concurrent-{step}")}]}),
            )
            .unwrap();
            let extra_id = extra[0]["id"].as_str().unwrap();
            peer.lease["stepId"] = json!(format!("peer-claim-step-{step}"));
            work_call(&peer, &format!("peer-claim-{step}"), json!({"action":"claim","id":extra_id})).unwrap();
            work_call(&peer, &format!("peer-done-{step}"), json!({"action":"complete","id":extra_id,"summary":"done"})).unwrap();
            peer.finish();

            // Increment B's own work_audit operations counter via the real work::admit path
            // (the exact trigger of the ¥140 incident).
            work::admit(
                &b,
                &json!({"id": format!("call-{step}"), "name": "read_file", "input": {"path": "README.md"}}),
            )
            .unwrap()
            .finish(true)
            .unwrap();

            let (step_sys, step_defs, step_hash) = build_prefix(&mut b, &cfg_b);
            assert_eq!(step_sys, active_sys, "system mutated on tool step {step}");
            assert_eq!(step_defs, active_defs, "tools mutated on tool step {step}");
            assert_eq!(step_hash, active_hash, "prefixHash mutated on tool step {step}");

            let rec = usage::Record::begin_with_prefix(
                &b,
                &cfg_b,
                "tool",
                &json!({"localInputTokens": 1200 + step * 50}),
                None,
                usage::PrefixInput {
                    system: &step_sys,
                    defs: &step_defs,
                    closing: false,
                    reviews: 0,
                },
            )
            .unwrap();
            assert_eq!(rec.data["prefixChanged"], false, "step {step} must have prefixChanged=false");
            assert!(rec.data["prefixChangeReason"].is_null());
        }
        b.finish();
    }

    #[tokio::test]
    async fn stage_n_solo_owner_auto_work_step_one_to_two_prefix_byte_identical() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        {
            let conn = db(&core).unwrap();
            conn.execute("UPDATE group_members SET removed_at=1 WHERE group_session_id=?1 AND id='B'", [&sid]).unwrap();
        }
        let mut settings = store::load_config(&core).unwrap();
        // Include non-auto gated capabilities (MCP + child group) alongside auto tools
        // so Step 1 -> Step 2 proves `group_work.description` does not flip when automated begins.
        settings["agent_types"]["general"]["tools"] = json!([
            "read_file",
            "write_file",
            "run_command",
            "mcp_register",
            "group_create_child"
        ]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;

        let mut solo = work_turn(&core, &sid, "A");
        solo.lease["mode"] = json!("owner");
        solo.lease["stepId"] = json!("solo-step");
        solo.direct_owner = true;
        let floor = Arc::new(tokio::sync::Mutex::new(()));
        let front = speech::reserve(floor.clone()).await;
        solo.speech = Some(Arc::new(speech::Speech::new(floor, front, 0)));
        solo.response_id = Some("solo-resp-1".into());
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();

        let build = |turn: &mut Turn| -> (String, Value) {
            let (mut system, mut defs) = cfg.surface(turn);
            work::configure(turn, &mut system, &mut defs).unwrap();
            work::describe_access(turn, &cfg, &mut defs).unwrap();
            work::surface(turn, &cfg, &mut system, &mut defs).unwrap();
            (system, defs)
        };

        // Step 1: auto == true (before automated work is created).
        let (sys1, defs1) = build(&mut solo);
        assert!(solo.work_execution.is_none());

        // Trigger automated solo work (simulating Step 1 tool call creating automated execution).
        let call = json!({"id":"auto-call-1","name":"run_command","input":{"command":"echo hi"}});
        work::automatic::prepare(&mut solo, &call, false).unwrap();
        let (sys2, defs2) = build(&mut solo);
        assert!(solo.work_execution.is_some());
        assert_eq!(sys1, sys2, "solo auto Step 1->2 system must stay byte-identical");
        assert_eq!(defs1, defs2, "solo auto Step 1->2 tools must stay byte-identical");
        solo.finish();
    }

    #[tokio::test]
    async fn stage_n_continue_work_version_conflict_and_external_snapshot() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);

        let mut owner = work_turn(&core, &sid, "A");
        owner.lease["mode"] = json!("owner");
        owner.lease["stepId"] = json!("owner-s1");
        let cfg_a = Config::load(&core, &sid, Some("A")).unwrap();
        let jobs = work_call(
            &owner,
            "pub-cw",
            json!({"action":"publish","tasks":[{"title":"follow-up task"}]}),
        )
        .unwrap();
        let wid = jobs[0]["id"].as_str().unwrap().to_owned();

        // B claims the work, then B's step finishes so the work is active (inactive grant, continuable).
        let mut b = work_turn(&core, &sid, "B");
        b.lease["stepId"] = json!("b-s1");
        work_call(&b, "claim-cw", json!({"action":"claim","id":wid})).unwrap();
        work::abort(&b, "step_ended").unwrap();
        b.finish();

        // New owner turn sees initial snapshot via work::snapshot_for_turn (populates review_versions once).
        owner.finish();
        let owner2 = work_turn(&core, &sid, "A");
        let snap = work::snapshot_for_turn(&owner2).unwrap().expect("initial work snapshot");
        assert!(snap.contains(&wid));
        assert!(!snap.contains("\"operations\""));

        let b_name = cfg_a.members.iter().find(|m| m.id == "B").unwrap().name.clone();

        // continueWork succeeds while version matches what was shown in snapshot_for_turn.
        let ok_reply = control(
            &json!({"input":{"pass":false,"message":"请继续完善","members":[&b_name],"continueWork":wid}}),
            true,
            &cfg_a.members,
            "A",
            &owner2,
        )
        .expect("continueWork should succeed on matching version");
        assert_eq!(ok_reply.continuations.len(), 1);

        // Concurrent modification bumps updated version; owner2 has NOT refreshed via group_work(list) -> rejected!
        db(&core)
            .unwrap()
            .execute("UPDATE group_work SET updated=updated+1 WHERE id=?1", [&wid])
            .unwrap();
        let Err(err) = control(
            &json!({"input":{"pass":false,"message":"请继续完善","members":[&b_name],"continueWork":wid}}),
            true,
            &cfg_a.members,
            "A",
            &owner2,
        ) else {
            panic!("expected version conflict");
        };
        assert!(err.contains("工作已变化"), "expected version conflict, got: {err}");

        // Refreshing via group_work(list) updates review_versions and succeeds again.
        work::manage(&owner2, &json!({"id":"list-1","input":{"action":"list"}})).unwrap();
        let ok_after_list = control(
            &json!({"input":{"pass":false,"message":"请继续完善","members":[&b_name],"continueWork":wid}}),
            true,
            &cfg_a.members,
            "A",
            &owner2,
        );
        assert!(ok_after_list.is_ok());

        // External participant roster text is still produced via participation::roster_text.
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('ext-1',?1,'another','member-ext','外部协作者',1,1,1,0)",
                [&sid],
            )
            .unwrap();
        let roster = participation::roster_text(&owner2).unwrap().expect("roster note");
        assert!(roster.contains("外部协作者"));
        owner2.finish();
    }

    #[test]
    fn stage_n_cache_guard_anomaly_storm_and_local_model_immunity() {
        let window = 100_000;

        // 1) Local non-caching model: 40 large-context turns with cacheHitRatio=null -> ZERO anomaly, ZERO stop.
        let mut local_guard = CacheGuard::default();
        for _ in 0..40 {
            let rec = json!({
                "budget": {"localInputTokens": 80_000},
                "prefixChangeReason": Value::Null,
                "cacheMetrics": {
                    "uncachedInputTokens": 80_000,
                    "cacheReadInputTokens": Value::Null,
                    "cacheCreationInputTokens": Value::Null,
                    "cacheHitRatio": Value::Null
                }
            });
            let (anomaly, stopped) = local_guard.observe(window, &rec);
            assert!(anomaly.is_none());
            assert!(!stopped);
        }

        // 2) Caching endpoint: 3 consecutive low-hit (<20%) large-context turns -> anomaly; > window*30 -> storm stop.
        let mut guard = CacheGuard::default();
        for i in 1..=2 {
            let rec = json!({
                "budget": {"localInputTokens": 80_000},
                "prefixChangeReason": Value::Null,
                "cacheMetrics": {"uncachedInputTokens": 80_000, "cacheReadInputTokens": 0, "cacheCreationInputTokens": 0, "cacheHitRatio": 0.0}
            });
            let (anomaly, stopped) = guard.observe(window, &rec);
            assert!(anomaly.is_none(), "turn {i} should not alarm yet");
            assert!(!stopped);
        }
        let low_rec = json!({
            "budget": {"localInputTokens": 80_000},
            "prefixChangeReason": Value::Null,
            "cacheMetrics": {"uncachedInputTokens": 80_000, "cacheReadInputTokens": 1000, "cacheCreationInputTokens": 0, "cacheHitRatio": 0.012}
        });
        let (a3, s3) = guard.observe(window, &low_rec);
        assert_eq!(a3.as_ref().unwrap()["kind"], "low_cache_hit_streak");
        assert_eq!(a3.as_ref().unwrap()["consecutiveLowHit"], 3);
        assert!(!s3);

        // Push cumulative uncached past window * 30 (3_000_000) -> triggers cache_miss_storm_stopped.
        let mut storm_triggered = false;
        for _ in 0..40 {
            let (anom, stopped) = guard.observe(window, &low_rec);
            if stopped {
                assert_eq!(anom.unwrap()["kind"], CACHE_MISS_STORM_STOPPED);
                storm_triggered = true;
                break;
            }
        }
        assert!(storm_triggered, "storm guard must stop once cumulative uncached > window * 30");
    }

    /// Rule-file or group-fragment edits are attributed to `prompt_layers_changed`
    /// and never count as an unexpected prefix mutation; a frozen turn keeps
    /// `prefixChanged = false`, and a config change still wins the attribution.
    #[tokio::test]
    async fn prompt_layer_changes_attribute_to_prompt_layers_without_a_cache_anomaly() {
        use crate::native::chat::tests::SingleDisplay;
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = crate::native::chat::tests::tracked_group(core);
        let turn = crate::native::chat::tests::work_turn(core, &sid, "A");
        let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
        let budget = |prefix: &str| {
            json!({"prefixHash":prefix,"localInputTokens":1000,"messageCount":0,"messageHash":"m","scope":"s"})
        };
        let first = usage::Record::begin(&turn, &cfg, "main", &budget("prefix-1"), None).unwrap();
        assert_eq!(first.data["prefixChangeReason"], "initial");
        assert_eq!(first.data["promptLayersHash"], cfg.prompt_layers_hash);
        // Same turn, same frozen prefix: a tool round stays unchanged.
        let frozen = usage::Record::begin(&turn, &cfg, "tool", &budget("prefix-1"), None).unwrap();
        assert_eq!(frozen.data["prefixChanged"], false);
        assert!(frozen.data["prefixChangeReason"].is_null());
        // A changed rule file between turns changes the layer digest and the
        // prefix, which is a legitimate change rather than a mutation.
        cfg.prompt_layers_hash = "changed-layers".into();
        let next = usage::Record::begin(&turn, &cfg, "main", &budget("prefix-2"), None).unwrap();
        assert_eq!(next.data["prefixChanged"], true);
        assert_eq!(next.data["prefixChangeReason"], "prompt_layers_changed");
        assert_eq!(next.data["promptLayersHash"], "changed-layers");
        let mut guard = CacheGuard::default();
        let large = json!({"budget":{"localInputTokens":80_000},"cacheMetrics":{"cacheHitRatio":0.95},"prefixChangeReason":"prompt_layers_changed"});
        assert!(guard.observe(1_000_000, &large).0.is_none());
        let mutated = json!({"budget":{"localInputTokens":80_000},"cacheMetrics":{"cacheHitRatio":0.95},"prefixChangeReason":"unexpected_mutation"});
        let (anomaly, stopped) = CacheGuard::default().observe(1_000_000, &mutated);
        assert_eq!(anomaly.unwrap()["kind"], "unexpected_prefix_mutation");
        assert!(!stopped);
        // A config change still wins the attribution order.
        cfg.model = "another-model".into();
        let config = usage::Record::begin(&turn, &cfg, "main", &budget("prefix-3"), None).unwrap();
        assert_eq!(config.data["prefixChanged"], true);
        assert_eq!(config.data["prefixChangeReason"], "config_changed");
        turn.finish();
        forget(&sid);
        fixture.turn.finish();
        forget(&fixture.turn.sid);
    }

    #[tokio::test]
    async fn malformed_tool_input_refuses_for_self_correction_and_respects_recovery_and_truncation() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let defs = json!([
            {"name":"group_work","input_schema":{"type":"object"}},
            {"name":"group_route","input_schema":{"type":"object"}}
        ]);

        // 1) Properly framed tool_use with malformed_input_error drains to Done and populates refused (not fatal err).
        let mut acc = Response::default();
        let bad_tc = json!({
            "id": "call_bad_1",
            "name": "group_work",
            "input": Value::Null,
            "malformed_input_error": "parse error at byte 1042: unexpected ']'"
        });
        assert!(acc.ingest(&turn, &defs, false, GatewayEvent::ToolCall { json: bad_tc.to_string() }).unwrap().is_none());
        let out = acc
            .ingest(
                &turn,
                &defs,
                false,
                GatewayEvent::Done {
                    code: 0,
                    error: String::new(),
                    stop_reason: "tool_use".into(),
                    input_tokens: 10,
                    output_tokens: 20,
                    usage: Value::Null,
                },
            )
            .unwrap()
            .expect("Done should yield Output");
        assert!(out.calls.is_empty());
        assert_eq!(out.refused.len(), 1);
        assert!(out.refused[0]["input"].is_null(), "persisted input must stay null");
        assert!(out.refused[0]["preflightError"].as_str().unwrap().contains("工具参数 JSON 语法错误"));

        // 2) Truncation (max_tokens) still wins over malformed_input_error even in single-chat.
        let single_sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?1,'single',1,1)",
                [&single_sid],
            )
            .unwrap();
        let single_turn = Turn::begin(&core, &single_sid, json!({"mode":"ordinary"})).unwrap();
        let mut acc2 = Response::default();
        assert!(acc2.ingest(&single_turn, &defs, false, GatewayEvent::ToolCall { json: bad_tc.to_string() }).unwrap().is_none());
        let trunc_err = acc2
            .ingest(
                &single_turn,
                &defs,
                false,
                GatewayEvent::Done {
                    code: 0,
                    error: String::new(),
                    stop_reason: "max_tokens".into(),
                    input_tokens: 10,
                    output_tokens: 99,
                    usage: Value::Null,
                },
            )
            .err()
            .expect("expected truncation error");
        assert!(trunc_err.message.contains("长度限制"), "got: {}", trunc_err.message);
        // Mixed single-chat batch [valid_call, malformed_call] tracks pre-announced count accurately.
        let mut acc3 = Response::default();
        let ok_tc = json!({"id":"call_ok_1","name":"group_work","input":{"action":"list"}});
        assert!(acc3.ingest(&single_turn, &defs, false, GatewayEvent::ToolCall { json: ok_tc.to_string() }).unwrap().is_none());
        assert_eq!(acc3.announced_single, 1);
        assert!(acc3.ingest(&single_turn, &defs, false, GatewayEvent::ToolCall { json: bad_tc.to_string() }).unwrap().is_none());
        assert_eq!(acc3.announced_single, 1, "malformed call must not increment announced_single");
        let out3 = acc3
            .ingest(&single_turn, &defs, false, GatewayEvent::Done {
                code: 0, error: String::new(), stop_reason: "tool_use".into(),
                input_tokens: 10, output_tokens: 20, usage: Value::Null,
            })
            .unwrap()
            .expect("Done should yield Output");
        assert_eq!(out3.refused.len(), 2);
        single_turn.finish();

        // 3) Recovery sentinel: repeated malformed calls with DIFFERENT error positions still trip closing on 2nd and BLOCKED on 3rd.
        let mut attempt = Attempt::new(None);
        let mk_bad = |id: &str, col: usize| {
            vec![json!({
                "id": id,
                "name": "group_work",
                "input": Value::Null,
                "malformed_input_error": format!("parse error at byte {col}"),
                "preflightError": format!("工具参数 JSON 语法错误。（byte {col}）")
            })]
        };
        attempt.refuse_batch(&turn, &cfg, &Reply::default(), &mk_bad("c1", 10), &defs).unwrap();
        assert!(!attempt.recovery.closing);
        attempt.refuse_batch(&turn, &cfg, &Reply::default(), &mk_bad("c2", 99), &defs).unwrap();
        assert!(attempt.recovery.closing, "2nd malformed call must set closing even with different error offset");
        let blocked = attempt.refuse_batch(&turn, &cfg, &Reply::default(), &mk_bad("c3", 200), &defs).unwrap_err();
        assert_eq!(blocked.message, recovery::BLOCKED);
        turn.finish();
    }

    #[tokio::test]
    async fn parallel_continue_works_and_held_ungranted_tool_refusal_message() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        for member in ["C", "D"] {
            db(&core)
                .unwrap()
                .execute(
                    "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'general',1)",
                    params![member, &sid],
                )
                .unwrap();
        }
        let cfg_a = Config::load(&core, &sid, Some("A")).unwrap();
        let b_name = cfg_a.members.iter().find(|m| m.id == "B").unwrap().name.clone();
        let id_c = "C".to_owned();
        let id_d = "D".to_owned();

        // Owner publishes W1 & W2; B claims W1, C claims W2; then old request grants end.
        let mut owner1 = work_turn(&core, &sid, "A");
        owner1.lease["mode"] = json!("owner");
        owner1.lease["stepId"] = json!("owner-s1");
        let pub_res = work_call(
            &owner1,
            "pub",
            json!({"action":"publish","tasks":[{"title":"t1"},{"title":"t2"}]}),
        )
        .unwrap();
        let w1 = pub_res[0]["id"].as_str().unwrap().to_owned();
        let w2 = pub_res[1]["id"].as_str().unwrap().to_owned();
        let mut tb = work_turn(&core, &sid, "B");
        tb.lease["stepId"] = json!("b-s1");
        let mut tc = work_turn(&core, &sid, &id_c);
        tc.lease["stepId"] = json!("c-s1");
        work_call(&tb, "cb", json!({"action":"claim","id":w1})).unwrap();
        work_call(&tc, "cc", json!({"action":"claim","id":w2})).unwrap();
        work::abort(&tb, "step_ended").unwrap();
        work::abort(&tc, "step_ended").unwrap();
        tb.finish();
        tc.finish();
        owner1.finish();

        // Next turn: owner sees snapshot and routes B, C (continueWorks=[w1,w2]) + D (new work).
        let owner2 = work_turn(&core, &sid, "A");
        let _ = work::snapshot_for_turn(&owner2).unwrap();
        let ok = control(
            &json!({"input":{"pass":false,"message":"并行续跑","members":[&b_name,"C","D"],"continueWorks":[&w1,&w2]}}),
            true,
            &cfg_a.members,
            "A",
            &owner2,
        )
        .expect("parallel continueWorks should succeed");
        assert_eq!(ok.continuations.len(), 2);
        assert_eq!(ok.routes, vec!["B".to_owned(), id_c.clone(), id_d.clone()]);

        // Validation guards: both continueWork & continueWorks, empty array, duplicate ID.
        assert!(control(
            &json!({"input":{"pass":false,"message":"x","members":[&b_name],"continueWork":&w1,"continueWorks":[&w2]}}),
            true, &cfg_a.members, "A", &owner2
        ).is_err());
        assert!(control(
            &json!({"input":{"pass":false,"message":"x","members":[&b_name],"continueWorks":[]}}),
            true, &cfg_a.members, "A", &owner2
        ).is_err());
        assert!(control(
            &json!({"input":{"pass":false,"message":"x","members":[&b_name],"continueWorks":[&w1,&w1]}}),
            true, &cfg_a.members, "A", &owner2
        ).is_err());
        owner2.finish();

        // Member B (whose template includes run_command) without current-turn work grant calling run_command receives clear refusal naming w1.
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] = json!(["read_file", "run_command", "edit_file"]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        let tb2 = work_turn(&core, &sid, "B");
        let cfg_b = Config::load(&core, &sid, Some("B")).unwrap();
        let mut attempt = Attempt::new(None);
        let idle_defs = json!([{"name":"read_file"},{"name":"group_react"},{"name":"group_work"}]);
        attempt
            .refuse_batch(
                &tb2,
                &cfg_b,
                &Reply::default(),
                &[json!({"id":"rc1","name":"run_command","input":{"command":"echo hi"}})],
                &idle_defs,
            )
            .unwrap();
        let last_msg = attempt.messages.last().unwrap().to_string();
        assert!(last_msg.contains(&w1), "refusal should name held active work {w1}: {last_msg}");
        assert!(last_msg.contains("continueWork"), "refusal should explain continuation: {last_msg}");
        assert!(last_msg.contains("你名下有进行中工作"), "member refusal keeps original wording: {last_msg}");
        assert!(last_msg.contains("请用 group_react 说明进展并请群主用 continueWork/continueWorks 续签授权"), "member refusal keeps original owner handoff guidance: {last_msg}");
        assert!(!last_msg.contains("group_route"), "member refusal must not use owner self-renewal route: {last_msg}");
        assert!(!last_msg.contains("members 传空数组 []"), "member refusal must not use owner self-renewal route: {last_msg}");
        // A tool NOT in the member's template (e.g. web_search) still gets the generic unavailable refusal.
        let mut attempt2 = Attempt::new(None);
        attempt2
            .refuse_batch(
                &tb2,
                &cfg_b,
                &Reply::default(),
                &[json!({"id":"ws1","name":"web_search","input":{"query":"hi"}})],
                &idle_defs,
            )
            .unwrap();
        let last_msg2 = attempt2.messages.last().unwrap().to_string();
        assert!(!last_msg2.contains(&w1), "non-template tool must not claim work continuation: {last_msg2}");
        tb2.finish();
    }

    #[tokio::test]
    async fn owner_held_ungranted_tool_refusal_and_step_notices_hint() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut settings = store::load_config(&core).unwrap();
        settings["agent_types"]["general"]["tools"] =
            json!(["read_file", "run_command", "edit_file", "group_external_read", "group_workspace_status"]);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;

        let mut publisher = work_turn(&core, &sid, "A");
        publisher.lease["mode"] = json!("owner");
        publisher.lease["stepId"] = json!("owner-s1");
        assert!(work::step_notices(&publisher).unwrap().is_empty());
        let job = work_call(&publisher, "pub", publish_input("统筹任务")).unwrap();
        let wid = job[0]["id"].as_str().unwrap().to_owned();
        publisher.finish();

        let mut runner = work_turn(&core, &sid, "A");
        runner.lease["mode"] = json!("owner");
        runner.lease["stepId"] = json!("owner-s2");
        work_call(&runner, "claim", json!({"action":"claim","id":&wid})).unwrap();
        work::abort(&runner, "step_ended").unwrap();
        runner.finish();

        // Next owner wake without continueWorks: held work exists but no grant this step.
        let mut owner = work_turn(&core, &sid, "A");
        owner.lease["mode"] = json!("owner");
        owner.lease["stepId"] = json!("owner-s3");
        let notices = work::step_notices(&owner).unwrap();
        let tail = notices
            .iter()
            .find(|n| n.contains(&wid))
            .expect("owner tail notice should name held active work");
        assert!(tail.contains("本轮尚未续签执行授权"), "{tail}");
        assert!(tail.contains("group_route"), "{tail}");
        assert!(tail.contains("members 传空数组 []"), "{tail}");
        assert!(tail.contains("continueWork"), "{tail}");
        assert!(tail.contains("continueWorks"), "{tail}");

        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let idle_defs = json!([{"name":"read_file"},{"name":"group_route"},{"name":"group_work"}]);
        let mut attempt = Attempt::new(None);
        attempt
            .refuse_batch(
                &owner,
                &cfg,
                &Reply::default(),
                &[json!({"id":"rc1","name":"run_command","input":{"command":"echo hi"}})],
                &idle_defs,
            )
            .unwrap();
        let refusal = attempt.messages.last().unwrap().to_string();
        assert!(refusal.contains(&wid), "{refusal}");
        assert!(refusal.contains("你作为群主"), "{refusal}");
        assert!(refusal.contains("group_route"), "{refusal}");
        assert!(refusal.contains("members 传空数组 []"), "{refusal}");
        assert!(refusal.contains("continueWork"), "{refusal}");
        assert!(refusal.contains("continueWorks"), "{refusal}");
        assert!(!refusal.contains("请群主"), "owner refusal must not tell the owner to ask the owner: {refusal}");
        // Non-template tools keep the generic refusal and do not blame held work.
        let mut attempt2 = Attempt::new(None);
        attempt2
            .refuse_batch(
                &owner,
                &cfg,
                &Reply::default(),
                &[json!({"id":"ws1","name":"web_search","input":{"query":"hi"}})],
                &idle_defs,
            )
            .unwrap();
        let generic = attempt2.messages.last().unwrap().to_string();
        assert!(!generic.contains(&wid), "{generic}");
        assert!(!generic.contains("group_route"), "{generic}");

        // Completing the work removes the tail notice on the next wake.
        work_call(&owner, "done", json!({"action":"complete","id":&wid})).unwrap();
        assert!(work::step_notices(&owner).unwrap().is_empty());
        owner.finish();
    }
}
