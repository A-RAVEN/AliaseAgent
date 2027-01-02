#include "model_gateway.h"
#include "logger.h"
#include "crash_handler.h"
#include <curl/curl.h>
#include <nlohmann/json.hpp>
#include <string>
#include <vector>
#include <array>
#include <cctype>
#include <cstdio>
#include <sstream>
#include <cstring>
#include <atomic>
#include <chrono>
#include <thread>
#include <mutex>
#include <deque>
#include <map>

using json = nlohmann::json;

// Bound a serialized request or the data retained to assemble an SSE block.
// Bytes already consumed by the synchronous receiver cost no parser space.
static constexpr size_t gateway_buffer_bytes = 48 * 1024 * 1024;

// ---------------------------------------------------------------------------
// API 报错原因（fix-silent-truncation 8.6）
// ---------------------------------------------------------------------------

static std::string provider_error_message(const json& error) {
  if (!error.is_object()) return {};
  const auto message = error.find("message");
  const std::string detail = message != error.end() && message->is_string()
      ? message->get<std::string>() : "";
  if (error.value("code", json()) == "context_length_exceeded" ||
      error.value("type", json()) == "context_length_exceeded") {
    return detail.empty() ? "context_length_exceeded" : "context_length_exceeded: " + detail;
  }
  return detail;
}

static bool provider_context_error(std::string reason) {
  const auto start = reason.find_first_not_of(" \t\r\n");
  if (start == std::string::npos) return false;
  reason.erase(0, start);
  for (char& c : reason) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
  for (const char* prefix : {
      "context_length_exceeded", "prompt_too_long", "prompt is too long",
      "the prompt is too long", "your prompt is too long", "context window exceeded",
      "maximum context length is ", "the maximum context length is ",
      "this model's maximum context length is ", "输入上下文长度超", "输入上下文超", "上下文长度超限"}) {
    if (reason.rfind(prefix, 0) == 0) return true;
  }
  for (const char* subject : {"input", "prompt", "request"}) {
    for (const char* suffix : {" exceeds ", " length exceeds "}) {
      const std::string prefix = std::string(subject) + suffix;
      if (reason.rfind(prefix, 0) != 0) continue;
      auto rest = reason.substr(prefix.size());
      if (rest.rfind("the ", 0) == 0) rest.erase(0, 4);
      if (rest.rfind("maximum ", 0) == 0) rest.erase(0, 8);
      if (rest.rfind("context length", 0) == 0 || rest.rfind("context window", 0) == 0)
        return true;
    }
  }
  return false;
}

// Private transport may return only fixed diagnostics. Never echo provider
// field names, model input, request IDs, or an excerpt from the response.
static const char* private_request_diagnostic(const std::string& body) {
  const auto parsed = json::parse(body, nullptr, false);
  if (!parsed.is_object()) return "unknown: 未提供可识别的拒绝原因";
  const auto nested = parsed.find("error");
  const auto& error = nested != parsed.end() && nested->is_object() ? *nested : parsed;
  const auto field = [&](const char* key) {
    const auto it = error.find(key);
    if (it == error.end() || !it->is_string()) return std::string();
    auto value = it->get<std::string>();
    for (char& c : value) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return value;
  };
  const auto code = field("code");
  const auto type = field("type");
  const auto param = field("param");
  const auto message = field("message");
  const auto matches = [&](const char* key) { return code == key || type == key; };
  const auto has = [&](const char* part) { return message.find(part) != std::string::npos; };
  if (matches("invalid_tool_call_id") || matches("tool_result_mismatch") ||
      (has("tool_result") && has("tool_use") &&
       (has("without") || has("missing") || has("unexpected") || has("not found"))) ||
      (has("tool_call_id") && (has("must be followed") || has("did not have response"))))
    return "tool_pair: 请检查工具调用与结果是否一一对应";
  if (matches("invalid_image") || matches("invalid_image_url") || matches("unsupported_image") ||
      matches("invalid_video") || matches("unsupported_media_type") ||
      has("image is not supported") || has("does not support image") ||
      has("image blocks are not allowed") || has("invalid image data") || has("invalid video data"))
    return "media: 请核对媒体格式和模型输入能力";
  if (matches("invalid_messages") || matches("invalid_message") || param == "messages" ||
      param.rfind("messages[", 0) == 0 || param.rfind("messages.", 0) == 0 ||
      message.rfind("messages.", 0) == 0 || message.rfind("messages[", 0) == 0)
    return "messages: 请核对消息角色和内容块顺序";
  if (matches("invalid_parameter") || matches("unsupported_parameter") ||
      matches("missing_required_parameter") || matches("invalid_tool_schema") ||
      param == "tools" || param == "max_tokens" || param == "temperature" ||
      param.rfind("tools[", 0) == 0 || message.rfind("tools.", 0) == 0)
    return "parameter: 请核对模型参数和工具定义";
  return "unknown: 未提供可识别的拒绝原因";
}

// Fixed diagnostics for common upstream HTTP statuses under private_transport.
// Never echoes arbitrary upstream response bodies, unknown fields, or secrets.
static const char* private_http_status_diagnostic(long http_code) {
  if (http_code == 401) return "provider_auth_failed: API key invalid or unauthorized";
  if (http_code == 402) return "provider_billing_exhausted: Provider account balance or quota exhausted";
  if (http_code == 403) return "provider_permission_denied: Provider rejected access or model permission";
  if (http_code == 429) return "provider_rate_limited: Provider rate limit or quota exceeded";
  if (http_code >= 500 && http_code <= 599) return "provider_upstream_error: Provider upstream service error";
  return nullptr;
}

// Fixed diagnostics for SSE/JSON provider error objects under private_transport.
// Preserves context_length_exceeded priority and inspects error.type/error.code
// (plus narrow safe keywords in error.message) without echoing raw text.
static const char* private_sse_error_diagnostic(const json& error,
                                                const char* fallback = "Gateway provider error") {
  const std::string raw_msg = provider_error_message(error);
  if (provider_context_error(raw_msg)) return "context_length_exceeded:";
  if (!error.is_object()) return fallback;
  const auto field = [&](const char* key) {
    const auto it = error.find(key);
    if (it == error.end() || !it->is_string()) return std::string();
    auto value = it->get<std::string>();
    for (char& c : value) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return value;
  };
  const auto type = field("type");
  const auto code = field("code");
  const auto message = field("message");
  const auto match_tc = [&](const char* token) {
    return type == token || code == token ||
        type.find(token) != std::string::npos || code.find(token) != std::string::npos;
  };
  const auto has_msg = [&](const char* token) {
    return message.find(token) != std::string::npos;
  };

  if (match_tc("authentication_error") || match_tc("invalid_api_key") || match_tc("unauthorized"))
    return "provider_auth_failed: API key invalid or unauthorized";
  if (match_tc("insufficient_balance") || match_tc("billing") || match_tc("payment") ||
      match_tc("insufficient_quota") || match_tc("quota_exceeded") || match_tc("quota"))
    return "provider_billing_exhausted: Provider account balance or quota exhausted";
  if (match_tc("permission_error") || match_tc("permission_denied") || match_tc("forbidden"))
    return "provider_permission_denied: Provider rejected access or model permission";
  if (match_tc("rate_limit_error") || match_tc("rate_limit") || match_tc("too_many_requests"))
    return "provider_rate_limited: Provider rate limit or quota exceeded";
  if (match_tc("overloaded_error") || match_tc("overloaded") || match_tc("server_error") ||
      match_tc("api_error") || match_tc("service_unavailable") || match_tc("internal_error"))
    return "provider_upstream_error: Provider upstream service error";

  if (has_msg("insufficient balance") || has_msg("insufficient_balance") ||
      has_msg("credit balance is too low") || has_msg("payment required") ||
      has_msg("billing"))
    return "provider_billing_exhausted: Provider account balance or quota exhausted";
  if (has_msg("rate limit") || has_msg("too many requests"))
    return "provider_rate_limited: Provider rate limit or quota exceeded";
  if (has_msg("overloaded"))
    return "provider_upstream_error: Provider upstream service error";

  return fallback;
}

std::string describe_api_error_reason(const std::string& raw_body) {
  if (raw_body.empty()) return std::string();
  bool parsed_as_json = false;
  try {
    const auto j = json::parse(raw_body);
    parsed_as_json = true;
    if (j.is_object()) {
      if (j.contains("error") && j["error"].is_object()) {
        const auto detail = provider_error_message(j["error"]);
        if (!detail.empty()) return detail;
      }
      if (j.contains("error") && j["error"].is_string()) {
        return j["error"].get<std::string>();
      }
      if (j.contains("message") && j["message"].is_string()) {
        return j["message"].get<std::string>();
      }
    }
  } catch (...) {
    // 不是 JSON：走下面的"原样带一段"
  }
  // 能解析成 JSON 但结构里没有原因 ⇒ **返回空**：那种正文（例如 `{"error":{}}`）
  // 当成"原因"带出去只会让人误以为服务端说了什么。由调用方写成"没有更多信息"。
  if (parsed_as_json) return std::string();
  // 不是 JSON：把正文前面一段原样带出去（去掉换行，免得把日志与界面撑成多行）。
  // 上限 2048 字节，与原来写日志时的取法一致。
  std::string preview = raw_body.size() > 2048 ? raw_body.substr(0, 2048) + "..." : raw_body;
  std::string flat;
  flat.reserve(preview.size());
  for (char c : preview) {
    if (c == '\n' || c == '\r' || c == '\t') {
      if (!flat.empty() && flat.back() != ' ') flat += ' ';
    } else {
      flat += c;
    }
  }
  while (!flat.empty() && flat.back() == ' ') flat.pop_back();
  return flat;
}

// ---------------------------------------------------------------------------
// FFI ring buffer — records recent C→caller callback invocations
// ---------------------------------------------------------------------------

enum class FfiEventType { CHUNK, TOOL_CALL, THINKING, DONE };

struct FfiEvent {
  FfiEventType type;
  size_t payload_size;
  uint64_t timestamp_ms;
};

struct FfiRingBuffer {
  static constexpr size_t CAPACITY = 256;
  std::array<FfiEvent, CAPACITY> events{};
  std::atomic<size_t> write_idx{0};
  std::atomic_flag spinlock = ATOMIC_FLAG_INIT;

  void push(FfiEventType type, size_t payload_size) {
    // Spinlock — lightweight, no contention (callbacks are synchronous)
    while (spinlock.test_and_set(std::memory_order_acquire)) {}
    uint64_t ts = std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::steady_clock::now().time_since_epoch()).count();
    size_t idx = write_idx.fetch_add(1, std::memory_order_relaxed) % CAPACITY;
    events[idx] = {type, payload_size, ts};
    spinlock.clear(std::memory_order_release);
  }
};

// ---------------------------------------------------------------------------
// PendingThinking — per-block delta accumulation (single writer: curl thread)
// ---------------------------------------------------------------------------

struct PendingThinking {
  std::string thinking;
  std::string signature;
};

struct PendingTool {
  json header;
  std::string partial;
  size_t header_bytes;
};

// ---------------------------------------------------------------------------
// Internal state
// ---------------------------------------------------------------------------

struct ModelGateway::Impl {
  CURL* curl = nullptr;
  struct curl_slist* headers = nullptr;
  long timeout_secs = 120;
  std::chrono::steady_clock::time_point last_progress;
  curl_off_t last_download = 0;
  curl_off_t last_upload = 0;
  bool timed_out = false;
  std::string user_id;

  // FFI ring buffer (always on, independent of log level)
  FfiRingBuffer ffi_ring;

  // ---- Request serialization (D1) ----------------------------------------
  // At most one active request: execute() holds this mutex across the whole
  // request lifecycle (spawn + join). Concurrent send_message calls from
  // multiple workers serialize on it, and the same CURL handle is
  // never used by more than one thread at any given time (libcurl requirement:
  // curl.se/libcurl/c/threadsafe.html — "You must never use a single handle
  // from more than one thread at any given time").
  std::mutex request_mutex;

  // ---- Cancellation (D7 / D8) ----------------------------------------------
  // cancel_flag: generic "abort whatever is currently running" (observed by the
  // curl thread's XFERINFO callback; reset by every execute()).
  // cancel_request_id: request-id TARGETED cancel — set by cancel_request(id);
  // NOT reset by execute(), so a cancel that lands in the enqueue→start window
  // still aborts the SPECIFIC request (closes the global-flag reset race).
  std::atomic<bool> cancel_flag{false};
  std::atomic<int> cancel_request_id{0};

  bool cancelled() const {
    return cancel_flag.load(std::memory_order_relaxed) ||
        (request_id != 0 && cancel_request_id.load(std::memory_order_relaxed) == request_id);
  }

  // ---- Callback string lifetime (D3) --------------------------------------
  // Incremental event texts are stored in a deque of strings; the curl thread
  // hands out pointers to element addresses (std::deque::emplace_back does not
  // invalidate existing references). Consumers copy callback text before
  // returning. Reclaim the storage only after the curl thread has joined.
  std::mutex pending_mutex;
  std::deque<std::string> pending_strings;

  // ---- Active callbacks (set at execute() start, curl-thread read) --------
  ModelGateway::StreamCallback on_chunk;
  ModelGateway::StreamCallback on_tool_call;
  ModelGateway::StreamCallback on_thinking;
  ModelGateway::DoneCallback on_done;
  ModelGateway::BodyWriter writer;
  ModelGateway::StreamCallback on_upload;
  const char* upload_body = nullptr;
  bool private_transport = false;
  json usage = json::object();
  size_t retained_bytes = 0;
  size_t sse_data_fields = 0;
  const char* private_stream_error = nullptr;
  bool invalid_tool_input = false;

  bool retain(size_t bytes) {
    if (bytes > gateway_buffer_bytes - retained_bytes) {
      private_stream_error = "gateway SSE buffer exceeded its byte budget";
      return false;
    }
    retained_bytes += bytes;
    return true;
  }

  // ---- SSE parsing state (single writer: curl thread) ---------------------
  std::string line_buf;
  bool done_dispatched = false;
  bool writer_vetoed = false;
  // Raw response body buffer (capped at 64KB, logged on HTTP errors)
  std::string raw_body;
  // Tool use assembly: accumulate input_json_delta partial_json per block index
  std::map<int, PendingTool> pending_tool_uses;
  // Thinking block assembly: accumulate thinking/signature deltas per block index
  std::map<int, PendingThinking> pending_thinking;
  // stop_reason from message_delta, carried into DONE events
  std::string last_stop_reason;
  // Measured usage carried into DONE events (field dialect [UNVERIFIED]:
  // Anthropic-format /v1/messages uses input_tokens/output_tokens; the sidecar
  // parses whichever token-count field the endpoint returns, defaulting to 0).
  int last_input_tokens = 0;
  int last_output_tokens = 0;

  int request_id = 0;
  static std::atomic<int> next_request_id;
};

std::atomic<int> ModelGateway::Impl::next_request_id{1};

// 全局指针 for crash handler access (dump_ffi_ring_buffer).
//
// 每上下文一个网关（change add-context-handles）：这个指针仍然只有一份，因为它
// 服务的是「崩溃时看一眼最近那次请求的回调环形缓冲」这条诊断用途。它是指向网关
// 内部缓冲的裸指针，所以必须配一把独立的锁：`execute` 在锁内登记；网关析构时
// 只在仍指向自己时才清空；崩溃转储在锁内读取。多上下文并发时，最后登记且仍存活
// 的那一只被转储。
static FfiRingBuffer* g_ffi_ring = nullptr;
static std::mutex g_ffi_ring_mutex;

// Forward declarations (defined below write_callback)
static bool http_status_ok(ModelGateway::Impl* impl);
static void trace_gateway_response(ModelGateway::Impl* impl, const char* end);
static std::string gateway_failure(ModelGateway::Impl* impl, const std::string& reason, const char* end);
static void dispatch_done(ModelGateway::Impl* impl, int code,
                          const std::string& err, const std::string& stop_reason);

// ---------------------------------------------------------------------------
// Stable string storage — callbacks receive pointers into pending_strings
// (deque element addresses are stable across emplace_back; strings are written
// once by the curl thread and copied by the receiver during the callback).
// ---------------------------------------------------------------------------

static const char* stable_str(ModelGateway::Impl* impl, std::string&& s) {
  std::lock_guard<std::mutex> lock(impl->pending_mutex);
  impl->pending_strings.emplace_back(std::move(s));
  return impl->pending_strings.back().c_str();
}

static void emit_text(ModelGateway::Impl* impl, const ModelGateway::StreamCallback& callback, std::string text) {
  if (impl->private_transport) callback(text.c_str());
  else if (impl->retain(sizeof(std::string) + text.size())) callback(stable_str(impl, std::move(text)));
}

static void record_usage(ModelGateway::Impl* impl, const json& usage) {
  if (impl->private_transport) {
    // Count the merged snapshot, not every update to the same usage fields.
    const size_t before = impl->usage.dump().size();
    impl->usage.update(usage, true);
    const size_t after = impl->usage.dump().size();
    if (after < before) impl->retained_bytes -= before - after;
    else if (!impl->retain(after - before)) impl->usage = json::object();
  }
  for (const char* field : {"input_tokens", "prompt_tokens"}) {
    const auto value = usage.find(field);
    if (value != usage.end() && value->is_number_integer()) {
      impl->last_input_tokens = value->get<int>();
      break;
    }
  }
  for (const char* field : {"output_tokens", "completion_tokens"}) {
    const auto value = usage.find(field);
    if (value != usage.end() && value->is_number_integer()) {
      impl->last_output_tokens = value->get<int>();
      break;
    }
  }
}

// ---------------------------------------------------------------------------
// CURL write callback — parses SSE lines and invokes callbacks in real-time
// from the curl thread (no buffering): text_delta → on_chunk immediately,
// thinking_delta → on_thinking immediately, tool_use → on_tool_call at
// content_block_stop, done → on_done at message_stop/[DONE]/error.
// ---------------------------------------------------------------------------

static bool process_sse_line(ModelGateway::Impl* impl, std::string line) {
  if (impl->cancelled()) return false;
  if (!line.empty() && line.back() == '\r') line.pop_back();
  if (line.empty()) return true;

  // SSE data line
  if (line.rfind("data:", 0) == 0) {
    // SSE removes one optional space after the field delimiter.
    const size_t content = line.size() > 5 && line[5] == ' ' ? 6 : 5;
    std::string data = line.substr(content);
    if (data.empty()) return true;
    ++impl->sse_data_fields;

    // [DONE] is an OpenAI-format marker, NOT part of the Anthropic wire format
    // (which terminates with message_stop — platform.claude.com/docs/en/build-with-claude/streaming).
    // Kept as a compatibility redundancy for proxies that inject it.
    if (data == "[DONE]") {
      LOG_TRACE("SSE: [DONE] marker (OpenAI-format redundancy)");
      // Single-done guard: message_stop and [DONE] may both appear in a
      // successful stream (recorded in the DeepSeek endpoint fixture) —
      // on_done must fire exactly once. HTTP-error responses additionally
      // suppress stream done: the error branch reports unconditionally.
      if (!impl->done_dispatched && http_status_ok(impl)) {
        impl->done_dispatched = true;
        if (impl->private_transport) trace_gateway_response(impl, "done_marker");
        dispatch_done(impl, 0, "", impl->last_stop_reason);
      }
      return true;
    }

    try {
      auto ev = json::parse(data);
      std::string type = ev.value("type", "");

      if (type == "content_block_delta") {
        if (ev.contains("delta")) {
          auto& delta = ev["delta"];
          std::string delta_type = delta.value("type", "");
          if (delta_type == "text_delta") {
            std::string text = delta.value("text", "");
            // These two fields cross the C ABI as raw NUL-terminated
            // strings. A JSON-escaped NUL must never become a valid prefix.
            if (text.find('\0') != std::string::npos) {
              impl->private_stream_error = "gateway text delta contains NUL";
              return false;
            }
            if (!impl->private_transport) LOG_TRACE("SSE: content_block_delta text=\"" + text + "\"");
            // Real-time delivery (D5): text streams while curl is active
            if (impl->on_chunk) {
              impl->ffi_ring.push(FfiEventType::CHUNK, text.size());
              emit_text(impl, impl->on_chunk, std::move(text));
            }
          } else if (delta_type == "input_json_delta") {
            int idx = ev.value("index", -1);
            std::string pj = delta.value("partial_json", "");
            auto it = impl->pending_tool_uses.find(idx);
            if (it == impl->pending_tool_uses.end()) {
              impl->invalid_tool_input = true;
              return true;
            }
            if (!impl->retain(pj.size())) return false;
            it->second.partial += pj;
            if (!impl->private_transport) LOG_TRACE("SSE: input_json_delta index=" + std::to_string(idx) + " partial=" + pj);
          } else if (delta_type == "thinking_delta") {
            int idx = ev.value("index", -1);
            std::string thinking = delta.value("thinking", "");
            auto [it, inserted] = impl->pending_thinking.try_emplace(idx);
            if (!impl->retain(thinking.size() + (inserted ? sizeof(PendingThinking) : 0))) return false;
            it->second.thinking += thinking;
            LOG_TRACE("SSE: thinking_delta index=" + std::to_string(idx) + " len=" + std::to_string(thinking.size()));
            // Real-time delivery (D4): incremental event
            // wire: content_block_delta {index, delta:{type:"thinking_delta", thinking:...}}
            // → sidecar-composed callback payload (internal format only):
            //   {"type":"thinking_delta","index":N,"delta":"<partial>"}
            if (impl->on_thinking) {
              json evt;
              evt["type"] = "thinking_delta";
              evt["index"] = idx;
              evt["delta"] = thinking;
              std::string payload = evt.dump();
              impl->ffi_ring.push(FfiEventType::THINKING, payload.size());
              emit_text(impl, impl->on_thinking, std::move(payload));
            }
          } else if (delta_type == "signature_delta") {
            int idx = ev.value("index", -1);
            std::string sig = delta.value("signature", "");
            auto [it, inserted] = impl->pending_thinking.try_emplace(idx);
            if (!impl->retain(sig.size() + (inserted ? sizeof(PendingThinking) : 0))) return false;
            it->second.signature += sig;
            LOG_TRACE("SSE: signature_delta index=" + std::to_string(idx) + " len=" + std::to_string(sig.size()));
          }
        }
      }
      else if (type == "content_block_start") {
        if (ev.contains("content_block")) {
          auto& cb = ev["content_block"];
          if (cb.value("type", "") == "tool_use") {
            int idx = ev.value("index", -1);
            const size_t header_bytes = cb.dump().size() + sizeof(PendingTool);
            if (impl->pending_tool_uses.count(idx)) {
              impl->private_stream_error = "duplicate gateway tool block";
              return false;
            }
            if (!impl->retain(header_bytes)) return false;
            if (!impl->private_transport) LOG_TRACE("SSE: content_block_start tool_use index=" + std::to_string(idx) + " name=" + cb.value("name", ""));
            impl->pending_tool_uses.emplace(idx, PendingTool{std::move(cb), {}, header_bytes});
          } else if (cb.value("type", "") == "thinking") {
            int idx = ev.value("index", -1);
            if (impl->pending_thinking.try_emplace(idx).second &&
                !impl->retain(sizeof(PendingThinking))) return false;
            LOG_TRACE("SSE: content_block_start thinking index=" + std::to_string(idx));
          } else {
            if (!impl->private_transport) LOG_TRACE("SSE: content_block_start type=" + cb.value("type", ""));
          }
        }
      }
      else if (type == "message_stop") {
        LOG_TRACE("SSE: message_stop");
        // Single-done guard (same as [DONE]): exactly one on_done per request
        if (!impl->done_dispatched && http_status_ok(impl)) {
          impl->done_dispatched = true;
          if (impl->private_transport) trace_gateway_response(impl, "message_stop");
          dispatch_done(impl, 0, "", impl->last_stop_reason);
        }
      }
      else if (type == "error") {
        const auto err_obj = ev.value("error", json::object());
        std::string msg = provider_error_message(err_obj);
        if (msg.empty()) msg = "Unknown API error";
        if (impl->private_transport) {
          if (!http_status_ok(impl)) return true; // Preserve HTTP error classification.
          msg = gateway_failure(impl, private_sse_error_diagnostic(err_obj), "sse_error");
        } else LOG_ERR("SSE: error \"" + msg + "\"");
        // API-level error (HTTP 200 with error event): unconditional error done
        if (!impl->done_dispatched) {
          impl->done_dispatched = true;
          dispatch_done(impl, -1, msg, impl->last_stop_reason);
        }
      }
      else if (type == "message_start") {
        LOG_TRACE("SSE: message_start");
        // Usage may ride on message_start (input_tokens). Defensive parse —
        // read whichever token-count field the endpoint returns ([UNVERIFIED]).
        // The start event normally carries only input_tokens; output_tokens
        // typically arrives on message_delta.
        if (ev.contains("message") && ev["message"].is_object() &&
            ev["message"].contains("usage") &&
            ev["message"]["usage"].is_object()) {
          record_usage(impl, ev["message"]["usage"]);
        }
      }
      else if (type == "content_block_stop") {
        int idx = ev.value("index", -1);
        LOG_TRACE("SSE: content_block_stop index=" + std::to_string(idx));
        // Thinking block final (accumulated from deltas — the wire stop
        // event carries only {type,index}, no content_block object)
        auto th_it = impl->pending_thinking.find(idx);
        if (th_it != impl->pending_thinking.end()) {
          impl->retained_bytes -= sizeof(PendingThinking) + th_it->second.thinking.size() +
              th_it->second.signature.size();
          json thinking;
          thinking["type"] = "thinking";
          thinking["index"] = idx;
          thinking["thinking"] = std::move(th_it->second.thinking);
          thinking["signature"] = std::move(th_it->second.signature);
          std::string thinking_json_str = thinking.dump();
          LOG_TRACE("SSE: thinking final len=" + std::to_string(thinking_json_str.size()));
          if (impl->on_thinking) {
            impl->ffi_ring.push(FfiEventType::THINKING, thinking_json_str.size());
            emit_text(impl, impl->on_thinking, std::move(thinking_json_str));
          }
          impl->pending_thinking.erase(th_it);
        }
        // Tool use final (block-complete delivery — never incremental)
        auto it = impl->pending_tool_uses.find(idx);
        if (it != impl->pending_tool_uses.end()) {
          PendingTool block = std::move(it->second);
          impl->pending_tool_uses.erase(it);
          impl->retained_bytes -= block.header_bytes + block.partial.size();
          json tool = std::move(block.header);
          if (!block.partial.empty()) {
            try {
              tool["input"] = json::parse(block.partial);
            } catch (const json::parse_error& e) {
              // Preserve a later usage/stop_reason (e.g. max_tokens) and never
              // substitute an empty object as valid input. If the tool block has
              // valid framing (non-empty id & name), emit a structured malformed
              // tool marker so the host can reject the batch and let the model
              // self-correct in-step instead of aborting the whole chain.
              const bool valid_header =
                  tool.contains("id") && tool["id"].is_string() && !tool["id"].get_ref<const std::string&>().empty() &&
                  tool.contains("name") && tool["name"].is_string() && !tool["name"].get_ref<const std::string&>().empty();
              if (!valid_header) {
                impl->invalid_tool_input = true;
                if (!impl->private_transport) LOG_ERR("SSE: invalid tool input (broken header): " + std::string(e.what()));
                return true;
              }
              std::string brief;
              const char* raw_err = e.what();
              for (const unsigned char* p = reinterpret_cast<const unsigned char*>(raw_err);
                   *p != '\0' && brief.size() < 200; ++p) {
                brief.push_back((*p >= 0x20 && *p <= 0x7E) ? static_cast<char>(*p) : '?');
              }
              tool["input"] = nullptr;
              tool["malformed_input_error"] = brief;
              if (!impl->private_transport) LOG_ERR("SSE: malformed tool input (soft): " + brief);
            }
          }
          std::string tool_json = tool.dump(-1, ' ', false, json::error_handler_t::replace);
          if (!impl->private_transport) LOG_TRACE("SSE: tool_use final " + tool_json);
          if (impl->on_tool_call) {
            impl->ffi_ring.push(FfiEventType::TOOL_CALL, tool_json.size());
            emit_text(impl, impl->on_tool_call, std::move(tool_json));
          }
        }
      }
      else if (type == "message_delta") {
        // Retain reported usage even if the stop reason is invalid.
        if (ev.contains("usage") && ev["usage"].is_object()) {
          record_usage(impl, ev["usage"]);
        }
        if (ev.contains("delta") && ev["delta"].is_object()) {
          const auto stop = ev["delta"].find("stop_reason");
          if (stop != ev["delta"].end() && stop->is_string()) {
            const auto& reason = stop->get_ref<const std::string&>();
            if (reason.find('\0') != std::string::npos) {
              impl->last_stop_reason.clear();
              impl->private_stream_error = "gateway stop reason contains NUL";
              return false;
            }
            impl->last_stop_reason = reason;
          }
        }
        if (!impl->private_transport) LOG_TRACE("SSE: message_delta stop_reason=" + impl->last_stop_reason);
      }
      else if (type == "ping") {
        // Ignore
      }
      else {
        if (impl->private_transport) LOG_WARN("SSE: unrecognized event type");
        else LOG_WARN("SSE: unrecognized event type=\"" + type + "\" raw=" + data.substr(0, 200));
      }
    } catch (const json::exception& e) {
      if (impl->private_transport) {
        impl->private_stream_error = "invalid gateway SSE event";
        return false;
      }
      else LOG_ERR("SSE: JSON parse failed — " + std::string(e.what()) + " raw=" + data.substr(0, 512));
    }
  }
  return impl->private_stream_error == nullptr;
}

static size_t write_callback(char* ptr, size_t size, size_t nmemb, void* userdata) {
  auto* impl = static_cast<ModelGateway::Impl*>(userdata);
  size_t total = size * nmemb;

  if (impl->writer && !impl->writer(1, ptr, total)) {
    impl->writer_vetoed = true;
    // Per libcurl CURLOPT_WRITEFUNCTION contract, returning any value != total
    // aborts the transfer (including when total == 0, where returning 0 would continue).
    return total == 0 ? 1 : 0;
  }

  // Append to raw_body buffer (capped at 64KB) for error logging
  if (impl->raw_body.size() < 64 * 1024) {
    size_t remaining = 64 * 1024 - impl->raw_body.size();
    size_t to_append = total < remaining ? total : remaining;
    impl->raw_body.append(ptr, to_append);
  }
  if (impl->private_transport && !http_status_ok(impl)) return total;

  for (size_t i = 0; i < total; ++i) {
    // Post-done guard (9.4): once the stream's done has been dispatched
    // (message_stop/[DONE]/error), stop processing further bytes. A
    // wire-format-violating server sending content_block_delta after
    // message_stop would otherwise invoke callbacks after the terminal event.
    if (impl->done_dispatched) break;
    char c = ptr[i];
    if (c == '\n') {
      std::string line;
      line.swap(impl->line_buf);
      if (!process_sse_line(impl, std::move(line))) return 0;
    } else {
      if (impl->line_buf.size() >= gateway_buffer_bytes - impl->retained_bytes) {
        impl->private_stream_error = "gateway SSE buffer exceeded its byte budget";
        return 0;
      }
      impl->line_buf += c;
    }
  }
  // Synchronous callbacks can wait for the local reader. Start the next
  // network-idle interval only when the receiver is ready for more bytes.
  impl->last_progress = std::chrono::steady_clock::now();
  return total;
}

// ---------------------------------------------------------------------------
// Done dispatch helper + HTTP status check (single-done + error-suppression)
// ---------------------------------------------------------------------------

/// True when the HTTP response is not an error status. Stream done events
/// (message_stop/[DONE]) are suppressed on HTTP >= 400 so the error branch
/// (which reports unconditionally) is never masked by a fake success done.
static bool http_status_ok(ModelGateway::Impl* impl) {
  long code = 0;
  curl_easy_getinfo(impl->curl, CURLINFO_RESPONSE_CODE, &code);
  return impl->private_transport ? code >= 200 && code < 300 : code < 400;
}

static const char* gateway_content_type(ModelGateway::Impl* impl) {
  char* raw = nullptr;
  curl_easy_getinfo(impl->curl, CURLINFO_CONTENT_TYPE, &raw);
  if (!raw || !*raw) return "missing";
  std::string type(raw);
  type = type.substr(0, type.find(';'));
  const auto start = type.find_first_not_of(" \t");
  if (start == std::string::npos) return "missing";
  type = type.substr(start, type.find_last_not_of(" \t") - start + 1);
  for (char& c : type) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
  if (type == "text/event-stream") return "text/event-stream";
  if (type == "application/json" || type == "application/problem+json") return "application/json";
  if (type == "text/html") return "text/html";
  if (type == "text/plain") return "text/plain";
  return "other";
}

static std::string gateway_response_details(ModelGateway::Impl* impl, const char* end) {
  long status = 0;
  curl_easy_getinfo(impl->curl, CURLINFO_RESPONSE_CODE, &status);
  return "HTTP " + std::to_string(status) +
      ", content-type=" + gateway_content_type(impl) + ", end=" + end;
}

static void trace_gateway_response(ModelGateway::Impl* impl, const char* end) {
  // Stderr carries only whitelisted
  // response metadata; stdout remains the worker transport's protocol channel.
  const auto details = gateway_response_details(impl, end);
  std::fprintf(stderr, "[aliasagent-gateway] %s\n", details.c_str());
}

static std::string gateway_failure(ModelGateway::Impl* impl, const std::string& reason, const char* end) {
  trace_gateway_response(impl, end);
  return reason + " (" + gateway_response_details(impl, end) + ")";
}

/// Dispatch a done callback. Called from two contexts (17.4): the curl thread
/// for in-stream done (message_stop/[DONE]/SSE error), and the FFI thread
/// after join for post-perform done (cancel/connection error/HTTP error/
/// fallback). The pending_strings pool also owns the error text.
static void dispatch_done(ModelGateway::Impl* impl, int code, const std::string& err,
                          const std::string& stop_reason) {
  if (code == 0 && (impl->invalid_tool_input || !impl->pending_tool_uses.empty())) {
    dispatch_done(impl, -1, "invalid gateway tool input", stop_reason);
    return;
  }
  impl->ffi_ring.push(FfiEventType::DONE, 0);
  LOG_TRACE("FFI: on_done(code=" + std::to_string(code) +
            " input=" + std::to_string(impl->last_input_tokens) +
            " output=" + std::to_string(impl->last_output_tokens) + ")");
  if (!impl->on_done) return;
  if (impl->private_transport) {
    impl->on_done(code, err.c_str(), stop_reason.c_str(), impl->last_input_tokens, impl->last_output_tokens);
    return;
  }
  // A temporary stop_reason must be copied into stable callback storage.
  const char* stop = stable_str(impl, std::string(stop_reason));
  if (err.empty()) {
    impl->on_done(code, "", stop,
                  impl->last_input_tokens, impl->last_output_tokens);
  } else {
    impl->on_done(code, stable_str(impl, std::string(err)), stop,
                  impl->last_input_tokens, impl->last_output_tokens);
  }
}

// ---------------------------------------------------------------------------
// Process-global libcurl initialization (thread-safe, once per process)
// ---------------------------------------------------------------------------

bool ensure_curl_global_init() {
  static std::once_flag curl_once;
  static CURLcode curl_status = CURLE_FAILED_INIT;
  std::call_once(curl_once, []() {
    curl_status = curl_global_init(CURL_GLOBAL_DEFAULT);
  });
  return curl_status == CURLE_OK;
}

// ---------------------------------------------------------------------------
// Construction / destruction
// ---------------------------------------------------------------------------

ModelGateway::ModelGateway(bool private_transport) : impl_(new Impl{}) {
  impl_->private_transport = private_transport;
  if (ensure_curl_global_init()) {
    impl_->curl = curl_easy_init();
  }
}

ModelGateway::~ModelGateway() {
  // 只清自己登记的那一格：别的上下文可能已经把指针换成它自己的网关。
  {
    std::lock_guard<std::mutex> lock(g_ffi_ring_mutex);
    if (g_ffi_ring == &impl_->ffi_ring) g_ffi_ring = nullptr;
  }
  if (impl_->headers) curl_slist_free_all(impl_->headers);
  if (impl_->curl) curl_easy_cleanup(impl_->curl);
  delete impl_;
}

void ModelGateway::set_timeout(long seconds) {
  impl_->timeout_secs = seconds;
}

// ---------------------------------------------------------------------------
// Cancellation (D7) — observed by the curl thread via XFERINFO callback
// ---------------------------------------------------------------------------

void ModelGateway::bind_writer(BodyWriter writer) {
  impl_->writer = std::move(writer);
}

void ModelGateway::observe_upload(StreamCallback callback) {
  impl_->on_upload = std::move(callback);
}

static bool valid_gateway_user_id(const char* raw) {
  if (!raw || raw[0] == '\0') return false;
  size_t len = 0;
  for (const unsigned char* p = reinterpret_cast<const unsigned char*>(raw); *p != '\0'; ++p) {
    if (++len > 512) return false;
    const unsigned char c = *p;
    const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                    (c >= '0' && c <= '9') || c == '-' || c == '_';
    if (!ok) return false;
  }
  return len > 0;
}

void ModelGateway::set_user_id(const char* user_id) {
  if (valid_gateway_user_id(user_id)) {
    impl_->user_id = user_id;
  } else {
    impl_->user_id.clear();
  }
}

static int xferinfo_cb(void* userdata,
                       curl_off_t dltotal, curl_off_t dlnow,
                       curl_off_t ultotal, curl_off_t ulnow) {
  (void)dltotal;
  auto* impl = static_cast<ModelGateway::Impl*>(userdata);
  if (impl->cancelled()) return 1;
  if (impl->on_upload && impl->upload_body && ultotal > 0 && ulnow >= ultotal) {
    const auto* body = impl->upload_body;
    impl->upload_body = nullptr;
    impl->on_upload(body);
  }
  const auto now = std::chrono::steady_clock::now();
  if (dlnow != impl->last_download || ulnow != impl->last_upload) {
    impl->last_download = dlnow;
    impl->last_upload = ulnow;
    impl->last_progress = now;
  } else if (impl->timeout_secs > 0 &&
             now - impl->last_progress >= std::chrono::seconds(impl->timeout_secs)) {
    impl->timed_out = true;
    return 1;
  }
  return 0;
}

// ---------------------------------------------------------------------------
// Main execution — threaded with request serialization (D1)
// ---------------------------------------------------------------------------

int ModelGateway::execute(
  const char* api_key,
  const char* base_url,
  const char* model,
  const char* system_prompt,
  const char* messages_json,
  const char* tools_json,
  const char* thinking_mode,
  const char* thinking_effort,
  StreamCallback on_chunk,
  StreamCallback on_tool_call,
  StreamCallback on_thinking,
  DoneCallback on_done,
  int request_id,
  int64_t max_tokens
) {
  // ---- Request serialization: at most one active request ------------------
  // Held across spawn + join. A second concurrent send_message (e.g. from a
  // fresh worker after a session switch) blocks here until the previous
  // request fully terminates — impl_ state and the CURL handle are never
  // accessed concurrently (libcurl threadsafe requirement).
  std::lock_guard<std::mutex> lock(impl_->request_mutex);

  // RAII cleanup guarantees per-request callbacks (including bind_writer /
  // observe_upload stack-bound closures) and targeted cancel latch are never
  // left dangling on any exit path — including !impl_->curl early return.
  struct ExecuteCleanup {
    ModelGateway::Impl* impl;
    int rid = 0;
    ~ExecuteCleanup() {
      impl->on_chunk = nullptr;
      impl->on_tool_call = nullptr;
      impl->on_thinking = nullptr;
      impl->on_done = nullptr;
      impl->writer = nullptr;
      impl->on_upload = nullptr;
      impl->upload_body = nullptr;
      impl->user_id.clear();
      if (rid != 0 && impl->cancel_request_id.load(std::memory_order_relaxed) == rid) {
        impl->cancel_request_id.store(0, std::memory_order_relaxed);
      }
    }
  } execute_cleanup{impl_, 0};

  if (!impl_->curl) {
    LOG_ERR("CURL handle not initialized");
    if (on_done) on_done(-1, "Internal error: CURL not initialized", "", 0, 0);
    return -1;
  }

  // request-id targeted cancel (D8): the caller supplies the id (caller bridge
  // assigns it at enqueue) so a cancel_request(id) can target THIS request even
  // before it starts. id==0 auto-assigns a monotonic id (C++ tests).
  int rid = (request_id != 0) ? request_id : impl_->next_request_id++;
  execute_cleanup.rid = rid;
  impl_->request_id = rid;

  // ---- Reset per-request state (single writer before the curl thread) -----
  // The preceding curl thread and its callbacks finished before request_mutex was released.
  {
    std::lock_guard<std::mutex> plock(impl_->pending_mutex);
    impl_->pending_strings.clear();
  }
  impl_->cancel_flag.store(false, std::memory_order_relaxed);
  impl_->line_buf.clear();
  impl_->raw_body.clear();
  impl_->done_dispatched = false;
  impl_->last_stop_reason.clear();
  impl_->last_input_tokens = 0;
  impl_->last_output_tokens = 0;
  impl_->usage = json::object();
  impl_->retained_bytes = 0;
  impl_->sse_data_fields = 0;
  impl_->private_stream_error = nullptr;
  impl_->invalid_tool_input = false;
  impl_->pending_thinking.clear();
  impl_->pending_tool_uses.clear();
  impl_->on_chunk = on_chunk;
  impl_->on_tool_call = on_tool_call;
  impl_->on_thinking = on_thinking;
  impl_->on_done = on_done;
  impl_->writer_vetoed = false;

  // Request-id targeted cancel (D8): if a cancel_request(rid) landed while THIS
  // request was enqueued-but-not-yet-running, abort immediately without touching
  // the network. The global cancel_flag was reset at :499 and cannot catch this
  // window; the persistent cancel_request_id can.
  if (rid != 0 && impl_->cancel_request_id.load(std::memory_order_relaxed) == rid) {
    LOG_INFO("Request #" + std::to_string(rid) + " cancelled before start (targeted)");
    impl_->done_dispatched = true;
    dispatch_done(impl_, -1, "cancelled", "");
    // Clear the latch so a later request that reuses this id (hot-restart) is not
    // spuriously cancelled; this path returns before the end-of-execute clear.
    impl_->cancel_request_id.store(0, std::memory_order_relaxed);
    return -1;
  }

  {
    std::lock_guard<std::mutex> lock(g_ffi_ring_mutex);
    g_ffi_ring = &impl_->ffi_ring;  // register for crash handler visibility
  }

  LOG_INFO("=== Request #" + std::to_string(rid) + " start ===");
  if (!impl_->private_transport) LOG_TRACE("execute: model=" + std::string(model ? model : "null") + " msgs=" + std::to_string(messages_json ? std::strlen(messages_json) : 0) + " bytes");

  // ---- Build JSON request body ---------------------------------------------
  json body;
  body["model"] = model;
  body["stream"] = true;
  if (max_tokens > 0) body["max_tokens"] = max_tokens;

  // Cheap layer (D10): DeepSeek prompt caching — set a STABLE app-level user_id so
  // the endpoint's KVCache is scoped to this app and consecutive requests with the
  // same prefix hit the cache. On the Anthropic-compatible /v1/messages endpoint
  // this field is NESTED under `metadata`, NOT top-level — Docs/DeepSeekAPIDoc.md
  // §2.4 (/v1/messages 简单字段 / Simple Fields): "`metadata` | 支持 `user_id`，
  // 其它字段忽略", and §7 第 9 条: "`metadata`：**仅** `user_id` 支持，其它字段忽略
  // （`user_id` 可用于限速与隔离）". A top-level `user_id` is the chat/completions
  // (§3.1) form and §2.4 marks unknown /v1/messages fields as Ignored, so it would
  // be a silent no-op. char set [a-zA-Z0-9\-_], max 512. A stable app identifier
  // (not a per-session id) is the first cut — it avoids threading session_id through
  // the summary profile, which has no session context; per-session isolation is a
  // later refinement.
  body["metadata"]["user_id"] = impl_->user_id.empty() ? std::string("aliasagent") : impl_->user_id;

  // Thinking on/off + intensity (unified for DeepSeek /v1/messages, Anthropic format).
  // Docs/DeepSeekAPIDoc.md §2.7 "思考模式（Thinking）相关":
  //   thinking.type        | ON/OFF switch: "enabled" | "disabled" — per §2.7 documented
  //                          switch. Our code also sends "adaptive" for the interactive
  //                          path (project/live-verified usage; §2.7 does NOT document
  //                          adaptive — see doc §2.7.5 note). Live-verified 2026-08-26:
  //                          thinking.type="disabled" turns thinking OFF; the endpoint
  //                          DEFAULTS thinking to enabled (default effort high), so
  //                          ABSENCE is NOT a disable — we must explicitly send it (see
  //                          summary + else branches).
  //   output_config.effort | intensity ONLY (low/high/max), NOT the on/off switch.
  //   reasoning.effort / reasoning_effort | chat/completions only; NO effect on
  //                          /v1/messages (live-verified) — do not use for on/off here.
  // The caller resolves the output budget independently for every profile.
  // Summary requests also supply a budget when the endpoint requires one.
  const bool summary_mode = (thinking_mode && std::string(thinking_mode) == "summary");
  const bool thinking_enabled = (thinking_mode && std::string(thinking_mode) == "adaptive");
  if (thinking_enabled) {
    body["thinking"]["type"] = "adaptive";
    body["thinking"]["display"] = "summarized";
    if (thinking_effort && std::strlen(thinking_effort) > 0) {
      body["output_config"]["effort"] = thinking_effort;
    }
    if (!impl_->private_transport) LOG_INFO("Thinking: adaptive, effort=" + std::string(thinking_effort ? thinking_effort : "default"));
  } else if (summary_mode) {
    // Summary profile: thinking.type="disabled". DeepSeek's
    // /v1/messages endpoint DEFAULTS thinking to enabled
    // (Docs/DeepSeekAPIDoc.md §2.7.1 注(1): 思考模式默认打开, 且 effort 默认为 high — this
    // is the §2.7.1 prose, NOT a field-table line; §3.1 is chat/completions),
    // so absence is NOT a disable — without thinking.type="disabled" the summary
    // burns the output budget on reasoning.
    body["thinking"]["type"] = "disabled";
    LOG_INFO("Summary profile: thinking disabled");
  } else {
    // Interactive "disabled" path (agent has no / invalid thinkingEffort).
    // DeepSeek's Anthropic-format endpoint DEFAULTS thinking to enabled, so
    // absence is NOT a disable — we must explicitly send thinking.type="disabled"
    // or the model silently reasons. (R3-1: R1-1 only patched the summary branch.)
    body["thinking"]["type"] = "disabled";
    LOG_INFO("Thinking: disabled");
  }

  if (system_prompt && std::strlen(system_prompt) > 0) {
    body["system"] = system_prompt;
  }

  try {
    body["messages"] = json::parse(messages_json);
  } catch (const json::parse_error& e) {
    if (impl_->private_transport) LOG_ERR("Invalid gateway messages JSON");
    else LOG_ERR("Failed to parse messages_json: " + std::string(e.what()));
    if (on_done) on_done(-1, "Invalid messages JSON", "", 0, 0);
    return -1;
  }

  if (tools_json && std::strlen(tools_json) > 0) {
    try {
      body["tools"] = json::parse(tools_json);
    } catch (const json::parse_error& e) {
      if (impl_->private_transport) LOG_ERR("Invalid gateway tools JSON");
      else LOG_ERR("Failed to parse tools_json: " + std::string(e.what()));
      if (on_done) on_done(-1, "Invalid tools JSON", "", 0, 0);
      return -1;
    }
  }

  std::string body_str = body.dump();
  if (body_str.size() > gateway_buffer_bytes) {
    if (on_done) on_done(-1, "gateway request exceeded its byte budget", "", 0, 0);
    return -1;
  }
  if (impl_->writer && !impl_->writer(0, body_str.data(), body_str.size())) {
    impl_->writer_vetoed = true;
    if (on_done) on_done(-1, "gateway history write failed before transfer", "", 0, 0);
    return -1;
  }

  std::string url = (base_url && std::strlen(base_url) > 0)
      ? std::string(base_url) + "/v1/messages"
      : "https://api.anthropic.com/v1/messages";

  if (!impl_->private_transport) {
    LOG_INFO("POST " + url);
    LOG_INFO("model=" + std::string(model));
  }

  // ---- Curl thread (D1) ----------------------------------------------------
  // All CURLOPT setup + curl_easy_perform run on the dedicated thread: the
  // handle is touched by exactly one thread at any given time. Streaming
  // callbacks (on_chunk/on_thinking, and on_done from message_stop/[DONE])
  // fire from this thread in real-time while the stream is active.
  //
  // Post-perform done delivery (cancel/connection error/HTTP error/fallback)
  // runs on the calling thread after join, when no further chunks can arrive.
  CURLcode res = CURLE_OK;
  bool cancelled = false;
  long http_code = 0;

  std::thread curl_thread([&] {
    curl_easy_reset(impl_->curl);

    if (impl_->headers) {
      curl_slist_free_all(impl_->headers);
      impl_->headers = nullptr;
    }

    std::string api_key_header = "x-api-key: " + std::string(api_key ? api_key : "");
    impl_->headers = curl_slist_append(impl_->headers, api_key_header.c_str());
    impl_->headers = curl_slist_append(impl_->headers, "anthropic-version: 2023-06-01");
    impl_->headers = curl_slist_append(impl_->headers, "content-type: application/json");

    curl_easy_setopt(impl_->curl, CURLOPT_URL, url.c_str());
    curl_easy_setopt(impl_->curl, CURLOPT_POST, 1L);
    curl_easy_setopt(impl_->curl, CURLOPT_POSTFIELDS, body_str.c_str());
    curl_easy_setopt(impl_->curl, CURLOPT_POSTFIELDSIZE, (long)body_str.size());
    curl_easy_setopt(impl_->curl, CURLOPT_HTTPHEADER, impl_->headers);
    curl_easy_setopt(impl_->curl, CURLOPT_WRITEFUNCTION, write_callback);
    curl_easy_setopt(impl_->curl, CURLOPT_WRITEDATA, impl_);
    curl_easy_setopt(impl_->curl, CURLOPT_CONNECTTIMEOUT, 30L);
    curl_easy_setopt(impl_->curl, CURLOPT_USERAGENT, "AliasAgent/1.0");
    curl_easy_setopt(impl_->curl, CURLOPT_SSL_VERIFYPEER, 1L);
    if (impl_->private_transport) {
      curl_easy_setopt(impl_->curl, CURLOPT_SSL_VERIFYHOST, 2L);
      curl_easy_setopt(impl_->curl, CURLOPT_PROTOCOLS_STR, "http,https");
    }
    // Cancellation (D7): XFERINFO callback observes cancel_flag (invoked
    // frequently during the transfer loop); non-zero return aborts promptly.
    curl_easy_setopt(impl_->curl, CURLOPT_XFERINFOFUNCTION, xferinfo_cb);
    curl_easy_setopt(impl_->curl, CURLOPT_XFERINFODATA, impl_);
    curl_easy_setopt(impl_->curl, CURLOPT_NOPROGRESS, 0L);

    LOG_INFO("Sending request (idle timeout=" + std::to_string(impl_->timeout_secs) + "s)...");
    if (!impl_->private_transport) LOG_TRACE("body=" + body_str);

    impl_->upload_body = body_str.c_str();
    impl_->last_progress = std::chrono::steady_clock::now();
    impl_->last_download = impl_->last_upload = 0;
    impl_->timed_out = false;
    res = curl_easy_perform(impl_->curl);
    curl_easy_getinfo(impl_->curl, CURLINFO_RESPONSE_CODE, &http_code);
    impl_->upload_body = nullptr;

    // Request-id targeted cancellation (D8): the transfer can abort via the
    // targeted (cancel_request_id == request_id) path too — xferinfo_cb returns 1
    // for it WITHOUT setting the generic cancel_flag. So the post-perform
    // classification must recognize BOTH, otherwise an in-flight targeted cancel
    // is mislabeled "Connection error" instead of on_done(-1,"cancelled").
    if ((res == CURLE_ABORTED_BY_CALLBACK || res == CURLE_WRITE_ERROR) && impl_->cancelled()) {
      // 14.7 (F5): the abort may arrive AFTER the stream's done was already
      // dispatched in real-time (success path — _endStreaming's cancelRequest
      // aborts the curl thread still finishing the connection close). That is
      // not a cancellation; only a stream that never delivered its done is.
      // This keeps the log honest ("complete", not "cancelled").
      cancelled = !impl_->done_dispatched;
      if (cancelled) {
        LOG_INFO("Request #" + std::to_string(rid) + " cancelled");
      } else {
        // The Rust completion callback intentionally stops the HTTP carrier
        // after the SSE terminal. Do not classify that stop as a second error.
        if (impl_->private_transport) trace_gateway_response(impl_, "carrier_closed_after_done");
        res = CURLE_OK;
      }
      return;
    }

    if (impl_->timed_out) res = CURLE_OPERATION_TIMEDOUT;
    if (res != CURLE_OK) {
      LOG_ERR("Connection error: " + std::string(curl_easy_strerror(res)));
      return;
    }

    // Flush any final SSE event line that arrived without a trailing '\n' before EOF.
    if (!impl_->done_dispatched && !impl_->line_buf.empty() && !impl_->cancelled() &&
        (!impl_->private_transport || http_status_ok(impl_))) {
      std::string tail;
      tail.swap(impl_->line_buf);
      if (!process_sse_line(impl_, std::move(tail))) {
        res = CURLE_WRITE_ERROR;
        return;
      }
    }

    LOG_INFO("HTTP " + std::to_string(http_code));
  });

  // Block the FFI thread until the curl thread terminates (synchronous
  // contract: send_message returns only after the request completes).
  curl_thread.join();
  if (impl_->writer && !impl_->writer_vetoed && http_code > 0) {
    const auto status = std::to_string(http_code);
    if (!impl_->writer(2, status.data(), status.size())) {
      impl_->writer_vetoed = true;
      if (!impl_->done_dispatched) {
        impl_->done_dispatched = true;
        dispatch_done(impl_, -1, "gateway history write failed for http status", impl_->last_stop_reason);
      }
      if (rid != 0 && impl_->cancel_request_id.load(std::memory_order_relaxed) == rid) {
        impl_->cancel_request_id.store(0, std::memory_order_relaxed);
      }
      return -1;
    }
  }

  // ---- Post-perform done delivery on the FFI thread (see note above) ------
  if (cancelled) {
    // on_done(-1) delivered after join: the main isolate closes NativeCallables
    // only after processing this done, by which time the curl thread has fully
    // terminated (no callback after close).
    if (!impl_->done_dispatched) {
      impl_->done_dispatched = true;
      if (impl_->private_transport) trace_gateway_response(impl_, "cancelled");
      dispatch_done(impl_, -1, "cancelled", "");
    }
  } else if (res != CURLE_OK) {
    std::string err = impl_->timed_out ? "Gateway transfer idle timeout" :
        impl_->private_stream_error ? impl_->private_stream_error :
        "Connection error: " + std::string(curl_easy_strerror(res));
    if (impl_->private_transport) {
      err = gateway_failure(impl_, err, impl_->private_stream_error ? "invalid_sse" : "transport_error");
    }
    // Unconditional error done — a partial stream must not mask the connection
    // error as a fake success (stream done is suppressed on error statuses via
    // http_status_ok / done_dispatched guard).
    if (!impl_->done_dispatched) {
      impl_->done_dispatched = true;
      dispatch_done(impl_, -1, err, impl_->last_stop_reason);
    }
  } else if (http_code == 401) {
    LOG_ERR("Authentication failed (HTTP 401)");
    const std::string reason = describe_api_error_reason(impl_->raw_body);
    // 服务端给的原因要**交给模型与用户**，不能只写日志（fix-silent-truncation 8.6）：
    // 401 可能是"key 不对"，也可能是"余额不足"之类，只看一句固定话术判断不了。
    const std::string err = impl_->private_transport
        ? gateway_failure(impl_, private_http_status_diagnostic(http_code), "http_error")
        : reason.empty()
        ? std::string("Authentication failed — invalid API key（服务端没有给出更多信息）")
        : "Authentication failed — invalid API key（服务端说：" + reason + "）";
    if (!impl_->private_transport) LOG_ERR("API error reason: " + (reason.empty() ? std::string("(none)") : reason));
    // Unconditional error done — never masked by a stream's message_stop
    // (stream done is suppressed when http_status_ok() is false).
    if (!impl_->done_dispatched) {
      impl_->done_dispatched = true;
      dispatch_done(impl_, -1, err, "");
    }
  } else if (http_code >= 400 || (impl_->private_transport && http_code >= 300)) {
    std::string err = "API returned HTTP " + std::to_string(http_code);
    LOG_ERR(err);
    const std::string reason = describe_api_error_reason(impl_->raw_body);
    if (impl_->private_transport) {
      if (const char* status_diag = private_http_status_diagnostic(http_code)) {
        err = gateway_failure(impl_, status_diag, "http_error");
      } else {
        const bool context_error = (http_code == 400 || http_code == 413 || http_code == 422) &&
            provider_context_error(reason);
        if (context_error) err += " — context_length_exceeded:";
        if (!context_error && (http_code == 400 || http_code == 422)) {
          err += " — ";
          err += private_request_diagnostic(impl_->raw_body);
        }
        err = gateway_failure(impl_, err, "http_error");
      }
    } else if (!reason.empty()) {
      err += " — " + reason;
    } else if (!impl_->raw_body.empty()) {
      err += "（服务端没有给出可读原因）";
    }
    if (!impl_->private_transport) LOG_ERR("API error reason: " + (reason.empty() ? std::string("(none)") : reason));
    // Same suppression as 401: HTTP errors always surface as errors.
    if (!impl_->done_dispatched) {
      impl_->done_dispatched = true;
      dispatch_done(impl_, -1, err, "");
    }
  } else if (!impl_->done_dispatched) {
    // A clean HTTP EOF can still truncate the SSE protocol. Summary callers
    // need this distinction before committing text for future turns.
    impl_->done_dispatched = true;
    if (impl_->private_transport) {
      std::string incomplete;
      if (impl_->sse_data_fields == 0) {
        auto body = json::parse(impl_->raw_body, nullptr, false);
        if (body.is_object() && body.contains("error")) {
          const auto reason = describe_api_error_reason(impl_->raw_body);
          const char* diag = provider_context_error(reason)
              ? "context_length_exceeded:"
              : private_sse_error_diagnostic(body["error"], "Gateway returned a JSON error instead of SSE");
          incomplete = gateway_failure(impl_, diag, "json_error");
        } else {
          incomplete = gateway_failure(impl_, "Gateway response contained no SSE data fields", "no_sse_data");
        }
      } else {
        incomplete = gateway_failure(impl_, "Gateway stream ended before terminal event", "sse_eof");
      }
      dispatch_done(impl_, -1, incomplete, impl_->last_stop_reason);
    } else if (summary_mode) {
      dispatch_done(impl_, -1, "summary stream ended before terminal event", impl_->last_stop_reason);
    } else {
      dispatch_done(impl_, 0, "", impl_->last_stop_reason);
    }
  }

  if (!cancelled) {
    LOG_INFO("=== Request #" + std::to_string(rid) + " complete ===");
  }
  // Request-id targeted cancel (D8): once THIS request (the one cancel_request_id
  // identifies) resolves, clear the latch so a later request that happens to reuse
  // the same id (e.g. after a hot-restart resets the caller id counter to 1 while the
  // DLL's g_gateway persists) is not spuriously cancelled. Non-target requests leave
  // it alone (they are not the one being cancelled); cancel_flag is untouched.
  if (rid != 0 && impl_->cancel_request_id.load(std::memory_order_relaxed) == rid) {
    impl_->cancel_request_id.store(0, std::memory_order_relaxed);
  }
  return rid;
}

std::string ModelGateway::usage_json() const {
  return impl_->usage.dump();
}

// ---------------------------------------------------------------------------
// Cancel (D7) — thread-safe, returns immediately
// ---------------------------------------------------------------------------

void ModelGateway::cancel() {
  impl_->cancel_flag.store(true, std::memory_order_relaxed);
}

// Request-id targeted cancel (D8): sets a persistent cancel_request_id that
// execute() checks at start AND xferinfo_cb checks mid-transfer, so the SPECIFIC
// request aborts even in the enqueue→start window (which the single global flag,
// reset by the next execute(), cannot catch).
void ModelGateway::cancel(int request_id) {
  if (request_id != 0) {
    impl_->cancel_request_id.store(request_id, std::memory_order_relaxed);
  } else {
    impl_->cancel_flag.store(true, std::memory_order_relaxed);
  }
}

// ---------------------------------------------------------------------------
// dump_ffi_ring_buffer — called by crash handler to dump ring buffer contents
// Lock-free snapshot read of the ring buffer → crash_log()
// ---------------------------------------------------------------------------

static const char* ffi_event_type_str(FfiEventType t) {
  switch (t) {
    case FfiEventType::CHUNK:     return "chunk";
    case FfiEventType::TOOL_CALL: return "tool_call";
    case FfiEventType::THINKING:  return "thinking";
    case FfiEventType::DONE:      return "done";
  }
  return "?";
}

void dump_ffi_ring_buffer() {
  // Crash-handler safe snapshot: never block on g_ffi_ring_mutex (which may be
  // held by the crashing thread or a suspended thread). Copy to stack under
  // try_to_lock, release immediately, then emit crash_log lines without locks.
  FfiEvent snapshot[FfiRingBuffer::CAPACITY];
  size_t count = 0;
  {
    std::unique_lock<std::mutex> lock(g_ffi_ring_mutex, std::try_to_lock);
    if (!lock.owns_lock()) {
      crash_log("FFI ring buffer: skipped (lock held)");
      return;
    }
    if (!g_ffi_ring) {
      crash_log("FFI ring buffer: empty");
      return;
    }

    FfiRingBuffer* ring = g_ffi_ring;
    const size_t write_idx = ring->write_idx.load(std::memory_order_acquire);
    count = write_idx < FfiRingBuffer::CAPACITY ? write_idx : FfiRingBuffer::CAPACITY;
    for (size_t i = 0; i < count; ++i) {
      const size_t idx = (write_idx - count + i) % FfiRingBuffer::CAPACITY;
      snapshot[i] = ring->events[idx];
    }
  }

  char header[128];
  snprintf(header, sizeof(header), "Last %zu FFI calls:", count);
  crash_log(header);

  for (size_t i = 0; i < count; ++i) {
    const FfiEvent& ev = snapshot[i];
    char line[256];
    snprintf(line, sizeof(line), "  [%llu] %s payload=%zu",
             (unsigned long long)ev.timestamp_ms,
             ffi_event_type_str(ev.type),
             ev.payload_size);
    crash_log(line);
  }
}
