#ifndef KIMI_SEARCH_H
#define KIMI_SEARCH_H

#include "search_provider.h"
#include <string>
#include <mutex>

// ============================================================================
// KimiSearch — search provider using Kimi $web_search builtin function
// ============================================================================

class KimiSearch : public ISearchProvider {
public:
  KimiSearch() = default;

  std::string name() const override { return "kimi"; }

  std::string description() const override {
    return "Kimi $web_search — AI-synthesized answer (single summary, no URLs). "
           "Requires API key.";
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
    std::string model;
    std::string base_url;
  };

  /// 原子多字段配置：一次性写入全部字段，供并发重配与 search() 入口快照使用。
  void configure(const std::string& api_key,
                 const std::string& model,
                 const std::string& base_url) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    api_key_ = api_key;
    model_ = model;
    base_url_ = base_url;
  }

  ConfigSnapshot snapshot() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return ConfigSnapshot{api_key_, model_, base_url_};
  }

  void set_api_key(const std::string& key) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    api_key_ = key;
  }
  void set_model(const std::string& model) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    model_ = model;
  }
  void set_base_url(const std::string& url) {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    base_url_ = url;
  }

  // ---- Accessors (按值返回：锁内拷贝，避免并发引用悬垂) ----

  std::string api_key() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return api_key_;
  }
  std::string model() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return model_;
  }
  std::string base_url() const {
    std::lock_guard<std::mutex> lock(cfg_mutex_);
    return base_url_;
  }

private:
  mutable std::mutex cfg_mutex_;  // 保护以下全部配置字段
  std::string api_key_;
  std::string model_ = "kimi-k2.6";  // current flagship per Kimi docs, was "moonshot-v1-auto"
  std::string base_url_ = "https://api.moonshot.cn/v1/chat/completions";

  /// Perform a single HTTP POST + SSE parse attempt.
  /// @param cfg            Entry config snapshot (model / base_url / api_key)
  /// @param messages_json  The conversation messages JSON
  /// @param result_json    Output: the tool_call arguments JSON (NO-OP relay)
  /// @param text_answer    Output: the final text answer
  /// @param error_msg      Output: error message on failure
  /// @param http_code      Output: HTTP response code (for 429 detection)
  /// @return true if the request completed without transport error
  bool perform_request(
    const ConfigSnapshot& cfg,
    const std::string& messages_json,
    std::string& result_json,
    std::string& text_answer,
    std::string& error_msg,
    long& http_code
  ) const;
};

// ============================================================================
// Factory / registration
// ============================================================================

/// Get the global KimiSearch instance.
std::shared_ptr<KimiSearch> get_kimi_provider();

#endif // KIMI_SEARCH_H
