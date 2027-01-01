#include "zhipuai_search.h"
#include "model_gateway.h"
#include "search_provider.h"
#include "logger.h"
#include "tools.h"
#include <nlohmann/json.hpp>
#include <curl/curl.h>
#include <string>
#include <vector>
#include <chrono>
#include <algorithm>
#include <mutex>
#include <thread>

using json = nlohmann::json;

// ============================================================================
// Timeout constants
// ============================================================================

static const long REQUEST_TIMEOUT_SEC = 30L;
static const long CONNECT_TIMEOUT_SEC = 15L;
static const size_t MAX_RESPONSE_SIZE = 5 * 1024 * 1024; // 5MB

// ============================================================================
// Write callback — simple body capture
// ============================================================================

struct WriteCtx {
  std::string body;
};

static size_t write_callback(char* ptr, size_t size, size_t nmemb, void* userdata) {
  auto* ctx = static_cast<WriteCtx*>(userdata);
  size_t total = size * nmemb;
  if (ctx->body.size() + total > MAX_RESPONSE_SIZE) {
    LOG_ERR("ZhipuAI: response exceeded " + std::to_string(MAX_RESPONSE_SIZE) + " bytes");
    return 0; // abort transfer
  }
  ctx->body.append(ptr, total);
  return total;
}

// ============================================================================
// Rate limit guard — 冷却槽位预约 + moderation 400 指数退避
//
// 独立短锁只包住"预约槽位"与"更新计数"两步；sleep_until 与 curl_easy_perform
// 一律在锁外，不阻塞同 provider 的其他请求。
// ============================================================================

namespace zhipuai_rate {

std::chrono::steady_clock::time_point reserve_slot(
    State& state, std::chrono::steady_clock::time_point now) {
  if (state.last_request_time.time_since_epoch().count() == 0) {
    // 首次调用（last_request_time 为默认 epoch 0）：直接取 now，不等待。
    state.last_request_time = now;
    return now;
  }
  const int shift = std::min(state.consecutive_400_count > 0
                                 ? state.consecutive_400_count
                                 : 0,
                             3);
  const long cooldown_ms = kBaseCooldownMs * (1L << shift);  // 500 → 1000 → 2000 → 4000
  const auto scheduled = std::max(
      now, state.last_request_time + std::chrono::milliseconds(cooldown_ms));
  state.last_request_time = scheduled;
  return scheduled;
}

void update_moderation_400(State& state, int http_code,
                           const std::string& response_body) {
  if (http_code == 400) {
    const bool is_moderation = response_body.find("不安全") != std::string::npos ||
                               response_body.find("敏感") != std::string::npos;
    if (is_moderation) {
      state.consecutive_400_count++;
    } else {
      state.consecutive_400_count = 0;
    }
  } else {
    // 非 400（含网络错误 / 429 / 500 / 200）一律归零。
    state.consecutive_400_count = 0;
  }
}

namespace {
std::mutex g_zhipuai_mutex;  // 只保护槽位与计数；不跨 sleep / 网络 I/O
State g_rate_state;
}  // namespace

std::chrono::steady_clock::time_point reserve_slot(
    std::chrono::steady_clock::time_point now) {
  std::lock_guard<std::mutex> lock(g_zhipuai_mutex);
  return reserve_slot(g_rate_state, now);
}

void update_moderation_400(int http_code, const std::string& response_body) {
  std::lock_guard<std::mutex> lock(g_zhipuai_mutex);
  update_moderation_400(g_rate_state, http_code, response_body);
}

int consecutive_400_count() {
  std::lock_guard<std::mutex> lock(g_zhipuai_mutex);
  return g_rate_state.consecutive_400_count;
}

void reset_for_tests() {
  std::lock_guard<std::mutex> lock(g_zhipuai_mutex);
  g_rate_state = State{};
}

}  // namespace zhipuai_rate

// ============================================================================
// TODO: Deferred API features (see design.md Non-Goals)
//   - search_domain_filter: whitelist domain filter (supported by search_pro_jina)
//   - search_recency_filter: oneDay|oneWeek|oneMonth|oneYear|noLimit
//   - request_id: 6-64 char unique request identifier
//   - user_id: 6-128 char end-user identifier
// ============================================================================

// ============================================================================
// Global provider instance (C++11 function-local static: thread-safe init)
// ============================================================================

std::shared_ptr<ZhipuAISearch> get_zhipuai_provider() {
  static const auto instance = std::make_shared<ZhipuAISearch>();
  return instance;
}

// ============================================================================
// is_configured
// ============================================================================

bool ZhipuAISearch::is_configured() const {
  std::lock_guard<std::mutex> lock(cfg_mutex_);
  return !api_key_.empty();
}

// ============================================================================
// Search implementation — standalone Web Search API POST + JSON parsing
// ============================================================================

ProviderResult ZhipuAISearch::search(
  const std::string& query,
  const std::string& depth,
  int max_results
) {
  ProviderResult result;
  (void)depth; // Web Search API does not support depth
  long http_code = 0;
  std::string response_body;

  // 入口全量配置快照：之后全程无锁使用局部副本。
  const ConfigSnapshot cfg = snapshot();

  // ---- Input validation（先校验：空 key / 空查询不碰冷却锁）----
  if (cfg.api_key.empty()) {
    result.error = {"ZhipuAI API key not configured", false};
    return result;
  }

  if (query.empty()) {
    result.error = {"ZhipuAI: search query is empty", false};
    return result;
  }

  // Clamp max_results to API limit (1-50)
  if (max_results < 1) max_results = 1;
  if (max_results > 50) max_results = 50;

  LOG_INFO("ZhipuAI search: query=\"" + query + "\" max_results=" + std::to_string(max_results));

  // ---- Rate guard: 仅在独立短锁内预约发送槽位，锁外等待 ----
  const auto now = std::chrono::steady_clock::now();
  const auto scheduled = zhipuai_rate::reserve_slot(now);
  if (scheduled > now) {
    const long sleep_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
        scheduled - now).count();
    LOG_INFO("ZhipuAI: cooldown sleep " + std::to_string(sleep_ms) + "ms");
    std::this_thread::sleep_until(scheduled);
  }

  // ---- Build request body (standalone Web Search API format) ----
  json body;
  body["search_engine"] = cfg.search_engine;
  body["search_query"] = query;
  body["count"] = max_results;

  std::string body_str = body.dump();

  // ---- Create curl handle ----
  if (!ensure_curl_global_init()) {
    result.error = {"ZhipuAI: curl_global_init failed", false};
    return result;
  }
  CURL* curl = curl_easy_init();
  if (!curl) {
    result.error = {"ZhipuAI: curl_easy_init failed", false};
    return result;
  }

  struct curl_slist* headers = nullptr;
  headers = curl_slist_append(headers, "Content-Type: application/json");
  std::string auth = "Authorization: Bearer " + cfg.api_key;
  headers = curl_slist_append(headers, auth.c_str());

  curl_easy_setopt(curl, CURLOPT_URL, cfg.base_url.c_str());
  curl_easy_setopt(curl, CURLOPT_POST, 1L);
  curl_easy_setopt(curl, CURLOPT_POSTFIELDS, body_str.c_str());
  curl_easy_setopt(curl, CURLOPT_POSTFIELDSIZE, (long)body_str.size());
  curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);
  curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, write_callback);
  curl_easy_setopt(curl, CURLOPT_TIMEOUT, REQUEST_TIMEOUT_SEC);
  curl_easy_setopt(curl, CURLOPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SEC);
  curl_easy_setopt(curl, CURLOPT_USERAGENT, "AliasAgent/1.0");
  curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 1L);
  curl_easy_setopt(curl, CURLOPT_ACCEPT_ENCODING, "");

  // ---- Perform request（锁外网络 I/O）----
  WriteCtx ctx;
  curl_easy_setopt(curl, CURLOPT_WRITEDATA, &ctx);

  LOG_INFO("ZhipuAI: POST " + cfg.base_url);
  CURLcode cres = curl_easy_perform(curl);

  // Check HTTP status code
  curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &http_code);

  curl_easy_cleanup(curl);
  curl_slist_free_all(headers);
  response_body = ctx.body;

  // ---- 请求结束后在短锁内按既有 moderation 400 规则更新计数（锁外无 I/O）----
  zhipuai_rate::update_moderation_400(http_code, response_body);

  if (cres != CURLE_OK) {
    std::string err = "ZhipuAI: connection error — " + std::string(curl_easy_strerror(cres));
    LOG_ERR(err);
    result.error = {err, true};
    return result;
  }

  if (http_code >= 400) {
    std::string err = "ZhipuAI: HTTP " + std::to_string(http_code);
    // Parse error body: the API may return either flat {"code":...,"message":"..."}
    // or nested {"error":{"code":"...","message":"..."}} format. Try both.
    try {
      auto err_json = json::parse(response_body);
      if (err_json.is_object() && err_json.contains("error") && err_json["error"].is_object() &&
          err_json["error"].contains("message") && err_json["error"]["message"].is_string()) {
        err += " — " + err_json["error"]["message"].get<std::string>();
      } else if (err_json.is_object() && err_json.contains("message") && err_json["message"].is_string()) {
        err += " — " + err_json["message"].get<std::string>();
      }
    } catch (...) {}
    LOG_ERR(err);
    // 429 from billing (余额不足) is NOT transient; only rate-limit 429 is transient.
    bool is_billing = (response_body.find("余额不足") != std::string::npos ||
                       response_body.find("资源包") != std::string::npos ||
                       response_body.find("1113") != std::string::npos);
    result.error = {err, (http_code == 429 && !is_billing) || http_code >= 500};
    return result;
  }

  // ---- Parse JSON response ----
  LOG_INFO("ZhipuAI: response HTTP " + std::to_string(http_code) + " body_len=" + std::to_string(response_body.size()));
  try {
    auto resp = json::parse(response_body);
    if (!resp.is_object()) {
      result.error = {"ZhipuAI: invalid JSON response", false};
      return result;
    }

    // Log top-level id/created for tracing (not exposed to upper layers)
    if (resp.contains("id") && resp["id"].is_string()) {
      LOG_INFO("ZhipuAI: request id=" + resp["id"].get<std::string>());
    }

    // Parse search_result[] — the only result source (no synthesized answer)
    if (resp.contains("search_result") && resp["search_result"].is_array()) {
      for (auto& item : resp["search_result"]) {
        if (!item.is_object()) continue;
        SearchResult r;
        if (item.contains("title") && item["title"].is_string()) r.title = item["title"].get<std::string>();
        if (item.contains("link") && item["link"].is_string()) r.url = item["link"].get<std::string>();
        if (item.contains("content") && item["content"].is_string()) r.content = item["content"].get<std::string>();
        // Include results that have at least title+link OR non-empty content
        if (!r.content.empty() || (!r.title.empty() && !r.url.empty())) {
          result.results.push_back(std::move(r));
        }
      }
    }

    LOG_INFO("ZhipuAI search: " + std::to_string(result.results.size()) + " results");

  } catch (const json::exception& e) {
    LOG_ERR("ZhipuAI: failed to parse response JSON — " + std::string(e.what()));
    LOG_ERR("ZhipuAI: raw body prefix=" + response_body.substr(0, 512));
    result.error = {"ZhipuAI: invalid JSON response", false};
  }

  return result;
}
