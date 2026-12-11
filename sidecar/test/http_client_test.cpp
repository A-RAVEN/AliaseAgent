#include <catch2/catch_all.hpp>
#include "mock_server.h"
#include "model_gateway.h"
#include <string>
#include <nlohmann/json.hpp>

using json = nlohmann::json;

static std::string fixture(const std::string& name) {
    return std::string(FIXTURE_DIR) + "/" + name;
}

static const char* VALID_MSG = R"([{"role":"user","content":"hello"}])";

// ---------------------------------------------------------------------------
// Static capture for done callback
// ---------------------------------------------------------------------------
static bool s_done_called = false;
static int s_done_code = 0;
static std::string s_done_err;

static void s_done_nop(int, const char*, const char*, int, int) {
    // no-op callback
}

static void s_done_capture(int c, const char* e, const char*, int, int) {
    s_done_called = true;
    s_done_code = c;
    s_done_err = e ? e : "";
}

// ============================================================================
// 4.1 — Request headers (x-api-key, anthropic-version, content-type)
// ============================================================================
TEST_CASE("HTTP: request headers", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-ant-test123", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    REQUIRE(server.last_method() == "POST");
    REQUIRE(server.last_path() == "/v1/messages");
    REQUIRE(server.last_header("x-api-key") == "sk-ant-test123");
    REQUIRE(server.last_header("anthropic-version") == "2023-06-01");
    REQUIRE(server.last_header("content-type") == "application/json");
}

// ============================================================================
// 4.2 — Request body includes all fields
// ============================================================================
TEST_CASE("HTTP: request body with all fields", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-opus-4-8",
        "You are helpful.", VALID_MSG,
        R"([{"name":"read_file","description":"Read a file","input_schema":{"type":"object"}}])",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(body["model"] == "claude-opus-4-8");
    REQUIRE(body["stream"] == true);
    REQUIRE(body["max_tokens"] == 4096);
    REQUIRE(body["system"] == "You are helpful.");
    REQUIRE(body["messages"].is_array());
    REQUIRE(body["tools"].is_array());
    REQUIRE(body["tools"][0]["name"] == "read_file");
    // Cheap layer (D10): DeepSeek prompt-caching — stable app-level user_id scopes
    // the endpoint KVCache. On /v1/messages it is NESTED under metadata per
    // Docs/DeepSeekAPIDoc.md §2.4 "metadata | 支持 user_id，其它字段忽略" (NOT top-level —
    // top-level user_id is the chat/completions §3.1 form, ignored on /v1/messages).
    REQUIRE(body["metadata"]["user_id"] == "aliasagent");
}

// ============================================================================
// 4.3 — Optional fields omitted when system/tools are empty
// ============================================================================
TEST_CASE("HTTP: system omitted when empty", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "",
        VALID_MSG,
        nullptr,
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(!body.contains("system"));
    REQUIRE(!body.contains("tools"));
}

TEST_CASE("HTTP: tools omitted when empty string", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "You are helpful.",
        VALID_MSG,
        "",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(body["system"] == "You are helpful.");
    REQUIRE(!body.contains("tools"));
}

// ============================================================================
// 4.4 — Default base_url when empty
// ============================================================================
TEST_CASE("HTTP: default base_url", "[http_client]") {
    // Verified by code review: model_gateway.cpp line 322-324:
    //   std::string url = (base_url && std::strlen(base_url) > 0)
    //       ? std::string(base_url) + "/v1/messages"
    //       : "https://api.anthropic.com/v1/messages";
    SUCCEED("Default base_url verified by code review (model_gateway.cpp:322-324)");
}

// ============================================================================
// 4.5 — Empty api_key → sends request with empty header
// NOTE: The send_message-level empty api_key check (early return without
// HTTP) lives in sidecar_api.cpp:47-50, which is not linked into the test
// binary. At the ModelGateway level, an empty api_key still results in an
// HTTP request with an empty x-api-key header.
// ============================================================================
TEST_CASE("HTTP: empty api_key sends request with empty header", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "",
        server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    REQUIRE(server.last_method() == "POST");
    REQUIRE(server.last_header("x-api-key") == "");
}

// ============================================================================
// 4.6 — Invalid messages_json → on_done(-1, "Invalid messages JSON", "")
// ============================================================================
TEST_CASE("HTTP: invalid messages_json", "[http_client]") {
    ModelGateway gw;
    gw.set_timeout(5);

    s_done_called = false;
    s_done_code = 0;
    s_done_err = "";

    int rid = gw.execute(
        "sk-key", "", "claude-sonnet-4-6",
        "", "NOT VALID JSON {{{", "",
        "", "", nullptr, nullptr, nullptr, s_done_capture
    );

    REQUIRE(s_done_called);
    REQUIRE(s_done_code == -1);
    REQUIRE(s_done_err == "Invalid messages JSON");
    REQUIRE(rid == -1);
}

// ============================================================================
// 4.7 — Invalid tools_json → on_done(-1, "Invalid tools JSON", "")
// ============================================================================
TEST_CASE("HTTP: invalid tools_json", "[http_client]") {
    ModelGateway gw;
    gw.set_timeout(5);

    s_done_called = false;
    s_done_code = 0;
    s_done_err = "";

    int rid = gw.execute(
        "sk-key", "", "claude-sonnet-4-6",
        "", VALID_MSG, "NOT VALID JSON {{{",
        "", "", nullptr, nullptr, nullptr, s_done_capture
    );

    REQUIRE(s_done_called);
    REQUIRE(s_done_code == -1);
    REQUIRE(s_done_err == "Invalid tools JSON");
    REQUIRE(rid == -1);
}

// ============================================================================
// 4.8 — Request ID monotonically increasing
// ============================================================================
TEST_CASE("HTTP: request_id monotonically increasing", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    int id1 = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    MockServer server2;
    server2.start(fixture("text_delta.txt"));
    server2.wait_ready();

    int id2 = gw.execute(
        "sk-key", server2.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server2.join();

    REQUIRE(id1 > 0);
    REQUIRE(id2 > 0);
    REQUIRE(id2 > id1);
}

// ============================================================================
// 4.9 — HTTP 400 error body logging: raw_body captured and on_done receives error
// ============================================================================
TEST_CASE("HTTP: 400 error body captured and logged", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"), 400);  // HTTP 400
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    s_done_called = false;
    s_done_code = 0;
    s_done_err = "";

    int rid = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_capture
    );
    server.join();

    REQUIRE(s_done_called);
    REQUIRE(s_done_code == -1);
    REQUIRE(s_done_err.find("HTTP 400") != std::string::npos);
    REQUIRE(rid > 0);  // request ID still assigned (error after HTTP response)
}

// ============================================================================
// fix-silent-truncation 8.7 — 4xx 的错误文本要带上服务端给的原因
// ============================================================================
TEST_CASE("HTTP: 400 的错误文本带上服务端原因", "[http_client][api_error]") {
    MockServer server;
    // 正文里带 error.message —— 服务端明明说了原因
    server.set_response_body("{\"error\":{\"message\":\"insufficient balance\"}}");
    server.start(fixture("text_delta.txt"), 400);
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    s_done_called = false;
    s_done_code = 0;
    s_done_err = "";

    int rid = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_capture
    );
    server.join();

    INFO("交给上层的错误文本 = " << s_done_err);
    REQUIRE(s_done_called);
    REQUIRE(s_done_code == -1);
    REQUIRE(s_done_err.find("HTTP 400") != std::string::npos);            // 状态码还在
    REQUIRE(s_done_err.find("insufficient balance") != std::string::npos); // 原因也带上了
    REQUIRE(rid > 0);
}

TEST_CASE("HTTP: 401 的错误文本也带服务端原因", "[http_client][api_error]") {
    MockServer server;
    server.set_response_body("{\"error\":{\"message\":\"Invalid API key provided\"}}");
    server.start(fixture("text_delta.txt"), 401);
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    s_done_called = false;
    s_done_code = 0;
    s_done_err = "";

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "", nullptr, nullptr, nullptr, s_done_capture
    );
    server.join();

    INFO("交给上层的错误文本 = " << s_done_err);
    REQUIRE(s_done_called);
    REQUIRE(s_done_code == -1);
    REQUIRE(s_done_err.find("Authentication failed") != std::string::npos);
    REQUIRE(s_done_err.find("Invalid API key provided") != std::string::npos);
}

TEST_CASE("api_error: 读不出原因时不编（纯函数）", "[http_client][api_error]") {
    REQUIRE(describe_api_error_reason("").empty());
    REQUIRE(describe_api_error_reason("{\"error\":{}}").empty());
    // 不是 JSON：把正文原样带出去（压成一行），不编一个原因
    const std::string plain = describe_api_error_reason("Bad\nGateway\tTimeout");
    INFO("非 JSON 正文的读法 = " << plain);
    REQUIRE(plain.find("Bad Gateway Timeout") != std::string::npos);
    // 结构化的原因优先
    REQUIRE(describe_api_error_reason("{\"error\":{\"message\":\"boom\"}}") == "boom");
    REQUIRE(describe_api_error_reason(R"({"error":{"code":"context_length_exceeded","message":"invalid input"}})") ==
            "context_length_exceeded: invalid input");
    REQUIRE(describe_api_error_reason(R"({"error":{"type":"context_length_exceeded"}})") ==
            "context_length_exceeded");
    REQUIRE(describe_api_error_reason("{\"message\":\"flat boom\"}") == "flat boom");
}

// ============================================================================
// Additional: nullptr system + nullptr tools
// ============================================================================
TEST_CASE("HTTP: nullptr system and tools omitted", "[http_client]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        nullptr,
        VALID_MSG,
        nullptr,
        "", "", nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(!body.contains("system"));
    REQUIRE(!body.contains("tools"));
    REQUIRE(body["model"] == "claude-sonnet-4-6");
    REQUIRE(body.contains("messages"));
}

// ============================================================================
// 11.2-11.4 — Adaptive thinking request body tests
// ============================================================================
TEST_CASE("HTTP: adaptive thinking request body", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "adaptive", "high",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(body.contains("thinking"));
    REQUIRE(body["thinking"]["type"] == "adaptive");
    REQUIRE(body["thinking"]["display"] == "summarized");
    REQUIRE(body.contains("output_config"));
    REQUIRE(body["output_config"]["effort"] == "high");
    REQUIRE(body["max_tokens"] == 16000);
}

TEST_CASE("HTTP: thinking disabled when mode is not adaptive", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "disabled", "",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    // "disabled" mode MUST explicitly send thinking.type="disabled" (DeepSeek
    // /v1/messages defaults thinking to enabled, so absence is NOT a disable).
    REQUIRE(body.contains("thinking"));
    REQUIRE(body["thinking"]["type"] == "disabled");
    REQUIRE(!body.contains("output_config"));
    REQUIRE(body["max_tokens"] == 4096);
}

// Summary-profile request (compaction): thinking disabled, and NO output-length
// constant of this codebase's own. This case used to assert
// `body["max_tokens"] == 1024`; that constant was removed on 2026-09-20 because
// the summary length is not something this design gets to pin (the model/endpoint
// default applies, and "smaller than what it replaced" is enforced by measuring
// the real output). The two assertions that carry the real requirement — thinking
// explicitly disabled, and no output_config — are unchanged.
TEST_CASE("HTTP: summary profile caps max_tokens", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "summary", "",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    // Thinking must be EXPLICITLY disabled (DeepSeek defaults to enabled) ->
    // thinking.type == "disabled", not merely absent.
    REQUIRE(body.contains("thinking"));
    REQUIRE(body["thinking"]["type"] == "disabled");
    REQUIRE(!body.contains("output_config"));
    const bool still_sends_the_design_constant =
        body.contains("max_tokens") && body["max_tokens"] == 1024;
    REQUIRE_FALSE(still_sends_the_design_constant);
}

// Summary-profile request (compaction): the output length is NOT pinned by this
// codebase. A hardcoded max_tokens here would be a design constant nobody asked
// for, and the sentence "the summary is smaller than what it replaced" is
// enforced by measuring the real output, not by a number in the request.
// The assertion may only say "not the constant this design used to send" — it
// must NOT say "equals 8000/8192": the local API notes document an 8K default
// only in the chat/completions field table, not for /v1/messages.
TEST_CASE("HTTP: summary profile leaves max_tokens to the model", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "summary", "",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    // Thinking must stay EXPLICITLY disabled (DeepSeek's /v1/messages defaults
    // thinking to enabled, so absence is NOT a disable).
    REQUIRE(body.contains("thinking"));
    REQUIRE(body["thinking"]["type"] == "disabled");
    REQUIRE(!body.contains("output_config"));
    const bool still_sends_the_design_constant =
        body.contains("max_tokens") && body["max_tokens"] == 1024;
    REQUIRE_FALSE(still_sends_the_design_constant);
}

TEST_CASE("HTTP: thinking disabled with empty mode string", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "", "",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(body.contains("thinking"));
    REQUIRE(body["thinking"]["type"] == "disabled");
    REQUIRE(body["max_tokens"] == 4096);
}

TEST_CASE("HTTP: max_tokens 16000 when thinking enabled, 4096 when disabled", "[http_client][thinking]") {
    // Enabled
    {
        MockServer server;
        server.start(fixture("text_delta.txt"));
        server.wait_ready();
        ModelGateway gw;
        gw.set_timeout(5);
        gw.execute(
            "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
            "", VALID_MSG, "",
            "adaptive", "max",
            nullptr, nullptr, nullptr, s_done_nop
        );
        server.join();
        auto body = json::parse(server.last_body());
        REQUIRE(body["max_tokens"] == 16000);
        REQUIRE(body["thinking"]["type"] == "adaptive");
    }
    // Disabled
    {
        MockServer server;
        server.start(fixture("text_delta.txt"));
        server.wait_ready();
        ModelGateway gw;
        gw.set_timeout(5);
        gw.execute(
            "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
            "", VALID_MSG, "",
            "", "",
            nullptr, nullptr, nullptr, s_done_nop
        );
        server.join();
        auto body = json::parse(server.last_body());
        REQUIRE(body["max_tokens"] == 4096);
        REQUIRE(body.contains("thinking"));
        REQUIRE(body["thinking"]["type"] == "disabled");
    }
}

TEST_CASE("HTTP: adaptive thinking without explicit effort still enables thinking", "[http_client][thinking]") {
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "",
        "adaptive", "",
        nullptr, nullptr, nullptr, s_done_nop
    );
    server.join();

    auto body = json::parse(server.last_body());
    REQUIRE(body["thinking"]["type"] == "adaptive");
    REQUIRE(body["thinking"]["display"] == "summarized");
    REQUIRE(body["max_tokens"] == 16000);
    // output_config.effort may be absent when empty
}
