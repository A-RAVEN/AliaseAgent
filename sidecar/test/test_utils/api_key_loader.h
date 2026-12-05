#ifndef API_KEY_LOADER_H
#define API_KEY_LOADER_H

#include "runtime_paths.h"
#include <string>
#include <fstream>
#include <sstream>
#include <nlohmann/json.hpp>
#include <cstdlib>

// ============================================================================
// ApiKeyLoader — read API keys from user config for live integration tests
// ============================================================================

class ApiKeyLoader {
public:
  /// Load the full config.json from the explicitly selected live fixture.
  /// Returns parsed JSON, or empty object on failure.
  static nlohmann::json load_config() {
    const auto path = runtime_paths::environment_path("ALIASAGENT_LIVE_CONFIG");
    if (path.empty()) return nlohmann::json::object();
    std::ifstream f(path);
    if (!f.is_open()) return nlohmann::json::object();

    try {
      std::ostringstream ss;
      ss << f.rdbuf();
      return nlohmann::json::parse(ss.str());
    } catch (...) {
      return nlohmann::json::object();
    }
  }

  /// Get the ZhipuAI API key from config.json.
  /// Returns empty string if not configured.
  static std::string get_zhipuai_key() {
    auto cfg = load_config();
    if (cfg.contains("search") && cfg["search"].contains("zhipuai")) {
      return cfg["search"]["zhipuai"].value("api_key", "");
    }
    return "";
  }

  /// Get the Kimi API key from config.json.
  /// Returns empty string if not configured.
  static std::string get_kimi_key() {
    auto cfg = load_config();
    if (cfg.contains("search") && cfg["search"].contains("kimi")) {
      return cfg["search"]["kimi"].value("api_key", "");
    }
    return "";
  }

};

#endif
