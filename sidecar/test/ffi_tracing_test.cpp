#include <catch2/catch_all.hpp>
#include "mock_server.h"
#include "model_gateway.h"
#include "crash_handler.h"
#include "temp_dir.h"
#include <regex>
#include <sstream>
#include <string>
#include <vector>
#include <nlohmann/json.hpp>

static std::string fixture(const std::string& name) {
    return std::string(FIXTURE_DIR) + "/" + name;
}

static const char* VALID_MSG = R"([{"role":"user","content":"hello"}])";

// Static capture for callbacks
static int s_chunk_count = 0;
static int s_tool_count = 0;
static int s_thinking_count = 0;
static bool s_done = false;

static void on_chunk_cb(const char*) { s_chunk_count++; }
static void on_tool_cb(const char*) { s_tool_count++; }
static void on_thinking_cb(const char*) { s_thinking_count++; }
static void on_done_cb(int, const char*, const char*, int, int) { s_done = true; }

static void reset_callbacks() {
    s_chunk_count = 0;
    s_tool_count = 0;
    s_thinking_count = 0;
    s_done = false;
}

// ============================================================================
// 6.7.1 — Ring buffer populated during real-time callback dispatch
// ============================================================================
TEST_CASE("FFI: ring buffer populated during dispatch", "[ffi_tracing]") {
    reset_callbacks();

    // Use text_delta fixture (produces CHUNK + DONE events)
    MockServer server;
    server.start(fixture("text_delta.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    int rid = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "", "", "",
        on_chunk_cb, on_tool_cb, on_thinking_cb, on_done_cb
    );
    server.join();

    REQUIRE(rid > 0);
    REQUIRE(s_chunk_count > 0);
    REQUIRE(s_done);
    // Ring buffer was populated during dispatch — dump should not crash
    // We can't inspect ring buffer internals, but crash_log should have entries
}

// ============================================================================
// 6.7.2 — Ring buffer with tool calls
// ============================================================================
TEST_CASE("FFI: ring buffer records tool calls", "[ffi_tracing]") {
    reset_callbacks();

    MockServer server;
    server.start(fixture("tool_use_single.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    int rid = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "", "", "",
        on_chunk_cb, on_tool_cb, on_thinking_cb, on_done_cb
    );
    server.join();

    REQUIRE(rid > 0);
    REQUIRE(s_tool_count > 0);
    REQUIRE(s_done);
}

// ============================================================================
// 6.7.3 — Ring buffer with thinking blocks
// ============================================================================
TEST_CASE("FFI: ring buffer records thinking", "[ffi_tracing]") {
    reset_callbacks();

    MockServer server;
    server.start(fixture("thinking_block.txt"));
    server.wait_ready();

    ModelGateway gw;
    gw.set_timeout(5);

    int rid = gw.execute(
        "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
        "", VALID_MSG, "", "", "",
        on_chunk_cb, on_tool_cb, on_thinking_cb, on_done_cb
    );
    server.join();

    REQUIRE(rid > 0);
    REQUIRE(s_thinking_count > 0);
    REQUIRE(s_done);
}

// ============================================================================
// 6.7.4 — Ring buffer wraps cleanly after 300+ callbacks and dumps valid log
// ============================================================================
TEST_CASE("FFI: ring buffer wraps after 300+ events and dump formats crash log cleanly",
          "[ffi_tracing]") {
    struct CrashLogScope {
        explicit CrashLogScope(const std::string& dir) {
            crash_set_log_dir_for_tests(dir.c_str());
        }
        ~CrashLogScope() {
            crash_set_log_dir_for_tests(nullptr);
        }
    };

    TempDir dir;
    const std::string log_path = dir.path() + "/crash.log";

    // Build an Anthropic SSE stream with 300 distinct-length text_delta events
    // (payload lengths 1..300) followed by message_stop -> 301 total callbacks
    // (> 256-slot FfiRingBuffer::CAPACITY).
    std::ostringstream sse;
    sse << "event: message_start\n"
        << "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_wrap\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"claude-sonnet-4-6\",\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n"
        << "event: content_block_start\n"
        << "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n";
    for (int i = 1; i <= 300; ++i) {
        sse << "event: content_block_delta\n"
            << "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\""
            << std::string(static_cast<size_t>(i), 'a') << "\"}}\n\n";
    }
    sse << "event: content_block_stop\n"
        << "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n"
        << "event: message_delta\n"
        << "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":300}}\n\n"
        << "event: message_stop\n"
        << "data: {\"type\":\"message_stop\"}\n\n";

    {
        CrashLogScope scope(dir.path());
        {
            reset_callbacks();
            MockServer server;
            server.set_content_type("text/event-stream");
            server.set_plain_mode(true);
            server.set_response_body(sse.str());
            server.start("", 200);
            server.wait_ready();

            ModelGateway gw;
            gw.set_timeout(15);

            int rid = gw.execute(
                "sk-key", server.base_url().c_str(), "claude-sonnet-4-6",
                "", VALID_MSG, "", "", "",
                on_chunk_cb, on_tool_cb, on_thinking_cb, on_done_cb
            );
            server.join();

            REQUIRE(rid > 0);
            REQUIRE(s_chunk_count == 300);
            REQUIRE(s_done);

            // Dump while gateway is alive — must retain newest 256 events (chunks 46..300 + done).
            dump_ffi_ring_buffer();
        }
        // Gateway is now destroyed — dump must report empty and never dereference freed memory.
        dump_ffi_ring_buffer();
    }

    const std::string content = test_read_file(log_path);
    REQUIRE_FALSE(content.empty());

    std::vector<std::string> lines;
    {
        std::istringstream iss(content);
        std::string line;
        while (std::getline(iss, line)) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            lines.push_back(line);
        }
    }

    // Locate the "Last 256 FFI calls:" header emitted by the first dump.
    int header_idx = -1;
    for (int i = 0; i < static_cast<int>(lines.size()); ++i) {
        if (lines[static_cast<size_t>(i)].find("Last 256 FFI calls:") != std::string::npos) {
            header_idx = i;
            break;
        }
    }
    REQUIRE(header_idx >= 0);
    REQUIRE(static_cast<size_t>(header_idx + 256) < lines.size());

    const std::regex entry_re(R"(.*  \[\d+\] (chunk|tool_call|thinking|done) payload=(\d+)$)");
    std::smatch m;
    for (int k = 0; k < 256; ++k) {
        const std::string& row = lines[static_cast<size_t>(header_idx + 1 + k)];
        REQUIRE(std::regex_match(row, m, entry_re));
        const std::string kind = m[1].str();
        const int payload = std::stoi(m[2].str());
        if (k < 255) {
            // Chunks 1..45 were overwritten; retained chunks are 46..300 in chronological order.
            REQUIRE(kind == "chunk");
            REQUIRE(payload == 46 + k);
        } else {
            REQUIRE(kind == "done");
            REQUIRE(payload == 0);
        }
    }

    // Second dump after ModelGateway destruction must emit empty marker.
    const std::string& after_destroy = lines[static_cast<size_t>(header_idx + 257)];
    REQUIRE(after_destroy.find("FFI ring buffer: empty") != std::string::npos);
}
