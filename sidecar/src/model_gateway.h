#ifndef MODEL_GATEWAY_H
#define MODEL_GATEWAY_H

#include "sidecar_api.h"
#include <functional>
#include <string>

/// Build Anthropic Messages API HTTP request and parse SSE stream.
/// Owns the curl handle for a single request.
class ModelGateway {
public:
  struct Impl;
  Impl* impl_;

  using StreamCallback = std::function<void(const char*)>;
  using DoneCallback = std::function<void(int, const char*, const char*, int, int)>;

  explicit ModelGateway(bool private_transport = false);
  ~ModelGateway();

  /// Execute a streaming send_message request. Blocks until complete or error.
  /// Returns the request_id on success, -1 on error. `request_id` is caller-
  /// supplied (caller bridge assigns it per request); 0 auto-assigns a monotonic id
  /// (used by C++ tests).
  int execute(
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
    int request_id = 0,
    int64_t max_tokens = 0
  );

  /// Set the network inactivity timeout in seconds (default 120).
  void set_timeout(long seconds);
  using BodyWriter = std::function<bool(int, const char*, uint64_t)>;
  void bind_writer(BodyWriter writer);
  void observe_upload(StreamCallback callback);
  /// Set optional per-request metadata.user_id ([a-zA-Z0-9\-_], <= 512 bytes).
  /// Reset automatically at the end of execute().
  void set_user_id(const char* user_id);

  /// Cancel the in-flight request (if any). Thread-safe; returns immediately.
  /// The curl thread observes the flag (XFERINFO callback), aborts the
  /// transfer (CURLE_ABORTED_BY_CALLBACK) and delivers on_done(-1,"cancelled").
  void cancel();

  /// Request-id targeted cancel (design D8): cancel the SPECIFIC request whose
  /// id is `request_id`, even if it is only enqueued (not yet running). Sets a
  /// per-request cancel id that execute() checks at start AND during the transfer
  /// (XFERINFO), so a cancel that lands in the enqueue→start window still aborts
  /// that request — which the single global cancel_flag cannot (execute() resets it).
  void cancel(int request_id);

  /// Snapshot for a synchronous terminal callback on this request's thread.
  std::string usage_json() const;
};

// ---------------------------------------------------------------------------
// API 报错原因（fix-silent-truncation 8.5 / 8.6 / 8.7，抽出来为了能被单测直接调）
// ---------------------------------------------------------------------------

/// 从端点返回的错误正文里抠出**服务端给的原因**：优先 `{"error":{"message":…}}`，
/// 其次 `{"message":…}`，都没有就退回正文前若干字节（去掉换行）。
/// 抠不出任何东西时返回空串 —— 调用方据此说明"服务端没有给出更多信息"，不许编。
/// 纯函数：不联网。
std::string describe_api_error_reason(const std::string& raw_body);

/// Ensure libcurl process-global state is initialized exactly once (thread-safe).
bool ensure_curl_global_init();

#endif
