#ifndef TEMP_DIR_H
#define TEMP_DIR_H

#include "tools.h"
#include <string>
#include <fstream>
#include <sstream>
#include <filesystem>
#include <system_error>
#include <cstdlib>
#include <cstdio>

#ifdef _WIN32
#include <windows.h>
#include <direct.h>
#define mkdir_impl(p) _mkdir(p)
#define rmdir_impl(p)  _rmdir(p)
#define unlink_impl(p) _unlink(p)
#else
#include <sys/stat.h>
#include <dirent.h>
#include <unistd.h>
#define mkdir_impl(p) mkdir(p, 0755)
#define rmdir_impl(p)  rmdir(p)
#define unlink_impl(p) unlink(p)
#endif

// ---------------------------------------------------------------------------
// UTF-8 <-> native path helpers (test side)
//
// The tools all take UTF-8 paths. `std::ifstream` / `std::ofstream`'s narrow
// overload decodes through the ANSI code page on Windows, and the `_A` Win32
// APIs do the same, so test fixtures that create or inspect Chinese names must
// widen explicitly. Keeping these helpers in the header puts the fixture on
// the same encoding contract as the production path code.
// ---------------------------------------------------------------------------

#ifdef _WIN32
inline std::wstring test_utf8_to_wide(const std::string& s) {
    if (s.empty()) return std::wstring();
    const int need = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.c_str(),
                                         static_cast<int>(s.size()), nullptr, 0);
    if (need <= 0) return std::wstring();
    std::wstring wide(static_cast<size_t>(need), L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.c_str(),
                        static_cast<int>(s.size()), &wide[0], need);
    return wide;
}

inline std::string test_wide_to_utf8(const std::wstring& s) {
    if (s.empty()) return std::string();
    const int need = WideCharToMultiByte(CP_UTF8, 0, s.c_str(),
                                         static_cast<int>(s.size()), nullptr, 0,
                                         nullptr, nullptr);
    if (need <= 0) return std::string();
    std::string out(static_cast<size_t>(need), '\0');
    WideCharToMultiByte(CP_UTF8, 0, s.c_str(), static_cast<int>(s.size()), &out[0],
                        need, nullptr, nullptr);
    return out;
}

inline std::filesystem::path test_path_utf8(const std::string& s) {
    return std::filesystem::path(test_utf8_to_wide(s));
}
#else
inline std::filesystem::path test_path_utf8(const std::string& s) {
    return std::filesystem::path(s);
}
#endif

/// True when the UTF-8 path names something on disk (Unicode-safe).
inline bool test_path_exists(const std::string& path) {
    std::error_code ec;
    return std::filesystem::exists(test_path_utf8(path), ec);
}

/// Whole-file read through the same Unicode-safe path conversion.
inline std::string test_read_file(const std::string& path) {
    std::ifstream f(test_path_utf8(path), std::ios::binary);
    if (!f) return std::string();
    std::ostringstream ss;
    ss << f.rdbuf();
    return ss.str();
}

// ---------------------------------------------------------------------------
// TempDir — RAII temporary directory
// Creates a unique directory under the system temp path.
// The directory and all its contents are removed on destruction.
// ---------------------------------------------------------------------------

class TempDir {
public:
    TempDir() {
#ifdef _WIN32
        wchar_t tmp_path[MAX_PATH] = {0};
        const DWORD n = GetTempPathW(MAX_PATH, tmp_path);
        wchar_t dir_path[MAX_PATH] = {0};
        if (n > 0 && n < MAX_PATH &&
            GetTempFileNameW(tmp_path, L"st_", 0, dir_path) != 0) {
            // GetTempFileNameW creates a FILE — delete it and use the name as a dir
            DeleteFileW(dir_path);
            if (CreateDirectoryW(dir_path, nullptr)) {
                path_ = test_wide_to_utf8(dir_path);
            }
        }
#else
        char tmp[] = "/tmp/sidecar_test_XXXXXX";
        char* p = mkdtemp(tmp);
        if (p) path_ = p;
#endif
        // Normalize backslashes
        for (auto& c : path_) if (c == '\\') c = '/';
    }

    ~TempDir() {
        if (path_.empty()) return;
        remove_all(path_);
    }

    const std::string& path() const { return path_; }

    /// Write content to a file relative to the temp directory.
    /// Creates parent directories as needed.
    void write(const std::string& rel_path, const std::string& content) {
        std::string full = path_ + "/" + rel_path;

        // Create parent directories
        size_t last_slash = full.rfind('/');
        if (last_slash != std::string::npos) {
            std::string parent = full.substr(0, last_slash);
            mkdirs(parent);
        }

        std::ofstream f(test_path_utf8(full), std::ios::binary);
        f.write(content.data(), static_cast<std::streamsize>(content.size()));
        f.close();
    }

    /// Create a subdirectory relative to the temp directory.
    void mkdir(const std::string& rel_path) {
        std::string full = path_ + "/" + rel_path;
        mkdirs(full);
    }

private:
    std::string path_;

    static void mkdirs(const std::string& path) {
        std::error_code ec;
        std::filesystem::create_directories(test_path_utf8(path), ec);
    }

    static void remove_all(const std::string& dir_path) {
        if (dir_path.empty()) return;
        std::error_code ec;
        std::filesystem::remove_all(test_path_utf8(dir_path), ec);
    }
};

// ---------------------------------------------------------------------------
// WorkspaceGuard — RAII set_workspace cleanup
//
// Calls tools::set_workspace(path) on construction and
// tools::set_workspace("") on destruction.
// Guarantees that g_workspace is reset even if Catch2 REQUIRE assertions
// throw (Catch2 catches exceptions between tests).
// ---------------------------------------------------------------------------

class WorkspaceGuard {
public:
    explicit WorkspaceGuard(const std::string& path) {
        tools::set_workspace(path);
        // Start every case with an empty observation table: a read in an earlier
        // case must not authorize an edit in this one.
        tools::reset_observation_state_for_tests();
    }
    ~WorkspaceGuard() {
        tools::set_workspace("");
    }
};

#endif // TEMP_DIR_H
