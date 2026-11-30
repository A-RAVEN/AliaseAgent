#include <catch2/catch_all.hpp>
#include "browser.h"
#include "context.h"
#include "context_api.h"
#include <nlohmann/json.hpp>
#include <string>
#include <vector>
#include <map>
#include <cwctype>

#ifdef _WIN32
#include <windows.h>
#include <tlhelp32.h>
#endif

using json = nlohmann::json;
using namespace browser;

namespace {

#ifdef _WIN32

struct ProcessRow {
    DWORD pid;
    std::string image;  // lower-case basename of the executable path
};

// 从 `root` 出发的全部后代 PID（Toolhelp 快照按 ParentProcessID 走整棵树）。
std::vector<DWORD> descendant_pids_of(DWORD root) {
    std::map<DWORD, std::vector<DWORD>> children;
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return {};
    PROCESSENTRY32W entry = {};
    entry.dwSize = sizeof(entry);
    if (Process32FirstW(snapshot, &entry)) {
        do {
            children[entry.th32ParentProcessID].push_back(entry.th32ProcessID);
        } while (Process32NextW(snapshot, &entry));
    }
    CloseHandle(snapshot);

    std::vector<DWORD> pids;
    std::vector<DWORD> frontier{root};
    while (!frontier.empty()) {
        const DWORD parent = frontier.back();
        frontier.pop_back();
        const auto it = children.find(parent);
        if (it == children.end()) continue;
        for (const DWORD child : it->second) {
            pids.push_back(child);
            frontier.push_back(child);
        }
    }
    return pids;
}

// 本进程的全部后代（image 取小写 basename，便于找 msedge/python）。
std::vector<ProcessRow> descendant_processes() {
    const std::vector<DWORD> pids = descendant_pids_of(GetCurrentProcessId());

    std::vector<ProcessRow> rows;
    for (const DWORD pid : pids) {
        std::string image;
        HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if (process != nullptr) {
            wchar_t buffer[32768] = {0};
            DWORD size = 32768;
            if (QueryFullProcessImageNameW(process, 0, buffer, &size)) {
                std::wstring wide(buffer, size);
                const size_t sep = wide.find_last_of(L"\\/");
                if (sep != std::wstring::npos) wide = wide.substr(sep + 1);
                for (const wchar_t ch : wide) {
                    image.push_back(static_cast<char>(towlower(ch)));
                }
            }
            CloseHandle(process);
        }
        rows.push_back(ProcessRow{pid, image});
    }
    return rows;
}

std::vector<DWORD> browser_descendants() {
    std::vector<DWORD> out;
    for (const auto& row : descendant_processes()) {
        if (row.image == "msedge.exe" || row.image == "chrome.exe") out.push_back(row.pid);
    }
    return out;
}

bool terminate_pid(DWORD pid) {
    HANDLE process = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, FALSE, pid);
    if (process == nullptr) return false;
    const bool ok = TerminateProcess(process, 1) != 0;
    WaitForSingleObject(process, 2000);
    CloseHandle(process);
    return ok;
}

#endif  // _WIN32

}  // namespace

// ============================================================================
// add-browser-tool (tasks 3.1-3.3, 5.2) — persistent Playwright browser worker.
//
// These tests exercise the sidecar's browser tool boundary:
//   - browser_available() probe returns well-formed JSON (never empty/throw).
//   - When the browser stack is ABSENT the ops degrade to a readable error
//     (never a silent success placeholder) — the graceful-degradation contract.
//   - When the stack IS present, one real persistent session drives a navigate
//     then snapshot — validating the C++ persistent-subprocess process
//     management (spawn + per-command stdin/stdout round-trip + state carry).
//     (The full multi-step behavior is covered by the live integration test.)
//
// change browser-headless-panel: the browser is HEADLESS now (no OS window), and
// browser_screenshot is covered below — per-context routing (two contexts must not
// capture each other's page) and the deliberate "never auto-open a session"
// difference from browser_snapshot.
//
// A json::parse failure throws and fails the case, so invalid JSON from any
// browser_* export is a caught regression.
// ============================================================================

TEST_CASE("browser: availability probe returns well-formed JSON", "[browser]") {
    auto result = browser::browser_available();
    CHECK_FALSE(result.empty());
    auto j = json::parse(result);  // throws -> fail if malformed
    REQUIRE(j["ok"].get<bool>() == true);
    REQUIRE(j.contains("available"));
    REQUIRE(j["available"].is_boolean());
    INFO("browser_available -> " << result);
}

TEST_CASE("browser: ops return model-visible JSON (never empty / throw)", "[browser]") {
    // Each op (even on a missing stack) must produce a parseable JSON object with
    // an `ok` field — never an empty string, never a crash.
    auto avail = json::parse(browser::browser_available());
    bool has_browser = avail["available"].get<bool>();

    if (!has_browser) {
        // Graceful degradation: without the stack, ops return a readable error,
        // NOT a success placeholder.
        auto nav = json::parse(browser::browser_navigate("{\"url\":\"data:text/html,hi\"}"));
        CHECK(nav["ok"].get<bool>() == false);
        CHECK(nav.contains("error"));
        auto snap = json::parse(browser::browser_snapshot("{}"));
        CHECK(snap["ok"].get<bool>() == false);
        CHECK(snap.contains("error"));
        WARN("browser stack absent - verified degradation contract");
    } else {
        WARN("browser present - headless real behavior is exercised in the "
             "next case, not here");
    }
}

TEST_CASE("browser: persistent session carries state across commands", "[browser]") {
    auto avail = json::parse(browser::browser_available());
    if (!avail["available"].get<bool>()) {
        WARN("browser stack absent - skipping real-session case");
        SUCCEED();
        return;
    }
    browser::reset_session(false);  // fresh session startup

    // Navigate a synthetic data URL (no network), assert a non-trivial snapshot.
    const char* html =
        "<html><body><h1>Hello Browser</h1><p id='p'>Alpha</p></body></html>";
    std::string url = std::string("data:text/html,<html><body><h1>Hello Browser</h1>"
                                  "<p id='p'>Alpha</p></body></html>");
    auto nav_req = json{{"url", url}}.dump();
    auto nav = json::parse(browser::browser_navigate(nav_req));
    INFO("navigate -> " << nav.dump());
    REQUIRE(nav["ok"].get<bool>() == true);
    REQUIRE(nav.value("snapshot_len", 0) > 0);
    REQUIRE(nav["snapshot"].get<std::string>().find("Hello Browser") != std::string::npos);

    // A second command on the SAME session must succeed and see the same page
    // (state carries — this is what distinguishes persistent from one-shot).
    auto snap = json::parse(browser::browser_snapshot("{}"));
    INFO("snapshot -> " << snap.dump());
    REQUIRE(snap["ok"].get<bool>() == true);
    REQUIRE(snap.value("snapshot_len", 0) > 0);
    REQUIRE(snap["snapshot"].get<std::string>().find("Hello Browser") != std::string::npos);

    // Click a selector that exists; still ok, snapshot fresh.
    auto click = json::parse(browser::browser_click("{\"selector\":\"#p\"}"));
    INFO("click -> " << click.dump());
    REQUIRE(click["ok"].get<bool>() == true);
    (void)html;
}

TEST_CASE("browser: dead worker surfaces dead:true once, then explicit reopen", "[browser]") {
    auto avail = json::parse(browser::browser_available());
    if (!avail["available"].get<bool>()) {
        WARN("browser stack absent - skipping dead-path case");
        SUCCEED();
        return;
    }
    // Simulate a session that HAD started then its worker died between commands.
    browser::reset_session(true);

    // The next command must surface a detectable dead:true (never silently restart).
    auto dead = json::parse(browser::browser_snapshot("{}"));
    INFO("post-death snapshot -> " << dead.dump());
    REQUIRE(dead["ok"].get<bool>() == false);
    REQUIRE(dead["dead"].get<bool>() == true);
    REQUIRE(dead["needs_relaunch"].get<bool>() == true);

    // The AI's explicit reopen is the next command: a fresh session starts and works.
    auto reopened = json::parse(browser::browser_snapshot("{}"));
    INFO("reopen snapshot -> " << reopened.dump());
    REQUIRE(reopened["ok"].get<bool>() == true);
}

// change browser-headless-panel task 4.3: browser_screenshot routing + the
// no-implicit-open semantic difference. Real worker + real Edge (headless).
TEST_CASE("browser: screenshot routes per context and never opens a session", "[browser]") {
    auto avail = json::parse(browser::browser_available());
    if (!avail["available"].get<bool>()) {
        WARN("browser stack absent - skipping screenshot case");
        SUCCEED();
        return;
    }
    context::reset_registry_for_tests();
    auto ctx_a = context_api::ensure_context("shot-ctx-a", nullptr);
    auto ctx_b = context_api::ensure_context("shot-ctx-b", nullptr);
    // 已注册但从未开浏览器会话的上下文（组 context 在真实流程里就是这个状态）。
    auto ctx_idle = context_api::ensure_context("shot-ctx-idle", nullptr);
    REQUIRE(ctx_a != nullptr);
    REQUIRE(ctx_b != nullptr);
    REQUIRE(ctx_idle != nullptr);

    const std::string url_a =
        "data:text/html,<body style='background:%23ff0000'><h1>PAGE-ALPHA</h1></body>";
    const std::string url_b =
        "data:text/html,<body style='background:%230000ff'><h1>PAGE-BETA</h1></body>";

    // 每个上下文各自导航（ctx 版入口 = 导出函数走的同一条 Lease/FFI 路径）。
    auto nav_a = json::parse(context_api::browser_navigate(*ctx_a, json{{"url", url_a}}.dump().c_str()));
    auto nav_b = json::parse(context_api::browser_navigate(*ctx_b, json{{"url", url_b}}.dump().c_str()));
    INFO("nav A -> " << nav_a.dump());
    INFO("nav B -> " << nav_b.dump());
    REQUIRE(nav_a["ok"].get<bool>() == true);
    REQUIRE(nav_b["ok"].get<bool>() == true);

    const std::string req = json{{"quality", 60}, {"maxWidth", 640}}.dump();
    auto shot_a = json::parse(context_api::browser_screenshot(*ctx_a, req.c_str()));
    auto shot_b = json::parse(context_api::browser_screenshot(*ctx_b, req.c_str()));
    INFO("shot A -> " << shot_a.dump().substr(0, 400));
    INFO("shot B -> " << shot_b.dump().substr(0, 400));
    REQUIRE(shot_a["ok"].get<bool>() == true);
    REQUIRE(shot_b["ok"].get<bool>() == true);
    // 路由：各自截到各自的活跃页，不串。
    REQUIRE(shot_a["url"].get<std::string>() == url_a);
    REQUIRE(shot_b["url"].get<std::string>() == url_b);
    REQUIRE(shot_a["mime"].get<std::string>() == "image/jpeg");
    REQUIRE(shot_a["image"].get<std::string>() != shot_b["image"].get<std::string>());
    // 形状与 base64：/9j/ 前缀 = JPEG(ffd8ff)、宽度受 maxWidth 约束。
    const std::string image_a = shot_a["image"].get<std::string>();
    REQUIRE(image_a.rfind("/9j/", 0) == 0);
    const int bytes_a = shot_a["byteLength"].get<int>();
    REQUIRE(bytes_a > 0);
    REQUIRE(static_cast<int>(image_a.size()) == ((bytes_a + 2) / 3) * 4);
    REQUIRE(shot_a["width"].get<int>() == 640);
    REQUIRE(shot_a["height"].get<int>() > 0);

    // 无存活会话：已注册但从未开浏览器的 ctx 必须可归因失败，且不隐式开会话。
    auto idle = json::parse(context_api::browser_screenshot(*ctx_idle, "{}"));
    INFO("idle ctx screenshot -> " << idle.dump());
    REQUIRE(idle["ok"].get<bool>() == false);
    REQUIRE(idle["dead"].get<bool>() == true);
    REQUIRE(idle["code"].get<std::string>() == "no_session");
    REQUIRE(ctx_idle->browser_state().has_session == false);

    // 未知句柄：走既有的 unknown_context 形状（不创建上下文）。
    auto unknown = json::parse(context_api::browser_screenshot("never-created", "{}"));
    INFO("unknown handle -> " << unknown.dump());
    REQUIRE(unknown["ok"].get<bool>() == false);
    REQUIRE(unknown["code"].get<std::string>() == "unknown_context");

    // 对照：同一个从未开过会话的 ctx，browser_snapshot 仍会（显式 open 语义）建会话
    // ——证明截图的「不隐式开会话」是刻意的唯一差异，不是两边都坏了。
    auto opened = json::parse(context_api::browser_snapshot(*ctx_idle, "{}"));
    INFO("idle ctx snapshot (auto-open) -> " << opened.dump());
    REQUIRE(opened["ok"].get<bool>() == true);
    REQUIRE(ctx_idle->browser_state().has_session == true);
    auto after_open = json::parse(context_api::browser_screenshot(*ctx_idle, "{}"));
    REQUIRE(after_open["ok"].get<bool>() == true);

    // 死亡 worker：把 ctx_a 记成「开过、但进程已死」→ 截图必须报 no_session
    // （worker not running），不是静默重开一张空白页去截。
    context::Context::bind(ctx_a.get());
    browser::reset_session(true);
    auto dead = json::parse(context_api::browser_screenshot(*ctx_a, "{}"));
    context::Context::bind(nullptr);
    INFO("dead worker screenshot -> " << dead.dump());
    REQUIRE(dead["ok"].get<bool>() == false);
    REQUIRE(dead["dead"].get<bool>() == true);
    REQUIRE(dead["code"].get<std::string>() == "no_session");
    REQUIRE(dead["error"].get<std::string>().find("worker not running") != std::string::npos);

    context::reset_registry_for_tests();
}

// change browser-headless-panel 任务 7.2：浏览器任务结束 / worker 被强杀后不得残留
// msedge 子进程。这里**先强杀 python worker**（不走 stdin EOF 的优雅退出），再让
// sidecar 的 stop_worker 扫尾 —— 断言的是「进程树回收」这条产品路径，不是 Playwright
// 自己正常关闭的那种情况。
TEST_CASE("browser: killing the worker leaves no browser child processes (orphan sweep)",
          "[browser]") {
    auto avail = json::parse(browser::browser_available());
    if (!avail["available"].get<bool>()) {
        WARN("browser stack absent - skipping orphan-sweep case");
        SUCCEED();
        return;
    }
#ifdef _WIN32
    context::reset_registry_for_tests();
    // 先正常停一次，保证这个用例从“干净状态”起。
    browser::reset_session(false);
    auto ctx = context_api::ensure_context("orphan-ctx", nullptr);
    REQUIRE(ctx != nullptr);
    auto nav = json::parse(context_api::browser_navigate(
        *ctx, R"({"url":"data:text/html,<body><h1>ORPHAN-TEST</h1></body>"})"));
    INFO("navigate -> " << nav.dump());
    REQUIRE(nav["ok"].get<bool>() == true);

    // 等 Edge 真的起来（headless：无窗口，但进程在）。
    std::vector<DWORD> before;
    for (int attempt = 0; attempt < 50; ++attempt) {
        before = browser_descendants();
        if (!before.empty()) break;
        Sleep(100);
    }
    INFO("msedge descendants before kill: " << before.size());
    REQUIRE_FALSE(before.empty());

    // 找 python worker（本进程的后代里 image == python.exe）并强杀它。
    DWORD worker_pid = 0;
    for (const auto& row : descendant_processes()) {
        if (row.image == "python.exe" || row.image == "python3.exe") {
            worker_pid = row.pid;
            break;
        }
    }
    INFO("worker pid: " << worker_pid);
    REQUIRE(worker_pid != 0);
    REQUIRE(terminate_pid(worker_pid));
    // 等进程真的消失（强杀是异步的）。
    for (int attempt = 0; attempt < 50; ++attempt) {
        bool alive = false;
        for (const auto& row : descendant_processes()) {
            if (row.pid == worker_pid) alive = true;
        }
        if (!alive) break;
        Sleep(100);
    }

    // 产品路径：停 worker（stop_worker 里的整棵后代树回收）。
    context::Context::bind(ctx.get());
    browser::reset_session(true);
    context::Context::bind(nullptr);

    std::vector<DWORD> after;
    for (int attempt = 0; attempt < 50; ++attempt) {
        after = browser_descendants();
        if (after.empty()) break;
        Sleep(200);
    }
    INFO("msedge descendants after sweep: " << after.size());
    for (const DWORD pid : after) INFO("  leftover pid: " << pid);
    REQUIRE(after.empty());

    context::reset_registry_for_tests();
#else
    WARN("orphan sweep is Windows-only");
    SUCCEED();
#endif
}

// change browser-headless-panel 7.1/7.2 的机制级证据：本机 AssignProcessToJobObject
// 恰好成功时，job 关闭也能杀掉 Edge，会把「整棵后代树回收」这条 in_job=false 路径
// 盖住（实测：把 stop_worker 里的 sweep 注释掉，上面那条 outcome 用例仍绿）。
// 所以这里直接对一棵**自造的**两层进程树（cmd.exe → ping.exe）调用同一个 sweep 函数，
// 断言它真的按父子关系把后代杀干净。
TEST_CASE("browser: orphan sweep terminates a whole descendant tree (in_job=false path)",
          "[browser]") {
#ifdef _WIN32
    // cmd.exe /c ping：cmd 是 root，ping 是它的子进程（两层树）。
    STARTUPINFOA si = {};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi = {};
    std::string cmdline = "cmd.exe /c ping -n 30 127.0.0.1";
    std::vector<char> buffer(cmdline.begin(), cmdline.end());
    buffer.push_back('\0');
    REQUIRE(CreateProcessA(nullptr, buffer.data(), nullptr, nullptr, FALSE,
                           CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi) != 0);
    CloseHandle(pi.hThread);
    const DWORD root = pi.dwProcessId;

    // 等子进程 ping 真的起来（sweep 只看调用那一刻快照里的树）。
    std::vector<DWORD> children;
    for (int attempt = 0; attempt < 50; ++attempt) {
        children = descendant_pids_of(root);
        if (!children.empty()) break;
        Sleep(100);
    }
    INFO("spawned tree root=" << root << " child count=" << children.size());
    REQUIRE_FALSE(children.empty());

    const int terminated = browser::sweep_descendants_for_tests(root);
    INFO("sweep terminated: " << terminated);
    REQUIRE(terminated >= 1);

    // 后代必须真的消失（不是“调了就算”）。
    bool any_left = false;
    for (int attempt = 0; attempt < 50; ++attempt) {
        any_left = false;
        const std::vector<DWORD> live = descendant_pids_of(root);
        for (const DWORD child : children) {
            for (const DWORD pid : live) {
                if (pid == child) any_left = true;
            }
        }
        if (!any_left) break;
        Sleep(100);
    }
    INFO("descendants left after sweep: " << (any_left ? "yes" : "no"));
    REQUIRE_FALSE(any_left);

    // 根进程归调用方收（stop_worker 也是分开杀 worker 本体）；这里清理掉。
    terminate_pid(root);
    CloseHandle(pi.hProcess);
#else
    WARN("orphan sweep is Windows-only");
    SUCCEED();
#endif
}
