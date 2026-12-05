// Windows UTF-8 path round-trip regression (change improve-chat-tool-experience,
// tasks 2.1): a Chinese workspace with nested Chinese names must survive
// write → list_dir → glob_file/grep_file → read_file → edit_file unchanged.
//
// Why the names below are spelled as explicit UTF-8 bytes: the MSVC project does
// not pass /utf-8, so a Chinese literal in this source file would be decoded
// through the compiler's ANSI code page. Explicit bytes keep the fixture's
// encoding contract identical to what the FFI boundary really sends. The
// comments name the characters.
#include <catch2/catch_all.hpp>
#include "temp_dir.h"
#include "tools.h"

#include <algorithm>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <system_error>
#include <utility>
#include <vector>
#include <nlohmann/json.hpp>

using json = nlohmann::json;

// 中文工作区
static const std::string kWsName =
    "\xE4\xB8\xAD\xE6\x96\x87\xE5\xB7\xA5\xE4\xBD\x9C\xE5\x8C\xBA";
// 资料
static const std::string kDirName = "\xE8\xB5\x84\xE6\x96\x99";
// 嵌套中文名
static const std::string kNestedName =
    "\xE5\xB5\x8C\xE5\xA5\x97\xE4\xB8\xAD\xE6\x96\x87\xE5\x90\x8D";
// 笔记.txt
static const std::string kFileName = "\xE7\xAC\x94\xE8\xAE\xB0.txt";
// 预置.txt (created by the fixture, i.e. outside the tool chain)
static const std::string kSeededName = "\xE9\xA2\x84\xE7\xBD\xAE.txt";
// 不存在.txt
static const std::string kMissingName =
    "\xE4\xB8\x8D\xE5\xAD\x98\xE5\x9C\xA8.txt";
// 中文内容 BLUE-314
static const std::string kContent =
    "\xE4\xB8\xAD\xE6\x96\x87\xE5\x86\x85\xE5\xAE\xB9 BLUE-314";

static json parse_result(const std::string& raw) { return json::parse(raw); }

/// Print the exact bytes, so a failure tells us *which* encoding went wrong
/// instead of just "path mismatch".
static std::string describe_utf8(const std::string& s) {
    std::ostringstream out;
    out << "\"" << s << "\" bytes:";
    for (unsigned char c : s) {
        char buf[8];
        std::snprintf(buf, sizeof(buf), " %02X", static_cast<unsigned>(c));
        out << buf;
    }
    return out.str();
}

static bool is_rg_missing(const json& j) {
    if (!j.contains("ok") || j["ok"] != false) return false;
    if (!j.contains("error") || !j["error"].is_string()) return false;
    return j["error"].get<std::string>().find("rg not found") != std::string::npos;
}

/// list_dir returns its entries as a JSON string nested in `content`.
static std::vector<std::pair<std::string, std::string>> list_entries(
    const json& result) {
    std::vector<std::pair<std::string, std::string>> out;
    if (result.value("ok", false) != true) return out;
    json entries = json::parse(result["content"].get<std::string>());
    for (const auto& entry : entries) {
        out.emplace_back(entry.value("name", std::string()),
                         entry.value("type", std::string()));
    }
    return out;
}

static bool has_entry(
    const std::vector<std::pair<std::string, std::string>>& entries,
    const std::string& name, const std::string& type) {
    return std::find(entries.begin(), entries.end(),
                     std::make_pair(name, type)) != entries.end();
}

static std::string join_path(const std::string& a, const std::string& b) {
    return a + "/" + b;
}

#ifdef _WIN32
/// `resolve_rg_path` on Windows has no PATH fallback: it looks next to the DLL
/// and at `tools/rg.exe` relative to the process CWD. ctest starts the binary
/// from the build directory, where that relative candidate does not exist, so
/// the Chinese search half would silently degrade to WARN. Point the CWD at the
/// repo root for the duration of this case (restored on exit).
class RepoRootCwdGuard {
public:
    RepoRootCwdGuard() {
        std::error_code ec;
        old_ = std::filesystem::current_path(ec);
#ifdef SIDECAR_SRC_DIR
        const std::filesystem::path repo_root =
            std::filesystem::path(SIDECAR_SRC_DIR).parent_path().parent_path();
        ec.clear();
        std::filesystem::current_path(repo_root, ec);
        active_ = !ec;
#endif
    }
    ~RepoRootCwdGuard() {
        if (!active_) return;
        std::error_code ec;
        std::filesystem::current_path(old_, ec);
    }

private:
    std::filesystem::path old_;
    bool active_ = false;
};
#endif

/// Print a reading on success too (Catch2 INFO is only echoed for failures);
/// the runner must be able to see which characters actually crossed the chain.
static void obs(const std::string& label, const std::string& value) {
    std::cout << "[OBS] " << label << " = " << describe_utf8(value) << std::endl;
}

static std::string joined_names(
    const std::vector<std::pair<std::string, std::string>>& entries) {
    std::string all;
    for (const auto& e : entries) all += describe_utf8(e.first) + " ";
    return all;
}

// ---------------------------------------------------------------------------
// 2.1 — the full Chinese path chain through the real tool implementations.
// ---------------------------------------------------------------------------
TEST_CASE("unicode path: Chinese workspace write/list/glob/grep/read/edit chain",
          "[unicode_path][tool_execution]") {
#ifdef _WIN32
    RepoRootCwdGuard repo_cwd;
#endif
    TempDir tmp;
    tmp.mkdir(kWsName);
    const std::string ws = join_path(tmp.path(), kWsName);
    WorkspaceGuard guard(ws);
    INFO("workspace = " << describe_utf8(tools::workspace()));
    obs("workspace", tools::workspace());
    REQUIRE(tools::workspace() == ws);

    const std::string rel_dir = join_path(kDirName, kNestedName);
    const std::string rel_file = join_path(rel_dir, kFileName);
    const std::string expected_content = kContent + "\n";
    const std::string seeded_rel = join_path(kDirName, kSeededName);

    // A file the fixture writes directly (not through write_file): this is the
    // audit shape — the workspace already contains a real UTF-8 Chinese name,
    // and the tools must list/search/read that existing file.
    tmp.write(join_path(kWsName, seeded_rel), "SEEDED\n");
    const json seeded_read =
        parse_result(tools::read_file(json{{"path", seeded_rel}}.dump()));
    INFO("read seeded = " << seeded_read.dump());
    obs("read pre-existing file", seeded_rel);
    REQUIRE(seeded_read["ok"] == true);
    REQUIRE(seeded_read["content"].get<std::string>().find("SEEDED") !=
            std::string::npos);

    // ---- write: creates two nested Chinese directories and the file ----
    const json written = parse_result(tools::write_file(
        json{{"path", rel_file}, {"content", expected_content}}.dump()));
    INFO("write_file = " << written.dump());
    REQUIRE(written["ok"] == true);
    REQUIRE(written["created"] == true);
    REQUIRE(written["bytes_written"] ==
            static_cast<int>(expected_content.size()));

    // The absolute path handed back to the model is UTF-8 and points at the
    // real file on disk (verified through a widened fs::path, not through our
    // own resolve()).
    const std::string abs_file = written["path"].get<std::string>();
    INFO("write_file path = " << describe_utf8(abs_file));
    obs("write_file path", abs_file);
    REQUIRE(abs_file.size() > rel_file.size());
    REQUIRE(abs_file.compare(abs_file.size() - rel_file.size(), rel_file.size(),
                             rel_file) == 0);
    REQUIRE(test_path_exists(abs_file));
    REQUIRE(test_read_file(abs_file) == expected_content);

    // ---- list_dir: root and nested directory return the exact names ----
    const auto root_entries = list_entries(parse_result(tools::list_dir(".")));
    obs("list_dir(.) names", joined_names(root_entries));
    REQUIRE(has_entry(root_entries, kDirName, "directory"));

    const auto dir_entries =
        list_entries(parse_result(tools::list_dir(kDirName)));
    obs("list_dir(dir) names", joined_names(dir_entries));
    REQUIRE(has_entry(dir_entries, kNestedName, "directory"));
    REQUIRE(has_entry(dir_entries, kSeededName, "file"));

    const auto nested_entries =
        list_entries(parse_result(tools::list_dir(rel_dir)));
    obs("list_dir(nested) names", joined_names(nested_entries));
    REQUIRE(has_entry(nested_entries, kFileName, "file"));

    // Absolute directory path is accepted too (same Unicode conversion path).
    const auto abs_entries =
        list_entries(parse_result(tools::list_dir(join_path(ws, kDirName))));
    REQUIRE(has_entry(abs_entries, kNestedName, "directory"));

    // ---- glob_file: the returned path must be the exact relative path ----
    std::string path_from_glob = rel_file;
    const json globbed = parse_result(tools::glob_file(
        json{{"pattern", "*.txt"}, {"max_results", 50}}.dump()));
    if (is_rg_missing(globbed)) {
        WARN("rg not found - skipping glob_file path round-trip assertions");
    } else {
        INFO("glob_file = " << globbed.dump());
        REQUIRE(globbed["ok"] == true);
        bool found = false;
        bool seeded_found = false;
        for (const auto& p : globbed["paths"]) {
            const std::string glob_path = p.get<std::string>();
            obs("glob path", glob_path);
            if (glob_path == rel_file) {
                found = true;
                path_from_glob = glob_path;  // use the returned bytes verbatim
            }
            if (glob_path == seeded_rel) seeded_found = true;
        }
        REQUIRE(found);
        REQUIRE(seeded_found);
    }

    // ---- grep_file: same path, byte for byte ----
    std::string path_from_grep = rel_file;
    const json grepped = parse_result(tools::grep_file(
        json{{"pattern", "BLUE-314"}, {"glob", "*.txt"}}.dump()));
    if (is_rg_missing(grepped)) {
        WARN("rg not found - skipping grep_file path round-trip assertions");
    } else {
        INFO("grep_file = " << grepped.dump());
        REQUIRE(grepped["ok"] == true);
        REQUIRE(grepped["count"].get<int>() >= 1);
        const std::string match_path = grepped["matches"][0]["path"];
        obs("grep match path", match_path);
        REQUIRE(match_path == rel_file);
        path_from_grep = match_path;
    }

    // ---- read_file through the search-returned path ----
    const json read_back =
        parse_result(tools::read_file(json{{"path", path_from_glob}}.dump()));
    INFO("read_file = " << read_back.dump());
    obs("read_file path", path_from_glob);
    REQUIRE(read_back["ok"] == true);
    REQUIRE(read_back["content"].get<std::string>().find(kContent) !=
            std::string::npos);

    // ---- edit_file through the grep-returned path ----
    // read_file above recorded the observation for the same resolved path, so
    // the read-before-edit guard is satisfied through the round trip itself.
    json edits = json::array();
    edits.push_back(json{{"old_text", "BLUE-314"}, {"new_text", "GREEN-271"}});
    const json edited = parse_result(tools::edit_file(
        json{{"path", path_from_grep}, {"edits", edits}}.dump()));
    INFO("edit_file = " << edited.dump());
    obs("edit_file path", path_from_grep);
    REQUIRE(edited["ok"] == true);
    REQUIRE(edited["replacements"] == 1);

    // Edited content is visible both through read_file and on the real file.
    const json read_after =
        parse_result(tools::read_file(json{{"path", path_from_grep}}.dump()));
    REQUIRE(read_after["ok"] == true);
    REQUIRE(read_after["content"].get<std::string>().find("GREEN-271") !=
            std::string::npos);
    REQUIRE(read_after["content"].get<std::string>().find("BLUE-314") ==
            std::string::npos);
    REQUIRE(test_read_file(abs_file).find("GREEN-271") != std::string::npos);
    REQUIRE(test_read_file(abs_file).find("BLUE-314") == std::string::npos);
    std::cout << "[OBS] on-disk contains GREEN-271 = true, BLUE-314 = false"
              << std::endl;
}

// ---------------------------------------------------------------------------
// 2.1 — boundary and error regressions stay intact on Chinese paths.
// ---------------------------------------------------------------------------
TEST_CASE("unicode path: traversal stays denied and missing Chinese path is reported",
          "[unicode_path][tool_execution]") {
    TempDir tmp;
    tmp.mkdir(kWsName);
    tmp.write("outside.txt", "OUTSIDE");
    const std::string ws = join_path(tmp.path(), kWsName);
    WorkspaceGuard guard(ws);

    // Reading a sibling of the workspace root through `..` is still refused.
    const json read_out = parse_result(tools::read_file("../outside.txt"));
    INFO("read ../outside.txt = " << read_out.dump());
    std::cout << "[OBS] traversal read error = " << read_out["error"].dump()
              << std::endl;
    REQUIRE(read_out["ok"] == false);
    REQUIRE(read_out["error"] == "Access denied: path outside workspace");

    // Writing outside is refused and leaves no file behind.
    const std::string escaped = join_path(tmp.path(), kMissingName);
    REQUIRE(test_path_exists(escaped) == false);
    const json write_out = parse_result(tools::write_file(
        json{{"path", "../" + kMissingName}, {"content", "nope"}}.dump()));
    INFO("write ../" << describe_utf8(kMissingName) << " = "
                     << write_out.dump());
    REQUIRE(write_out["ok"] == false);
    REQUIRE(write_out["error"] == "Access denied: path outside workspace");
    REQUIRE(test_path_exists(escaped) == false);

    // A missing Chinese file reports its own path, not a mojibake one.
    const std::string missing_rel = join_path(kDirName, kMissingName);
    const json missing_read =
        parse_result(tools::read_file(json{{"path", missing_rel}}.dump()));
    INFO("read missing = " << missing_read.dump());
    REQUIRE(missing_read["ok"] == false);
    REQUIRE(missing_read["error"] == "File not found: " + missing_rel);

    // Same for a missing Chinese directory.
    const json missing_dir = parse_result(tools::list_dir(kDirName));
    REQUIRE(missing_dir["ok"] == false);
    REQUIRE(missing_dir["error"] == "Directory not found: " + kDirName);
}

// ---------------------------------------------------------------------------
// 2.1 — ASCII paths must keep working inside the Chinese workspace.
// ---------------------------------------------------------------------------
TEST_CASE("unicode path: ASCII path in a Chinese workspace still works",
          "[unicode_path][tool_execution]") {
    TempDir tmp;
    tmp.mkdir(kWsName);
    WorkspaceGuard guard(join_path(tmp.path(), kWsName));

    const json written = parse_result(tools::write_file(
        json{{"path", "plain.txt"}, {"content", "ASCII-OK\n"}}.dump()));
    REQUIRE(written["ok"] == true);
    obs("ASCII write path", written["path"].get<std::string>());

    const auto entries = list_entries(parse_result(tools::list_dir(".")));
    REQUIRE(has_entry(entries, "plain.txt", "file"));

    const json read_back =
        parse_result(tools::read_file(json{{"path", "plain.txt"}}.dump()));
    REQUIRE(read_back["ok"] == true);
    REQUIRE(read_back["content"].get<std::string>().find("ASCII-OK") !=
            std::string::npos);

    json edits = json::array();
    edits.push_back(json{{"old_text", "ASCII-OK"}, {"new_text", "ASCII-EDITED"}});
    const json edited = parse_result(tools::edit_file(
        json{{"path", "plain.txt"}, {"edits", edits}}.dump()));
    REQUIRE(edited["ok"] == true);
    REQUIRE(test_read_file(join_path(tmp.path(),
                                     join_path(kWsName, "plain.txt"))) ==
            "ASCII-EDITED\n");
    std::cout << "[OBS] ASCII edit on disk = ASCII-EDITED" << std::endl;
}
