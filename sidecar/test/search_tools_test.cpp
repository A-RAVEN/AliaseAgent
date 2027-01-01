#include <catch2/catch_all.hpp>
#include "temp_dir.h"
#include "tools.h"
#include <string>
#include <algorithm>
#include <fstream>
#include <iostream>
#include <nlohmann/json.hpp>

using json = nlohmann::json;

static json parse_result(const std::string& raw) {
    return json::parse(raw);
}

// True when the tool returned the rg-not-found install guidance. Used to guard
// functional tests that require a real rg binary (matching the project's
// live-test precedent: skip with a WARN when the environment lacks the tool).
static bool is_rg_missing(const json& j) {
    if (!j.contains("ok") || j["ok"] != false) return false;
    if (!j.contains("error")) return false;
    std::string err = j["error"].get<std::string>();
    return err.find("rg not found") != std::string::npos;
}

// ============================================================================
// glob_file — validation (no rg required)
// ============================================================================

TEST_CASE("glob_file: path traversal segment rejected", "[glob_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"../secret\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "path traversal not allowed (..)");
}

TEST_CASE("glob_file: absolute path rejected", "[glob_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

#ifdef _WIN32
    auto j = parse_result(tools::glob_file("{\"pattern\":\"C:/Windows\"}"));
#else
    auto j = parse_result(tools::glob_file("{\"pattern\":\"/etc\"}"));
#endif
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "absolute path not allowed");
}

TEST_CASE("glob_file: invalid character rejected", "[glob_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"foo&bar\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"].get<std::string>().find("invalid character") != std::string::npos);
}

TEST_CASE("glob_file: empty pattern rejected", "[glob_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "pattern is required");
}

TEST_CASE("glob_file: no workspace set", "[glob_file]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    auto j = parse_result(tools::glob_file("{\"pattern\":\"*.txt\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

TEST_CASE("glob_file: rg missing returns install guidance", "[glob_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"*.txt\"}"));
    if (!is_rg_missing(j)) {
        WARN("rg present — skipping rg-missing assertion");
        SUCCEED();
        return;
    }
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"].get<std::string>().find("rg not found") != std::string::npos);
}

// ============================================================================
// glob_file — functional (requires rg; skipped with WARN when absent)
// ============================================================================

TEST_CASE("glob_file: recursive extension match", "[glob_file]") {
    TempDir tmp;
    tmp.write("lib/a.rs", "x");
    tmp.write("lib/sub/b.rs", "y");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"lib/**/*.rs\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    REQUIRE(std::find(paths.begin(), paths.end(), "lib/a.rs") != paths.end());
    REQUIRE(std::find(paths.begin(), paths.end(), "lib/sub/b.rs") != paths.end());
}

TEST_CASE("glob_file: 'foo' does not match foo/bar", "[glob_file]") {
    TempDir tmp;
    tmp.mkdir("foo");
    tmp.write("foo/bar", "x");
    WorkspaceGuard ws(tmp.path());

    // man page counter-example: "foo/bar does not match the glob foo"
    auto j = parse_result(tools::glob_file("{\"pattern\":\"foo\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    REQUIRE(std::find(paths.begin(), paths.end(), "foo/bar") == paths.end());

    // the man page remedy: -g 'foo/**' matches inside foo
    auto j2 = parse_result(tools::glob_file("{\"pattern\":\"foo/**\"}"));
    if (is_rg_missing(j2)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j2["ok"] == true);
    std::vector<std::string> paths2;
    for (auto& p : j2["paths"]) paths2.push_back(p.get<std::string>());
    REQUIRE(std::find(paths2.begin(), paths2.end(), "foo/bar") != paths2.end());
}

TEST_CASE("glob_file: question mark matches single character", "[glob_file]") {
    TempDir tmp;
    tmp.write("test/aa_x.rs", "x");
    tmp.write("test/ab_y.rs", "x");
    tmp.write("test/xyz.rs", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"test/??_*.rs\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    REQUIRE(std::find(paths.begin(), paths.end(), "test/aa_x.rs") != paths.end());
    REQUIRE(std::find(paths.begin(), paths.end(), "test/ab_y.rs") != paths.end());
    REQUIRE(std::find(paths.begin(), paths.end(), "test/xyz.rs") == paths.end());
}

TEST_CASE("glob_file: ! negation excludes matching files", "[glob_file]") {
    TempDir tmp;
    tmp.write("keep.txt", "x");
    tmp.write("skip.log", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"!**/*.log\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    REQUIRE(std::find(paths.begin(), paths.end(), "skip.log") == paths.end());
    REQUIRE(std::find(paths.begin(), paths.end(), "keep.txt") != paths.end());
}

TEST_CASE("glob_file: no matches is success with empty list", "[glob_file]") {
    TempDir tmp;
    tmp.write("only.txt", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"nomatch*.xyz\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 0);
    REQUIRE(j["paths"].size() == 0);
}

TEST_CASE("glob_file: truncation marks truncated:true beyond max_results", "[glob_file]") {
    TempDir tmp;
    for (int i = 0; i < 205; ++i) tmp.write("f" + std::to_string(i) + ".txt", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"*.txt\",\"max_results\":200}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 200);
    REQUIRE(j["paths"].size() == 200);
    REQUIRE(j["truncated"] == true);
}

TEST_CASE("glob_file: exactly max_results is not truncated", "[glob_file]") {
    TempDir tmp;
    for (int i = 0; i < 200; ++i) tmp.write("g" + std::to_string(i) + ".txt", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"*.txt\",\"max_results\":200}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 200);
    REQUIRE(j["paths"].size() == 200);
    REQUIRE_FALSE(j.contains("truncated"));
}

TEST_CASE("glob_file: paths are workspace-relative (de-rooted)", "[glob_file]") {
    TempDir tmp;
    tmp.write("rel.txt", "x");
    tmp.mkdir("deep");
    tmp.write("deep/nested.txt", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"**/*.txt\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    std::string root = tmp.path();
    for (auto& p : paths) {
        REQUIRE(p.find(root) == std::string::npos);
#ifdef _WIN32
        REQUIRE_FALSE((p.size() >= 2 && p[1] == ':'));
#endif
    }
    REQUIRE(std::find(paths.begin(), paths.end(), "rel.txt") != paths.end());
    REQUIRE(std::find(paths.begin(), paths.end(), "deep/nested.txt") != paths.end());
}

TEST_CASE("glob_file: filename with .. inside a segment is legal", "[glob_file]") {
    TempDir tmp;
    tmp.write("a..b.txt", "x");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::glob_file("{\"pattern\":\"a..b.txt\"}"));
    if (is_rg_missing(j)) {
        // Validation must have passed — any error is NOT traversal/invalid char
        REQUIRE(j["ok"] == false);
        std::string err = j["error"].get<std::string>();
        REQUIRE(err.find("path traversal") == std::string::npos);
        REQUIRE(err.find("invalid character") == std::string::npos);
        SUCCEED("rg missing — validation-only check");
        return;
    }
    REQUIRE(j["ok"] == true);
    std::vector<std::string> paths;
    for (auto& p : j["paths"]) paths.push_back(p.get<std::string>());
    REQUIRE(std::find(paths.begin(), paths.end(), "a..b.txt") != paths.end());
}

// ============================================================================
// grep_file — validation (no rg required)
// ============================================================================

TEST_CASE("grep_file: empty pattern rejected", "[grep_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "pattern is required");
}

TEST_CASE("grep_file: glob path traversal rejected", "[grep_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"x\",\"glob\":\"../secret\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "path traversal not allowed (..)");
}

TEST_CASE("grep_file: no workspace set", "[grep_file]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    auto j = parse_result(tools::grep_file("{\"pattern\":\"x\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

// ============================================================================
// grep_file — functional (requires rg; skipped with WARN when absent)
// ============================================================================

TEST_CASE("grep_file: find symbol references with relative paths", "[grep_file]") {
    TempDir tmp;
    tmp.write("code.cpp", "int request_mutex = 0;\nint main() {\n  return request_mutex;\n}\n");
    tmp.write("other.txt", "no match here\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"request_mutex\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 2);
    for (auto& m : j["matches"]) {
        REQUIRE(m["path"].get<std::string>().find(tmp.path()) == std::string::npos);
    }
}

TEST_CASE("grep_file: glob filter restricts search", "[grep_file]") {
    TempDir tmp;
    tmp.write("sidecar/a.cpp", "TODO: fix\n");
    tmp.write("sidecar/b.txt", "TODO: fix\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"TODO\",\"glob\":\"sidecar/*.cpp\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 1);
    REQUIRE(j["matches"][0]["path"].get<std::string>() == "sidecar/a.cpp");
}

TEST_CASE("grep_file: ignore_case matches all case variants", "[grep_file]") {
    TempDir tmp;
    tmp.write("t.txt", "today Today TODAY\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"today\",\"ignore_case\":true}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 1);  // one matching line
    REQUIRE(j["matches"][0]["line"] == 1);
}

TEST_CASE("grep_file: dash-leading pattern is literal", "[grep_file]") {
    TempDir tmp;
    tmp.write("d.txt", "-foo bar\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"-foo\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 1);
    REQUIRE(j["matches"][0]["text"].get<std::string>().find("-foo") != std::string::npos);
}

TEST_CASE("grep_file: invalid regex returns invalid regex error", "[grep_file]") {
    TempDir tmp;
    tmp.write("x.txt", "hello\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"(?<unclosed\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"].get<std::string>().find("invalid regex") != std::string::npos);
}

TEST_CASE("grep_file: no matches is success with empty list", "[grep_file]") {
    TempDir tmp;
    tmp.write("n.txt", "hello world\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"zzznomatch\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 0);
}

TEST_CASE("grep_file: truncation beyond max_results", "[grep_file]") {
    TempDir tmp;
    std::string content;
    for (int i = 0; i < 250; ++i) content += "match line " + std::to_string(i) + "\n";
    tmp.write("big.txt", content);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"match\",\"max_results\":100}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 100);
    REQUIRE(j["matches"].size() == 100);
    REQUIRE(j["truncated"] == true);
}

TEST_CASE("grep_file: exactly max_results not truncated", "[grep_file]") {
    TempDir tmp;
    std::string content;
    for (int i = 0; i < 100; ++i) content += "exact " + std::to_string(i) + "\n";
    tmp.write("exact.txt", content);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"exact\",\"max_results\":100}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 100);
    REQUIRE(j["matches"].size() == 100);
    REQUIRE_FALSE(j.contains("truncated"));
}

TEST_CASE("grep_file: pattern with space survives command-line construction", "[grep_file]") {
    TempDir tmp;
    tmp.write("s.txt", "hello world here\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"hello world\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 1);
}

TEST_CASE("grep_file: pattern with double quote survives command-line construction", "[grep_file]") {
    TempDir tmp;
    tmp.write("q.txt", "say \"hi\" now\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"say \\\"hi\\\"\"}"));
    if (is_rg_missing(j)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j["ok"] == true);
    REQUIRE(j["count"] == 1);
}

TEST_CASE("grep_file: rg missing returns install guidance", "[grep_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::grep_file("{\"pattern\":\"x\"}"));
    if (!is_rg_missing(j)) {
        WARN("rg present — skipping rg-missing assertion");
        SUCCEED();
        return;
    }
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"].get<std::string>().find("rg not found") != std::string::npos);
}

// ============================================================================
// grep_file — deterministic ordering (rg --sort path)
// ============================================================================

TEST_CASE("grep_file: multi-file results follow rg --sort path order deterministically", "[grep_file]") {
    TempDir tmp;
    // Deliberately written in scrambled/reverse order so raw directory
    // enumeration order cannot accidentally match the expected sequence.
    tmp.write("z_last.txt", "determinism_probe target\n");
    tmp.write("m_mid/b.txt", "determinism_probe target\n");
    tmp.write("a_first/2.txt", "determinism_probe target\n");
    tmp.write("c_file.txt", "determinism_probe target\n");
    tmp.write("b_dir/x.txt", "determinism_probe target\n");
    tmp.write("a_first/1.txt", "determinism_probe target\n");
    WorkspaceGuard ws(tmp.path());

    // rg --sort path sorts by entry name within each directory and walks
    // depth-first — NOT a flat ASCII sort of full relative paths. Root entries
    // in order: a_first/ (dir), b_dir/ (dir), c_file.txt, m_mid/ (dir),
    // z_last.txt.
    const std::vector<std::string> expected = {
        "a_first/1.txt",
        "a_first/2.txt",
        "b_dir/x.txt",
        "c_file.txt",
        "m_mid/b.txt",
        "z_last.txt",
    };

    std::vector<std::string> first_run;
    for (int run = 0; run < 5; ++run) {
        auto j = parse_result(tools::grep_file("{\"pattern\":\"determinism_probe\",\"max_results\":100}"));
        if (is_rg_missing(j)) { WARN("rg not installed — skipping deterministic-order assertion"); SUCCEED(); return; }
        REQUIRE(j["ok"] == true);
        REQUIRE(j["count"] == 6);
        std::vector<std::string> paths;
        for (auto& m : j["matches"]) paths.push_back(m["path"].get<std::string>());
        INFO("run " << run << " paths: " << json(paths).dump());
        REQUIRE(paths == expected);
        if (run == 0) {
            first_run = paths;
        } else {
            // Repeated calls must be byte-identical to the first run.
            REQUIRE(paths == first_run);
        }
    }
}

// ============================================================================
// grep_file — stderr classification (soft error vs regex error discrimination)
// ============================================================================

TEST_CASE("grep_file: stderr classifier distinguishes regex vs soft errors", "[grep_file]") {
    // Regex parse error (rg's typical regex-error stderr format) → regex
    REQUIRE(tools::classify_grep_regex_error(
        "regex parse error:\n    (?<foo\n    ^\nerror: unclosed group") == true);
    REQUIRE(tools::classify_grep_regex_error("regex parse error") == true);
    // Soft error (e.g. unreadable file) → NOT a regex error → "search failed"
    REQUIRE(tools::classify_grep_regex_error("file.txt: Permission denied (os error 13)") == false);
    REQUIRE(tools::classify_grep_regex_error("") == false);
    REQUIRE(tools::classify_grep_regex_error("failed to open directory: No such file") == false);
}

// ============================================================================
// grep_file — lenient --json match-entry parsing degradation
// ============================================================================

TEST_CASE("grep_file: lenient match-entry parsing degrades gracefully", "[grep_file]") {
    using json = nlohmann::json;
    const std::string root = "C:/ws";

    // path.text + line_number + lines.text → normal entry, path de-rooted
    json data1 = {
        {"path", {{"text", "C:/ws/a.txt"}}},
        {"line_number", 3},
        {"lines", {{"text", "hello world\n"}}},
    };
    auto e1 = tools::build_match_entry(data1, root);
    REQUIRE(e1["path"] == "a.txt");
    REQUIRE(e1["line"] == 3);
    REQUIRE(e1["text"] == "hello world\n");

    // path.bytes (base64) instead of text → decoded; no line_number → omitted
    // ("a.txt" in base64 is "YS50eHQ=")
    json data2 = {
        {"path", {{"bytes", "YS50eHQ="}}},
        {"lines", {{"text", "x\n"}}},
    };
    auto e2 = tools::build_match_entry(data2, root);
    REQUIRE(e2["path"] == "a.txt");
    REQUIRE_FALSE(e2.contains("line"));

    // lines.bytes (base64) instead of text → decoded ("hi\n" is "aGkK")
    json data3 = {
        {"path", {{"text", "b.txt"}}},
        {"line_number", 1},
        {"lines", {{"bytes", "aGkK"}}},
    };
    auto e3 = tools::build_match_entry(data3, root);
    REQUIRE(e3["text"] == "hi\n");

    // path entirely absent → no path field (degraded)
    json data4 = {{"line_number", 1}, {"lines", {{"text", "y\n"}}}};
    auto e4 = tools::build_match_entry(data4, root);
    REQUIRE_FALSE(e4.contains("path"));
    REQUIRE(e4["line"] == 1);

    // non-object data → empty entry (no crash)
    auto e5 = tools::build_match_entry(json("not an object"), root);
    REQUIRE(e5.empty());
}

TEST_CASE("search root selects a sibling with the same filename", "[glob_file][grep_file]") {
    TempDir tmp;
    tmp.mkdir("work");
    tmp.mkdir("extra");
    tmp.write("work/shared.txt", "inner");
    tmp.write("extra/shared.txt", "outer");
    WorkspaceGuard guard(tmp.path() + "/work");
    for (const auto& input : {"../extra/*.txt", "中文/*.txt"}) {
        const auto rejected = parse_result(tools::glob_file(json{{"pattern",input}}.dump()));
        REQUIRE(rejected["ok"] == false);
        REQUIRE(rejected["hint"].get<std::string>().find("root") != std::string::npos);
    }
    const auto wrong = parse_result(tools::grep_file(
        json{{"glob", "../extra/*.txt"}, {"pattern", "outer"}}.dump()));
    REQUIRE(wrong["error"] == "path traversal not allowed (..)");
    REQUIRE(wrong["hint"].get<std::string>().find("root") != std::string::npos);
    const auto paths = parse_result(tools::glob_file(
        json{{"root", "../extra"}, {"pattern", "*.txt"}}.dump()));
    INFO(paths.dump());
    REQUIRE(paths["paths"] == json::array({"shared.txt"}));
    const auto matches = parse_result(tools::grep_file(
        json{{"root", tmp.path() + "/extra"}, {"pattern", "outer"}}.dump()));
    INFO(matches.dump());
    REQUIRE(matches["matches"].size() == 1);
    REQUIRE(matches["matches"][0]["path"] == "shared.txt");
    REQUIRE(parse_result(tools::grep_file(R"({"pattern":"outer"})"))["count"] == 0);
    REQUIRE(parse_result(tools::glob_file(R"({"root":"shared.txt","pattern":"*"})"))["ok"] == false);
}

TEST_CASE("grep_file: truncates megabyte single line and preserves UTF-8 boundaries", "[grep_file]") {
    TempDir tmp;
    // 1 MB ASCII single-line payload (mimics ASCII FBX embedded Base64 texture)
    std::string giant = "PREFIX_NEEDLE_" + std::string(1024 * 1024, 'A') + "\n";
    tmp.write("giant.fbx", giant);
    // Multi-byte UTF-8 long line (> 512 bytes)
    std::string utf8_line = "中文命中_";
    for (int i = 0; i < 200; ++i) utf8_line += "汉字测试";
    utf8_line += "\n";
    tmp.write("utf8_long.txt", utf8_line);
    tmp.write("short.txt", "PREFIX_NEEDLE_short\n");
    WorkspaceGuard ws(tmp.path());

    auto j1 = parse_result(tools::grep_file(R"({"pattern":"PREFIX_NEEDLE"})"));
    if (is_rg_missing(j1)) { WARN("rg not installed — skipping functional assertion"); SUCCEED(); return; }
    REQUIRE(j1["ok"] == true);
    REQUIRE(j1["count"] == 2);
    bool saw_giant = false, saw_short = false;
    for (const auto& m : j1["matches"]) {
        if (m["path"] == "giant.fbx") {
            saw_giant = true;
            REQUIRE(m["line"] == 1);
            REQUIRE(m["line_truncated"] == true);
            const auto text = m["text"].get<std::string>();
            REQUIRE(text.size() < 600);
            REQUIRE(text.find("PREFIX_NEEDLE_") == 0);
            REQUIRE(text.find("line truncated") != std::string::npos);
        } else if (m["path"] == "short.txt") {
            saw_short = true;
            REQUIRE_FALSE(m.contains("line_truncated"));
            REQUIRE(m["text"] == "PREFIX_NEEDLE_short\n");
        }
    }
    REQUIRE(saw_giant);
    REQUIRE(saw_short);

    auto j2 = parse_result(tools::grep_file(R"({"pattern":"中文命中"})"));
    REQUIRE(j2["ok"] == true);
    REQUIRE(j2["count"] == 1);
    REQUIRE(j2["matches"][0]["line_truncated"] == true);
    const std::string utf8_text = j2["matches"][0]["text"].get<std::string>();
    REQUIRE(utf8_text.size() < 600);
    // Re-serializing with strict UTF-8 handler confirms no split code point.
    REQUIRE_NOTHROW(json(utf8_text).dump());
}
