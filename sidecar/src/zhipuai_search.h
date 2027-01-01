#ifndef ZHIPUAI_SEARCH_H
#define ZHIPUAI_SEARCH_H

#include "search_provider.h"
#include <chrono>
#include <string>
#include <mutex>

// ============================================================================
// ZhipuAISearch — search provider using ZhipuAI standalone Web Search API
//
// POST https://open.bigmodel.cn/api/paas/v4/web_search
// with body {"search_engine":"search-prime","search_query":"...","count":N}.
// Returns structured search_result[] array — no model, no tool calling, no SSE.
//
// Deferred features (see design.md Non-Goals):
//   - search_domain_filter / search_recency_filter
//   - request_id / user_id
// ============================================================================

class ZhipuAISearch : public ISearchProvider {
public:
  ZhipuAISearch() = default;

  std::string name() const override { return "zhipuai"; }

  std::string description() const override {
    return "ZhipuAI Web Search — standalone search API returning structured "
           "results (title, URL, content). Requires API key.";
  }

  bool is_configured() const override;

  ProviderResult search(
    const std::string& query,
    const std::string& depth,
    int max_results
  ) override;

  // ---- Configuration (called by ensure_search_infra) ----

  /// 入口全量配置快照：`search()` 开头在 cfg_mutex_ 下一次性拷贝，随后全程无锁
  /// 使用局部副本；并发 configure() 与 search() 之间零撕裂读。
  struct ConfigSnapshot {
    std::string api_key;
    std::string search_engine;
    std::string base_url;
  };

  /// 原子多字段配置：一次性写入全部字段，供并发重配与 search() 入口快照使用。
  void configure(const std::string& api_key,
                 const std::string& search_engine,
                 const std::string& base_url) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    api_key_ = api_key;
    search_engine_ = search_engine;
    base_url_ = base_url;
  }

  ConfigSnapshot snapshot() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return ConfigSnapshot{api_key_, search_engine_, base_url_};
  }

  void set_api_key(const std::string& key) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    api_key_ = key;
  }
  void set_search_engine(const std::string& engine) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    search_engine_ = engine;
  }
  void set_base_url(const std::string& url) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    base_url_ = url;
  }

  // ---- Accessors for testing (按值返回：锁内拷贝，避免并发引用悬垂) ----

  std::string api_key() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return api_key_;
  }
  std::string search_engine() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return search_engine_;
  }
  std::string base_url() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return base_url_;
  }

private:
  mutable std::mutex cfg_mutex_;  // 保护以下全部配置字段；不与冷却锁嵌套
  std::string api_key_;
  std::string search_engine_ = "search-prime";
  std::string base_url_ = "https://open.bigmodel.cn/api/paas/v4/web_search";
};

// ============================================================================
// Rate guard — 冷却槽位预约与 moderation 400 计数（与配置锁完全独立）
//
// search() 先完成配置快照与参数校验，再在独立短锁内预约发送槽位，随后在锁外
// sleep_until 与 curl_easy_perform；请求结束后短暂加锁按既有规则更新计数。
// 下面同时提供对显式 State 的纯函数 helper（单测用）与进程全局入口（生产用）。
// ============================================================================

namespace zhipuai_rate {

constexpr long kBaseCooldownMs = 500;

struct State {
  // 默认 epoch 0：视为首次调用（直接取 now，不等待）。
  std::chrono::steady_clock::time_point last_request_time{};
  int consecutive_400_count = 0;
};

/// 预约下一次发包槽位（调用方已在独立短锁内）：
///   - 首次（last_request_time 为默认 epoch 0）→ scheduled = now；
///   - 否则 cooldown = BASE_COOLDOWN_MS << min(count, 3)，
///     scheduled = max(now, last_request_time + cooldown)，并更新 last_request_time。
std::chrono::steady_clock::time_point reserve_slot(
    State& state, std::chrono::steady_clock::time_point now);

/// 按既有 moderation 400 规则更新计数（调用方已在独立短锁内）：
/// 仅 HTTP 400 且正文含 "不安全" 或 "敏感" 时自增，普通 400 及所有非 400
/// （含网络错误 / 429 / 500 / 200）一律归零。
void update_moderation_400(State& state, int http_code,
                           const std::string& response_body);

/// 进程全局入口：每次仅持有独立短锁，绝不跨 sleep 或网络 I/O。
std::chrono::steady_clock::time_point reserve_slot(
    std::chrono::steady_clock::time_point now);
void update_moderation_400(int http_code, const std::string& response_body);
int consecutive_400_count();

/// 测试重置钩子：清空进程全局冷却槽位与 moderation 400 计数。
void reset_for_tests();

}  // namespace zhipuai_rate

// ============================================================================
// Factory / registration
// ============================================================================

/// Get the global ZhipuAISearch instance (created on first ensure_search_infra call).
std::shared_ptr<ZhipuAISearch> get_zhipuai_provider();

#endif // ZHIPUAI_SEARCH_H
