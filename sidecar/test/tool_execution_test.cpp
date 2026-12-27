#include <catch2/catch_all.hpp>
#include "temp_dir.h"
#include "tools.h"
#include "command_tool.h"
#include <string>
#include <vector>
#include <fstream>
#include <cstdint>
#include <nlohmann/json.hpp>

using json = nlohmann::json;

extern "C" std::uint64_t begin_file_write() noexcept;
extern "C" void cancel_file_write(std::uint64_t id) noexcept;
extern "C" void end_file_write(std::uint64_t id) noexcept;

namespace tools {
void set_diagnostic_hook_for_tests(void (*hook)());
}

// Helper: parse tool result JSON
static json parse_result(const std::string& raw) {
    return json::parse(raw);
}

// Helper: create a binary file (with null bytes)
static void write_binary_file(const std::string& path) {
    std::ofstream f(path, std::ios::binary);
    char data[] = "text start\x00\x01\x02null bytes here";
    f.write(data, sizeof(data));
    f.close();
}

// ============================================================================
// 3.1 — set_workspace: valid directory → returns ""
// ============================================================================
TEST_CASE("set_workspace: valid directory", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::set_workspace(tmp.path());
    REQUIRE(result == "");
    REQUIRE(tools::workspace() == tmp.path());
}

// ============================================================================
// 3.2 — set_workspace: empty path → returns error
// ============================================================================
TEST_CASE("set_workspace: empty path", "[tool_execution]") {
    std::string result = tools::set_workspace("");
    REQUIRE(result == "Workspace path is empty");
    REQUIRE(tools::workspace() == "");
}

// ============================================================================
// 3.3 — set_workspace: invalid path → returns error
// ============================================================================
TEST_CASE("set_workspace: invalid path", "[tool_execution]") {
    // Use a path that is syntactically problematic.  On Windows,
    // GetFullPathNameA is very permissive and may canonicalize almost
    // anything; the key assertion is that set_workspace returns an
    // error (non-empty) and clears g_workspace.
    std::string result = tools::set_workspace("C:\\INVALID<PATH>");
    REQUIRE(result != "");  // must return an error message
    REQUIRE(tools::workspace() == "");
}

// ============================================================================
// 3.4 — set_workspace: path is not a directory → returns error
// ============================================================================
TEST_CASE("set_workspace: path is not a directory", "[tool_execution]") {
    TempDir tmp;
    tmp.write("a_file.txt", "hello");

    std::string file_path = tmp.path() + "/a_file.txt";
    std::string result = tools::set_workspace(file_path);
    REQUIRE(result.find("Workspace is not a directory:") == 0);
    REQUIRE(tools::workspace() == "");
}

// ============================================================================
// 3.5 — read_file: existing text file → ok:true (line numbers)
// ============================================================================
TEST_CASE("read_file: existing text file", "[tool_execution]") {
    TempDir tmp;
    tmp.write("hello.txt", "hello world\nline 2");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"hello.txt\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["total_lines"] == 2);
    REQUIRE(j["start_line"] == 1);
    REQUIRE(j["end_line"] == 2);
    // Content should have line numbers (cat -n format)
    std::string content = j["content"];
    REQUIRE(content.find("1\thello world") != std::string::npos);
    REQUIRE(content.find("2\tline 2") != std::string::npos);
}

// ============================================================================
// 3.6 — read_file: file not found → ok:false
// ============================================================================
TEST_CASE("read_file: file not found", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("nonexistent.txt");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "File not found: nonexistent.txt");
}

// ============================================================================
// 3.7 — read_file: read a parent path
// ============================================================================
TEST_CASE("read_file: parent path", "[tool_execution]") {
    TempDir tmp;
    tmp.mkdir("subdir");
    WorkspaceGuard ws(tmp.path() + "/subdir");

    tmp.write("outside.txt", "shared");
    std::string result = tools::read_file("../outside.txt");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["content"].get<std::string>().find("shared") != std::string::npos);
}

// ============================================================================
// 3.8 — read_file: binary file → rejected
// ============================================================================
TEST_CASE("read_file: binary file", "[tool_execution]") {
    TempDir tmp;
    std::string bin_path = tmp.path() + "/data.bin";
    write_binary_file(bin_path);
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("data.bin");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Cannot read binary file");
}

// ============================================================================
// 3.9 — read_file: path is a directory → rejected
// ============================================================================
TEST_CASE("read_file: path is a directory", "[tool_execution]") {
    TempDir tmp;
    tmp.mkdir("subdir");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("subdir");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Path is a directory, not a file: subdir");
}

// ============================================================================
// 3.10 — read_file: empty file → ok:true with empty content
// ============================================================================
TEST_CASE("read_file: empty file", "[tool_execution]") {
    TempDir tmp;
    tmp.write("empty.txt", "");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"empty.txt\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["content"] == "");
    REQUIRE(j["total_lines"] == 0);
}

// ============================================================================
// 3.11 — read_file: no workspace set → error
// ============================================================================
TEST_CASE("read_file: no workspace set", "[tool_execution]") {
    // Ensure workspace is cleared from any prior test
    tools::set_workspace("");
    WorkspaceGuard ws("");  // RAII cleanup

    std::string result = tools::read_file("anything.txt");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

// ============================================================================
// 3.12 — read_file: cannot resolve path → error (best-effort)
// ============================================================================
TEST_CASE("read_file: cannot resolve path", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    // On Windows, GetFullPathNameA almost always succeeds even for
    // non-existent relative paths as long as the workspace is valid.
    // This is a best-effort test; skip with WARN if untriggerable.
    std::string result = tools::read_file("some/file.txt");
    auto j = parse_result(result);
    // "File not found" is the normal Windows outcome
    // "Cannot resolve path" is the expected Unix outcome
    if (j["ok"] == false && j["error"] == "Cannot resolve path: some/file.txt") {
        SUCCEED("Cannot resolve path correctly detected");
    } else if (j["ok"] == false && j["error"] == "File not found: some/file.txt") {
        WARN("Cannot resolve path not triggerable on this platform (best-effort)");
    } else {
        // On Windows with subdirectory creation:
        // If "some/file.txt" can be resolved but not found, that's File not found
        REQUIRE(j["error"] == "File not found: some/file.txt");
    }
}

// ============================================================================
// 3.13 — list_dir: list directory contents → ok:true with JSON entries
// ============================================================================
TEST_CASE("list_dir: directory with files and subdirs", "[tool_execution]") {
    TempDir tmp;
    tmp.write("a.txt", "content A");
    tmp.write("b.txt", "content B");
    tmp.mkdir("sub");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::list_dir(".");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    // content is a JSON-escaped string containing the entries array
    auto entries = json::parse(j["content"].get<std::string>());
    REQUIRE(entries.is_array());

    // Collect names
    std::vector<std::string> names;
    bool has_a = false, has_b = false, has_sub = false;
    for (auto& e : entries) {
        std::string name = e["name"];
        std::string type = e["type"];
        if (name == "a.txt") { REQUIRE(type == "file"); has_a = true; }
        if (name == "b.txt") { REQUIRE(type == "file"); has_b = true; }
        if (name == "sub") { REQUIRE(type == "directory"); has_sub = true; }
    }
    REQUIRE(has_a);
    REQUIRE(has_b);
    REQUIRE(has_sub);
}

// ============================================================================
// 3.14 — list_dir: empty directory → ok:true with "[]"
// ============================================================================
TEST_CASE("list_dir: empty directory", "[tool_execution]") {
    TempDir tmp;
    tmp.mkdir("empty_dir");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::list_dir("empty_dir");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["content"] == "[]");
}

// ============================================================================
// 3.15 — list_dir: directory not found → error
// ============================================================================
TEST_CASE("list_dir: directory not found", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::list_dir("no_such_dir");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Directory not found: no_such_dir");
}

// ============================================================================
// 3.16 — list_dir: path is a file → error
// ============================================================================
TEST_CASE("list_dir: path is a file", "[tool_execution]") {
    TempDir tmp;
    tmp.write("a_file.txt", "hello");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::list_dir("a_file.txt");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Not a directory: a_file.txt");
}

// ============================================================================
// 3.17 — list_dir: read a parent path
// ============================================================================
TEST_CASE("list_dir: parent path", "[tool_execution]") {
    TempDir tmp;
    tmp.mkdir("sub");
    WorkspaceGuard ws(tmp.path() + "/sub");

    std::string result = tools::list_dir("..");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
}

// ============================================================================
// 3.18 — list_dir: cannot read directory → error (best-effort)
// ============================================================================
TEST_CASE("list_dir: cannot read directory (permissions)", "[tool_execution]") {
    // This requires OS-level permission restriction (ACLs/chmod).
    // Best-effort: skip with WARN if the test environment cannot set up
    // the precondition.
    WARN("Cannot read directory test skipped — requires OS-level permission setup (best-effort)");
    SUCCEED("Best-effort: skipped");
}

// ============================================================================
// 3.19 — list_dir: no workspace set → error
// ============================================================================
TEST_CASE("list_dir: no workspace set", "[tool_execution]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    std::string result = tools::list_dir(".");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

// ============================================================================
// 3.20 — list_dir: cannot resolve path (best-effort)
// ============================================================================
TEST_CASE("list_dir: cannot resolve path", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    // Same platform constraints as read_file Cannot resolve path.
    // On Windows, GetFullPathNameA almost always succeeds.
    std::string result = tools::list_dir("nonexistent/subdir");
    auto j = parse_result(result);
    if (j["ok"] == false && j["error"] == "Cannot resolve path: nonexistent/subdir") {
        SUCCEED("Cannot resolve path correctly detected");
    } else if (j["ok"] == false) {
        // Directory not found or File not found are normal on Windows
        WARN("Cannot resolve path not triggerable on this platform (best-effort)");
    }
}

// ============================================================================
// Additional: check workspace() returns the set path
// ============================================================================
TEST_CASE("workspace: returns current workspace", "[tool_execution]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    TempDir tmp;
    tools::set_workspace(tmp.path());
    REQUIRE(tools::workspace() == tmp.path());
}

// ============================================================================
// Additional: set_workspace preserves canonical form
// ============================================================================
TEST_CASE("set_workspace: canonical path", "[tool_execution]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    // Should work and store in canonical form
    std::string result = tools::set_workspace(tmp.path());
    REQUIRE(result == "");
    REQUIRE(tools::workspace() == tmp.path());
}

// ============================================================================
// write_file tests (task 4.1)
// ============================================================================

TEST_CASE("write_file: create new file", "[write_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::write_file("{\"path\":\"new.txt\",\"content\":\"hello world\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["bytes_written"] == 11);
    REQUIRE(j["created"] == true);

    // Verify file exists and has correct content
    std::ifstream f(tmp.path() + "/new.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "hello world");
}

TEST_CASE("write_file: overwrite existing file", "[write_file]") {
    TempDir tmp;
    tmp.write("existing.txt", "old content");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::write_file("{\"path\":\"existing.txt\",\"content\":\"new content\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["created"] == false);

    // Verify content was replaced
    std::ifstream f(tmp.path() + "/existing.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "new content");
}

TEST_CASE("write_file: create parent directories", "[write_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::write_file("{\"path\":\"sub/deep/nested/file.txt\",\"content\":\"nested\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["created"] == true);

    // Verify file exists
    std::ifstream f(tmp.path() + "/sub/deep/nested/file.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "nested");
}

TEST_CASE("write_file: path outside workspace", "[write_file]") {
    TempDir tmp;
    tmp.mkdir("subdir");
    WorkspaceGuard ws(tmp.path() + "/subdir");

    std::string result = tools::write_file("{\"path\":\"../outside.txt\",\"content\":\"bad\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
}

TEST_CASE("write_file: empty path rejected", "[write_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::write_file("{\"path\":\"\",\"content\":\"x\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "path is required");
}

// ============================================================================
// edit_file tests — exact matching (tier 1)
// ============================================================================

TEST_CASE("edit_file: exact match succeeds", "[edit_file]") {
    TempDir tmp;
    tmp.write("test.txt", "line 1\nline 2\nline 3\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"test.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file("{\"path\":\"test.txt\",\"edits\":[{\"old_text\":\"line 2\",\"new_text\":\"line two\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);

    // Verify content
    std::ifstream f(tmp.path() + "/test.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "line 1\nline two\nline 3\n");
}

TEST_CASE("edit_file: replace_all replaces all occurrences", "[edit_file]") {
    TempDir tmp;
    tmp.write("test.txt", "foo bar foo baz foo\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"test.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"test.txt\",\"edits\":[{\"old_text\":\"foo\",\"new_text\":\"qux\",\"replace_all\":true}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/test.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "qux bar qux baz qux\n");
}

TEST_CASE("edit_file: multiple exact matches rejected with line numbers", "[edit_file]") {
    TempDir tmp;
    tmp.write("test.txt", "TODO: fix bug\nsome code\nTODO: more work\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"test.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"test.txt\",\"edits\":[{\"old_text\":\"TODO:\",\"new_text\":\"DONE:\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j.contains("matches"));
    REQUIRE(j["matches"].is_array());
    REQUIRE(j["matches"].size() == 2);
}

TEST_CASE("edit_file: empty old_text rejected", "[edit_file]") {
    TempDir tmp;
    tmp.write("test.txt", "some content\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"test.txt\",\"edits\":[{\"old_text\":\"\",\"new_text\":\"x\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "old_text must not be empty");
}

// ============================================================================
// edit_file tests — whitespace normalization (tier 2)
// ============================================================================

TEST_CASE("edit_file: CRLF vs LF mismatch auto-corrected", "[edit_file][normalized]") {
    TempDir tmp;
    // Write file with CRLF endings
    {
        std::ofstream f(tmp.path() + "/crlf.txt", std::ios::binary);
        f.write("line1\r\nline2\r\nline3\r\n", 21);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    // old_text "line2" is found literally in the file content (it contains no line endings),
    // so exact match succeeds without needing normalization.
    tools::read_file("{\"path\":\"crlf.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"crlf.txt\",\"edits\":[{\"old_text\":\"line2\",\"new_text\":\"line TWO\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);
}

// ============================================================================
// edit_file tests — binary protection and large text files
// ============================================================================

TEST_CASE("edit_file: binary file rejected", "[edit_file]") {
    TempDir tmp;
    std::string bin_path = tmp.path() + "/data.bin";
    write_binary_file(bin_path);
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"data.bin\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Cannot edit binary or non-text file");
}

TEST_CASE("Large text files support paged reads and guarded edits beyond the page", "[read_file][edit_file][guard]") {
    TempDir tmp;
    // CRLF straddles a 64 KiB buffer boundary. An empty line and a skipped
    // line larger than the former whole-file read limit precede the page.
    const auto prefix = std::string(65535, 'p') + "\r\n\r" + std::string(10 * 1024 * 1024, 'x') + "\n";
    tmp.write("large.txt", prefix + "visible\r\ntail");
    WorkspaceGuard ws(tmp.path());

    const auto edit = R"({"path":"large.txt","edits":[{"old_text":"tail","new_text":"changed"}]})";
    REQUIRE(parse_result(tools::edit_file(edit))["code"] == "not_observed");
    const auto page = parse_result(tools::read_file(R"({"path":"large.txt","offset":4,"limit":1})"));
    REQUIRE(page["ok"] == true);
    REQUIRE(page["content"] == "     4\tvisible\n");
    REQUIRE(page["total_lines"] == 5);
    REQUIRE(page["truncated"] == true);
    REQUIRE(page["notice"].get<std::string>().find("\"offset\": 5") != std::string::npos);

    const auto applied = parse_result(tools::edit_file(edit));
    REQUIRE(applied["ok"] == true);
    REQUIRE(applied["hunks"][0]["start_line"] == 5);
    REQUIRE(test_read_file(tmp.path() + "/large.txt") == prefix + "visible\r\nchanged");
    tmp.write("large.txt", prefix + "external\n");
    REQUIRE(parse_result(tools::edit_file(edit))["code"] == "stale");
    REQUIRE(test_read_file(tmp.path() + "/large.txt") == prefix + "external\n");
}

TEST_CASE("read_file: column resumes a long UTF-8 line at scalar boundaries", "[read_file][truncation]") {
    TempDir tmp;
    // The emoji's leading byte ends the first 64 KiB buffer.
    const std::string emoji = "\xf0\x9f\x98\x80";
    const std::string suffix = u8"汉\tend";
    tmp.write("column.txt", "first\n" + std::string(65529, 'x') + emoji + suffix + "\r\nnext");
    WorkspaceGuard ws(tmp.path());
    auto page = parse_result(tools::read_file(R"({"path":"column.txt","offset":2,"column":65530,"limit":1})"));
    REQUIRE(page["ok"] == true);
    REQUIRE(page["content"] == "     2\t" + emoji + suffix + "\n");
    REQUIRE(page["truncated"] == true);
    REQUIRE(page["notice"].get<std::string>().find("\"offset\": 3") != std::string::npos);
    page = parse_result(tools::read_file(R"({"path":"column.txt","offset":2,"column":65531,"limit":2})"));
    REQUIRE(page["start_column"] == 65531);
    REQUIRE(page["content"] == "     2\t" + suffix + "\n     3\tnext\n");
    REQUIRE(!page.contains("truncated"));
    page = parse_result(tools::read_file(R"({"path":"column.txt","offset":2,"column":100000})"));
    REQUIRE(page["content"] == "     2\t\n     3\tnext\n");
    REQUIRE(parse_result(tools::read_file(R"({"path":"column.txt","column":0})"))["ok"] == false);
}

TEST_CASE("Invalid UTF-8 cannot authorize a failed read or be published after a valid page", "[read_file][edit_file][guard]") {
    TempDir tmp;
    const std::string original = "editable\n\xff\n";
    tmp.write("invalid.txt", original);
    WorkspaceGuard ws(tmp.path());
    const auto edit = R"({"path":"invalid.txt","edits":[{"old_text":"editable","new_text":"changed"}]})";
    auto failed = parse_result(tools::read_file("invalid.txt"));
    REQUIRE(failed["ok"] == false);
    REQUIRE(failed["error"].get<std::string>().find("UTF-8") != std::string::npos);
    REQUIRE(parse_result(tools::edit_file(edit))["code"] == "not_observed");
    REQUIRE(parse_result(tools::read_file(R"({"path":"invalid.txt","limit":1})"))["ok"] == true);
    failed = parse_result(tools::edit_file(edit));
    REQUIRE(failed["ok"] == false);
    REQUIRE(failed["error"].get<std::string>().find("UTF-8") != std::string::npos);
    REQUIRE(test_read_file(tmp.path() + "/invalid.txt") == original);
}

TEST_CASE("edit_file: huge missing-pattern diagnostics stay bounded and preserve exact edits", "[edit_file][diagnostic]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());
    const std::string missing(4096, 'y');
    const auto request = json{{"path", "huge.txt"},
        {"edits", json::array({{{"old_text", missing}, {"new_text", "changed"}}})}}.dump();
    // A naive 10 MiB x 4 KiB distance evaluation would visit 42,949,672,960 cells.
    const std::string huge = std::string(10 * 1024 * 1024, 'x') + "tail";
    SECTION("No verified candidate reports the omission, leaving a subsequent edit usable") {
        tmp.write("huge.txt", huge);
        REQUIRE(parse_result(tools::read_file(R"({"path":"huge.txt","offset":2})"))["ok"] == true);
        auto result = parse_result(tools::edit_file(request));
        REQUIRE(result["ok"] == false);
        REQUIRE(result["error"] == "old_text not found in file");
        REQUIRE(result["pair"] == 0);
        REQUIRE(result["diagnosis"].contains("file_line_ending"));
        REQUIRE(result["diagnosis"]["closest_match_omitted"].get<std::string>().find("work budget") != std::string::npos);
        REQUIRE(!result["diagnosis"].contains("closest_match"));
        REQUIRE(test_read_file(tmp.path() + "/huge.txt") == huge);
        auto edited = parse_result(tools::edit_file(
            R"({"path":"huge.txt","edits":[{"old_text":"tail","new_text":"updated"}]})"));
        REQUIRE(edited["ok"] == true);
        REQUIRE(test_read_file(tmp.path() + "/huge.txt") == huge.substr(0, huge.size() - 4) + "updated");
    }
    SECTION("A closer later line can be proven by the length lower bound") {
        const auto near_line = missing.substr(1) + "z";
        tmp.write("huge.txt", huge + "\r\n" + near_line);
        REQUIRE(parse_result(tools::read_file(R"({"path":"huge.txt","offset":2})"))["ok"] == true);
        auto result = parse_result(tools::edit_file(request));
        REQUIRE(result["diagnosis"]["closest_match"]["line"] == 2);
        REQUIRE(result["diagnosis"]["closest_match"]["actual_text"] == near_line);
        REQUIRE(!result["diagnosis"].contains("closest_match_omitted"));
    }
    SECTION("Work accumulates across lines and an unverified candidate is never called closest") {
        const std::string line(1024, 'x');
        tmp.write("huge.txt", line + "\n" + line + "\n" + line);
        REQUIRE(parse_result(tools::read_file("huge.txt"))["ok"] == true);
        auto result = parse_result(tools::edit_file(request));
        REQUIRE(result["diagnosis"].contains("closest_match_omitted"));
        REQUIRE(!result["diagnosis"].contains("closest_match"));
    }
}

TEST_CASE("read_file: page limit and continuation preserve seven-digit line numbers", "[read_file][truncation]") {
    TempDir tmp;
    tmp.write("million.txt", std::string(1000000, '\n') + "last");
    WorkspaceGuard ws(tmp.path());
    const auto page = parse_result(tools::read_file(R"({"path":"million.txt","offset":900001,"limit":100001})"));
    REQUIRE(page["total_lines"] == 1000001);
    REQUIRE(page["end_line"] == 1000000);
    REQUIRE(page["truncated"] == true);
    const auto notice = page["notice"].get<std::string>();
    REQUIRE(notice.find("\"offset\": 1000001") != std::string::npos);
    REQUIRE(notice.find("\"limit\": 100000") != std::string::npos);
    const auto tail = parse_result(tools::read_file(R"({"path":"million.txt","offset":1000001})"));
    REQUIRE(tail["content"] == "1000001\tlast\n");
    REQUIRE(!tail.contains("truncated"));
}

TEST_CASE("edit_file: file not found", "[edit_file]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"nonexistent.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "File not found: nonexistent.txt");
}

TEST_CASE("edit_file: path outside workspace", "[edit_file]") {
    TempDir tmp;
    tmp.mkdir("subdir");
    WorkspaceGuard ws(tmp.path() + "/subdir");

    tmp.write("outside.txt", "x");
    REQUIRE(parse_result(tools::read_file(tmp.path() + "/outside.txt"))["ok"] == true);
    std::string result = tools::edit_file("{\"path\":\"../outside.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
}

TEST_CASE("edit_file: edit of directory rejected", "[edit_file]") {
    TempDir tmp;
    tmp.mkdir("subdir");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"subdir\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Path is a directory, not a file: subdir");
}

// ============================================================================
// edit_file — diagnostic error (tier 3)
// ============================================================================

TEST_CASE("edit_file: no match returns diagnostic info", "[edit_file]") {
    TempDir tmp;
    tmp.write("code.rs", "  final count = 0;\n  print(count);\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"code.rs\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"code.rs\",\"edits\":[{\"old_text\":\"final count = 1\",\"new_text\":\"final count = 99\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "old_text not found in file");
    REQUIRE(j.contains("diagnosis"));
    REQUIRE(j["diagnosis"].contains("file_indent"));
    REQUIRE(j["diagnosis"].contains("file_line_ending"));
    REQUIRE(j["diagnosis"].contains("closest_match"));
    REQUIRE(j["diagnosis"]["closest_match"].contains("line"));
    REQUIRE(j["diagnosis"]["closest_match"].contains("actual_text"));
}

// ============================================================================
// read_file — offset/limit edge cases
// ============================================================================

TEST_CASE("read_file: offset/limit partial read", "[read_file]") {
    TempDir tmp;
    // Create a file with 10 lines
    std::string content;
    for (int i = 1; i <= 10; ++i) {
        content += "line " + std::to_string(i) + "\n";
    }
    tmp.write("ten.txt", content);
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"ten.txt\",\"offset\":3,\"limit\":2}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["total_lines"] == 10);
    REQUIRE(j["start_line"] == 3);
    REQUIRE(j["end_line"] == 4); // lines 3,4
    std::string c = j["content"];
    REQUIRE(c.find("3\tline 3") != std::string::npos);
    REQUIRE(c.find("4\tline 4") != std::string::npos);
    REQUIRE(c.find("5\tline 5") == std::string::npos); // line 5 not included
}

TEST_CASE("read_file: offset <= 0 rejected", "[read_file]") {
    TempDir tmp;
    tmp.write("test.txt", "hello\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"test.txt\",\"offset\":0}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "offset must be >= 1");
}

TEST_CASE("read_file: offset exceeds file length", "[read_file]") {
    TempDir tmp;
    tmp.write("test.txt", "line1\nline2\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"test.txt\",\"offset\":100}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["content"] == "");
    REQUIRE(j["total_lines"] == 2);
    REQUIRE(j.contains("notice"));
}

TEST_CASE("read_file: offset+limit exceeds file length returns truncated", "[read_file]") {
    TempDir tmp;
    tmp.write("test.txt", "a\nb\nc\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"test.txt\",\"offset\":2,\"limit\":100}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["start_line"] == 2);
    REQUIRE(j["end_line"] == 3); // only 2 lines available from offset 2
    std::string c = j["content"];
    REQUIRE(c.find("2\tb") != std::string::npos);
    REQUIRE(c.find("3\tc") != std::string::npos);
}

TEST_CASE("read_file: backward compatible with plain path", "[read_file]") {
    TempDir tmp;
    tmp.write("hello.txt", "hello\n");
    WorkspaceGuard ws(tmp.path());

    // Plain path string (not JSON) should still work
    std::string result = tools::read_file("hello.txt");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["total_lines"] == 1);
}

TEST_CASE("read_file: line numbering format", "[read_file]") {
    TempDir tmp;
    tmp.write("test.txt", "first line\nsecond line\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::read_file("{\"path\":\"test.txt\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    std::string c = j["content"];
    // Check cat -n format: 6-char right-aligned number + tab
    // Line 1 should have "     1\tfirst line"
    REQUIRE(c.find("\tfirst line") != std::string::npos);
    REQUIRE(c.find("\tsecond line") != std::string::npos);
}

// ============================================================================
// whitespace normalization tests
// ============================================================================

TEST_CASE("edit_file: indentation mismatch falls through to diagnostic", "[edit_file][normalized]") {
    TempDir tmp;
    // File uses 4-space indentation
    tmp.write("test.rs", "class Foo {\n    void bar() {\n        code();\n    }\n}\n");
    WorkspaceGuard ws(tmp.path());

    // old_text uses 2-space indentation and slightly different code.
    // We deliberately avoid substring matches (e.g. "  void bar()" would
    // accidentally match at offset 2 inside "    void bar()" since both
    // share "  void bar()" as a common substring).
    tools::read_file("{\"path\":\"test.rs\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"test.rs\",\"edits\":[{\"old_text\":\"  void bar(int x)\",\"new_text\":\"  void baz()\"}]}");
    auto j = parse_result(result);
    // Should return diagnostic info since neither exact nor normalized match succeeds
    REQUIRE(j["ok"] == false);
    REQUIRE(j.contains("diagnosis"));
    REQUIRE(j["diagnosis"].contains("closest_match"));
}

// ============================================================================
// edit_file: diagnostic differences
// ============================================================================

TEST_CASE("edit_file: diagnostic lists indentation differences", "[edit_file]") {
    TempDir tmp;
    // File uses 4-space indentation
    tmp.write("test.rs", "    final count = 0;\n    print(count);\n");
    WorkspaceGuard ws(tmp.path());

    // old_text uses 2-space indentation + different code (avoid accidental substring match)
    tools::read_file("{\"path\":\"test.rs\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"test.rs\",\"edits\":[{\"old_text\":\"  final count = 1;\",\"new_text\":\"  final count = 99;\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j.contains("diagnosis"));
    // Should tell us about the file's indentation
    std::string file_indent = j["diagnosis"]["file_indent"];
    REQUIRE(!file_indent.empty());
    REQUIRE(j["diagnosis"].contains("closest_match"));
}

// ============================================================================
// 7.1 — replace_all + normalized match preserves CRLF format
// ============================================================================
TEST_CASE("edit_file: replace_all with normalization preserves CRLF", "[edit_file][normalized]") {
    TempDir tmp;
    // File with CRLF. old_text with LF → exact match fails → Tier 2 activates.
    // "hello\nworld" appears at 2 positions in normalized content.
    {
        std::ofstream f(tmp.path() + "/crlf.txt", std::ios::binary);
        f.write("hello\r\nworld\r\nhello\r\nworld\r\n", 28);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"crlf.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"crlf.txt\",\"edits\":[{\"old_text\":\"hello\\nworld\",\"new_text\":\"REPLACED\",\"replace_all\":true}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 2);
    REQUIRE(j["matched_with"] == "whitespace normalization");

    // Verify CRLF format preserved
    std::ifstream f(tmp.path() + "/crlf.txt", std::ios::binary);
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content.find("\r\n") != std::string::npos);
    REQUIRE(content.find("hello") == std::string::npos);
    REQUIRE(content.find("world") == std::string::npos);
    REQUIRE(content.find("REPLACED") != std::string::npos);
}

// ============================================================================
// 7.2 — normalized match + tab indentation: position accuracy
// ============================================================================
TEST_CASE("edit_file: normalized match preserves non-matching content", "[edit_file][normalized]") {
    TempDir tmp;
    // File uses 4-space indentation. old_text uses tab → forces Tier 2 normalization.
    tmp.write("code.txt", "class A {\n    int x = 1;\n    int y = 2;\n}\n");
    WorkspaceGuard ws(tmp.path());

    // old_text with tab (file has 4-space indent, tab→4 spaces via normalization)
    tools::read_file("{\"path\":\"code.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"code.txt\",\"edits\":[{\"old_text\":\"\\tint y = 2;\",\"new_text\":\"\\tint z = 3;\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);
    REQUIRE(j["matched_with"] == "whitespace normalization");

    // Verify non-matching content intact
    std::ifstream f(tmp.path() + "/code.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content.find("class A") != std::string::npos);
    REQUIRE(content.find("int x = 1") != std::string::npos);
    REQUIRE(content.find("int z = 3") != std::string::npos);
    REQUIRE(content.find("int y = 2") == std::string::npos);
}

// ============================================================================
// 7.3 — multi-line old_text with CRLF normalization
// ============================================================================
TEST_CASE("edit_file: multi-line old_text with CRLF normalization", "[edit_file][normalized]") {
    TempDir tmp;
    // File with CRLF, containing a 2-line block
    {
        std::ofstream f(tmp.path() + "/ml.txt", std::ios::binary);
        f.write("header\r\nblock line 1\r\nblock line 2\r\nfooter\r\n", 44);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    // old_text uses LF — should normalize to match the CRLF block
    tools::read_file("{\"path\":\"ml.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"ml.txt\",\"edits\":[{\"old_text\":\"block line 1\\nblock line 2\",\"new_text\":\"REPLACED\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);

    std::ifstream f(tmp.path() + "/ml.txt", std::ios::binary);
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content.find("REPLACED") != std::string::npos);
    REQUIRE(content.find("block line 1") == std::string::npos);
    REQUIRE(content.find("header") != std::string::npos); // non-matching content intact
}

// ============================================================================
// 7.4 — read_file truncation for 2000+ line files
// ============================================================================
TEST_CASE("read_file: truncation notice for 2000+ line file", "[read_file]") {
    TempDir tmp;
    // Create a file with more than 2000 lines
    std::ostringstream oss;
    for (int i = 1; i <= 2050; ++i) {
        oss << "line " << i << "\n";
    }
    tmp.write("big.txt", oss.str());
    WorkspaceGuard ws(tmp.path());

    // Read without offset/limit — should truncate at 2000 lines
    std::string result = tools::read_file("{\"path\":\"big.txt\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["total_lines"] == 2050);
    REQUIRE(j["start_line"] == 1);
    REQUIRE(j["end_line"] == 2000);
    REQUIRE(j["truncated"] == true);
    REQUIRE(j.contains("notice"));
    std::string notice = j["notice"];
    // fix-silent-truncation 8.2：续读说明要给成"能直接照抄"的 —— 总行数、本次区间、
    // 以及下一段该用的 offset。只写"Use offset/limit to read more."不够。
    REQUIRE(notice.find("2050") != std::string::npos);              // 总行数
    REQUIRE(notice.find("1-2000") != std::string::npos);            // 本次区间
    REQUIRE(notice.find("offset") != std::string::npos);
    REQUIRE(notice.find("2001") != std::string::npos);              // 可照抄的下一段起点

    // Read remaining lines with offset
    std::string result2 = tools::read_file("{\"path\":\"big.txt\",\"offset\":2001,\"limit\":100}");
    auto j2 = parse_result(result2);
    REQUIRE(j2["ok"] == true);
    REQUIRE(j2["start_line"] == 2001);
    REQUIRE(j2["end_line"] == 2050);
}

// ============================================================================
// 7.5 — replace_all with exact match: all occurrences replaced
// ============================================================================
TEST_CASE("edit_file: replace_all exact match replaces all occurrences", "[edit_file]") {
    TempDir tmp;
    tmp.write("reps.txt", "AAA BBB AAA CCC AAA DDD\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"reps.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"reps.txt\",\"edits\":[{\"old_text\":\"AAA\",\"new_text\":\"ZZZ\",\"replace_all\":true}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/reps.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "ZZZ BBB ZZZ CCC ZZZ DDD\n");
    REQUIRE(content.find("AAA") == std::string::npos);
}

// ============================================================================
// 7.6 — write_file/edit_file errors when no workspace set
// ============================================================================
TEST_CASE("write_file: no workspace set returns error", "[write_file]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    std::string result = tools::write_file("{\"path\":\"test.txt\",\"content\":\"x\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

TEST_CASE("edit_file: no workspace set returns error", "[edit_file]") {
    tools::set_workspace("");
    WorkspaceGuard ws("");

    std::string result = tools::edit_file("{\"path\":\"test.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "No workspace set");
}

// ============================================================================
// 11.7 — normalized multi-match rejection returns line numbers
// ============================================================================
TEST_CASE("edit_file: normalized multi-match rejected with line numbers", "[edit_file][normalized]") {
    TempDir tmp;
    {
        std::ofstream f(tmp.path() + "/rep.txt", std::ios::binary);
        f.write("header\r\nAA\r\nBB\r\nmiddle\r\nAA\r\nBB\r\nfooter\r\n", 40);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"rep.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"rep.txt\",\"edits\":[{\"old_text\":\"AA\\nBB\",\"new_text\":\"XX\",\"replace_all\":false}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["matches"].is_array());
    REQUIRE(j["matches"].size() == 2);
    REQUIRE(j["matched_with"] == "whitespace normalization");
}

// ============================================================================
// 11.8 — tab old_text matches space-indented file via normalization
// ============================================================================
TEST_CASE("edit_file: tab old_text matches space-indented file", "[edit_file][normalized]") {
    TempDir tmp;
    tmp.write("indent.txt", "first\n    indented line\nlast\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"indent.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"indent.txt\",\"edits\":[{\"old_text\":\"\\tindented line\",\"new_text\":\"\\treplaced\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);
    REQUIRE(j["matched_with"] == "whitespace normalization");
}

// ============================================================================
// 11.9 — diagnostic includes your_text and actual_text
// ============================================================================
TEST_CASE("edit_file: diagnostic includes your_text for mismatch", "[edit_file]") {
    TempDir tmp;
    tmp.write("diag.txt", "    final x = 1;\n    print(x);\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"diag.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"diag.txt\",\"edits\":[{\"old_text\":\"  final x = 2;\",\"new_text\":\"  final x = 99;\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j.contains("diagnosis"));
    auto diag = j["diagnosis"];
    REQUIRE(diag["closest_match"].contains("your_text"));
    REQUIRE(diag["closest_match"]["your_text"] == "  final x = 2;");
    // 13.2: verify differences array is populated when indentation mismatches
    if (diag["closest_match"].contains("differences")) {
      auto diffs = diag["closest_match"]["differences"];
      REQUIRE(diffs.is_array());
      REQUIRE(diffs.size() > 0);
    }
}

// ============================================================================
// 11.16 — UTF-16 file rejected
// ============================================================================
TEST_CASE("edit_file: UTF-16 text file rejected as binary", "[edit_file]") {
    TempDir tmp;
    {
        std::ofstream f(tmp.path() + "/utf16.txt", std::ios::binary);
        unsigned char bom[] = {0xFF, 0xFE};
        f.write(reinterpret_cast<const char*>(bom), 2);
        const char* text = "hello";
        for (int i = 0; i < 5; ++i) {
            f.put(text[i]);
            f.put('\0');
        }
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file(
        "{\"path\":\"utf16.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Cannot edit binary or non-text file");
}

// ============================================================================
// 13.3 — old_text == new_text: no-op, file unchanged
// ============================================================================
TEST_CASE("edit_file: old_text equals new_text is no-op", "[edit_file]") {
    TempDir tmp;
    tmp.write("same.txt", "hello world\nfoo bar\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"same.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"same.txt\",\"edits\":[{\"old_text\":\"foo bar\",\"new_text\":\"foo bar\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);

    std::ifstream f(tmp.path() + "/same.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "hello world\nfoo bar\n");
}

// ============================================================================
// 13.4 — replace_all where old_text is substring of new_text
// ============================================================================
TEST_CASE("edit_file: replace_all substring overlap no infinite loop", "[edit_file]") {
    TempDir tmp;
    tmp.write("sub.txt", "a a a\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"sub.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"sub.txt\",\"edits\":[{\"old_text\":\"a\",\"new_text\":\"aa\",\"replace_all\":true}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/sub.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "aa aa aa\n");
}

// ============================================================================
// edit_file batch tests — edits array schema (task 1.8)
// ============================================================================

TEST_CASE("edit_file: multiple replacements in one call", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("multi.txt", "alpha\nbeta\ngamma\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"multi.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"multi.txt\",\"edits\":["
        "{\"old_text\":\"alpha\",\"new_text\":\"ALPHA\"},"
        "{\"old_text\":\"beta\",\"new_text\":\"BETA\"},"
        "{\"old_text\":\"gamma\",\"new_text\":\"GAMMA\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/multi.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "ALPHA\nBETA\nGAMMA\n");
}

TEST_CASE("edit_file: any failed match aborts all", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("abort.txt", "aaa\nbbb\n");
    WorkspaceGuard ws(tmp.path());

    // Second pair's old_text does not exist — whole request fails, zero changes
    tools::read_file("{\"path\":\"abort.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"abort.txt\",\"edits\":["
        "{\"old_text\":\"aaa\",\"new_text\":\"AAA\"},"
        "{\"old_text\":\"zzz\",\"new_text\":\"ZZZ\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["pair"] == 1);
    REQUIRE(j["error"] == "old_text not found in file");
    REQUIRE(j.contains("diagnosis"));

    // Verify NO edit applied (zero modifications)
    std::ifstream f(tmp.path() + "/abort.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "aaa\nbbb\n");
}

TEST_CASE("edit_file: batch pair non-unique match rejected with pair index", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("dup.txt", "x\nTODO\ny\nTODO\nz\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"dup.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"dup.txt\",\"edits\":["
        "{\"old_text\":\"TODO\",\"new_text\":\"DONE\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["pair"] == 0);
    REQUIRE(j["matches"].is_array());
    REQUIRE(j["matches"].size() == 2);
}

TEST_CASE("edit_file: overlapping edits rejected", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("overlap.txt", "hello world\n");
    WorkspaceGuard ws(tmp.path());

    // Ranges [0,5) "hello" and [4,9) "o wor" overlap
    tools::read_file("{\"path\":\"overlap.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"overlap.txt\",\"edits\":["
        "{\"old_text\":\"hello\",\"new_text\":\"X\"},"
        "{\"old_text\":\"o wor\",\"new_text\":\"Y\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "edits overlap");
    REQUIRE(j["pairs"] == json::array({0, 1}));

    // Verify NO edit applied
    std::ifstream f(tmp.path() + "/overlap.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "hello world\n");

    // Non-first colliding pairs report exact 0-indexed [1, 2].
    tmp.write("overlap3.txt", "alpha beta gamma\n");
    tools::read_file("{\"path\":\"overlap3.txt\"}");
    std::string result3 = tools::edit_file(
        "{\"path\":\"overlap3.txt\",\"edits\":["
        "{\"old_text\":\"alpha\",\"new_text\":\"A\"},"
        "{\"old_text\":\"beta gam\",\"new_text\":\"B\"},"
        "{\"old_text\":\"ta gamma\",\"new_text\":\"C\"}"
        "]}");
    auto j3 = parse_result(result3);
    REQUIRE(j3["ok"] == false);
    REQUIRE(j3["error"] == "edits overlap");
    REQUIRE(j3["pairs"] == json::array({1, 2}));
}

TEST_CASE("edit_file: per-pair replace_all semantics", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("per.txt", "a a b a\n");
    WorkspaceGuard ws(tmp.path());

    // Pair 0 replace_all replaces all 3 'a'; pair 1 (single, unique) replaces 'b'
    tools::read_file("{\"path\":\"per.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"per.txt\",\"edits\":["
        "{\"old_text\":\"a\",\"new_text\":\"A\",\"replace_all\":true},"
        "{\"old_text\":\"b\",\"new_text\":\"B\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 4);  // 3 'a' hits + 1 'b' hit

    std::ifstream f(tmp.path() + "/per.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "A A B A\n");
}

TEST_CASE("edit_file: empty edits array rejected", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("e.txt", "content\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"e.txt\",\"edits\":[]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "edits must contain at least one replacement");
}

TEST_CASE("edit_file: missing edits field rejected", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("m.txt", "content\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file("{\"path\":\"m.txt\"}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "edits must contain at least one replacement");
}

TEST_CASE("edit_file: 101 replacements validate against the original and commit together", "[edit_file][batch]") {
    TempDir tmp;
    std::string original, expected;
    json edits = json::array();
    for (int i = 0; i < 101; ++i) {
      const auto old_text = "[" + std::to_string(i) + "]";
      const auto new_text = "updated " + std::to_string(i);
      original += old_text + "\n";
      expected += new_text + "\n";
      edits.push_back({{"old_text", old_text}, {"new_text", new_text}});
    }
    tmp.write("limit.txt", original);
    WorkspaceGuard ws(tmp.path());
    REQUIRE(parse_result(tools::read_file("limit.txt"))["ok"] == true);
    json request{{"path", "limit.txt"}, {"edits", edits}};
    request["edits"][100]["old_text"] = "updated 0";
    const auto failed = parse_result(tools::edit_file(request.dump()));
    REQUIRE(failed["ok"] == false);
    REQUIRE(failed["pair"] == 100);
    REQUIRE(failed["error"] == "old_text not found in file");
    REQUIRE(test_read_file(tmp.path() + "/limit.txt") == original);

    request["edits"][100] = edits[100];
    const auto result = parse_result(tools::edit_file(request.dump()));
    REQUIRE(result["ok"] == true);
    REQUIRE(result["replacements"] == 101);
    REQUIRE(result["hunks"][100]["start_line"] == 101);
    REQUIRE(test_read_file(tmp.path() + "/limit.txt") == expected);
}

TEST_CASE("edit_file: array order differs from position order", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("order.txt", "one two three\n");
    WorkspaceGuard ws(tmp.path());

    // Pairs given in REVERSE position order — apply must still be correct
    tools::read_file("{\"path\":\"order.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"order.txt\",\"edits\":["
        "{\"old_text\":\"three\",\"new_text\":\"3\"},"
        "{\"old_text\":\"two\",\"new_text\":\"2\"},"
        "{\"old_text\":\"one\",\"new_text\":\"1\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/order.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "1 2 3\n");
}

TEST_CASE("edit_file: replace_all pair with hit after another pair's range (per-hit reverse)", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("cross.txt", "X middle X end\n");
    WorkspaceGuard ws(tmp.path());

    // Pair 0: replace_all "X" → hits at [0,1) and [9,10)
    // Pair 1: "middle" → hit at [2,8)
    // Pair 0's replacement "YY" (length 2) changes length. A per-pair ordering
    // that applies [0,1) before [2,8) would shift pair 1's target by +1 and
    // corrupt it. Per-hit global reverse applies [9,10) → [2,8) → [0,1),
    // keeping every target position valid.
    tools::read_file("{\"path\":\"cross.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"cross.txt\",\"edits\":["
        "{\"old_text\":\"X\",\"new_text\":\"YY\",\"replace_all\":true},"
        "{\"old_text\":\"middle\",\"new_text\":\"M\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);

    std::ifstream f(tmp.path() + "/cross.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "YY M YY end\n");
}

TEST_CASE("edit_file: empty old_text in a later pair rejected", "[edit_file][batch]") {
    TempDir tmp;
    tmp.write("e2.txt", "content\n");
    WorkspaceGuard ws(tmp.path());

    std::string result = tools::edit_file(
        "{\"path\":\"e2.txt\",\"edits\":["
        "{\"old_text\":\"content\",\"new_text\":\"c\"},"
        "{\"old_text\":\"\",\"new_text\":\"x\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "old_text must not be empty");
    REQUIRE(j["pair"] == 1);
}

TEST_CASE("edit_file: batch with normalized pair and matched_with", "[edit_file][batch][normalized]") {
    TempDir tmp;
    {
        std::ofstream f(tmp.path() + "/bn.txt", std::ios::binary);
        f.write("A\r\nB\r\nC\r\n", 9);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    // Pair 0 exact, pair 1 uses LF old_text against a CRLF file → normalized
    tools::read_file("{\"path\":\"bn.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"bn.txt\",\"edits\":["
        "{\"old_text\":\"A\",\"new_text\":\"AAA\"},"
        "{\"old_text\":\"B\\nC\",\"new_text\":\"BC\"}"
        "]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 2);
    REQUIRE(j["matched_with"] == "whitespace normalization");

    std::ifstream f(tmp.path() + "/bn.txt");
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content.find("BC") != std::string::npos);
}

TEST_CASE("edit_file: bare CR line boundary with trailing whitespace (8.4 regression)", "[edit_file][batch][normalized]") {
    TempDir tmp;
    // "x  \rY": two spaces before a BARE \r (not CRLF). normalize_whitespace
    // strips those spaces (bare \r -> \n first), so old_text "x\r" matches
    // with trailing-whitespace stripping. The mapped original range must cover
    // "x  \r" (4 bytes) — a too-short range would orphan the spaces and \r.
    {
        std::ofstream f(tmp.path() + "/barecr.txt", std::ios::binary);
        f.write("x  \rY", 5);
        f.close();
    }
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"barecr.txt\"}");  // 先观测一次，再过守卫
    std::string result = tools::edit_file(
        "{\"path\":\"barecr.txt\",\"edits\":[{\"old_text\":\"x\\r\",\"new_text\":\"z\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);

    std::ifstream f(tmp.path() + "/barecr.txt", std::ios::binary);
    std::string content((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    REQUIRE(content == "zY");
}

// ============================================================================
// Atomic publication — staging file + rename (harden-edit-tool-and-diff-card 1.2)
// ============================================================================

// Directory entries (files only) whose name starts with `prefix`.
static std::vector<std::string> entries_with_prefix(const std::string& dir,
                                                    const std::string& prefix) {
    std::vector<std::string> out;
#ifdef _WIN32
    std::string search = dir + "/*";
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(search.c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return out;
    do {
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
        std::string name(fd.cFileName);
        if (name.rfind(prefix, 0) == 0) out.push_back(name);
    } while (FindNextFileA(h, &fd));
    FindClose(h);
#else
    DIR* d = opendir(dir.c_str());
    if (!d) return out;
    struct dirent* entry;
    while ((entry = readdir(d)) != nullptr) {
        std::string name(entry->d_name);
        if (name.rfind(prefix, 0) == 0) out.push_back(name);
    }
    closedir(d);
#endif
    return out;
}

static std::string read_all(const std::string& path) {
    // Widened path: the non-ASCII round-trip case below creates a real
    // “中文目录”, and the narrow ifstream overload would decode this UTF-8
    // path through the ANSI code page and look for a different name.
    std::ifstream f(test_path_utf8(path), std::ios::binary);
    return std::string((std::istreambuf_iterator<char>(f)),
                       std::istreambuf_iterator<char>());
}

TEST_CASE("file write cancellation and publication have one winner", "[file_write_commit]") {
    TempDir tmp;
    tmp.write("order.txt", "old\n");
    WorkspaceGuard ws(tmp.path());
    const auto file_path = tmp.path() + "/order.txt";
    (void)tools::read_file("order.txt");

    static thread_local std::uint64_t operation;
    static thread_local bool cancel_after_claim;
    struct Scope {
        ~Scope() { tools::set_staging_hook_for_tests(nullptr); end_file_write(operation); }
    } scope;
    operation = begin_file_write();
    REQUIRE(operation != 0);
    tools::set_staging_hook_for_tests([](bool claimed_commit) {
        if (claimed_commit == cancel_after_claim) cancel_file_write(operation);
    });
    const auto fields = json{{"_file_write_operation", operation},
        {"_file_write_workspace", tools::workspace()},
        {"_file_write_physical_workspace", tmp.path()}, {"path", "order.txt"}};

    SECTION("Cancellation during write staging keeps the old target") {
        cancel_after_claim = false;
        auto request = fields;
        request["content"] = "new\n";
        const auto result = parse_result(tools::write_file(request.dump()));
        REQUIRE(result["cancelled"] == true);
        REQUIRE(read_all(file_path) == "old\n");
    }
    SECTION("Cancellation after edit obtains the commit right keeps the edit result") {
        cancel_after_claim = true;
        auto request = fields;
        request["edits"] = json::array({{{"old_text", "old"}, {"new_text", "new"}}});
        const auto result = parse_result(tools::edit_file(request.dump()));
        REQUIRE(result["ok"] == true);
        REQUIRE(result["replacements"] == 1);
        REQUIRE(read_all(file_path) == "new\n");
    }
    REQUIRE(entries_with_prefix(tmp.path(), "order.txt.tmp-").empty());
}

TEST_CASE("edit_file: cancellation inside closest-line computation leaves the file untouched", "[edit_file][diagnostic][file_write_commit]") {
    TempDir tmp;
    tmp.write("diagnostic.txt", "original\n");
    WorkspaceGuard ws(tmp.path());
    REQUIRE(parse_result(tools::read_file("diagnostic.txt"))["ok"] == true);
    static thread_local std::uint64_t operation;
    static thread_local size_t visited_rows;
    operation = begin_file_write();
    visited_rows = 0;
    struct Scope {
        ~Scope() { tools::set_diagnostic_hook_for_tests(nullptr); end_file_write(operation); }
    } scope;
    REQUIRE(operation != 0);
    tools::set_diagnostic_hook_for_tests([] {
        if (++visited_rows == 2) cancel_file_write(operation);
    });
    const auto request = json{{"_file_write_operation", operation},
        {"_file_write_workspace", tools::workspace()}, {"_file_write_physical_workspace", tmp.path()},
        {"path", "diagnostic.txt"}, {"edits", json::array({{{"old_text", "missing"}, {"new_text", "changed"}}})}};
    auto result = parse_result(tools::edit_file(request.dump()));
    REQUIRE(visited_rows == 2);
    REQUIRE(result["ok"] == false);
    REQUIRE(result["cancelled"] == true);
    REQUIRE(!result.contains("diagnosis"));
    REQUIRE(read_all(tmp.path() + "/diagnostic.txt") == "original\n");
    REQUIRE(entries_with_prefix(tmp.path(), "diagnostic.txt.tmp-").empty());
}

TEST_CASE("edit rechecks the observed version immediately before publication", "[file_write_commit]") {
    TempDir tmp;
    tmp.write("version.txt", "old\n");
    WorkspaceGuard ws(tmp.path());
    static thread_local std::string target;
    target = tmp.path() + "/version.txt";
    REQUIRE(parse_result(tools::read_file("version.txt"))["ok"] == true);
    struct Scope { ~Scope() { tools::set_staging_hook_for_tests(nullptr); } } scope;
    tools::set_staging_hook_for_tests([](bool claimed_commit) {
        if (!claimed_commit) std::ofstream(test_path_utf8(target), std::ios::binary) << "external update\n";
    });
    const auto result = parse_result(tools::edit_file(
        R"({"path":"version.txt","edits":[{"old_text":"old","new_text":"new"}]})"));
    REQUIRE(result["code"] == "stale");
    REQUIRE(read_all(target) == "external update\n");
    REQUIRE(entries_with_prefix(tmp.path(), "version.txt.tmp-").empty());
}

#ifdef _WIN32
// Restores normal attributes even when a REQUIRE throws, so TempDir can clean up.
struct ReadOnlyFile {
    std::string path;
    explicit ReadOnlyFile(const std::string& p) : path(p) {
        SetFileAttributesA(path.c_str(), FILE_ATTRIBUTE_READONLY);
    }
    ~ReadOnlyFile() { SetFileAttributesA(path.c_str(), FILE_ATTRIBUTE_NORMAL); }
};

TEST_CASE("edit_file: read-only target reports Cannot replace file and keeps bytes intact",
          "[edit_file][atomic]") {
    TempDir tmp;
    tmp.write("ro.txt", "line 1\nline 2\n");
    WorkspaceGuard ws(tmp.path());
    const std::string full = tmp.path() + "/ro.txt";

    // Observe first, so the read-before-edit guard (2.3) is not the one answering.
    tools::read_file("{\"path\":\"ro.txt\"}");
    const std::string before = read_all(full);

    ReadOnlyFile read_only(full);
    std::string result = tools::edit_file(
        "{\"path\":\"ro.txt\",\"edits\":[{\"old_text\":\"line 2\",\"new_text\":\"LINE 2\"}]}");
    auto j = parse_result(result);
    REQUIRE(j["ok"] == false);
    const std::string msg = j["error"].get<std::string>();
    // Direct ofstream overwrite answers "Cannot write file: …"; only the staged
    // publication reaches the rename and reports it.
    REQUIRE(msg.rfind("Cannot replace file:", 0) == 0);
    REQUIRE(read_all(full) == before);
    REQUIRE(entries_with_prefix(tmp.path(), "ro.txt.tmp-").empty());
}
#endif

TEST_CASE("edit_file: successful write leaves no staging file behind", "[edit_file][atomic]") {
    TempDir tmp;
    tmp.write("ok.txt", "a\nb\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"ok.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"ok.txt\",\"edits\":[{\"old_text\":\"b\",\"new_text\":\"B\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/ok.txt") == "a\nB\n");
    REQUIRE(entries_with_prefix(tmp.path(), "ok.txt.tmp-").empty());
}

TEST_CASE("write_file: stale staging leftovers are cleaned before publishing",
          "[write_file][atomic]") {
    TempDir tmp;
    tmp.write("st.txt", "old");
    WorkspaceGuard ws(tmp.path());
    {
        std::ofstream f(tmp.path() + "/st.txt.tmp-999999-1", std::ios::binary);
        f << "junk";
    }
    REQUIRE(entries_with_prefix(tmp.path(), "st.txt.tmp-").size() == 1);

    auto j = parse_result(tools::write_file("{\"path\":\"st.txt\",\"content\":\"new\"}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/st.txt") == "new");
    REQUIRE(entries_with_prefix(tmp.path(), "st.txt.tmp-").empty());
}

TEST_CASE("write_file and edit_file round-trip a non-ASCII path", "[write_file][edit_file][atomic]") {
    // "中文目录" as UTF-8 bytes. The tool chain now widens this to the real
    // UTF-16 name; the fixture and the read-back use the same conversion
    // (temp_dir.h's test_path_utf8), so a regression back to the A-suffixed
    // APIs shows up as "file not found" here.
    const std::string dir = "\xe4\xb8\xad\xe6\x96\x87\xe7\x9b\xae\xe5\xbd\x95";
    const std::string file = dir + "/note.txt";

    TempDir tmp;
    WorkspaceGuard ws(tmp.path());
    tmp.mkdir(dir);

    auto w = parse_result(tools::write_file(
        "{\"path\":\"" + file + "\",\"content\":\"first\\nsecond\\n\"}"));
    REQUIRE(w["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/" + file) == "first\nsecond\n");

    tools::read_file("{\"path\":\"" + file + "\"}");
    auto e = parse_result(tools::edit_file(
        "{\"path\":\"" + file + "\",\"edits\":[{\"old_text\":\"second\",\"new_text\":\"SECOND\"}]}"));
    REQUIRE(e["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/" + file) == "first\nSECOND\n");
}

// ============================================================================
// Read-before-edit / freshness guard (harden-edit-tool-and-diff-card 2.1–2.5)
// ============================================================================

// ---- 2.2: the test hook really clears the table ----
TEST_CASE("guard: reset_observation_state_for_tests clears prior observations", "[guard]") {
    TempDir tmp;
    tmp.write("r.txt", "alpha\n");
    WorkspaceGuard ws(tmp.path());

    REQUIRE(parse_result(tools::read_file("{\"path\":\"r.txt\"}"))["ok"] == true);
    tools::reset_observation_state_for_tests();
    auto refused = parse_result(tools::edit_file(
        "{\"path\":\"r.txt\",\"edits\":[{\"old_text\":\"alpha\",\"new_text\":\"beta\"}]}"));
    REQUIRE(refused["ok"] == false);
    REQUIRE(refused["code"] == "not_observed");

    // Control: the same edit succeeds once the file is observed again, so the
    // refusal above came from the reset and not from something else.
    REQUIRE(parse_result(tools::read_file("{\"path\":\"r.txt\"}"))["ok"] == true);
    auto allowed = parse_result(tools::edit_file(
        "{\"path\":\"r.txt\",\"edits\":[{\"old_text\":\"alpha\",\"new_text\":\"beta\"}]}"));
    REQUIRE(allowed["ok"] == true);
}

// ---- 2.1 negatives: listing/searching/running a command observes nothing ----
TEST_CASE("guard: list_dir does not observe a file", "[guard]") {
    TempDir tmp;
    tmp.write("d.txt", "x\n");
    WorkspaceGuard ws(tmp.path());

    tools::list_dir(".");
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"d.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["code"] == "not_observed");
}

TEST_CASE("guard: glob_file and grep_file do not observe a file", "[guard]") {
    TempDir tmp;
    tmp.write("g.txt", "needle\n");
    WorkspaceGuard ws(tmp.path());

    tools::glob_file("{\"pattern\":\"*.txt\",\"max_results\":10}");
    auto after_glob = parse_result(tools::edit_file(
        "{\"path\":\"g.txt\",\"edits\":[{\"old_text\":\"needle\",\"new_text\":\"hay\"}]}"));
    REQUIRE(after_glob["code"] == "not_observed");

    tools::grep_file("{\"pattern\":\"needle\",\"glob\":\"\",\"ignore_case\":false,\"max_results\":10}");
    auto after_grep = parse_result(tools::edit_file(
        "{\"path\":\"g.txt\",\"edits\":[{\"old_text\":\"needle\",\"new_text\":\"hay\"}]}"));
    REQUIRE(after_grep["code"] == "not_observed");
}

TEST_CASE("guard: run_command does not observe a file", "[guard]") {
    TempDir tmp;
    tmp.write("c.txt", "z\n");
    WorkspaceGuard ws(tmp.path());

    command_tool::run_command("{\"command\":\"echo hello\"}");
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"c.txt\",\"edits\":[{\"old_text\":\"z\",\"new_text\":\"w\"}]}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["code"] == "not_observed");
}

// ---- 2.5 ①: never read → refused, file untouched ----
TEST_CASE("guard: editing an unobserved file is refused and changes nothing", "[guard]") {
    TempDir tmp;
    tmp.write("n.txt", "keep me\n");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"n.txt\",\"edits\":[{\"old_text\":\"keep\",\"new_text\":\"lose\"}]}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["code"] == "not_observed");
    REQUIRE(j["error"].get<std::string>().find("read the file first") != std::string::npos);
    REQUIRE(read_all(tmp.path() + "/n.txt") == "keep me\n");
}

// ---- 2.5 ②③: read first, or write first ----
TEST_CASE("guard: reading first authorizes the edit", "[guard]") {
    TempDir tmp;
    tmp.write("a.txt", "one\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"a.txt\"}");
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"a.txt\",\"edits\":[{\"old_text\":\"one\",\"new_text\":\"two\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/a.txt") == "two\n");
}

TEST_CASE("guard: write_file authorizes an immediate edit", "[guard]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    REQUIRE(parse_result(tools::write_file("{\"path\":\"new.txt\",\"content\":\"draft\\n\"}"))["ok"] == true);
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"new.txt\",\"edits\":[{\"old_text\":\"draft\",\"new_text\":\"final\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/new.txt") == "final\n");
}

// ---- 2.5 ④⑤: external change → stale (not "not found"), re-read recovers ----
TEST_CASE("guard: an externally changed file reports stale, and re-reading recovers", "[guard]") {
    TempDir tmp;
    tmp.write("s.txt", "old text\n");
    WorkspaceGuard ws(tmp.path());
    const std::string full = tmp.path() + "/s.txt";

    tools::read_file("{\"path\":\"s.txt\"}");

    // Change both content and size behind the tool's back; old_text is gone.
    {
        std::ofstream f(full, std::ios::binary | std::ios::trunc);
        f << "completely different\n";
    }

    auto stale = parse_result(tools::edit_file(
        "{\"path\":\"s.txt\",\"edits\":[{\"old_text\":\"old text\",\"new_text\":\"new text\"}]}"));
    REQUIRE(stale["ok"] == false);
    REQUIRE(stale["code"] == "stale");
    REQUIRE(stale["error"].get<std::string>().find("read it again") != std::string::npos);
    REQUIRE(stale.find("diagnosis") == stale.end());  // not the match-failure path
    REQUIRE(read_all(full) == "completely different\n");

    tools::read_file("{\"path\":\"s.txt\"}");
    auto recovered = parse_result(tools::edit_file(
        "{\"path\":\"s.txt\",\"edits\":[{\"old_text\":\"completely\",\"new_text\":\"COMPLETELY\"}]}"));
    REQUIRE(recovered["ok"] == true);
    REQUIRE(read_all(full) == "COMPLETELY different\n");
}

// ---- 2.5 ⑥: different spelling of the same path is the same observation ----
TEST_CASE("guard: a path reached by another spelling is still observed", "[guard]") {
    TempDir tmp;
    tmp.mkdir("dir");
    tmp.write("dir/a.txt", "alpha\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"dir/a.txt\"}");
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"dir/../dir/a.txt\",\"edits\":[{\"old_text\":\"alpha\",\"new_text\":\"beta\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/dir/a.txt") == "beta\n");
}

// ---- 2.5 ⑦: reading an empty file still counts ----
TEST_CASE("guard: reading an empty file counts as observing it", "[guard]") {
    TempDir tmp;
    tmp.write("empty.txt", "");
    WorkspaceGuard ws(tmp.path());

    REQUIRE(parse_result(tools::read_file("{\"path\":\"empty.txt\"}"))["ok"] == true);
    auto j = parse_result(tools::edit_file(
        "{\"path\":\"empty.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(!j.contains("code"));  // reached matching, not the guard
}

// ---- 2.5 ⑧: unreadable targets keep their original errors ----
TEST_CASE("guard: binary and directory targets keep their own errors", "[guard]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    write_binary_file(tmp.path() + "/bin.dat");
    auto bin = parse_result(tools::edit_file(
        "{\"path\":\"bin.dat\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}"));
    REQUIRE(bin["error"] == "Cannot edit binary or non-text file");
    REQUIRE(!bin.contains("code"));

    {
        std::ofstream f(tmp.path() + "/big.txt", std::ios::binary);
        f << "x";
        f.seekp(1024 * 1024 + 1);
        f << "y";
    }
    auto big = parse_result(tools::edit_file(
        "{\"path\":\"big.txt\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}"));
    // Sparse padding in the first 512 bytes is binary even for large files.
    REQUIRE(big["error"] == "Cannot edit binary or non-text file");
    REQUIRE(!big.contains("code"));

    tmp.mkdir("subdir");
    auto dir = parse_result(tools::edit_file(
        "{\"path\":\"subdir\",\"edits\":[{\"old_text\":\"x\",\"new_text\":\"y\"}]}"));
    REQUIRE(dir["error"] == "Path is a directory, not a file: subdir");
    REQUIRE(!dir.contains("code"));
}

// ---- 2.5 ⑨: a successful edit itself records the new version ----
TEST_CASE("guard: a successful edit re-observes the file it just wrote", "[guard]") {
    TempDir tmp;
    tmp.write("e.txt", "aaa\n");
    WorkspaceGuard ws(tmp.path());

    tools::read_file("{\"path\":\"e.txt\"}");
    // Unequal length, so the size changes too and the version cannot "collide".
    REQUIRE(parse_result(tools::edit_file(
        "{\"path\":\"e.txt\",\"edits\":[{\"old_text\":\"aaa\",\"new_text\":\"bbbb\"}]}"))["ok"] == true);

    auto second = parse_result(tools::edit_file(
        "{\"path\":\"e.txt\",\"edits\":[{\"old_text\":\"bbbb\",\"new_text\":\"ccc\"}]}"));
    REQUIRE(second["ok"] == true);
    REQUIRE(read_all(tmp.path() + "/e.txt") == "ccc\n");
}

// ---- 2.5 ⑩: an offset-past-the-end read still counts ----
TEST_CASE("guard: a read past the end still counts as observing", "[guard]") {
    TempDir tmp;
    tmp.write("o.txt", "line\n");
    WorkspaceGuard ws(tmp.path());

    auto read = parse_result(tools::read_file("{\"path\":\"o.txt\",\"offset\":50,\"limit\":10}"));
    REQUIRE(read["ok"] == true);
    REQUIRE(read.contains("notice"));

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"o.txt\",\"edits\":[{\"old_text\":\"line\",\"new_text\":\"LINE\"}]}"));
    REQUIRE(j["ok"] == true);
}

// ============================================================================
// hunks in the edit_file result (harden-edit-tool-and-diff-card 3.1/3.2)
// ============================================================================

// ---- 3.2 ①: line number and the exact bytes that left the file ----
TEST_CASE("hunks: a single replacement reports its line and exact bytes", "[hunks]") {
    TempDir tmp;
    tmp.write("h1.txt", "line 1\nline 2\nline 3\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h1.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h1.txt\",\"edits\":[{\"old_text\":\"line 3\",\"new_text\":\"LINE 3\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["hunks"].size() == 1);
    REQUIRE(j["hunks"][0]["start_line"] == 3);
    REQUIRE(j["hunks"][0]["old_text"] == "line 3");
    REQUIRE(j["hunks"][0]["new_text"] == "LINE 3");
    REQUIRE(read_all(tmp.path() + "/h1.txt") == "line 1\nline 2\nLINE 3\n");
}

// ---- 3.2 ②: one element per applied hit, in file order ----
TEST_CASE("hunks: replace_all reports one element per hit in file order", "[hunks]") {
    TempDir tmp;
    // foo on lines 2, 7 and 9
    tmp.write("h2.txt", "x\nfoo\na\nb\nc\nd\nfoo\ne\nfoo\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h2.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h2.txt\",\"edits\":[{\"old_text\":\"foo\",\"new_text\":\"BAR\",\"replace_all\":true}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 3);
    REQUIRE(j["hunks"].size() == 3);
    REQUIRE(j["hunks"][0]["start_line"] == 2);
    REQUIRE(j["hunks"][1]["start_line"] == 7);
    REQUIRE(j["hunks"][2]["start_line"] == 9);
}

// ---- 3.2 ③: a normalized hit reports the bytes the disk had, not the caller's ----
TEST_CASE("hunks: a normalized hit reports the file's own bytes", "[hunks]") {
    TempDir tmp;
    // Disk holds four spaces; the caller sends a tab. Normalization maps the tab
    // to the detected indent width, so the hit is real but old_text must still be
    // what actually left the file.
    tmp.write("h3.txt", "first\n    indented line\nlast\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h3.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h3.txt\",\"edits\":[{\"old_text\":\"\\tindented line\",\"new_text\":\"\\treplaced\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["matched_with"] == "whitespace normalization");
    REQUIRE(j["hunks"].size() == 1);
    const std::string replaced = j["hunks"][0]["old_text"].get<std::string>();
    REQUIRE(replaced == "    indented line");          // disk bytes: spaces
    REQUIRE(replaced.find('\t') == std::string::npos);  // not the caller's tab
}

TEST_CASE("hunks: an exact tab match keeps the tab", "[hunks]") {
    TempDir tmp;
    tmp.write("h3b.txt", "a\tb\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h3b.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h3b.txt\",\"edits\":[{\"old_text\":\"a\\tb\",\"new_text\":\"a\\tB\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["hunks"][0]["old_text"] == "a\tb");
}

// ---- 3.2 ④: a multi-line replacement reports its starting line ----
TEST_CASE("hunks: a multi-line replacement reports its starting line", "[hunks]") {
    TempDir tmp;
    tmp.write("h4.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\nAAA\nBBB\nCCC\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h4.txt\"}");

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h4.txt\",\"edits\":[{\"old_text\":\"AAA\\nBBB\\nCCC\",\"new_text\":\"ZZZ\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["hunks"].size() == 1);
    REQUIRE(j["hunks"][0]["start_line"] == 10);
    REQUIRE(j["hunks"][0]["old_text"] == "AAA\nBBB\nCCC");
}

// ---- 3.2 ⑤: every failure path carries no hunks ----
TEST_CASE("hunks: failures never carry a hunks array", "[hunks]") {
    TempDir tmp;
    tmp.write("h5.txt", "dup\ndup\n");
    WorkspaceGuard ws(tmp.path());
    tools::read_file("{\"path\":\"h5.txt\"}");

    auto ambiguous = parse_result(tools::edit_file(
        "{\"path\":\"h5.txt\",\"edits\":[{\"old_text\":\"dup\",\"new_text\":\"x\"}]}"));
    REQUIRE(ambiguous["ok"] == false);
    REQUIRE(!ambiguous.contains("hunks"));

    auto empty_old = parse_result(tools::edit_file(
        "{\"path\":\"h5.txt\",\"edits\":[{\"old_text\":\"\",\"new_text\":\"x\"}]}"));
    REQUIRE(empty_old["ok"] == false);
    REQUIRE(!empty_old.contains("hunks"));

    auto not_found = parse_result(tools::edit_file(
        "{\"path\":\"h5.txt\",\"edits\":[{\"old_text\":\"absent\",\"new_text\":\"x\"}]}"));
    REQUIRE(not_found["ok"] == false);
    REQUIRE(!not_found.contains("hunks"));
}

// ---- 3.2 ⑥: oversized hunks are omitted, and the omission is stated ----
TEST_CASE("hunks: an oversized diff is omitted with a stated reason", "[hunks]") {
    TempDir tmp;
    const std::string big_old(600 * 1024, 'A');
    const std::string big_new(600 * 1024, 'B');
    tmp.write("h6.txt", big_old + "\n");
    WorkspaceGuard ws(tmp.path());
    REQUIRE(parse_result(tools::read_file("{\"path\":\"h6.txt\"}"))["ok"] == true);

    auto j = parse_result(tools::edit_file(
        "{\"path\":\"h6.txt\",\"edits\":[{\"old_text\":\"" + big_old + "\",\"new_text\":\"" + big_new + "\"}]}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["replacements"] == 1);
    REQUIRE(!j.contains("hunks"));
    REQUIRE(j["hunks_omitted"] == "too large");
    REQUIRE(read_all(tmp.path() + "/h6.txt") == big_new + "\n");
}

TEST_CASE("hunks: many adjacent normalized replacements keep all edits when preview fills", "[edit_file][hunks][normalized]") {
    TempDir tmp;
    std::string original;
    for (int i = 0; i < 25000; ++i) original += "a  \r\n";
    tmp.write("many.txt", original);
    WorkspaceGuard ws(tmp.path());
    REQUIRE(parse_result(tools::read_file("many.txt"))["ok"] == true);
    const auto result = parse_result(tools::edit_file(
        R"({"path":"many.txt","edits":[{"old_text":"a\n","new_text":"z","replace_all":true}]})"));
    REQUIRE(result["ok"] == true);
    REQUIRE(result["matched_with"] == "whitespace normalization");
    REQUIRE(result["replacements"] == 25000);
    REQUIRE(result["hunks_omitted"] == "too large");
    REQUIRE(!result.contains("hunks"));
    REQUIRE(test_read_file(tmp.path() + "/many.txt") == std::string(25000, 'z'));
}

// ============================================================================
// read_file 的截断标记：只要没读到末尾就要标（9.1）
// ============================================================================

TEST_CASE("read_file: a caller-supplied limit still reports truncation", "[read_file][truncation]") {
    TempDir tmp;
    std::string content;
    for (int i = 1; i <= 8000; ++i) {
        content += "line " + std::to_string(i) + "\n";
    }
    tmp.write("long.txt", content);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_file("{\"path\":\"long.txt\",\"limit\":5000}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["truncated"] == true);
    const std::string notice = j["notice"].get<std::string>();
    REQUIRE(notice.find("\"offset\": 5001") != std::string::npos);

    // 读到末尾那一次不应再报截断
    auto tail = parse_result(
        tools::read_file("{\"path\":\"long.txt\",\"offset\":5001,\"limit\":5000}"));
    REQUIRE(tail["ok"] == true);
    REQUIRE(!tail.contains("truncated"));
}

// ============================================================================
// read_image（tasks.md 4.1）
//
// 七条：成功、文件不存在、路径是目录、越界、超字节、超单边、扩展名撒谎。
// 夹具来自 sidecar/test/fixtures/images（4×3 的真图，见 tasks.md 3.1）。
// ============================================================================

namespace {

std::string image_fixture_bytes(const char* name) {
    std::ifstream f(std::string(IMAGE_FIXTURE_DIR) + "/" + name, std::ios::binary);
    if (!f) return std::string();
    return std::string(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
}

}  // namespace

TEST_CASE("read_image: success describes the image", "[image]") {
    TempDir tmp;
    std::string png = image_fixture_bytes("tiny.png");
    REQUIRE(png.size() > 0);
    tmp.write("pic.png", png);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"pic.png\"}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["image"]["media_type"] == "image/png");
    REQUIRE(j["image"]["width"] == 4);
    REQUIRE(j["image"]["height"] == 3);
    REQUIRE(j["image"]["bytes"] == static_cast<int>(png.size()));
    // 路径必须是**解析后的绝对路径**，不是模型给的那串 `pic.png`：调用侧要用它读文件
    // （卡片缩略图、下一轮请求里的 image 块），相对路径在界面进程里打不开。
    // 这条比原来严：不只比对字符串，还要求这个路径真的能读回文件。
    const std::string returned = j["image"]["path"];
    REQUIRE(returned != "pic.png");
    REQUIRE(returned.find("pic.png") != std::string::npos);
    {
      std::ifstream probe(returned, std::ios::binary);
      REQUIRE(probe.good());
    }
    std::string content = j["content"];
    REQUIRE(content.find("<path>" + returned + "</path>") != std::string::npos);
    REQUIRE(content.find("<type>image</type>") != std::string::npos);
    REQUIRE(content.find("image/png image, 4x3 px,") != std::string::npos);
}

TEST_CASE("read_image: file not found", "[image]") {
    TempDir tmp;
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"nope.png\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "File not found: nope.png");
}

TEST_CASE("read_image: path is a directory", "[image]") {
    TempDir tmp;
    tmp.mkdir("folder.png");
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"folder.png\"}"));
    REQUIRE(j["ok"] == false);
    REQUIRE(j["error"] == "Path is a directory, not a file: folder.png");
}

TEST_CASE("read_image: path outside workspace", "[image]") {
    TempDir tmp;
    tmp.mkdir("sub");
    WorkspaceGuard ws(tmp.path() + "/sub");

    tmp.write("outside.png", image_fixture_bytes("tiny.png"));
    auto j = parse_result(tools::read_image("{\"path\":\"../outside.png\"}"));
    REQUIRE(j["ok"] == true);
    REQUIRE(j["image"]["width"] == 4);
}

TEST_CASE("read_image: oversized file is rejected before reading it", "[image]") {
    TempDir tmp;
    // 33554432 字节是官方单张上限（Docs/DeepSeekAPIDoc.md §6.4.3），这里多出 1 字节。
    std::string big(33554432 + 1, '\0');
    tmp.write("big.png", big);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"big.png\"}"));
    REQUIRE(j["ok"] == false);
    std::string err = j["error"];
    REQUIRE(err.find("Image too large: big.png") == 0);
    REQUIRE(err.find("33554432") != std::string::npos);
}

TEST_CASE("read_image: oversized dimension is rejected", "[image]") {
    TempDir tmp;
    // 夹具是一张真的 9000×100 PNG（3799 字节）：单边超过官方 8192 像素上限。
    std::string wide = image_fixture_bytes("wide.png");
    REQUIRE(wide.size() > 0);
    tmp.write("wide.png", wide);
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"wide.png\"}"));
    REQUIRE(j["ok"] == false);
    std::string err = j["error"];
    REQUIRE(err.find("Image dimension too large: wide.png") == 0);
    REQUIRE(err.find("9000x100") != std::string::npos);
    REQUIRE(err.find("8192") != std::string::npos);
}

TEST_CASE("read_image: extension that lies about the bytes is rejected", "[image]") {
    TempDir tmp;
    std::string jpeg = image_fixture_bytes("tiny.jpg");
    REQUIRE(jpeg.size() > 0);
    tmp.write("lying.png", jpeg);   // 真实字节是 JPEG
    WorkspaceGuard ws(tmp.path());

    auto j = parse_result(tools::read_image("{\"path\":\"lying.png\"}"));
    REQUIRE(j["ok"] == false);
    std::string err = j["error"];
    REQUIRE(err.find("Image type mismatch: lying.png") == 0);
    REQUIRE(err.find("image/png") != std::string::npos);
    REQUIRE(err.find("image/jpeg") != std::string::npos);
}
