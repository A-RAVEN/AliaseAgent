#pragma once

#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <optional>
#include <string>
#ifdef _WIN32
#include <windows.h>
#endif

namespace runtime_paths {
namespace fs = std::filesystem;

inline std::FILE* open_file(const std::string& path, const char* mode) {
#ifdef _WIN32
    const std::wstring wide_mode(mode, mode + std::char_traits<char>::length(mode));
    return _wfopen(fs::u8path(path).c_str(), wide_mode.c_str());
#else
    return std::fopen(path.c_str(), mode);
#endif
}

inline void remove_file(const std::string& path) {
    std::error_code ec;
    fs::remove(fs::u8path(path), ec);
}

// Read the process environment, including changes made by the embedding VM.
inline fs::path environment_path(const char* name) {
#ifdef _WIN32
    std::wstring key(name, name + std::char_traits<char>::length(name));
    DWORD size = GetEnvironmentVariableW(key.c_str(), nullptr, 0);
    if (!size) return {};
    std::wstring value(size, L'\0');
    DWORD written = GetEnvironmentVariableW(key.c_str(), value.data(), size);
    if (!written || written >= size) return {};
    value.resize(written);
    return value;
#else
    const char* value = std::getenv(name);
    return value ? fs::path(value) : fs::path();
#endif
}

inline fs::path data_root() {
    auto root = environment_path("ALIASAGENT_DATA_ROOT");
    if (!root.empty()) return root;
#ifdef _WIN32
    auto home = environment_path("USERPROFILE");
#else
    auto home = environment_path("HOME");
#endif
    return home / ".aliasagent";
}

// An engaged empty string means a declared release resource is missing.
// Only source mode may continue through the development search paths.
inline std::optional<std::string> release_file(const char* relative) {
    auto root = environment_path("ALIASAGENT_PROGRAM_ROOT");
    if (root.empty()) return std::nullopt;
    auto file = root / relative;
    std::error_code ec;
    return fs::is_regular_file(file, ec) ? file.u8string() : std::string();
}
}  // namespace runtime_paths
