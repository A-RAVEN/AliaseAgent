#include <catch2/catch_all.hpp>

#include "browser.h"
#include "context.h"
#include "mock_server.h"
#include "model_gateway.h"
#include "openai_transport.h"
#include "search_provider.h"
#include "spill.h"
#include "tools.h"
#include "web_fetch.h"

#include <atomic>
#include <chrono>
#include <climits>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <future>
#include <memory>
#include <nlohmann/json.hpp>
#include <string>
#include <thread>
#include <vector>

using json = nlohmann::json;
namespace fs = std::filesystem;

namespace {

struct TempDirGuard {
  fs::path dir;
  explicit TempDirGuard(const std::string& tag) {
    auto stamp = std::chrono::steady_clock::now().time_since_epoch().count();
    dir = fs::temp_directory_path() / ("aliasagent_c1_" + tag + "_" + std::to_string(stamp));
    fs::create_directories(dir);
  }
  ~TempDirGuard() {
    std::error_code ec;
    fs::remove_all(dir, ec);
  }
};

struct WorkspaceRestore {
  std::string prev;
  explicit WorkspaceRestore(const std::string& next) : prev(tools::workspace()) {
    tools::set_workspace(next);
  }
  ~WorkspaceRestore() {
    tools::set_workspace(prev);
  }
};

class BlockingProvider : public ISearchProvider {
 public:
  BlockingProvider(std::string name, std::promise<void>& entered,
                   std::shared_future<void> release)
      : name_(std::move(name)), entered_(entered), release_(std::move(release)) {}
  std::string name() const override { return name_; }
  std::string description() const override { return "slow mock"; }
  bool is_configured() const override { return true; }
  ProviderResult search(const std::string&, const std::string&, int) override {
    if (!signaled_.exchange(true)) {
      entered_.set_value();
    }
    release_.wait();
    return {{{ "slow", "https://example.com/slow", "done" }}, {}};
  }

 private:
  std::string name_;
  std::promise<void>& entered_;
  std::shared_future<void> release_;
  std::atomic<bool> signaled_{false};
};

class FastProvider : public ISearchProvider {
 public:
  explicit FastProvider(std::string name) : name_(std::move(name)) {}
  std::string name() const override { return name_; }
  std::string description() const override { return "fast mock"; }
  bool is_configured() const override { return true; }
  ProviderResult search(const std::string& query, const std::string&, int) override {
    return {{{ "fast", "https://example.com/fast", "hit:" + query }}, {}};
  }

 private:
  std::string name_;
};

}  // namespace

// ---------------------------------------------------------------------------
// 1. tools.cpp: GBK non-UTF-8 bytes, null optional params & read_file guardrail
// ---------------------------------------------------------------------------

TEST_CASE("C1 tools: grep/glob/list handle GBK bytes and null optional params while read_file keeps strict UTF-8 rejection",
          "[c1][tools]") {
  TempDirGuard tmp("gbk");
  WorkspaceRestore ws(tmp.dir.u8string());

  const fs::path gbk_file = tmp.dir / "sample_gbk.txt";
  {
    std::ofstream f(gbk_file, std::ios::binary);
    // GBK bytes for "中文" (0xD6 0xD0 0xCE 0xC4) + ASCII needle
    const char bytes[] = "\xD6\xD0\xCE\xC4 needle_gbk_c1\n";
    f.write(bytes, sizeof(bytes) - 1);
  }

  // grep_file with null optional params on GBK file must return valid JSON
  const std::string grep_out = tools::grep_file(
      R"({"pattern":"needle_gbk_c1","glob":null,"ignore_case":null,"max_results":null,"root":null})");
  auto gj = json::parse(grep_out);
  REQUIRE(gj["ok"].get<bool>() == true);
  REQUIRE(gj["count"].get<int>() >= 1);

  // glob_file with null optional params must return valid JSON
  const std::string glob_out = tools::glob_file(
      R"({"pattern":"*.txt","root":null,"max_results":null})");
  auto fl = json::parse(glob_out);
  REQUIRE(fl["ok"].get<bool>() == true);
  REQUIRE(fl["count"].get<int>() >= 1);

  // list_dir returns valid JSON
  const std::string ls_out = tools::list_dir(".");
  auto lj = json::parse(ls_out);
  REQUIRE(lj["ok"].get<bool>() == true);

  // read_file MUST preserve its strict UTF-8 rejection guardrail
  const std::string rf_out = tools::read_file(
      R"({"path":"sample_gbk.txt","offset":null,"limit":null,"column":null})");
  auto rj = json::parse(rf_out);
  REQUIRE(rj["ok"].get<bool>() == false);
  REQUIRE(rj["error"].get<std::string>().find("expected valid UTF-8 text") != std::string::npos);

  // Wrong non-null types return structured ok:false without throwing
  auto bad_grep = json::parse(tools::grep_file(R"({"pattern":123})"));
  REQUIRE(bad_grep["ok"].get<bool>() == false);
  auto bad_glob = json::parse(tools::glob_file(R"({"pattern":"*","max_results":"many"})"));
  REQUIRE(bad_glob["ok"].get<bool>() == false);
}

// ---------------------------------------------------------------------------
// 2. Context atomic try_enter() vs try_mark_disposing() TOCTOU
// ---------------------------------------------------------------------------

TEST_CASE("C1 context: try_enter rejects disposing context and serializes with active leases",
          "[c1][context]") {
  context::Context ctx("c1-toctou");
  REQUIRE(ctx.try_enter());
  REQUIRE(ctx.in_flight() == 1);
  // First try_mark_disposing succeeds and flips disposing=true; second fails.
  REQUIRE(ctx.try_mark_disposing() == true);
  REQUIRE(ctx.try_mark_disposing() == false);
  // Once disposing, try_enter must fail atomically while existing lease is still in flight.
  REQUIRE_FALSE(ctx.try_enter());
  ctx.leave();
  REQUIRE(ctx.in_flight() == 0);
  REQUIRE_FALSE(ctx.try_enter());
}

// ---------------------------------------------------------------------------
// 3. Windows case-insensitive & drive-root is_within_workspace
// ---------------------------------------------------------------------------

#ifdef _WIN32
TEST_CASE("C1 tools: is_within_workspace handles Windows case-insensitivity and drive roots",
          "[c1][tools][windows]") {
  TempDirGuard tmp("CaseDir");
  const std::string dir_str = tmp.dir.u8string();
  std::string lower_dir = dir_str;
  std::string upper_dir = dir_str;
  for (auto& c : lower_dir) {
    if (c == '\\') c = '/';
    c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
  }
  for (auto& c : upper_dir) {
    if (c == '\\') c = '/';
    c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
  }
  {
    WorkspaceRestore ws(dir_str);
    REQUIRE_FALSE(tools::workspace().empty());
    REQUIRE(tools::is_within_workspace(lower_dir + "/sub/a.txt"));
    REQUIRE(tools::is_within_workspace(upper_dir));
    // Raw Windows backslash paths and trailing slashes must match too (B1)
    std::string bs_lower = lower_dir;
    for (auto& c : bs_lower) if (c == '/') c = '\\';
    REQUIRE(tools::is_within_workspace(bs_lower + "\\sub\\a.txt"));
    REQUIRE(tools::is_within_workspace(bs_lower + "\\"));
    REQUIRE_FALSE(tools::is_within_workspace(lower_dir + "other/a.txt"));
    REQUIRE_FALSE(tools::is_within_workspace(bs_lower + "other\\a.txt"));
  }
  {
    WorkspaceRestore ws("E:/");
    REQUIRE(tools::workspace() == "E:/");
    REQUIRE(tools::is_within_workspace("e:/Projects/AliasAgent/README.md"));
    REQUIRE(tools::is_within_workspace("e:\\projects\\aliasagent\\README.md"));
    REQUIRE(tools::is_within_workspace("E:\\sample.txt"));
    REQUIRE(tools::is_within_workspace("E:/"));
    REQUIRE(tools::is_within_workspace("e:\\"));
    REQUIRE_FALSE(tools::is_within_workspace("D:/Projects/AliasAgent/README.md"));
    REQUIRE_FALSE(tools::is_within_workspace("D:\\Projects\\AliasAgent\\README.md"));
  }
}
#endif

// ---------------------------------------------------------------------------
// 4. browser::stop_worker against hung child ignoring stdin EOF
// ---------------------------------------------------------------------------

#ifdef _WIN32
TEST_CASE("C1 browser: stop_worker terminates hung child ignoring stdin EOF without deadlocking",
          "[c1][browser]") {
  auto t0 = std::chrono::steady_clock::now();
  // Child ignores stdin EOF and sleeps for 30s while keeping stderr open.
  const bool stopped = browser::stop_hung_child_for_tests(
      {"python", "-c", "import sys, time; sys.stderr.write('hung_ready\\n'); sys.stderr.flush(); time.sleep(30)"});
  auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
      std::chrono::steady_clock::now() - t0).count();
  REQUIRE(stopped);
  REQUIRE(elapsed_ms < 5000);
}
#endif

// ---------------------------------------------------------------------------
// 5. openai_transport: malformed JSON types, space-free data:, RAII curl_slist
// ---------------------------------------------------------------------------

TEST_CASE("C1 openai_transport: handles malformed field types, space-free data:, and RAII curl_slist",
          "[c1][openai_transport]") {
  OpenAITransferCtx ctx;
  std::string texts;
  std::string last_err;
  ctx.callbacks.on_text = [&](const std::string& t) { texts += t; };
  ctx.callbacks.on_error = [&](const std::string& e) { last_err = e; };

  // Malformed types must not throw out of openai_write_callback
  std::string bad =
      "data:{\"choices\":[{\"finish_reason\":123,\"delta\":{\"content\":456,\"tool_calls\":[{\"index\":\"x\",\"id\":7,\"function\":{\"name\":8,\"arguments\":9}}]}}]}\n"
      "data:{\"choices\":[{\"delta\":{\"content\":\"hello_nospace\"}}]}\n"
      "data:[DONE]\n";
  size_t consumed = openai_write_callback(bad.data(), 1, bad.size(), &ctx);
  REQUIRE(consumed == bad.size());
  REQUIRE(texts == "hello_nospace");
  REQUIRE(ctx.state.finished == true);

  // Error object with non-string error field
  OpenAITransferCtx ctx2;
  std::string bad_err = "data:{\"error\":12345}\n";
  REQUIRE(openai_write_callback(bad_err.data(), 1, bad_err.size(), &ctx2) == bad_err.size());
  REQUIRE(ctx2.state.error_message == "Unknown API error");

  // OpenAICurlHandle owns both CURL* and curl_slist* and cleans them up cleanly
  OpenAICurlHandle h1 = create_openai_curl_handle(
      "https://example.com/v1/chat/completions", "sk-test", R"({"model":"x"})", 10, 5);
  REQUIRE(static_cast<bool>(h1));
  REQUIRE(h1.headers != nullptr);
  OpenAICurlHandle h2 = std::move(h1);
  REQUIRE_FALSE(static_cast<bool>(h1));
  REQUIRE(h1.headers == nullptr);
  REQUIRE(static_cast<bool>(h2));
  REQUIRE(h2.headers != nullptr);
  h2.reset();
  REQUIRE_FALSE(static_cast<bool>(h2));
  REQUIRE(h2.headers == nullptr);
}

// ---------------------------------------------------------------------------
// 6. web_fetch: unconditional SSRF pre-flight, decompressed cap, attributed script/style
// ---------------------------------------------------------------------------

TEST_CASE("C1 web_fetch: blocks userinfo/backslash/IPv6 SSRF unconditionally, caps decompressed size, strips attributed tags",
          "[c1][web_fetch][ssrf]") {
  // Userinfo@ SSRF bypass
  {
    auto j = json::parse(web_fetch_impl(R"({"url":"http://example.com@127.0.0.1/"})"));
    REQUIRE(j["ok"].get<bool>() == false);
    REQUIRE(j["error"].get<std::string>().find("internal address") != std::string::npos);
  }
  // Backslash, whitespace, and control characters in authority (B3)
  {
    auto j = json::parse(web_fetch_impl(R"({"url":"http://127.0.0.1\\@example.com/"})"));
    REQUIRE(j["ok"].get<bool>() == false);

    auto j_tab = json::parse(web_fetch_impl("{\"url\":\"http://12\\t7.0.0.1/\"}"));
    REQUIRE(j_tab["ok"].get<bool>() == false);

    auto j_sp = json::parse(web_fetch_impl(R"({"url":"http://127.0.0.1 /"})"));
    REQUIRE(j_sp["ok"].get<bool>() == false);
  }
  // Bracketed IPv6 loopback and unspecified ::/128
  {
    auto j1 = json::parse(web_fetch_impl(R"({"url":"http://[::1]/"})"));
    REQUIRE(j1["ok"].get<bool>() == false);
    REQUIRE(j1["error"].get<std::string>().find("internal address") != std::string::npos);

    auto j2 = json::parse(web_fetch_impl(R"({"url":"http://[::]/"})"));
    REQUIRE(j2["ok"].get<bool>() == false);
    REQUIRE(j2["error"].get<std::string>().find("internal address") != std::string::npos);

    unsigned char zeros[16] = {};
    REQUIRE(is_blocked_ipv6(zeros));
  }

  // Decompressed write-callback cap & error wording
  {
    FetchWriteCtx wctx;
    const size_t cap = static_cast<size_t>(web_fetch_max_response_bytes());
    std::string chunk(1024 * 1024, 'A');  // 1MB
    for (int i = 0; i < 10; ++i) {
      REQUIRE(fetch_write_callback(chunk.data(), 1, chunk.size(), &wctx) == chunk.size());
    }
    REQUIRE(wctx.accumulated == cap);
    REQUIRE_FALSE(wctx.overflow);
    char extra[1] = {'B'};
    REQUIRE(fetch_write_callback(extra, 1, 1, &wctx) == 0);
    REQUIRE(wctx.overflow == true);

    const std::string msg = describe_fetch_size_rejection(
        CURLE_FILESIZE_EXCEEDED, -1, "https://example.com/compressed");
    REQUIRE(msg.find(std::to_string(cap)) != std::string::npos);
    REQUIRE(msg.find("未知大小") != std::string::npos);
    REQUIRE(msg.find("https://example.com/compressed") != std::string::npos);
  }

  // Attributed <script ...> and <style ...> stripping
  {
    const std::string html =
        "<html><body>Hello <script type=\"text/javascript\">secret_payload();</script>"
        "<style media=\"screen\">.hidden { color: red; }</style> World</body></html>";
    const std::string stripped = strip_html_tags(html);
    REQUIRE(stripped == "Hello World");
  }
}

// ---------------------------------------------------------------------------
// 7. search_provider: non-blocking concurrent dispatch & config/request type safety
// ---------------------------------------------------------------------------

TEST_CASE("C1 search_provider: concurrent dispatch does not block on slow provider and rejects bad types",
          "[c1][search_provider]") {
  // Reusable config parser handles malformed field types without throwing
  {
    std::string err;
    REQUIRE(apply_search_config_json(
        R"({"zhipuai":{"api_key":123,"search_engine":true},"kimi":{"api_key":null,"model":42},"deepseek":{"api_key":false,"base_url":[]}})",
        err));
    REQUIRE_FALSE(apply_search_config_json("[1,2,3]", err));
    REQUIRE_FALSE(err.empty());
  }

  // Request field validation
  {
    REQUIRE(json::parse(dispatch_web_search(R"({"query":null})"))["ok"] == false);
    REQUIRE(json::parse(dispatch_web_search(R"({"query":"hi","max_results":"x"})"))["ok"] == false);
    REQUIRE(json::parse(dispatch_web_search(R"({"query":"hi","depth":99})"))["ok"] == false);
    REQUIRE(json::parse(dispatch_web_search(R"({"query":"hi","providers":[123]})"))["ok"] == false);
  }

  // Non-blocking concurrent dispatch
  std::promise<void> entered;
  auto entered_future = entered.get_future();
  std::promise<void> release;
  auto release_shared = release.get_future().share();

  auto slow = std::make_shared<BlockingProvider>("slow", entered, release_shared);
  auto fast = std::make_shared<FastProvider>("fast");
  set_test_providers({slow, fast});

  std::future<std::string> slow_call = std::async(std::launch::async, []() {
    return dispatch_web_search(R"({"query":"block_me","providers":["slow"]})");
  });

  REQUIRE(entered_future.wait_for(std::chrono::seconds(5)) == std::future_status::ready);

  // While slow_call is actively blocked inside provider->search(), fast_call must finish immediately
  auto t0 = std::chrono::steady_clock::now();
  const std::string fast_resp = dispatch_web_search(R"({"query":"quick","providers":["fast"]})");
  auto fast_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
      std::chrono::steady_clock::now() - t0).count();
  auto fj = json::parse(fast_resp);
  REQUIRE(fj["ok"].get<bool>() == true);
  REQUIRE(fast_ms < 2000);

  release.set_value();
  auto sj = json::parse(slow_call.get());
  REQUIRE(sj["ok"].get<bool>() == true);

  set_test_providers({});
}

// ---------------------------------------------------------------------------
// 8. spill: dynamic how (>256B), INT64_MAX overflow -> ok:false, streaming slice
// ---------------------------------------------------------------------------

TEST_CASE("C1 spill: dynamic how avoids 256B truncation, overflow returns ok:false, streaming slice handles UTF-8 boundary",
          "[c1][spill]") {
  TempDirGuard tmp("spill");
  struct SpillRootRestore {
    explicit SpillRootRestore(const std::string& p) { spill::set_root_for_tests(p); }
    ~SpillRootRestore() { spill::set_root_for_tests(""); }
  } root_guard(tmp.dir.u8string());

  // Use a 120-char owner name: keeps full file path under Win32 MAX_PATH (~210B)
  // while pushing the formatted `how` hint well over the old 256-byte cap (~315B).
  const std::string long_owner(120, 'x');
  context::Context ctx(long_owner);
  // Multi-byte UTF-8 body ("中" is 3 bytes: E4 B8 AD)
  std::string body;
  for (int i = 0; i < 200; ++i) body += "\xE4\xB8\xAD";  // 600 bytes

  spill::Written written;
  const spill::StreamShape shape = spill::shape_stream(
      ctx, body, 10, long_owner, "content", &written);
  REQUIRE(written.ok);
  REQUIRE(shape.truncated);
  // Dynamic how in inline_text must not be truncated at 255 bytes
  const size_t how_start = shape.inline_text.find("[... ");
  REQUIRE(how_start != std::string::npos);
  const size_t how_end = shape.inline_text.find(']', how_start);
  REQUIRE(how_end != std::string::npos);
  const std::string how = shape.inline_text.substr(how_start, how_end - how_start + 1);
  REQUIRE(how.size() > 256);
  REQUIRE(how.find("read_spill") != std::string::npos);
  REQUIRE(how.find("limit=") != std::string::npos);

  // INT64_MAX offset/limit must return ok:false out-of-range error
  const std::string ref = written.path;
  {
    json req = {{"ref", ref}, {"offset", INT64_MAX}, {"limit", 10}};
    auto r = json::parse(spill::read_request(ctx, req.dump()));
    REQUIRE(r["ok"].get<bool>() == false);
    REQUIRE(r["error"].get<std::string>().find("越界") != std::string::npos);
  }
  {
    json req = {{"ref", ref}, {"offset", 10}, {"limit", INT64_MAX}};
    auto r = json::parse(spill::read_request(ctx, req.dump()));
    REQUIRE(r["ok"].get<bool>() == false);
    REQUIRE(r["error"].get<std::string>().find("越界") != std::string::npos);
  }

  // Sliced streaming read ending mid-UTF-8 character (byte 4 is inside 2nd "中" bytes 3..5)
  {
    json req = {{"ref", ref}, {"offset", 0}, {"limit", 4}};
    auto r = json::parse(spill::read_request(ctx, req.dump()));
    REQUIRE(r["ok"].get<bool>() == false);
    REQUIRE(r["error"].get<std::string>().find("多字节字符中间") != std::string::npos);
  }

  // Sliced streaming read on valid UTF-8 boundary succeeds
  {
    json req = {{"ref", ref}, {"offset", 3}, {"limit", 6}};
    auto r = json::parse(spill::read_request(ctx, req.dump()));
    REQUIRE(r["ok"].get<bool>() == true);
    REQUIRE(r["total_bytes"].get<int64_t>() == 600);
    REQUIRE(r["bytes_read"].get<int64_t>() == 6);
    REQUIRE(r["text"].get<std::string>() == "\xE4\xB8\xAD\xE4\xB8\xAD");
  }

  // Large preview_chars must not overflow size_t multiplication
  {
    spill::Written w2;
    const spill::StreamShape s2 = spill::shape_stream(
        ctx, "short", static_cast<size_t>(SIZE_MAX / 2 + 10), long_owner, "content", &w2);
    REQUIRE_FALSE(s2.truncated);
    REQUIRE(s2.inline_text == "short");
  }
}

// ---------------------------------------------------------------------------
// 9. model_gateway: EOF trailing SSE line without '\n'
// ---------------------------------------------------------------------------

TEST_CASE("C1 model_gateway: flushes final SSE line at EOF without trailing newline",
          "[c1][model_gateway]") {
  MockServer server;
  // Deliberately omit trailing '\n' on the final message_stop line.
  const std::string body =
      "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"tail_ok\"}}\n"
      "data: {\"type\":\"message_stop\"}";
  server.set_response_body(body);
  server.start("");
  server.wait_ready();

  ModelGateway gw(true);
  gw.set_timeout(5);
  std::string chunks;
  int done_count = 0;
  int done_code = -99;
  std::string done_err;
  gw.execute("sk-test", server.base_url().c_str(), "test-model", "",
             R"([{"role":"user","content":"hi"}])", "", "", "",
             [&](const char* t) { if (t) chunks += t; }, nullptr, nullptr,
             [&](int code, const char* err, const char*, int, int) {
               ++done_count;
               done_code = code;
               done_err = err ? err : "";
             });
  server.join();

  REQUIRE(chunks == "tail_ok");
  REQUIRE(done_count == 1);
  REQUIRE(done_code == 0);
  REQUIRE(done_err.empty());
}

TEST_CASE("C1 model_gateway: ExecuteCleanup clears bound writer and upload observer on all exit paths",
          "[c1][model_gateway]") {
  ModelGateway gw(true);
  gw.set_timeout(5);

  // Track whether bound callbacks from request #1 survive into request #2 after
  // request #1 returns early on invalid messages JSON (B2).
  int writer_calls_1 = 0;
  int upload_calls_1 = 0;
  gw.bind_writer([&](int, const char*, uint64_t) {
    ++writer_calls_1;
    return true;
  });
  gw.observe_upload([&](const char*) { ++upload_calls_1; });

  int done_code = 0;
  gw.execute("sk-test", "http://127.0.0.1:1", "test-model", "",
             "NOT_VALID_JSON", "", "", "",
             nullptr, nullptr, nullptr,
             [&](int code, const char*, const char*, int, int) { done_code = code; });
  REQUIRE(done_code == -1);
  REQUIRE(writer_calls_1 == 0);
  REQUIRE(upload_calls_1 == 0);

  // Second request with a live mock server must NOT invoke request #1's stale
  // writer or upload observer (they must have been cleared by ExecuteCleanup).
  MockServer server;
  server.set_response_body("data: {\"type\":\"message_stop\"}\n");
  server.start("");
  server.wait_ready();

  int done_code_2 = -99;
  gw.execute("sk-test", server.base_url().c_str(), "test-model", "",
             R"([{"role":"user","content":"hi"}])", "", "", "",
             nullptr, nullptr, nullptr,
             [&](int code, const char*, const char*, int, int) { done_code_2 = code; });
  server.join();

  REQUIRE(done_code_2 == 0);
  REQUIRE(writer_calls_1 == 0);
  REQUIRE(upload_calls_1 == 0);
}
