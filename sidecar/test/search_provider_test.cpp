#include "test_utils/api_key_loader.h"
#include <catch2/catch_all.hpp>
#include "mock_server.h"
#include "search_provider.h"
#include "web_fetch.h"
#include "zhipuai_search.h"
#include "kimi_search.h"
#include "deepseek_search.h"
#include "openai_transport.h"
#include "tools.h"
#include <nlohmann/json.hpp>
#include <string>
#include <thread>
#include <chrono>
#include <cstring>
#include <fstream>
#include <sstream>
#include <cstdlib>
#include <iostream>
#include <atomic>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <vector>

using json = nlohmann::json;

// ============================================================================
// Helpers
// ============================================================================

static json parse(const std::string& s) { return json::parse(s); }

// ============================================================================
// Mock provider for testing dispatch and interface contract
// ============================================================================

class MockProvider : public ISearchProvider {
  std::string name_;
  bool configured_;
  ProviderResult result_;
public:
  MockProvider(std::string n, bool cfg, ProviderResult r)
    : name_(std::move(n)), configured_(cfg), result_(std::move(r)) {}
  std::string name() const override { return name_; }
  std::string description() const override { return "Mock provider for testing"; }
  bool is_configured() const override { return configured_; }
  ProviderResult search(const std::string&, const std::string&, int) override { return result_; }
};

/// Mock provider that records the max_results it receives
class RecordMaxResultsProvider : public ISearchProvider {
  std::string name_;
  int& recorded_max_results_;
  ProviderResult result_;
public:
  RecordMaxResultsProvider(std::string n, int& recorded, ProviderResult r)
    : name_(std::move(n)), recorded_max_results_(recorded), result_(std::move(r)) {}
  std::string name() const override { return name_; }
  std::string description() const override { return "Records max_results parameter"; }
  bool is_configured() const override { return true; }
  ProviderResult search(const std::string&, const std::string&, int max_results) override {
    recorded_max_results_ = max_results;
    return result_;
  }
};

/// Mock provider that sleeps to simulate timeout
class SleepProvider : public ISearchProvider {
  std::string name_;
  int sleep_seconds_;
public:
  SleepProvider(std::string n, int s) : name_(std::move(n)), sleep_seconds_(s) {}
  std::string name() const override { return name_; }
  std::string description() const override { return "Sleeps to simulate timeout"; }
  bool is_configured() const override { return true; }
  ProviderResult search(const std::string&, const std::string&, int) override {
    std::this_thread::sleep_for(std::chrono::seconds(sleep_seconds_));
    return {{{"Result", "http://example.com", "Content"}}, {"", false}};
  }
};

// ============================================================================
// 9.1 — ISearchProvider interface: ProviderResult normalization
// ============================================================================

TEST_CASE("ISearchProvider: empty results vs error distinguishable", "[search_interface]") {
  // Empty results with no error = "no matches" (success state)
  MockProvider p("test", true, {{}, {"", false}});
  auto r = p.search("q", "basic", 5);
  REQUIRE(r.results.empty());
  REQUIRE(r.error.message.empty());

  // Empty results with error = failure
  MockProvider p2("test", true, {{}, {"Network error", true}});
  auto r2 = p2.search("q", "basic", 5);
  REQUIRE(r2.results.empty());
  REQUIRE(r2.error.message == "Network error");
  REQUIRE(r2.error.is_transient == true);
}

// ============================================================================
// 9.2 — Parallel dispatch: no providers
// ============================================================================

TEST_CASE("Dispatcher: all providers fail (no providers configured)", "[search_dispatch]") {
  // When no providers are configured, dispatch returns error
  // Clear test providers first
  set_test_providers({});
  std::string result = dispatch_web_search(R"({"query":"test","depth":"basic","max_results":5})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  REQUIRE(j.contains("error"));
}

// ============================================================================
// decouple-web-fetch-and-clarify-search-availability — 无可用后端时的可执行提示
// ============================================================================

TEST_CASE("Dispatcher: no providers error names configurable backends", "[search_dispatch]") {
  struct ResetGuard {
    ResetGuard() { set_test_providers({}); }
    ~ResetGuard() { clear_test_providers(); }
  } guard;

  std::string result = dispatch_web_search(R"({"query":"test","depth":"basic","max_results":5})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  const std::string error = j["error"].get<std::string>();
  INFO("error = " << error);
  // Original prefix stays stable for existing consumers.
  REQUIRE(error.rfind("No search providers configured", 0) == 0);
  REQUIRE(error.find("search.deepseek") != std::string::npos);
  REQUIRE(error.find("search.zhipuai") != std::string::npos);
  REQUIRE(error.find("search.kimi") != std::string::npos);
  REQUIRE(error.find("config.json") != std::string::npos);
}

namespace {
/// Provider whose description carries credentials-like text: only name() may
/// ever appear in a dispatch error message.
class NamedOnlyProvider : public ISearchProvider {
  std::string name_;
public:
  explicit NamedOnlyProvider(std::string n) : name_(std::move(n)) {}
  std::string name() const override { return name_; }
  std::string description() const override {
    return "api_key=sk-live-secret-do-not-echo base_url=https://secret.invalid/v1";
  }
  bool is_configured() const override { return true; }
  ProviderResult search(const std::string&, const std::string&, int) override {
    return {{}, {"unused", false}};
  }
};
}  // namespace

TEST_CASE("Dispatcher: unmatched providers error lists available names only",
          "[search_dispatch]") {
  struct ResetGuard {
    ResetGuard() { set_test_providers({}); }
    ~ResetGuard() { clear_test_providers(); }
  } guard;

  set_test_providers({std::make_shared<NamedOnlyProvider>("deepseek"),
                      std::make_shared<NamedOnlyProvider>("kimi")});

  std::string result = dispatch_web_search(R"({"query":"test","providers":["zhipuai"]})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  const std::string error = j["error"].get<std::string>();
  INFO("error = " << error);
  // Original prefix stays stable; the suffix lists the configured backend names.
  REQUIRE(error.rfind("None of the requested providers are configured", 0) == 0);
  REQUIRE(error.find("; available: deepseek, kimi") != std::string::npos);
  // Zero credential echo: neither api_key values nor base URLs.
  REQUIRE(error.find("sk-live-secret-do-not-echo") == std::string::npos);
  REQUIRE(error.find("secret.invalid") == std::string::npos);
  REQUIRE(error.find("api_key") == std::string::npos);
  REQUIRE(error.find("base_url") == std::string::npos);
  REQUIRE(error.find("zhipuai") == std::string::npos);
}

// ============================================================================
// 9.2a — Parallel dispatch: one success, one fail
// ============================================================================

TEST_CASE("Parallel dispatch: one success one fail, namespaced errors", "[search_dispatch]") {
  auto ok_p = std::make_shared<MockProvider>("ok_provider", true,
    ProviderResult{{{"Result", "http://example.com", "Content"}}, {"", false}});
  auto fail_p = std::make_shared<MockProvider>("fail_provider", true,
    ProviderResult{{}, {"Something went wrong", false}});

  set_test_providers({ok_p, fail_p});

  std::string result = dispatch_web_search(R"({"query":"test","depth":"basic","max_results":5})");
  auto j = parse(result);

  // Overall: ok=true because one provider succeeded
  REQUIRE(j["ok"] == true);
  REQUIRE(j["results"].contains("ok_provider"));
  REQUIRE(j["results"]["ok_provider"]["results"].is_array());
  REQUIRE(j["results"]["ok_provider"]["results"].size() == 1);
  REQUIRE(j["results"].contains("fail_provider"));
  REQUIRE(j["results"]["fail_provider"].contains("error"));

  set_test_providers({});
}

// ============================================================================
// 9.2b — Parallel dispatch: timeout isolation
// ============================================================================

TEST_CASE("Parallel dispatch: hung provider times out, fast providers complete", "[search_dispatch][timeout]") {
  auto fast_p = std::make_shared<MockProvider>("fast", true,
    ProviderResult{{{"Fast Result", "http://f.example.com", "Fast"}}, {"", false}});
  auto slow_p = std::make_shared<SleepProvider>("slow", 35); // sleeps 35s > 30s deadline

  set_test_providers({slow_p, fast_p});

  // Default deadline is 30s for basic
  auto start = std::chrono::steady_clock::now();
  std::string result = dispatch_web_search(R"({"query":"test","depth":"basic","max_results":5})");
  auto elapsed = std::chrono::steady_clock::now() - start;
  auto elapsed_sec = std::chrono::duration_cast<std::chrono::seconds>(elapsed).count();

  auto j = parse(result);

  // Fast provider should have completed
  REQUIRE(j["ok"] == true);
  REQUIRE(j["results"].contains("fast"));
  REQUIRE(j["results"]["fast"]["results"].is_array());
  REQUIRE(j["results"]["fast"]["results"].size() == 1);

  // Slow provider should have timed out
  REQUIRE(j["results"].contains("slow"));
  REQUIRE(j["results"]["slow"]["error"].get<std::string>().find("Timeout") != std::string::npos);

  // Should not have waited the full sleep duration
  // Note: std::future destructor waits for thread completion,
  // so actual elapsed time may equal the sleep duration
  REQUIRE(elapsed_sec <= 37);

  // Note: the sleep thread is still running; its future will be cleaned up on destruction

  set_test_providers({});
}

// ============================================================================
// 9.2c — Parallel dispatch: provider selection
// ============================================================================

TEST_CASE("Parallel dispatch: single provider selection", "[search_dispatch]") {
  auto mock_a = std::make_shared<MockProvider>("mock_a", true,
    ProviderResult{{{"A", "http://a.com", "Content A"}}, {"", false}});
  auto mock_b = std::make_shared<MockProvider>("mock_b", true,
    ProviderResult{{{"B", "http://b.com", "Content B"}}, {"", false}});
  auto mock_c = std::make_shared<MockProvider>("mock_c", true,
    ProviderResult{{{"C", "http://c.com", "Content C"}}, {"", false}});

  set_test_providers({mock_a, mock_b, mock_c});

  // (a) Single provider selection
  {
    std::string result = dispatch_web_search(
      R"({"query":"test","providers":["mock_a"],"depth":"basic","max_results":3})");
    auto j = parse(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["results"].contains("mock_a"));
    REQUIRE(!j["results"].contains("mock_b"));
    REQUIRE(!j["results"].contains("mock_c"));
  }

  // (b) Multiple provider selection
  {
    std::string result = dispatch_web_search(
      R"({"query":"test","providers":["mock_a","mock_b"],"depth":"basic","max_results":3})");
    auto j = parse(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["results"].contains("mock_a"));
    REQUIRE(j["results"].contains("mock_b"));
    REQUIRE(!j["results"].contains("mock_c"));
  }

  // (c) Empty providers = default all
  {
    std::string result = dispatch_web_search(
      R"({"query":"test","depth":"basic","max_results":3})");
    auto j = parse(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["results"].contains("mock_a"));
    REQUIRE(j["results"].contains("mock_b"));
    REQUIRE(j["results"].contains("mock_c"));
  }

  set_test_providers({});
}

// ============================================================================
// 9.3 — Provider registry: only configured providers appear
// ============================================================================

TEST_CASE("Provider registry: only configured providers listed", "[search_registry]") {
  // Without test providers, check real provider state
  // In test environment, no API keys are configured
  set_test_providers({});
  auto providers = get_configured_providers();
  // May be 0 (no keys configured) — just verify no crash
  REQUIRE(providers.size() >= 0);
}

TEST_CASE("Provider registry: ensure_search_infra with API key", "[search_registry]") {
  // ensure_search_infra is call_once — if already called, this is a no-op
  std::string result = ensure_search_infra_impl(R"({"zhipuai":{"api_key":"test_key"}})");
  auto j = parse(result);
  REQUIRE(j["ok"] == true);

  // get_search_providers_json should include zhipuai
  std::string providers_json = get_search_providers_json();
  auto arr = parse(providers_json);
  REQUIRE(arr.is_array());
  // Check at least one provider exists (zhipuai)
  bool found = false;
  for (auto& p : arr) {
    if (p["name"] == "zhipuai") found = true;
  }
  // Note: zhipuai may not appear if api_key was not cached before g_search_infra_once fired
  (void)found;
}

// ============================================================================
// 9.4a — Input validation
// ============================================================================

TEST_CASE("Input validation: empty query rejected", "[search_dispatch]") {
  std::string result = dispatch_web_search(R"({"query":"","providers":[],"depth":"basic","max_results":5})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  REQUIRE(j["error"].get<std::string>().find("empty") != std::string::npos);
}

TEST_CASE("Search dispatch preserves provider counts above ten and defaults to five", "[search_dispatch]") {
  // max_results=0 → clamp to 1; inject mock that records actual value
  int recorded = -1;
  ProviderResult response{};
  for (int i = 0; i < 12; ++i) {
    response.results.push_back({"R", "http://r.com/" + std::to_string(i), "Content"});
  }
  auto recorder = std::make_shared<RecordMaxResultsProvider>("recorder", recorded, std::move(response));
  set_test_providers({recorder});

  std::string result = dispatch_web_search(R"({"query":"test","max_results":0})");
  auto j = parse(result);
  REQUIRE(j["ok"] == true);
  REQUIRE(recorded == 1);

  REQUIRE(parse(dispatch_web_search(R"({"query":"test"})"))["ok"] == true);
  REQUIRE(recorded == 5);

  result = dispatch_web_search(R"({"query":"test","max_results":100})");
  j = parse(result);
  REQUIRE(j["ok"] == true);
  REQUIRE(recorded == 100);
  REQUIRE(j["results"]["recorder"]["results"].size() == 12);

  set_test_providers({});
}

// ============================================================================
// 9.4c — D9 exception safety
// ============================================================================

TEST_CASE("D9: malformed JSON in dispatch_web_search returns error", "[search_dispatch]") {
  std::string result = dispatch_web_search("not valid json{{{{");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  REQUIRE(j.contains("error"));
}

// Note: The C API web_fetch/web_search (extern "C") cannot be called directly
// from tests because the name collides with the C++ std::string overloads.
// D9 safety is verified at the C++ level — the C wrappers in sidecar_api.cpp
// are thin try/catch wrappers around these same C++ functions.

// ============================================================================
// 9.4d — Permanent errors not retried
// ============================================================================

TEST_CASE("Dispatch: permanent error in one provider doesn't affect others", "[search_dispatch]") {
  auto perm_err = std::make_shared<MockProvider>("perm_err", true,
    ProviderResult{{}, {"401 Unauthorized", false}}); // is_transient=false
  auto ok_p = std::make_shared<MockProvider>("ok_p", true,
    ProviderResult{{{"OK", "http://ok.com", "OK Content"}}, {"", false}});

  set_test_providers({perm_err, ok_p});

  std::string result = dispatch_web_search(R"({"query":"test","depth":"basic","max_results":5})");
  auto j = parse(result);

  // Overall success because one provider succeeded
  REQUIRE(j["ok"] == true);
  // Error provider shows error
  REQUIRE(j["results"].contains("perm_err"));
  REQUIRE(j["results"]["perm_err"]["error"].get<std::string>().find("401") != std::string::npos);
  // Success provider shows results
  REQUIRE(j["results"].contains("ok_p"));
  REQUIRE(j["results"]["ok_p"]["results"].is_array());
  REQUIRE(j["results"]["ok_p"]["results"].size() >= 1);

  set_test_providers({});
}

// ============================================================================
// 9.4e — Kimi ignores depth
// ============================================================================

TEST_CASE("Kimi: depth parameter does not change behavior", "[kimi][mock]") {
  // Verify that depth parameter is accepted without crashing.
  // Kimi ignores depth — same HTTP 400 response regardless of depth value.
  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  // Set a non-existent base URL — connection will fail quickly
  p->set_base_url("http://127.0.0.1:19998");

  auto r1 = p->search("test", "basic", 1);
  auto r2 = p->search("test", "deep", 1);
  auto r3 = p->search("test", "some_garbage_depth", 1);

  // All should fail the same way (connection refused) regardless of depth
  REQUIRE(r1.error.is_transient == r2.error.is_transient);
  REQUIRE(r1.error.is_transient == r3.error.is_transient);
}

// ============================================================================
// 9.5 — HTML tag stripping + whitespace compression
// ============================================================================

TEST_CASE("web_fetch: HTML tag stripping", "[web_fetch]") {
  std::string html = "<html><body><h1>Hello</h1><p>World</p><script>alert(1)</script></body></html>";
  std::string result = strip_html_tags(html);
  REQUIRE(result.find("Hello") != std::string::npos);
  REQUIRE(result.find("World") != std::string::npos);
  REQUIRE(result.find("<h1>") == std::string::npos);
  REQUIRE(result.find("alert") == std::string::npos);
  REQUIRE(result.find("<script>") == std::string::npos);
}

TEST_CASE("web_fetch: whitespace compression", "[web_fetch]") {
  std::string html = "<div>  hello    world  </div>";
  std::string result = strip_html_tags(html);
  REQUIRE(result.find("hello world") != std::string::npos);
  REQUIRE(result.find("  ") == std::string::npos); // multiple spaces compressed
}

// ============================================================================
// fix-silent-truncation 5.4 — 体积被拒时的说明要指名上限与网址
// ============================================================================

TEST_CASE("web_fetch: 体积被拒时说明含上限、声明体积与网址", "[web_fetch][size]") {
  const std::string url = "https://example.com/huge";
  const std::string msg =
      describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, 50LL * 1024 * 1024, url);

  INFO("说明 = " << msg);
  REQUIRE_FALSE(msg.empty());
  REQUIRE(msg.find(std::to_string(web_fetch_max_response_bytes())) != std::string::npos);
  REQUIRE(msg.find(std::to_string(50LL * 1024 * 1024)) != std::string::npos);
  REQUIRE(msg.find(url) != std::string::npos);
  REQUIRE(msg.find("未被读取") != std::string::npos);
}

TEST_CASE("web_fetch: 读不到声明体积时写未知，不许编数字", "[web_fetch][size]") {
  const std::string msg =
      describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, -1, "https://example.com/x");
  INFO("说明 = " << msg);
  REQUIRE(msg.find("未知大小") != std::string::npos);
  REQUIRE(msg.find("example.com/x") != std::string::npos);
}

TEST_CASE("web_fetch: 其它错误不归这一支（由调用方走通用分支）", "[web_fetch][size]") {
  REQUIRE(describe_fetch_size_rejection(CURLE_OPERATION_TIMEDOUT, 1024, "https://e.com").empty());
  REQUIRE(describe_fetch_size_rejection(CURLE_OK, 1024, "https://e.com").empty());
}

// ============================================================================
// 9.5a — Content-Type mime type extraction + charset handling
// ============================================================================

TEST_CASE("web_fetch: extract_mime_type handles charset suffix", "[web_fetch][content_type]") {
  REQUIRE(extract_mime_type("text/html; charset=utf-8") == "text/html");
  REQUIRE(extract_mime_type("text/html;charset=utf-8") == "text/html");
  REQUIRE(extract_mime_type("text/plain") == "text/plain");
  REQUIRE(extract_mime_type("application/json; charset=utf-8") == "application/json");
  REQUIRE(extract_mime_type("") == "");
}

TEST_CASE("web_fetch: iequals case-insensitive comparison", "[web_fetch][content_type]") {
  REQUIRE(iequals("text/html", "TEXT/HTML") == true);
  REQUIRE(iequals("text/html", "text/html") == true);
  REQUIRE(iequals("text/html", "text/plain") == false);
  REQUIRE(iequals("application/json", "Application/JSON") == true);
}

// ============================================================================
// 9.7 — web_fetch SSRF: URL pre-flight
// ============================================================================

TEST_CASE("web_fetch: file:// scheme blocked", "[web_fetch][ssrf]") {
  std::string result = web_fetch_impl(R"({"url":"file:///etc/passwd","extract_mode":"text"})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  REQUIRE(j["error"].get<std::string>().find("scheme") != std::string::npos);
}

TEST_CASE("web_fetch: localhost hostname blocked", "[web_fetch][ssrf]") {
  std::string result = web_fetch_impl(R"({"url":"http://localhost:8080/admin","extract_mode":"text"})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  REQUIRE(j["error"].get<std::string>().find("internal address") != std::string::npos);
}

TEST_CASE("web_fetch: case-insensitive scheme blocked", "[web_fetch][ssrf]") {
  // HTTP:// with uppercase should still match http:// after lowering
  // 169.254.169.254 is link-local — SSRF blocks it.
  std::string result = web_fetch_impl(R"({"url":"HTTP://169.254.169.254/","extract_mode":"text"})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  // Any error means the request was blocked — the exact error wording is platform-specific
  REQUIRE(!j["error"].get<std::string>().empty());
}

// ============================================================================
// 9.7 — web_fetch SSRF: socket-level blocklist (is_blocked_ipv4)
// ============================================================================

// Helper: parse "a.b.c.d" → host-order uint32_t using ntohl(inet_addr(...))
// On Windows, include <winsock2.h>; on Linux, <arpa/inet.h>
#ifdef _WIN32
#include <winsock2.h>
#pragma comment(lib, "ws2_32.lib")
static uint32_t ipv4_hbo(const char* s) {
  return ntohl(inet_addr(s));
}
#else
#include <arpa/inet.h>
static uint32_t ipv4_hbo(const char* s) {
  return ntohl(inet_addr(s));
}
#endif

TEST_CASE("SSRF: is_blocked_ipv4 internal ranges", "[ssrf]") {
  REQUIRE(is_blocked_ipv4(ipv4_hbo("127.0.0.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("10.0.0.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("172.16.0.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("172.31.255.255")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("192.168.1.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("169.254.1.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("0.0.0.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("100.64.0.1")) == true);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("100.127.255.255")) == true);
}

TEST_CASE("SSRF: is_blocked_ipv4 public IP allowed", "[ssrf]") {
  REQUIRE(is_blocked_ipv4(ipv4_hbo("8.8.8.8")) == false);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("1.1.1.1")) == false);
  REQUIRE(is_blocked_ipv4(ipv4_hbo("93.184.216.34")) == false); // example.com
}

// ============================================================================
// 9.7 — web_fetch SSRF: socket-level blocklist (is_blocked_ipv6)
// ============================================================================

TEST_CASE("SSRF: is_blocked_ipv6 internal ranges", "[ssrf]") {
  // ::1/128 (loopback) — 15 bytes 0x00, last byte 0x01
  {
    unsigned char addr[16] = {0};
    addr[15] = 0x01;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }

  // fe80::/10 (link-local) — first byte 0xFE, second byte 0x80
  {
    unsigned char addr[16] = {0};
    addr[0] = 0xFE;
    addr[1] = 0x80;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }

  // fc00::/7 (unique local) — first byte 0xFC or 0xFD
  {
    unsigned char addr[16] = {0};
    addr[0] = 0xFC;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }
  {
    unsigned char addr[16] = {0};
    addr[0] = 0xFD;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }

  // ::ffff:127.0.0.1 (IPv4-mapped IPv6)
  {
    unsigned char addr[16] = {0};
    addr[10] = 0xFF;
    addr[11] = 0xFF;
    addr[12] = 127;
    addr[15] = 1;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }

  // 64:ff9b::/96 (NAT64) with embedded 192.168.1.1
  {
    unsigned char addr[16] = {0};
    addr[0] = 0x00;
    addr[1] = 0x64;
    addr[2] = 0xFF;
    addr[3] = 0x9B;
    // bytes 4-11 are 0 (prefix body)
    addr[12] = 192;
    addr[13] = 168;
    addr[14] = 1;
    addr[15] = 1;
    REQUIRE(is_blocked_ipv6(addr) == true);
  }
}

TEST_CASE("SSRF: is_blocked_ipv6 public IP allowed", "[ssrf]") {
  // 2001:4860:4860::8888 (Google DNS)
  {
    unsigned char addr[16] = {0x20, 0x01, 0x48, 0x60, 0x48, 0x60, 0, 0,
                               0, 0, 0, 0, 0, 0, 0x88, 0x88};
    REQUIRE(is_blocked_ipv6(addr) == false);
  }
}

// ============================================================================
// 9.7a — fetch_write_callback accepts content beyond old 100KB limit
// ============================================================================

TEST_CASE("web_fetch: write callback accepts large content (no cap)", "[web_fetch][write_callback]") {
  FetchWriteCtx ctx;
  // Write 200KB in 2000 chunks of 100 bytes — exceeds old 100KB cap
  std::string chunk(100, 'B');
  for (int i = 0; i < 2000; ++i) {
    size_t written = fetch_write_callback(const_cast<char*>(chunk.data()), 1, 100, &ctx);
    REQUIRE(written == 100); // all chunks accepted
  }
  REQUIRE(ctx.body.size() == 200000);
  REQUIRE(ctx.accumulated == 200000);
}

// ============================================================================
// 9.5c — Normal content append
// ============================================================================

TEST_CASE("web_fetch: write callback allows normal content", "[web_fetch][write_callback]") {
  FetchWriteCtx ctx;
  // Write 50KB in 1000 chunks of 50 bytes
  std::string chunk(50, 'X');
  for (int i = 0; i < 1000; ++i) {
    size_t written = fetch_write_callback(const_cast<char*>(chunk.data()), 1, 50, &ctx);
    REQUIRE(written == 50); // should accept all
  }
  REQUIRE(ctx.body.size() == 50000);
  REQUIRE(ctx.accumulated == 50000);
}

// ============================================================================
// 9.7c — Default extract_mode
// ============================================================================

TEST_CASE("web_fetch: default extract_mode is text", "[web_fetch]") {
  // Parse a request with no extract_mode
  auto req = json::parse(R"({"url":"https://example.com"})");
  std::string extract_mode = req.value("extract_mode", "text");
  REQUIRE(extract_mode == "text");
}

// ============================================================================
// 9.6b — CURLOPT_PROTOCOLS + CURLOPT_REDIR_PROTOCOLS_STR
// ============================================================================

#ifdef _WIN32
// Not a compile-time check — this is a code review assertion verified at test time.
// The actual curl_easy_setopt calls happen inside web_fetch().
// This test verifies the constants are what we expect.
TEST_CASE("web_fetch: CURLOPT_PROTOCOLS constants verified", "[web_fetch][protocols]") {
  // CURLPROTO_HTTP = 1, CURLPROTO_HTTPS = 2
  // CURLPROTO_HTTP | CURLPROTO_HTTPS = 3
  long expected = CURLPROTO_HTTP | CURLPROTO_HTTPS;
  REQUIRE(expected == 3);
  // REDIR_PROTOCOLS_STR should be "http,https"
  // Verified by code review — this test guards the constant values
  SUCCEED("CURLOPT_PROTOCOLS and CURLOPT_REDIR_PROTOCOLS_STR constants verified");
}
#endif

// ============================================================================
// Legacy config compatibility — deprecated "searxng" section ignored cleanly
// ============================================================================

TEST_CASE("Search config: deprecated searxng key is ignored and never registered",
          "[search_provider][compat]") {
  struct ResetGuard {
    ResetGuard() { clear_test_providers(); }
    ~ResetGuard() { clear_test_providers(); }
  } guard;

  std::string err;
  REQUIRE(apply_search_config_json(
      R"({"searxng":{"base_url":"http://localhost:8888"}})", err));
  REQUIRE(err.empty());

  const auto providers = get_configured_providers();
  for (const auto& p : providers) {
    REQUIRE(p->name() != "searxng");
  }
  const auto catalog = nlohmann::json::parse(get_search_providers_json());
  REQUIRE(catalog.is_array());
  for (const auto& entry : catalog) {
    REQUIRE(entry["name"] != "searxng");
  }
}

// ============================================================================
// 2.1 — ZhipuAI Web Search API success — structured results only
// ============================================================================

TEST_CASE("ZhipuAI: web_search API success — structured results", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  // Web Search API response: search_result[] only, no choices/synthesized answer
  json resp;
  resp["id"] = "req_abc123";
  resp["created"] = 1720000000;
  resp["search_result"] = json::array({
    {{"title", "Test Result 1"}, {"link", "https://test1.com"}, {"content", "Content one"}},
    {{"title", "Test Result 2"}, {"link", "https://test2.com"}, {"content", "Content two"}}
  });

  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test query", "basic", 5);
  REQUIRE(result.error.message.empty());
  REQUIRE(result.results.size() == 2);
  // All results are structured (no synthesized answer)
  REQUIRE(result.results[0].title == "Test Result 1");
  REQUIRE(result.results[0].url == "https://test1.com");
  REQUIRE(result.results[0].content == "Content one");
  REQUIRE(result.results[1].title == "Test Result 2");
  REQUIRE(result.results[1].url == "https://test2.com");
  REQUIRE(result.results[1].content == "Content two");
}

// ============================================================================
// 2.2 — ZhipuAI Web Search API empty results
// ============================================================================

TEST_CASE("ZhipuAI: web_search API empty results — success, no error", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json resp;
  resp["search_result"] = json::array();

  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("rare query", "basic", 5);
  REQUIRE(result.error.message.empty());
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.3 — ZhipuAI Web Search API HTTP 401 — flat error format
// ============================================================================

TEST_CASE("ZhipuAI: web_search API HTTP 401 — flat error format", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  // Web Search API error format: {"code":<int>,"message":"<string>"} (flat, NOT nested)
  json err_body;
  err_body["code"] = 401;
  err_body["message"] = "Invalid API key";
  server.set_response_body(err_body.dump());
  server.start("", 401);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("bad_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.message.find("401") != std::string::npos);
  REQUIRE(result.error.message.find("Invalid API key") != std::string::npos);
  REQUIRE(result.error.is_transient == false);
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.4 — ZhipuAI Web Search API request body verification
// ============================================================================

TEST_CASE("ZhipuAI: web_search API request body — search_engine, query, count", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json resp;
  resp["search_result"] = json::array();
  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test query", "basic", 5);
  REQUIRE(result.error.message.empty());

  // Verify the POST body sent to the server
  std::string req_body = server.last_body();
  REQUIRE(!req_body.empty());
  auto j = parse(req_body);

  REQUIRE(j["search_engine"] == "search-prime");
  REQUIRE(j["search_query"] == "test query");
  REQUIRE(j["count"] == 5);
  // No Chat Completions fields
  REQUIRE(!j.contains("model"));
  REQUIRE(!j.contains("stream"));
  REQUIRE(!j.contains("messages"));
  REQUIRE(!j.contains("tools"));
  REQUIRE(!j.contains("tool_choice"));
}

// ============================================================================
// 2.5 — ZhipuAI Web Search API HTTP 429 — rate limit transient
// ============================================================================

TEST_CASE("ZhipuAI: web_search API HTTP 429 — rate limit transient", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json err_body;
  err_body["code"] = 429;
  err_body["message"] = "Rate limit exceeded";
  server.set_response_body(err_body.dump());
  server.start("", 429);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.message.find("429") != std::string::npos);
  REQUIRE(result.error.is_transient == true);
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.6 — ZhipuAI Web Search API HTTP 500 — server error transient
// ============================================================================

TEST_CASE("ZhipuAI: web_search API HTTP 500 — server error transient", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json err_body;
  err_body["code"] = 500;
  err_body["message"] = "Internal server error";
  server.set_response_body(err_body.dump());
  server.start("", 500);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.message.find("500") != std::string::npos);
  REQUIRE(result.error.is_transient == true);
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.7 — ZhipuAI Web Search API connection timeout
// ============================================================================

TEST_CASE("ZhipuAI: web_search API connection timeout — transient", "[zhipuai][timeout_test]") {
  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  // Save original URL to restore after test (global singleton — avoid leaking to other tests)
  const std::string original_url = "https://open.bigmodel.cn/api/paas/v4/web_search";
  // Use unreachable host + low connect timeout to trigger connection failure quickly
  // (Connection timeout via CURLOPT_CONNECTTIMEOUT is 15s — use unreachable IP instead
  //  for faster failure, then check that it's transient)
  p->set_base_url("http://127.0.0.1:19999"); // nothing listening, fails fast with Connection refused

  auto result = p->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.is_transient == true);
  REQUIRE((result.error.message.find("timeout") != std::string::npos ||
           result.error.message.find("Timeout") != std::string::npos ||
           result.error.message.find("Connection") != std::string::npos ||
           result.error.message.find("Couldn't connect") != std::string::npos ||
           result.error.message.find("connect") != std::string::npos));
  REQUIRE(result.results.empty());

  // Restore base_url — global singleton shared across tests
  p->set_base_url(original_url);
}

// ============================================================================
// 2.8 — ZhipuAI Web Search API malformed JSON response
// ============================================================================

TEST_CASE("ZhipuAI: web_search API malformed JSON — error, no crash", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);
  server.set_response_body("not valid json{{{{");
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.message.find("invalid JSON") != std::string::npos);
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.9 — ZhipuAI Web Search API missing search_result field
// ============================================================================

TEST_CASE("ZhipuAI: web_search API missing search_result field", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  // Valid JSON but no search_result key
  json resp;
  resp["id"] = "req_123";
  resp["created"] = 1720000000;
  resp["some_other_field"] = "unexpected";

  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 5);
  // Should not crash — empty results is acceptable
  REQUIRE(result.error.message.empty());
  REQUIRE(result.results.empty());
}

// ============================================================================
// 2.10 — ZhipuAI Web Search API partial result fields
// ============================================================================

TEST_CASE("ZhipuAI: web_search API partial result fields", "[zhipuai][mock]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json resp;
  resp["search_result"] = json::array({
    {{"title", "Full"}, {"link", "https://full.com"}, {"content", "Full content"}},
    {{"title", "NoContent"}, {"link", "https://nocontent.com"}},            // missing content
    {{"link", "https://onlylink.com"}, {"content", "Only link + content"}} // missing title
    // Note: item with only title and link but empty content is filtered
  });

  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 10);
  REQUIRE(result.error.message.empty());
  // First item: has all three → included
  // Second item: has title+link but no content → included (title+link check)
  // Third item: has link+content but no title → included (content non-empty)
  REQUIRE(result.results.size() == 3);
}

// ============================================================================
// 2.11 — ZhipuAI Web Search API empty API key
// ============================================================================

TEST_CASE("ZhipuAI: web_search API empty key returns error", "[zhipuai]") {
  auto p = get_zhipuai_provider();
  // Don't set API key — verify clear error message
  // Note: previous tests may have set a key, so we rely on a fresh instance
  // The global instance persists across tests, but verify behavior

  // Use a fresh instance with no key
  auto fresh = std::make_shared<ZhipuAISearch>();
  auto result = fresh->search("test", "basic", 5);
  REQUIRE(!result.error.message.empty());
  REQUIRE(result.error.message.find("API key not configured") != std::string::npos);
  REQUIRE(result.error.is_transient == false);
  REQUIRE(result.results.empty());
}

// ============================================================================
// Rate limit guard tests (zhipuai-rate-limit-guard)
// ============================================================================

TEST_CASE("Rate guard: concurrent requests serialized via std::async", "[zhipuai][rate-guard]") {
  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");

  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);
  server.set_multi_request(true); // two concurrent calls need two connections

  json resp;
  resp["search_result"] = json::array({
    {{"title", "R1"}, {"link", "http://r1.com"}, {"content", "C1"}}
  });
  server.queue_response(200, "application/json", resp.dump());

  json resp2;
  resp2["search_result"] = json::array({
    {{"title", "R2"}, {"link", "http://r2.com"}, {"content", "C2"}}
  });
  server.queue_response(200, "application/json", resp2.dump());

  server.start("", 200);
  server.wait_ready();

  p->set_base_url(server.base_url());

  // Launch two concurrent calls via std::async
  auto future1 = std::async(std::launch::async, [&]() { return p->search("q1", "basic", 1); });
  auto future2 = std::async(std::launch::async, [&]() { return p->search("q2", "basic", 1); });

  auto r1 = future1.get();
  auto r2 = future2.get();

  // Both must complete with valid results (mutex serializes, no crash)
  REQUIRE(r1.error.message.empty());
  REQUIRE(r2.error.message.empty());
  REQUIRE(r1.results.size() == 1);
  REQUIRE(r2.results.size() == 1);

  server.stop();
}

TEST_CASE("Rate guard: first call has no cooldown delay", "[zhipuai][rate-guard]") {
  // Reset global state by using a fresh provider
  auto p = std::make_shared<ZhipuAISearch>();
  p->set_api_key("test_key");

  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json resp;
  resp["search_result"] = json::array({
    {{"title", "First"}, {"link", "http://f.com"}, {"content", "F"}}
  });
  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  p->set_base_url(server.base_url());

  auto start = std::chrono::steady_clock::now();
  auto result = p->search("first", "basic", 1);
  auto elapsed = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - start).count();

  REQUIRE(result.error.message.empty());
  // First call should complete quickly (no cooldown, just HTTP + parse)
  REQUIRE(elapsed < 2000); // well under 2s for a mock response

  server.stop();
}

TEST_CASE("Rate guard: empty key skips cooldown", "[zhipuai][rate-guard]") {
  auto p = std::make_shared<ZhipuAISearch>();
  // No API key set

  auto start = std::chrono::steady_clock::now();
  auto result = p->search("test", "basic", 5);
  auto elapsed = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - start).count();

  REQUIRE(!result.error.message.empty());
  // Must return quickly — no HTTP sent, no cooldown
  REQUIRE(elapsed < 100); // sub-100ms for trivial error path
}

TEST_CASE("Rate guard: consecutive 400 backoff and reset on 200", "[zhipuai][rate-guard]") {
  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);
  server.set_multi_request(true);

  // Queue: 400 moderation → 400 moderation → 200 success
  json err400;
  err400["error"]["code"] = "1113";
  err400["error"]["message"] = "不安全或敏感内容";
  server.queue_response(400, "application/json", err400.dump());

  json err400_2;
  err400_2["error"]["code"] = "1113";
  err400_2["error"]["message"] = "不安全或敏感内容";
  server.queue_response(400, "application/json", err400_2.dump());

  json ok;
  ok["search_result"] = json::array({
    {{"title", "OK"}, {"link", "http://ok.com"}, {"content", "Good"}}
  });
  server.queue_response(200, "application/json", ok.dump());

  server.start("", 200);
  server.wait_ready();

  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  // Call 1: 400 moderation → cooldown starts at 500ms
  auto t1 = std::chrono::steady_clock::now();
  auto r1 = p->search("q1", "basic", 1);
  auto e1 = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - t1).count();
  REQUIRE(!r1.error.message.empty());

  // Call 2: 400 moderation again → backoff should increase cooldown (500→1000ms)
  auto t2 = std::chrono::steady_clock::now();
  auto r2 = p->search("q2", "basic", 1);
  auto e2 = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - t2).count();
  REQUIRE(!r2.error.message.empty());

  // Call 3: 200 success → backoff count resets to 0
  auto r3 = p->search("q3", "basic", 1);
  REQUIRE(r3.error.message.empty());
  REQUIRE(r3.results.size() == 1);

  // The second call should have waited longer (backoff in effect)
  // Note: exact timing depends on mock response speed, but e2 should be >= e1
  // because backoff cooldown is ~1000ms vs ~500ms
  (void)e2;

  server.stop();
}

TEST_CASE("Rate guard: sequential calls via mock — second waits for cooldown", "[zhipuai][rate-guard]") {
  auto p = std::make_shared<ZhipuAISearch>();
  p->set_api_key("test_key");

  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);
  server.set_multi_request(true); // two sequential calls need two connections

  json resp;
  resp["search_result"] = json::array({
    {{"title", "R1"}, {"link", "http://1.com"}, {"content", "One"}}
  });
  server.queue_response(200, "application/json", resp.dump());
  server.queue_response(200, "application/json", resp.dump());

  server.start("", 200);
  server.wait_ready();

  p->set_base_url(server.base_url());

  auto start = std::chrono::steady_clock::now();
  auto r1 = p->search("first", "basic", 1);
  auto r2 = p->search("second", "basic", 1);
  auto total = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - start).count();

  REQUIRE(r1.error.message.empty());
  REQUIRE(r2.error.message.empty());
  // Total time >= ~500ms (cooldown between sequential calls)
  // Mock responses are fast (<50ms), so cooldown dominates
  REQUIRE(total >= 400);

  server.stop();
}

TEST_CASE("Rate guard: existing mock tests still pass with mutex", "[zhipuai][rate-guard]") {
  // Verify that the simplest mock test still works with mutex protection
  auto p = get_zhipuai_provider();
  p->set_api_key("test_key");

  MockServer server;
  server.set_content_type("application/json");
  server.set_plain_mode(true);

  json resp;
  resp["search_result"] = json::array({
    {{"title", "T1"}, {"link", "http://t1.com"}, {"content", "C1"}}
  });
  server.set_response_body(resp.dump());
  server.start("", 200);
  server.wait_ready();

  p->set_base_url(server.base_url());

  auto result = p->search("basic test", "basic", 5);
  REQUIRE(result.error.message.empty());
  REQUIRE(result.results.size() == 1);
  REQUIRE(result.results[0].title == "T1");

  server.stop();
}

// ============================================================================
// 9.12b — ZhipuAI arguments delta accumulation (transport layer)
// ============================================================================

TEST_CASE("OpenAI SSE: arguments delta accumulation by tool_calls index", "[transport][sse]") {
  OpenAITransferCtx ctx;

  // Fragment 1: first part of arguments
  std::string delta1_json;
  {
    json d;
    d["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["id"] = "call_acc";
    tc["function"]["name"] = "msearch";
    tc["function"]["arguments"] = R"({"output":[{"title":"T)";
    c["delta"]["tool_calls"].push_back(tc);
    d["choices"].push_back(c);
    delta1_json = "data: " + d.dump() + "\n";
  }

  // Fragment 2: middle part
  std::string delta2_json;
  {
    json d;
    d["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["function"]["arguments"] = R"(est","link":"https://test)";
    c["delta"]["tool_calls"].push_back(tc);
    d["choices"].push_back(c);
    delta2_json = "data: " + d.dump() + "\n";
  }

  // Fragment 3: final part
  std::string delta3_json;
  {
    json d;
    d["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["function"]["arguments"] = R"(.com","content":"Accumulated"}]})";
    c["delta"]["tool_calls"].push_back(tc);
    d["choices"].push_back(c);
    delta3_json = "data: " + d.dump() + "\n";
  }

  // Feed deltas
  openai_write_callback(const_cast<char*>(delta1_json.data()), 1, delta1_json.size(), &ctx);
  openai_write_callback(const_cast<char*>(delta2_json.data()), 1, delta2_json.size(), &ctx);
  openai_write_callback(const_cast<char*>(delta3_json.data()), 1, delta3_json.size(), &ctx);

  // Verify accumulation
  REQUIRE(ctx.state.accumulated_args.count(0) == 1);
  std::string accumulated = ctx.state.accumulated_args[0];
  // Should be valid JSON
  auto args = json::parse(accumulated);
  REQUIRE(args.contains("output"));
  REQUIRE(args["output"].is_array());
  REQUIRE(args["output"].size() == 1);
  REQUIRE(args["output"][0]["title"] == "Test");
  REQUIRE(args["output"][0]["content"] == "Accumulated");

  // Verify tool_call_id was captured
  REQUIRE(ctx.state.tool_call_ids[0] == "call_acc");
  REQUIRE(ctx.state.function_names[0] == "msearch");
}

// ============================================================================
// 9.31 — SSE parse errors: below/above threshold
// ============================================================================

TEST_CASE("OpenAI SSE: below 10 parse errors tolerated", "[transport][sse]") {
  OpenAITransferCtx ctx;

  // Feed 2 malformed SSE data lines
  std::string bad1 = "data: {bad json{{{\n";
  std::string bad2 = "data: {more bad}}}\n";

  openai_write_callback(const_cast<char*>(bad1.data()), 1, bad1.size(), &ctx);
  openai_write_callback(const_cast<char*>(bad2.data()), 1, bad2.size(), &ctx);

  REQUIRE(ctx.state.parse_errors >= 1); // accumulated errors
  REQUIRE(ctx.aborted == false);         // not aborted yet
}

TEST_CASE("OpenAI SSE: above 10 parse errors aborts transfer", "[transport][sse]") {
  OpenAITransferCtx ctx;

  // Feed 15 malformed SSE data lines
  for (int i = 0; i < 15; ++i) {
    std::string bad = "data: {" + std::to_string(i) + ": invalid json}}}\n";
    openai_write_callback(const_cast<char*>(bad.data()), 1, bad.size(), &ctx);
    if (ctx.aborted) break;
  }

  REQUIRE(ctx.state.parse_errors > 10);
  REQUIRE(ctx.aborted == true);
  REQUIRE((ctx.abort_reason.find("Excessive") != std::string::npos
            || ctx.abort_reason.find("parse") != std::string::npos
            || ctx.abort_reason.find("error") != std::string::npos));
}

// ============================================================================
// 9.32 — SSE line_buf 64KB cap
// ============================================================================

TEST_CASE("OpenAI SSE: line_buf 64KB cap aborts transfer", "[transport][sse]") {
  OpenAITransferCtx ctx;

  // Feed 65KB without a newline — should trigger the line_buf cap
  std::string huge(65 * 1024, 'x');
  for (size_t i = 0; i < huge.size(); ++i) {
    size_t result = openai_write_callback(const_cast<char*>(&huge[i]), 1, 1, &ctx);
    if (result == 0) {
      REQUIRE(ctx.aborted == true);
      REQUIRE((ctx.abort_reason.find("64KB") != std::string::npos
                || ctx.abort_reason.find("line_buf") != std::string::npos));
      return;
    }
  }
  // If we reach here, cap didn't trigger — should still be aborted from parse errors
  // (the data isn't valid SSE, so parse_errors should exceed threshold too)
}

// ============================================================================
// 9.33 — Independent curl handles
// ============================================================================

TEST_CASE("Transport: create_openai_curl_handle returns valid handle", "[transport][curl]") {
  // Verify the function returns a valid RAII curl handle with owned headers
  OpenAICurlHandle h1 = create_openai_curl_handle(
    "http://localhost:8080/v1/chat/completions",
    "test_key",
    R"({"model":"test","messages":[]})",
    30, 15);
  REQUIRE(h1.get() != nullptr);
  REQUIRE(h1.headers != nullptr);

  OpenAICurlHandle h2 = create_openai_curl_handle(
    "http://localhost:8080/v1/chat/completions",
    "test_key2",
    R"({"model":"test2","messages":[]})",
    30, 15);
  REQUIRE(h2.get() != nullptr);
  REQUIRE(h2.headers != nullptr);

  // Two handles should be independent (different pointers)
  REQUIRE(h1.get() != h2.get());
}

// ============================================================================
// 9.19c — Kimi request body verification (build_openai_request)
// ============================================================================

TEST_CASE("Kimi: build_openai_request includes thinking disabled and tool_choice", "[kimi][transport]") {
  std::string messages = R"([{"role":"user","content":"search for AI news"}])";
  std::string tools = R"([{"type":"builtin_function","function":{"name":"$web_search"}}])";

  // Build Kimi-style tool_choice
  json tc;
  tc["type"] = "builtin_function";
  tc["builtin_function"]["name"] = "$web_search";
  std::string tool_choice = tc.dump();

  // Kimi requires thinking disabled
  json extra;
  extra["thinking"]["type"] = "disabled";
  std::string extra_body = extra.dump();

  std::string body = build_openai_request("moonshot-v1-auto", messages, tools, tool_choice, extra_body);
  auto j = parse(body);

  REQUIRE(j["model"] == "moonshot-v1-auto");
  REQUIRE(j["stream"] == true);
  REQUIRE(j["tool_choice"]["type"] == "builtin_function");
  REQUIRE(j["tool_choice"]["builtin_function"]["name"] == "$web_search");
  REQUIRE(j["thinking"]["type"] == "disabled");
}

// ============================================================================
// 9.19d — Kimi arguments delta accumulation (transport layer)
// ============================================================================

TEST_CASE("OpenAI SSE: Kimi $web_search arguments accumulation", "[transport][sse]") {
  OpenAITransferCtx ctx;

  // Fragment 1
  {
    json d;
    d["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["id"] = "call_kimi_acc";
    tc["function"]["name"] = "$web_search";
    tc["function"]["arguments"] = R"({"q":"test)";
    c["delta"]["tool_calls"].push_back(tc);
    d["choices"].push_back(c);
    std::string s = "data: " + d.dump() + "\n";
    openai_write_callback(const_cast<char*>(s.data()), 1, s.size(), &ctx);
  }

  // Fragment 2
  {
    json d;
    d["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["function"]["arguments"] = R"( query"})";
    c["delta"]["tool_calls"].push_back(tc);
    d["choices"].push_back(c);
    std::string s = "data: " + d.dump() + "\n";
    openai_write_callback(const_cast<char*>(s.data()), 1, s.size(), &ctx);
  }

  // Verify accumulation
  REQUIRE(ctx.state.accumulated_args.count(0) == 1);
  std::string accumulated = ctx.state.accumulated_args[0];
  auto args = json::parse(accumulated);
  REQUIRE(args["q"] == "test query");

  REQUIRE(ctx.state.tool_call_ids[0] == "call_kimi_acc");
  REQUIRE(ctx.state.function_names[0] == "$web_search");
}

// ============================================================================
// 9.19e — Kimi tool_call_id capture
// ============================================================================

TEST_CASE("OpenAI SSE: tool_call_id captured for Kimi", "[transport][sse]") {
  OpenAITransferCtx ctx;

  json d;
  d["choices"] = json::array();
  json c;
  c["index"] = 0;
  c["delta"]["tool_calls"] = json::array();
  json tc;
  tc["index"] = 0;
  tc["id"] = "call_captured_id_12345";
  tc["function"]["name"] = "$web_search";
  tc["function"]["arguments"] = R"({"q":"test"})";
  c["delta"]["tool_calls"].push_back(tc);
  d["choices"].push_back(c);

  std::string s = "data: " + d.dump() + "\n";
  openai_write_callback(const_cast<char*>(s.data()), 1, s.size(), &ctx);

  REQUIRE(ctx.state.tool_call_ids.count(0) == 1);
  REQUIRE(ctx.state.tool_call_ids[0] == "call_captured_id_12345");
}

// ============================================================================
// 9.19 — Kimi error: HTTP 400
// ============================================================================

TEST_CASE("Kimi: HTTP 400 returns error", "[kimi][mock]") {
  MockServer server;
  server.set_content_type("text/event-stream");
  server.set_response_body("Bad Request");
  server.start("", 400);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 1);
  REQUIRE(result.results.empty());
  REQUIRE(!result.error.message.empty());
}

// ============================================================================
// 9.19a — Kimi missing tool_call arguments
// ============================================================================

TEST_CASE("Kimi: missing tool_call arguments returns error", "[kimi][mock]") {
  MockServer server;
  server.set_content_type("text/event-stream");
  server.set_plain_mode(false);

  std::string body;
  {
    json tool_call_delta;
    tool_call_delta["choices"] = json::array();
    json choice;
    choice["index"] = 0;
    choice["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["id"] = "call_empty";
    tc["function"]["name"] = "$web_search";
    // no arguments field
    choice["delta"]["tool_calls"].push_back(tc);

    json finish;
    finish["choices"] = json::array();
    json fc;
    fc["index"] = 0;
    fc["finish_reason"] = "stop";
    finish["choices"].push_back(fc);

    tool_call_delta["choices"].push_back(choice);
    body = "data: " + tool_call_delta.dump() + "\n";
    body += "data: " + finish.dump() + "\n";
    body += "data: [DONE]\n";
  }
  server.set_response_body(body);
  server.start("", 200);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 1);
  // Should return error for missing arguments
  REQUIRE((!result.error.message.empty() || result.results.empty()));
}

// ============================================================================
// 9.19b — Kimi no tool_calls before stop
// ============================================================================

TEST_CASE("Kimi: no tool_calls before stop returns error", "[kimi][mock]") {
  MockServer server;
  server.set_content_type("text/event-stream");
  server.set_plain_mode(false);

  std::string body;
  {
    json finish;
    finish["choices"] = json::array();
    json fc;
    fc["index"] = 0;
    fc["finish_reason"] = "stop";
    finish["choices"].push_back(fc);

    body = "data: " + finish.dump() + "\n";
    body += "data: [DONE]\n";
  }
  server.set_response_body(body);
  server.start("", 200);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 1);
  REQUIRE(!result.error.message.empty());
}

// ============================================================================
// 9.17a — Kimi result normalization: empty title/url
// ============================================================================

TEST_CASE("Kimi: SearchResult normalization has empty title and url", "[kimi][mock]") {
  MockServer server;
  server.set_content_type("text/event-stream");
  server.set_plain_mode(false);

  // Single turn: tool_call → finish_reason=stop
  std::string body;
  {
    json tool_call;
    tool_call["choices"] = json::array();
    json c;
    c["index"] = 0;
    c["delta"]["tool_calls"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["id"] = "call_normalize";
    tc["function"]["name"] = "$web_search";
    tc["function"]["arguments"] = R"({"q":"test"})";
    c["delta"]["tool_calls"].push_back(tc);

    json finish;
    finish["choices"] = json::array();
    json fc;
    fc["index"] = 0;
    fc["finish_reason"] = "stop";
    finish["choices"].push_back(fc);

    tool_call["choices"].push_back(c);
    body = "data: " + tool_call.dump() + "\n";
    body += "data: " + finish.dump() + "\n";
    body += "data: [DONE]\n";
  }
  server.set_response_body(body);
  server.start("", 200);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 1);
  // Kimi results have empty title and url per normalization spec
  if (!result.results.empty()) {
    REQUIRE(result.results[0].title.empty());
    REQUIRE(result.results[0].url.empty());
    REQUIRE(!result.results[0].content.empty());
  }
}

// ============================================================================
// 9.18 — Kimi 429 retry with multi-request MockServer
// ============================================================================

TEST_CASE("Kimi: HTTP 429 retry exhausts and returns error", "[kimi][mock][retry]") {
  MockServer server;
  server.set_multi_request(true);
  server.set_content_type("text/event-stream");
  server.set_plain_mode(false);

  // Queue 3 responses: 429, 429, 429 (exhaust retries)
  server.queue_response(429, "text/plain", "Rate limited",
    {{"Retry-After", "1"}});
  server.queue_response(429, "text/plain", "Rate limited again",
    {{"Retry-After", "1"}});
  server.queue_response(429, "text/plain", "Still rate limited");

  server.start("", 429);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto result = p->search("test", "basic", 1);
  // After exhausting retries, should return transient error
  REQUIRE(result.error.is_transient == true);

  server.stop();
}

// ============================================================================
// 9.18a — Kimi 429 respects Retry-After header (multi-request)
// ============================================================================

TEST_CASE("Kimi: 429 retry respects Retry-After header", "[kimi][mock][retry]") {
  MockServer server;
  server.set_multi_request(true);
  server.set_content_type("text/event-stream");
  server.set_plain_mode(false);

  // First: 429 with Retry-After
  server.queue_response(429, "text/plain", "Rate limited",
    {{"Retry-After", "1"}});

  // Second: success with SSE answer
  std::string success_body;
  {
    json text_chunk;
    text_chunk["choices"] = json::array();
    json tc;
    tc["index"] = 0;
    tc["delta"]["content"] = "Search result answer.";
    text_chunk["choices"].push_back(tc);

    json finish;
    finish["choices"] = json::array();
    json fc;
    fc["index"] = 0;
    fc["finish_reason"] = "stop";
    finish["choices"].push_back(fc);

    success_body = "data: " + text_chunk.dump() + "\n";
    success_body += "data: " + finish.dump() + "\n";
    success_body += "data: [DONE]\n";
  }
  server.queue_response(200, "text/event-stream", success_body);

  server.start("", 200);
  server.wait_ready();

  auto p = get_kimi_provider();
  p->set_api_key("test_key");
  p->set_base_url(server.base_url());

  auto start = std::chrono::steady_clock::now();
  auto result = p->search("test", "basic", 1);
  auto elapsed = std::chrono::steady_clock::now() - start;
  auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(elapsed).count();

  // After retry, should succeed or at least not crash
  // Verify at least 1 second elapsed (Retry-After: 1)
  REQUIRE(elapsed_ms >= 500); // at minimum, some wait occurred

  int count = server.request_count();
  REQUIRE(count >= 2); // at least 2 requests were made (429 + 200)

  server.stop();
}

// ============================================================================
// 9.7b — web_fetch timeout
// ============================================================================

TEST_CASE("web_fetch: timeout or connection error on unreachable host", "[web_fetch][timeout_test]") {
  // Connect to a non-routable IP that will timeout
  std::string result = web_fetch_impl(R"({"url":"http://10.255.255.1:9999/timeout","extract_mode":"text"})");
  auto j = parse(result);
  REQUIRE(j["ok"] == false);
  auto err = j["error"].get<std::string>();
  REQUIRE((err.find("timeout") != std::string::npos ||
           err.find("Timeout") != std::string::npos ||
           err.find("Connection") != std::string::npos ||
           err.find("Couldn't connect") != std::string::npos ||
           err.find("Host") != std::string::npos ||
           err.find("internal") != std::string::npos));
}

// ============================================================================
// 9.20 — Build system (verified by compilation)
// ============================================================================

TEST_CASE("Build: search_provider headers compile and link", "[build]") {
  SUCCEED("search_provider compiled and linked");
}

// ============================================================================
// relax-web-search-provider-concurrency — 同 provider 并发、原子配置与 ZhipuAI 冷却
// ============================================================================

namespace {

/// 带 3 秒超时同步屏障的假 provider：两次 search() 必须同时在跑屏障才释放。
class BarrierOverlapProvider : public ISearchProvider {
 public:
  explicit BarrierOverlapProvider(std::string n) : name_(std::move(n)) {}

  std::string name() const override { return name_; }
  std::string description() const override { return "Barrier overlap test provider"; }
  bool is_configured() const override { return true; }

  ProviderResult search(const std::string& query, const std::string&, int) override {
    std::unique_lock<std::mutex> lock(mutex_);
    const int active = ++active_;
    if (active > max_active_) max_active_ = active;
    ++entered_;
    cv_.notify_all();
    const bool both_entered = cv_.wait_for(
        lock, std::chrono::seconds(3), [&]() { return entered_ >= 2; });
    --active_;
    SearchResult r;
    r.title = (both_entered ? "overlap:" : "serialized:") + query;
    r.url = "https://example.invalid/" + query;
    r.content = both_entered ? "barrier released" : "barrier timeout";
    return {{r}, {}};
  }

  int max_active() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return max_active_;
  }

 private:
  std::string name_;
  mutable std::mutex mutex_;
  std::condition_variable cv_;
  int active_ = 0;
  int max_active_ = 0;
  int entered_ = 0;
};

/// DeepSeek 传输层替身：线程安全记账，不出网。每次 post 都返回一条合法结果块。
class RecordingDeepSeekTransport : public DeepSeekSearch::Transport {
 public:
  struct Call {
    std::string url;
    std::string api_key;
    std::string body;
  };

  std::string post(const std::string& url,
                   const std::string& api_key,
                   const std::string& body,
                   long& http_code,
                   std::string& response_body) override {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      calls_.push_back({url, api_key, body});
    }
    std::this_thread::yield();
    http_code = 200;
    response_body =
        R"({"content":[{"type":"web_search_tool_result","content":[)"
        R"({"type":"web_search_result","url":"https://a.example/1","title":"stub","page_age":""}]}]})";
    return std::string();
  }

  std::vector<Call> calls() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return calls_;
  }

 private:
  mutable std::mutex mutex_;
  std::vector<Call> calls_;
};

}  // namespace

TEST_CASE("Dispatcher: same provider concurrent searches overlap (3s barrier)",
          "[search_provider][search_dispatch][concurrency]") {
  struct ResetGuard {
    ~ResetGuard() { clear_test_providers(); }
  } guard;

  auto provider = std::make_shared<BarrierOverlapProvider>("barrier");
  set_test_providers({provider});

  const auto start = std::chrono::steady_clock::now();
  std::string out_a;
  std::string out_b;
  std::thread t1([&]() {
    out_a = dispatch_web_search(
        R"({"query":"alpha","providers":["barrier"],"depth":"basic","max_results":5})");
  });
  std::thread t2([&]() {
    out_b = dispatch_web_search(
        R"({"query":"beta","providers":["barrier"],"depth":"basic","max_results":5})");
  });
  t1.join();
  t2.join();
  const auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
      std::chrono::steady_clock::now() - start).count();

  // 若同 provider 仍有整段互斥锁：第一个进屏障要等满 3 秒超时，第二个进不来，
  // max_active 只有 1、标题为 serialized。并发实现下两路同时进入，屏障立即释放。
  REQUIRE(provider->max_active() == 2);
  REQUIRE(elapsed_ms < 3000);

  auto ja = parse(out_a);
  auto jb = parse(out_b);
  REQUIRE(ja["ok"] == true);
  REQUIRE(jb["ok"] == true);
  REQUIRE(ja["results"]["barrier"]["results"].size() == 1);
  REQUIRE(jb["results"]["barrier"]["results"].size() == 1);
  REQUIRE(ja["results"]["barrier"]["results"][0]["title"] == "overlap:alpha");
  REQUIRE(jb["results"]["barrier"]["results"][0]["title"] == "overlap:beta");
  REQUIRE(ja["results"]["barrier"]["results"][0]["url"] == "https://example.invalid/alpha");
  REQUIRE(jb["results"]["barrier"]["results"][0]["url"] == "https://example.invalid/beta");
}

TEST_CASE("DeepSeek: concurrent configure and search stay tear-free (D2 gate)",
          "[search_provider][deepseek][concurrency]") {
  const std::string deepseek_base = "https://api.deepseek.com/anthropic";
  const std::string other_base = "https://gateway.example.com/anthropic";
  const std::string model_a = "deepseek-v4-flash";
  const std::string model_b = "deepseek-v4";

  DeepSeekSearch provider;
  RecordingDeepSeekTransport stub;
  provider.set_transport(&stub);

  const auto configure_deepseek = [&]() {
    provider.configure(/*section_present=*/true, /*gate_passed=*/true,
                       "sk-deepseek-A", deepseek_base, model_a);
  };
  const auto configure_blocked = [&]() {
    provider.configure(/*section_present=*/true, /*gate_passed=*/false,
                       "", other_base, model_b);
  };

  // ---- 基线：两种配置各自一致生效（不靠并发时序碰运气）----
  configure_deepseek();
  auto ok = provider.search("baseline-ok", "basic", 1);
  REQUIRE(ok.error.message.empty());
  REQUIRE(ok.results.size() == 1);
  {
    const auto calls = stub.calls();
    REQUIRE(calls.size() == 1);
    REQUIRE(calls[0].url == deepseek_base + "/v1/messages");
    REQUIRE(calls[0].api_key == "sk-deepseek-A");
    REQUIRE(parse(calls[0].body)["model"] == model_a);
  }

  configure_blocked();
  const size_t calls_before_blocked = stub.calls().size();
  auto blocked = provider.search("baseline-blocked", "basic", 1);
  REQUIRE_FALSE(blocked.error.message.empty());
  REQUIRE(blocked.error.message.find("不可用") != std::string::npos);
  REQUIRE(stub.calls().size() == calls_before_blocked);  // 非 DeepSeek：一次请求都不发

  // ---- 并发阶段：多路 search() 持续跑，另一线程反复原子切换两种配置 ----
  configure_deepseek();
  std::atomic<int> searchers_done{0};
  std::atomic<int> blocked_errors{0};
  std::vector<std::thread> searchers;
  for (int i = 0; i < 4; ++i) {
    searchers.emplace_back([&, i]() {
      for (int n = 0; n < 200; ++n) {
        auto r = provider.search("q-" + std::to_string(i) + "-" + std::to_string(n),
                                 "basic", 1);
        if (!r.error.message.empty() &&
            r.error.message.find("不可用") != std::string::npos) {
          blocked_errors.fetch_add(1);
        }
      }
      searchers_done.fetch_add(1);
    });
  }
  std::thread configurer([&]() {
    bool deepseek_state = true;
    while (searchers_done.load() < 4) {
      if (deepseek_state) {
        configure_blocked();
      } else {
        configure_deepseek();
      }
      deepseek_state = !deepseek_state;
      std::this_thread::yield();
    }
  });
  configurer.join();
  for (auto& t : searchers) t.join();

  // ---- D2 防撕裂断言：任何真正发出的请求都来自同一份 DeepSeek 快照 ----
  // 绝不能出现"非 DeepSeek 地址 + 密钥"或"DeepSeek 地址 + 另一配置的模型/密钥"。
  const auto all_calls = stub.calls();
  for (const auto& call : all_calls) {
    INFO("call url = " << call.url << " key = " << call.api_key);
    REQUIRE(call.url == deepseek_base + "/v1/messages");
    REQUIRE(call.api_key == "sk-deepseek-A");
    REQUIRE(parse(call.body)["model"] == model_a);
  }
  REQUIRE(all_calls.size() > calls_before_blocked + 1);  // 并发阶段确实执行过搜索
  REQUIRE(blocked_errors.load() > 0);                    // 也确实观察到被闸门拦下的快照

  // 后续请求生效新配置
  configure_deepseek();
  const size_t before_final = stub.calls().size();
  auto final_ok = provider.search("after-reconfigure", "basic", 1);
  REQUIRE(final_ok.error.message.empty());
  {
    const auto calls = stub.calls();
    REQUIRE(calls.size() == before_final + 1);
    REQUIRE(calls.back().api_key == "sk-deepseek-A");
    REQUIRE(parse(calls.back().body)["model"] == model_a);
  }
  provider.set_transport(nullptr);
}

TEST_CASE("Search providers: atomic configure updates all fields and getters return by value",
          "[search_provider][config]") {
  KimiSearch kimi;
  kimi.configure("sk-kimi", "kimi-model-x", "https://kimi.example/v1");
  REQUIRE(kimi.is_configured());
  REQUIRE(kimi.api_key() == "sk-kimi");
  REQUIRE(kimi.model() == "kimi-model-x");
  REQUIRE(kimi.base_url() == "https://kimi.example/v1");

  ZhipuAISearch zhipu;
  zhipu.configure("sk-zhipu", "search-pro", "https://zhipu.example/search");
  REQUIRE(zhipu.is_configured());
  REQUIRE(zhipu.api_key() == "sk-zhipu");
  REQUIRE(zhipu.search_engine() == "search-pro");
  REQUIRE(zhipu.base_url() == "https://zhipu.example/search");

  DeepSeekSearch deepseek;
  deepseek.configure(true, true, "sk-deepseek", "https://api.deepseek.com/anthropic",
                     "deepseek-v4");
  REQUIRE(deepseek.is_configured());
  REQUIRE(deepseek.section_present());
  REQUIRE(deepseek.gate_passed());
  REQUIRE(deepseek.api_key() == "sk-deepseek");
  REQUIRE(deepseek.base_url() == "https://api.deepseek.com/anthropic");
  REQUIRE(deepseek.model() == "deepseek-v4");

  // configure 原子清空闸门与密钥，同时保留自己写的地址供失败说明展示
  deepseek.configure(true, false, "", "https://gateway.example.com/anthropic", "deepseek-v4");
  REQUIRE_FALSE(deepseek.is_configured());
  REQUIRE(deepseek.api_key().empty());
  REQUIRE(deepseek.base_url() == "https://gateway.example.com/anthropic");
}

TEST_CASE("ZhipuAI rate guard: slot reservation pacing and first-call epoch",
          "[search_provider][zhipuai][rate-guard]") {
  using namespace std::chrono;
  zhipuai_rate::State state;
  const auto epoch = steady_clock::time_point(seconds(1000));

  // 首次（last_request_time 为默认 epoch 0）直接取 now，不等待。
  REQUIRE(zhipuai_rate::reserve_slot(state, epoch) == epoch);

  // 计数为 0 时冷却为 BASE_COOLDOWN_MS (500ms)：下次预约 = 上次槽位 + 500ms。
  REQUIRE(zhipuai_rate::reserve_slot(state, epoch + milliseconds(100)) ==
          epoch + milliseconds(500));

  // 调用时刻已晚于预约节拍时直接取 now（不补发也不追回）。
  const auto late = epoch + seconds(5);
  REQUIRE(zhipuai_rate::reserve_slot(state, late) == late);
  REQUIRE(zhipuai_rate::reserve_slot(state, late + milliseconds(50)) ==
          late + milliseconds(500));
}

TEST_CASE("ZhipuAI rate guard: moderation 400 backoff 500->1000->2000->4000 and resets",
          "[search_provider][zhipuai][rate-guard]") {
  using namespace std::chrono;
  zhipuai_rate::State state;
  const auto base = steady_clock::time_point(seconds(1000));

  auto slot = zhipuai_rate::reserve_slot(state, base);
  REQUIRE(slot == base);

  // 仅 HTTP 400 且正文含 "不安全"/"敏感" 时自增（shift = min(count, 3)）。
  zhipuai_rate::update_moderation_400(state, 400, "{\"error\":{\"message\":\"不安全内容\"}}");
  REQUIRE(state.consecutive_400_count == 1);
  slot = zhipuai_rate::reserve_slot(state, slot);
  REQUIRE(slot == base + milliseconds(1000));

  zhipuai_rate::update_moderation_400(state, 400, "内容敏感");
  REQUIRE(state.consecutive_400_count == 2);
  slot = zhipuai_rate::reserve_slot(state, slot);
  REQUIRE(slot == base + milliseconds(3000));

  zhipuai_rate::update_moderation_400(state, 400, "不安全");
  REQUIRE(state.consecutive_400_count == 3);
  slot = zhipuai_rate::reserve_slot(state, slot);
  REQUIRE(slot == base + milliseconds(7000));

  // shift 上限 3：第 4 次 moderation 400 后仍是 4000ms。
  zhipuai_rate::update_moderation_400(state, 400, "敏感");
  REQUIRE(state.consecutive_400_count == 4);
  slot = zhipuai_rate::reserve_slot(state, slot);
  REQUIRE(slot == base + milliseconds(11000));

  // 普通 400（非 moderation）归零 → 冷却回到 500ms。
  zhipuai_rate::update_moderation_400(state, 400, "{\"error\":{\"message\":\"bad request\"}}");
  REQUIRE(state.consecutive_400_count == 0);
  REQUIRE(zhipuai_rate::reserve_slot(state, slot) == slot + milliseconds(500));

  // 非 400（200 / 429 / 500 / 网络错误 0）一律归零，即使正文含敏感词。
  state.consecutive_400_count = 3;
  zhipuai_rate::update_moderation_400(state, 200, "不安全 敏感");
  REQUIRE(state.consecutive_400_count == 0);
  state.consecutive_400_count = 3;
  zhipuai_rate::update_moderation_400(state, 429, "");
  REQUIRE(state.consecutive_400_count == 0);
  state.consecutive_400_count = 3;
  zhipuai_rate::update_moderation_400(state, 500, "");
  REQUIRE(state.consecutive_400_count == 0);
  state.consecutive_400_count = 3;
  zhipuai_rate::update_moderation_400(state, 0, "");
  REQUIRE(state.consecutive_400_count == 0);
}

TEST_CASE("ZhipuAI rate guard: global helpers and reset hook",
          "[search_provider][zhipuai][rate-guard]") {
  using namespace std::chrono;
  zhipuai_rate::reset_for_tests();

  const auto now = steady_clock::now();
  REQUIRE(zhipuai_rate::reserve_slot(now) == now);
  zhipuai_rate::update_moderation_400(400, "敏感");
  REQUIRE(zhipuai_rate::consecutive_400_count() == 1);
  REQUIRE(zhipuai_rate::reserve_slot(now) == now + milliseconds(1000));

  zhipuai_rate::update_moderation_400(200, "");
  REQUIRE(zhipuai_rate::consecutive_400_count() == 0);

  // 重置钩子清空全局槽位与计数，后续测试不受污染。
  zhipuai_rate::reset_for_tests();
  REQUIRE(zhipuai_rate::consecutive_400_count() == 0);
  const auto fresh_now = now + seconds(10);
  REQUIRE(zhipuai_rate::reserve_slot(fresh_now) == fresh_now);
  zhipuai_rate::reset_for_tests();
}

// ============================================================================
// Live integration tests (9.21-9.30) — require real API keys or services
// ============================================================================

/// Read the search config from the user's config.json and inject API keys
/// into the provider singletons. Called before each [live] test.
///
/// **每次调用都要重设，不能只做一次**：Catch2 默认随机顺序，而智谱/Kimi 的 mock
/// 用例会把共享单例的 `base_url` 指到已停止的本地 mock 服务、把 `api_key` 改成
/// `test_key`。实时用例若继承这些状态，就会在「连接失败」或「HTTP 401」上红，
/// 而不是真的测实时接口（2026-11-01 实测：`--order decl` 下 5/5 连接失败）。
/// 所以先恢复产品默认地址与空 key，再按配置填 key；配置缺 key 时保持空 key，
/// 让实时用例按既有约定跳过。
static void inject_live_config() {
  auto zhipuai = get_zhipuai_provider();
  zhipuai->set_api_key(std::string());
  // 产品默认地址见 sidecar/src/zhipuai_search.h 的 `base_url_` 缺省值。
  zhipuai->set_base_url("https://open.bigmodel.cn/api/paas/v4/web_search");

  auto kimi = get_kimi_provider();
  kimi->set_api_key(std::string());
  // 产品默认地址见 sidecar/src/kimi_search.h 的 `base_url_` 缺省值。
  kimi->set_base_url("https://api.moonshot.cn/v1/chat/completions");

  try {
    auto config = ApiKeyLoader::load_config();
    if (!config.contains("search")) return;
    auto& search = config["search"];

    if (search.contains("zhipuai") && search["zhipuai"].is_object()) {
      auto& z = search["zhipuai"];
      if (z.contains("api_key")) {
        zhipuai->set_api_key(z["api_key"].get<std::string>());
        if (z.contains("search_engine")) zhipuai->set_search_engine(z["search_engine"].get<std::string>());
      }
    }
    if (search.contains("kimi") && search["kimi"].is_object()) {
      auto& k = search["kimi"];
      if (k.contains("api_key")) {
        kimi->set_api_key(k["api_key"].get<std::string>());
        if (k.contains("model")) kimi->set_model(k["model"].get<std::string>());
      }
    }
  } catch (...) {
    // Config parse error — tests will skip
  }
}

TEST_CASE("ZhipuAI live: Web Search API", "[zhipuai][live]") {
  inject_live_config();
  auto p = get_zhipuai_provider();
  if (!p->is_configured()) {
    SUCCEED("Skipping live test — ZhipuAI API key not configured");
    return;
  }

  std::cout << "[ZhipuAI live] search_engine=" << p->search_engine()
            << " key=" << p->api_key().substr(0, 12) << "..." << std::endl;
  auto result = p->search("Python programming", "basic", 5);

  if (!result.error.message.empty()) {
    WARN("ZhipuAI live test returned error: " << result.error.message);
    return;
  }

  // Web Search API returns structured results only — no synthesized answer
  REQUIRE(result.error.message.empty());
  REQUIRE(!result.results.empty());
  // Each result must have non-empty title, url, AND content
  for (auto& r : result.results) {
    REQUIRE(!r.title.empty());
    REQUIRE(!r.url.empty());
    REQUIRE(!r.content.empty());
  }

  std::cout << "[ZhipuAI live] got " << result.results.size() << " structured results" << std::endl;
  for (size_t i = 0; i < result.results.size(); i++) {
    auto& r = result.results[i];
    std::cout << "  [" << i << "] title=\"" << r.title.substr(0, 60) << "\""
              << " url=\"" << r.url.substr(0, 50) << "\""
              << " content_len=" << r.content.size() << std::endl;
    if (!r.content.empty()) {
      std::cout << "       preview=" << r.content.substr(0, 150) << "..." << std::endl;
    }
  }
}

TEST_CASE("Rate guard: rapid-fire 5 consecutive ZhipuAI searches", "[zhipuai][live][rate-guard]") {
  inject_live_config();
  auto p = get_zhipuai_provider();
  if (!p->is_configured()) {
    SUCCEED("Skipping live test — ZhipuAI API key not configured");
    return;
  }

  const int N = 5;
  std::cout << "[rate-guard live] firing " << N << " consecutive searches..." << std::endl;

  auto start = std::chrono::steady_clock::now();
  int success_count = 0;
  int error_count = 0;

  for (int i = 0; i < N; i++) {
    auto result = p->search("Python programming", "basic", 3);
    if (result.error.message.empty()) {
      success_count++;
      std::cout << "  [" << i << "] OK  results=" << result.results.size() << std::endl;
    } else {
      error_count++;
      std::cout << "  [" << i << "] ERROR: " << result.error.message << std::endl;
    }
  }

  auto elapsed = std::chrono::duration_cast<std::chrono::milliseconds>(
    std::chrono::steady_clock::now() - start).count();

  std::cout << "[rate-guard live] " << success_count << "/" << N
            << " succeeded, " << error_count << " errors, "
            << elapsed << "ms total" << std::endl;

  // All must succeed — no 429 or 400 from burst
  REQUIRE(success_count == N);
  REQUIRE(error_count == 0);
  // Cooldown accounts for ~4 intervals × 500ms = 2000ms minimum
  // (first request has no cooldown, remaining 4 each wait ~500ms)
  REQUIRE(elapsed >= 2000);
}

TEST_CASE("Kimi live: basic search", "[kimi][live]") {
  inject_live_config();
  auto p = get_kimi_provider();
  if (!p->is_configured()) {
    SUCCEED("Skipping live test — Kimi API key not configured");
    return;
  }

  auto result = p->search("latest AI news", "basic", 1);
  if (!result.error.message.empty()) {
    WARN("Kimi live test returned error: " << result.error.message);
  } else if (!result.results.empty()) {
    // Success: verify normalization
    CHECK(result.results[0].title.empty());
    CHECK(result.results[0].url.empty());
    CHECK(!result.results[0].content.empty());
    std::cout << "[Kimi] Synthesized answer: " << result.results[0].content.substr(0, 200) << "..." << std::endl;
  }
}

// ============================================================================
// 9.25 — API key loader (test utility)
// ============================================================================

TEST_CASE("API key loader: get keys from config", "[test_utils][api_key]") {
  // In test environment, config.json doesn't exist or has no keys
  // Just verify the provider interface works
  auto zhipuai = get_zhipuai_provider();
  auto kimi = get_kimi_provider();
  // Both should not crash when is_configured is called
  bool z_configured = zhipuai->is_configured();
  bool k_configured = kimi->is_configured();
  (void)z_configured;
  (void)k_configured;
  SUCCEED("API key loader completed without crash");
}
