#include "runtime_paths.h"
#include "sidecar_api.h"

#include <cstdlib>
#include <curl/curl.h>
#include <mutex>
#include <string>

#include "context.h"
#include "context_api.h"
#include "crash_handler.h"
#include "logger.h"
#include "model_gateway.h"

// ============================================================================
// 导出的薄壳（change add-context-handles，第二步）
//
// 这里只剩三件事：初始化日志/崩溃设施、把句柄交给 context_api 解析、把调用转给
// context_api。返回字符串由 context_api 里**每个入口专用的 thread_local 槽**持有，
// 本文件不再有 g_*_result，也不再有任何 err_static。
// ============================================================================

namespace {

std::once_flag g_log_once;
std::once_flag g_debug_infra_once;

void ensure_log() {
  std::call_once(g_log_once, []() {
    Logger::instance().init((runtime_paths::data_root() / "logs").u8string());
  });
}

void ensure_debug_infra() {
  std::call_once(g_debug_infra_once, []() { crash_init(Logger::crash_dir().c_str()); });
}

}  // namespace

extern "C" {

SIDECAR_API const char* ping(void) { return "pong"; }

SIDECAR_API const char* create_context(const char* name) {
  ensure_log();
  return context_api::create_context_json(name);
}

SIDECAR_API const char* dispose_context(const char* handle) {
  ensure_log();
  return context_api::dispose_context_json(handle);
}

SIDECAR_API const char* cancel_request(const char* handle, int request_id) {
  ensure_log();
  return context_api::cancel_request(handle, request_id);
}

SIDECAR_API int send_message(
  const char* handle,
  const char* api_key,
  const char* base_url,
  const char* model,
  const char* system_prompt,
  const char* messages_json,
  const char* tools_json,
  const char* thinking_mode,
  const char* thinking_effort,
  OnChunkCallback on_chunk,
  OnToolCallCallback on_tool_call,
  OnThinkingCallback on_thinking,
  OnDoneCallback on_done,
  int request_id
) {
  ensure_log();
  ensure_debug_infra();
  return context_api::send_message(
      handle, api_key, base_url, model, system_prompt, messages_json, tools_json,
      thinking_mode, thinking_effort, on_chunk, on_tool_call, on_thinking, on_done,
      request_id);
}

SIDECAR_API void* create_gateway_transport(void) {
  try {
    if (!ensure_curl_global_init()) return nullptr;
    return new ModelGateway(true);
  } catch (...) {
    return nullptr;
  }
}

SIDECAR_API void destroy_gateway_transport(void* gateway) {
  delete static_cast<ModelGateway*>(gateway);
}

SIDECAR_API void bind_gateway_body_writer(void* gateway, GatewayBodyWriter writer, void* user_data) {
  if (!gateway || !writer) return;
  static_cast<ModelGateway*>(gateway)->bind_writer(
      [writer,user_data](int phase,const char* data,uint64_t size) {
        return writer(user_data,phase,data,size) != 0;
      });
}

SIDECAR_API void observe_gateway_upload(void* gateway, GatewayStreamCallback callback, void* user_data) {
  if (!gateway || !callback) return;
  static_cast<ModelGateway*>(gateway)->observe_upload(
      [callback, user_data](const char* body) { callback(user_data, body); });
}

SIDECAR_API void set_gateway_user_id(void* gateway, const char* user_id) {
  if (!gateway) return;
  static_cast<ModelGateway*>(gateway)->set_user_id(user_id);
}

SIDECAR_API void cancel_gateway_transport(void* gateway, int request_id) {
  if (gateway != nullptr && request_id > 0)
    static_cast<ModelGateway*>(gateway)->cancel(request_id);
}

SIDECAR_API int send_message_with_userdata(
    void* gateway, const char* api_key, const char* base_url, const char* model,
    const char* system_prompt, const char* messages_json, const char* tools_json,
    const char* thinking_mode, const char* thinking_effort,
    GatewayStreamCallback on_chunk, GatewayStreamCallback on_tool_call,
    GatewayStreamCallback on_thinking, GatewayDoneCallback on_done,
    void* user_data, int request_id) {
  return send_message_with_userdata_v2(
      gateway, api_key, base_url, model, system_prompt, messages_json, tools_json,
      thinking_mode, thinking_effort, on_chunk, on_tool_call, on_thinking, on_done,
      user_data, request_id, 0);
}

SIDECAR_API int send_message_with_userdata_v2(
    void* gateway, const char* api_key, const char* base_url, const char* model,
    const char* system_prompt, const char* messages_json, const char* tools_json,
    const char* thinking_mode, const char* thinking_effort,
    GatewayStreamCallback on_chunk, GatewayStreamCallback on_tool_call,
    GatewayStreamCallback on_thinking, GatewayDoneCallback on_done,
    void* user_data, int request_id, int64_t max_tokens) {
  if (!gateway || !api_key || !model || !messages_json || request_id <= 0 || max_tokens < 0) {
    if (on_done) on_done(user_data, -1, "Invalid model transport request", "", 0, 0, "{}");
    return -1;
  }
  bool terminal_delivered = false;
  try {
    auto& transport = *static_cast<ModelGateway*>(gateway);
    auto done = [&](int code, const char* error, const char* stop, int input, int output) {
      if (!on_done || terminal_delivered) return;
      auto usage = transport.usage_json();
      std::string safe_error(error);
      if (*api_key != '\0') {
        const std::string key(api_key);
        for (std::size_t position = 0; (position = safe_error.find(key, position)) != std::string::npos;) {
          safe_error.replace(position, key.size(), "<redacted>");
          position += sizeof("<redacted>") - 1;
        }
      }
      terminal_delivered = true;
      on_done(user_data, code, safe_error.c_str(), stop, input, output, usage.c_str());
    };
    auto stream = [user_data](GatewayStreamCallback callback) -> ModelGateway::StreamCallback {
      if (!callback) return {};
      return [user_data, callback](const char* text) { callback(user_data, text); };
    };
    if (!*api_key) {
      done(0, "", "", 0, 0);
      return 1;
    }
    return transport.execute(
        api_key, base_url ? base_url : "", model, system_prompt ? system_prompt : "",
        messages_json, tools_json ? tools_json : "", thinking_mode ? thinking_mode : "",
        thinking_effort ? thinking_effort : "", stream(on_chunk), stream(on_tool_call),
        stream(on_thinking), done, request_id, max_tokens);
  } catch (...) {
    if (on_done && !terminal_delivered)
      on_done(user_data, -1, "Model transport failed", "", 0, 0, "{}");
    return -1;
  }
}

SIDECAR_API const char* set_workspace(const char* handle, const char* path) {
  return context_api::set_workspace(handle, path);
}

SIDECAR_API const char* get_workspace(const char* handle) {
  return context_api::get_workspace(handle);
}

SIDECAR_API const char* read_file(const char* handle, const char* path) {
  return context_api::read_file(handle, path);
}

SIDECAR_API const char* list_dir(const char* handle, const char* path) {
  return context_api::list_dir(handle, path);
}

SIDECAR_API const char* ensure_search_infra(const char* search_config_json) {
  return context_api::ensure_search_infra(search_config_json);
}

SIDECAR_API const char* get_search_providers(void) {
  return context_api::get_search_providers();
}

SIDECAR_API const char* web_search(const char* handle, const char* request_json) {
  return context_api::web_search(handle, request_json);
}

SIDECAR_API const char* web_fetch(const char* handle, const char* request_json) {
  return context_api::web_fetch(handle, request_json);
}

SIDECAR_API const char* write_file(const char* handle, const char* request_json) {
  return context_api::write_file(handle, request_json);
}

SIDECAR_API const char* edit_file(const char* handle, const char* request_json) {
  return context_api::edit_file(handle, request_json);
}

SIDECAR_API const char* glob_file(const char* handle, const char* request_json) {
  return context_api::glob_file(handle, request_json);
}

SIDECAR_API const char* grep_file(const char* handle, const char* request_json) {
  return context_api::grep_file(handle, request_json);
}

SIDECAR_API const char* read_image(const char* handle, const char* request_json) {
  return context_api::read_image(handle, request_json);
}

SIDECAR_API const char* read_clipboard_image(const char* handle, const char* request_json) {
  return context_api::read_clipboard_image(handle, request_json);
}

SIDECAR_API const char* browser_available(void) {
  return context_api::browser_available();
}

SIDECAR_API const char* browser_navigate(const char* handle, const char* request_json) {
  return context_api::browser_navigate(handle, request_json);
}

SIDECAR_API const char* browser_click(const char* handle, const char* request_json) {
  return context_api::browser_click(handle, request_json);
}

SIDECAR_API const char* browser_type(const char* handle, const char* request_json) {
  return context_api::browser_type(handle, request_json);
}

SIDECAR_API const char* browser_snapshot(const char* handle, const char* request_json) {
  return context_api::browser_snapshot(handle, request_json);
}

SIDECAR_API const char* browser_screenshot(const char* handle, const char* request_json) {
  return context_api::browser_screenshot(handle, request_json);
}

SIDECAR_API const char* job_list(const char* handle, const char* request_json) {
  return context_api::command_job(handle, "job_list", request_json);
}
SIDECAR_API const char* job_output(const char* handle, const char* request_json) {
  return context_api::command_job(handle, "job_output", request_json);
}
SIDECAR_API const char* job_kill(const char* handle, const char* request_json) {
  return context_api::command_job(handle, "job_kill", request_json);
}
SIDECAR_API const char* job_status(const char* handle, const char* request_json) {
  return context_api::command_job(handle, "job_status", request_json);
}
SIDECAR_API const char* run_command(const char* handle, const char* request_json) {
  return context_api::run_command(handle, request_json);
}

SIDECAR_API const char* read_spill(const char* handle, const char* request_json) {
  return context_api::read_spill(handle, request_json);
}

SIDECAR_API const char* load_skill(const char* handle, const char* request_json) {
  return context_api::load_skill(handle, request_json);
}

} // extern "C"
