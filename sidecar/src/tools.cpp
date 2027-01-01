#include "runtime_paths.h"
#include "tools.h"
#include "context.h"
#include "logger.h"
#include "subprocess.h"
#include "spill.h"
#include "image_probe.h"
#include "clipboard_image.h"

#include <string>
#include <string_view>
#include <vector>
#include <map>
#include <atomic>
#include <mutex>
#include <thread>
#include <optional>
#include <functional>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <algorithm>
#include <chrono>
#include <cstring>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <cerrno>
#include <nlohmann/json.hpp>

#ifdef _WIN32
#include <windows.h>
#include <direct.h>
#include <io.h>
#else
#include <limits.h>
#include <stdlib.h>
#include <unistd.h>
#include <dirent.h>
#include <sys/stat.h>
#endif

using json = nlohmann::json;

namespace tools {

// ---------------------------------------------------------------------------
// Internal state
//
// 工作区根与文件版本表都搬进了 Context（change add-context-handles）：这里不再有
// 进程级变量，所有读写都走 `Context::current()`（由 context_api 在调用前显式
// 绑定）。也正因为如此，本文件里跨函数传递工作区一律取**副本**，不保存引用。
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Path utilities
// ---------------------------------------------------------------------------

#ifdef _WIN32

/// UTF-8 → UTF-16. Every path reaching this file comes from JSON / FFI and is
/// UTF-8; decoding with CP_ACP (the old A-suffixed API behaviour) mangles
/// Chinese names, so all Win32 calls below go through this conversion.
static std::wstring utf8_to_wide(const std::string& s) {
  if (s.empty()) return std::wstring();
  const int need = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.c_str(),
                                       static_cast<int>(s.size()), nullptr, 0);
  if (need <= 0) return std::wstring();
  std::wstring wide(static_cast<size_t>(need), L'\0');
  if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.c_str(),
                          static_cast<int>(s.size()), &wide[0], need) <= 0) {
    return std::wstring();
  }
  return wide;
}

/// UTF-16 → UTF-8: Win32 wide results (directory entries, canonical paths)
/// must cross back to the JSON/FFI boundary as UTF-8.
static std::string wide_to_utf8(const std::wstring& s) {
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

/// Native path for a UTF-8 string. `std::ifstream` / `std::ofstream`'s narrow
/// overload decodes through CP_ACP on Windows, so file streams must be opened
/// with the wide path produced here.
static std::filesystem::path native_path(const std::string& utf8) {
  return std::filesystem::path(utf8_to_wide(utf8));
}

static std::string canonical(const std::string& path) {
  const std::wstring wide = utf8_to_wide(path);
  if (wide.empty()) return "";
  DWORD len = GetFullPathNameW(wide.c_str(), 0, nullptr, nullptr);
  if (len == 0) return "";
  std::wstring buf(static_cast<size_t>(len), L'\0');
  len = GetFullPathNameW(wide.c_str(), len, &buf[0], nullptr);
  if (len == 0 || len >= buf.size()) return "";
  buf.resize(len);
  std::string result = wide_to_utf8(buf);
  if (result.empty()) return "";
  // Normalize backslashes to forward slashes for consistency
  for (auto& c : result) if (c == '\\') c = '/';
  // Remove trailing slash
  while (result.size() > 1 && result.back() == '/' &&
         !(result.size() == 3 && result[1] == ':')) result.pop_back();
  return result;
}

static bool path_exists(const std::string& path) {
  const std::wstring wide = utf8_to_wide(path);
  if (wide.empty()) return false;
  return GetFileAttributesW(wide.c_str()) != INVALID_FILE_ATTRIBUTES;
}

static bool is_dir(const std::string& path) {
  const std::wstring wide = utf8_to_wide(path);
  if (wide.empty()) return false;
  const DWORD attr = GetFileAttributesW(wide.c_str());
  return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY);
}

/// Create one directory level. `_mkdir` takes an ANSI path; `_wmkdir` takes the
/// UTF-16 name, which is the only representation that survives a Chinese name.
static void make_one_dir(const std::string& path) {
  const std::wstring wide = utf8_to_wide(path);
  if (!wide.empty()) _wmkdir(wide.c_str());
}

#else

static std::filesystem::path native_path(const std::string& utf8) {
  return std::filesystem::path(utf8);
}

static std::string canonical(const std::string& path) {
  char buf[PATH_MAX];
  if (!realpath(path.c_str(), buf)) return "";
  std::string result(buf);
  while (result.size() > 1 && result.back() == '/') result.pop_back();
  return result;
}

static bool path_exists(const std::string& path) {
  struct stat st;
  return stat(path.c_str(), &st) == 0;
}

static bool is_dir(const std::string& path) {
  struct stat st;
  return stat(path.c_str(), &st) == 0 && S_ISDIR(st.st_mode);
}

static void make_one_dir(const std::string& path) { mkdir(path.c_str(), 0755); }

#endif

// ---------------------------------------------------------------------------
// Workspace
// ---------------------------------------------------------------------------

std::string set_workspace(const std::string& path) {
  LOG_TRACE("tools::set_workspace entry: " + path);
  context::Context& ctx = context::Context::current();
  if (path.empty()) {
    ctx.set_workspace_value("");
    return "Workspace path is empty";
  }
  std::string canon = canonical(path);
  if (canon.empty()) {
    ctx.set_workspace_value("");
    return "Invalid workspace path: " + path;
  }
  if (!is_dir(canon)) {
    ctx.set_workspace_value("");
    return "Workspace is not a directory: " + path;
  }
  ctx.set_workspace_value(canon);
  LOG_INFO("Workspace set to: " + canon);
  return ""; // success
}

std::string workspace() {
  // 按值返回：调用方拿不到锁内的引用，临界区外也不会读到被别的线程改写的字符串。
  return context::Context::current().workspace();
}

// ---------------------------------------------------------------------------
// Path resolution & sandboxing
// ---------------------------------------------------------------------------

std::string resolve(const std::string& path) {
  if (path.empty()) return "";
  std::string resolved;
  if (
#ifdef _WIN32
      path.size() >= 2 && path[1] == ':'
#else
      !path.empty() && path[0] == '/'
#endif
  ) {
    // Absolute path
    resolved = canonical(path);
  } else {
    // Relative to workspace
    const std::string ws = workspace();
    if (ws.empty()) return "";
    resolved = canonical(ws + "/" + path);
  }
  return resolved;
}

static std::string normalize_boundary_path(std::string p) {
  for (char& c : p) {
    if (c == '\\') c = '/';
  }
  while (p.size() > 1 && p.back() == '/') {
#ifdef _WIN32
    if (p.size() == 3 && p[1] == ':') break;  // preserve drive root "E:/"
#endif
    p.pop_back();
  }
  return p;
}

bool is_within_workspace(const std::string& resolved) {
  const std::string raw_ws = workspace();
  if (raw_ws.empty()) return true; // no workspace set = allow all
  if (resolved.empty()) return false;

  const std::string ws = normalize_boundary_path(raw_ws);
  const std::string target = normalize_boundary_path(resolved);
  if (ws.empty() || target.empty()) return false;

  // Workspace boundary: target path must start with workspace path
  // followed by either end-of-string or a path separator.
  // On Windows, NTFS paths are case-insensitive; drive roots (e.g. "E:/")
  // already end with '/', so any path starting with "E:/" is within it.
  if (target.size() < ws.size()) return false;
#ifdef _WIN32
  for (size_t i = 0; i < ws.size(); ++i) {
    if (std::tolower(static_cast<unsigned char>(target[i])) !=
        std::tolower(static_cast<unsigned char>(ws[i]))) {
      return false;
    }
  }
#else
  if (target.compare(0, ws.size(), ws) != 0) return false;
#endif
  if (target.size() == ws.size()) return true;
  if (!ws.empty() && ws.back() == '/') return true;
  return target[ws.size()] == '/';
}

// ---------------------------------------------------------------------------
// JSON helpers (lightweight string-level escape — nlohmann used for parsing/construction)
// ---------------------------------------------------------------------------

std::string json_escape(const std::string& s) {
  std::string out;
  out.reserve(s.size() + 16);
  for (char c : s) {
    switch (c) {
      case '"':  out += "\\\""; break;
      case '\\': out += "\\\\"; break;
      case '\n': out += "\\n";  break;
      case '\r': out += "\\r";  break;
      case '\t': out += "\\t";  break;
      default:
        if (static_cast<unsigned char>(c) < 0x20) {
          // Escape control characters as \u00XX (RFC 7159)
          char buf[8];
          snprintf(buf, sizeof(buf), "\\u%04x", static_cast<unsigned char>(c));
          out += buf;
        } else {
          out += c;
        }
    }
  }
  return out;
}

static std::string safe_dump(const json& j) {
  return j.dump(-1, ' ', false, json::error_handler_t::replace);
}

static std::string ok_result(const std::string& content) {
  return safe_dump(json{{"ok", true}, {"content", content}});
}

static std::string error_result(const std::string& msg) {
  return safe_dump(json{{"ok", false}, {"error", msg}});
}

static bool read_optional_string(const json& req, const char* key,
                                 const std::string& fallback, std::string& out,
                                 std::string& err) {
  if (!req.contains(key) || req[key].is_null()) {
    out = fallback;
    return true;
  }
  if (!req[key].is_string()) {
    err = std::string(key) + " must be a string";
    return false;
  }
  out = req[key].get<std::string>();
  return true;
}

// ---------------------------------------------------------------------------
// Binary detection
// ---------------------------------------------------------------------------

static bool is_binary(const std::string& path) {
  std::ifstream f(native_path(path), std::ios::binary);
  if (!f) return false;
  char buf[8192];
  f.read(buf, sizeof(buf));
  auto n = f.gcount();
  if (n == 0) return false;
  // Check for null bytes — strong binary indicator
  for (std::streamsize i = 0; i < n; ++i) {
    if (buf[i] == '\0') return true;
  }
  // Check for high proportion of non-printable characters (excluding whitespace)
  int non_printable = 0;
  for (std::streamsize i = 0; i < n; ++i) {
    unsigned char c = static_cast<unsigned char>(buf[i]);
    if (c < 0x20 && c != '\n' && c != '\r' && c != '\t') non_printable++;
  }
  return non_printable > n * 0.30;
}

// ---------------------------------------------------------------------------
// Resolve physical Windows names (including junctions and 8.3 names), keeping
// missing leaf components so write_file can still create a file and parents.
static std::string physical_file_path(std::filesystem::path path) {
#ifdef _WIN32
  path = path.lexically_normal();
  std::vector<std::filesystem::path> missing;
  while (!path.empty()) {
    const HANDLE handle = CreateFileW(path.c_str(), FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
        OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, nullptr);
    if (handle != INVALID_HANDLE_VALUE) {
      constexpr DWORD flags = FILE_NAME_NORMALIZED | VOLUME_NAME_DOS;
      const DWORD length = GetFinalPathNameByHandleW(handle, nullptr, 0, flags);
      std::wstring name(length, L'\0');
      const DWORD used = length ? GetFinalPathNameByHandleW(handle, name.data(), length, flags) : 0;
      CloseHandle(handle);
      if (!used || used >= length) return {};
      name.resize(used);
      if (name.compare(0, 8, L"\\\\?\\UNC\\") == 0) name.replace(0, 8, L"\\\\");
      else if (name.compare(0, 4, L"\\\\?\\") == 0) name.erase(0, 4);
      auto result = std::filesystem::path(name);
      for (auto it = missing.rbegin(); it != missing.rend(); ++it) result /= *it;
      return result.generic_u8string();
    }
    const DWORD error = GetLastError();
    if (error != ERROR_FILE_NOT_FOUND && error != ERROR_PATH_NOT_FOUND) return {};
    // A dangling reparse point is not a safely missing leaf.
    const DWORD attributes = GetFileAttributesW(path.c_str());
    if (attributes != INVALID_FILE_ATTRIBUTES) return {};
    const auto parent = path.parent_path();
    if (parent == path || path.filename().empty()) return {};
    missing.push_back(path.filename());
    path = parent;
  }
  return {};
#else
  std::error_code error;
  const auto resolved = std::filesystem::weakly_canonical(path, error);
  return error ? std::string() : resolved.generic_u8string();
#endif
}

static bool within_physical_workspace(const std::string& root, const std::string& path) {
  if (path.size() < root.size()) return false;
#ifdef _WIN32
  const auto base = utf8_to_wide(root);
  const auto target = utf8_to_wide(path);
  if (base.empty() || target.size() < base.size()) return false;
  const auto compared = static_cast<int>(base.size());
  if (CompareStringOrdinal(base.c_str(), compared, target.c_str(), compared, TRUE) != CSTR_EQUAL ||
      (target.size() != base.size() && base.back() != L'/' && target[base.size()] != L'/')) return false;
  // Windows also permits case-sensitive directories. Similar spelling alone
  // cannot establish that the file's ancestor is the granted directory.
  std::error_code error;
  return std::filesystem::equivalent(std::filesystem::path(base),
      std::filesystem::path(target.substr(0, base.size())), error);
#else
  return path.compare(0, root.size(), root) == 0 &&
      (path.size() == root.size() || root.back() == '/' || path[root.size()] == '/');
#endif
}

static std::string check_file_path(const std::string& path, std::string& resolved) {
  const auto root = workspace();
  auto target = native_path(path);
  if (!target.is_absolute()) {
    if (root.empty()) return "No workspace set";
    // Reject drive-relative or rooted-but-not-absolute Windows paths.
    if (target.has_root_name() || target.has_root_directory()) return "Cannot resolve path: " + path;
    target = native_path(root) / target;
  }
  if (path.find('\0') != std::string::npos) return "Invalid local path";
#ifdef _WIN32
  // Only local drive paths. Never pass a device, UNC name or alternate stream to Win32.
  const auto local = [](const std::filesystem::path& p) {
    const auto drive = p.root_name().native();
    return drive.size() == 2 && drive[1] == L':' &&
           p.relative_path().native().find(L':') == std::wstring::npos &&
           GetDriveTypeW(p.root_path().c_str()) != DRIVE_REMOTE;
  };
  if (!local(target)) return "Invalid local path";
#endif
  resolved = physical_file_path(target);
  if (resolved.empty()) return "Cannot resolve path: " + path;
#ifdef _WIN32
  if (!local(native_path(resolved))) return "Invalid local path";
#endif
  return {};
}

static std::string search_directory(const std::string& requested, std::string& root) {
  if (requested.empty()) return "root must be a non-empty directory path";
  auto error = check_file_path(requested, root);
  if (!error.empty()) return error;
  if (!is_dir(root)) return "Not a directory: " + requested;
  return {};
}

// ---------------------------------------------------------------------------
// Observation table — which files this process has seen, and at which version
//
// A key is the canonical absolute path, so `a/../a.txt` and `a.txt` share one
// entry. The value is the file's last-write time plus its size; both come from
// one metadata call, no handle needed. Only successful reads/writes of a file
// count — listing a directory or grepping its contents does not observe them.
// ---------------------------------------------------------------------------

// 版本记录按上下文各存一份（Context::observed_version / record_observation）。
// 这里只保留「怎么读版本」这条无状态逻辑。
using FileVersion = context::FileVersion;

static bool stat_version(const std::string& path, FileVersion& out) {
#ifdef _WIN32
  const std::wstring wide = utf8_to_wide(path);
  if (wide.empty()) return false;
  HANDLE file = CreateFileW(wide.c_str(), FILE_READ_ATTRIBUTES,
      FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
      OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, nullptr);
  if (file == INVALID_HANDLE_VALUE) return false;
  BY_HANDLE_FILE_INFORMATION data;
  FILE_BASIC_INFO basic;
  const bool ok = GetFileInformationByHandle(file, &data) &&
      GetFileInformationByHandleEx(file, FileBasicInfo, &basic, sizeof(basic));
  CloseHandle(file);
  if (!ok) return false;
  ULARGE_INTEGER ft;
  ft.LowPart = data.ftLastWriteTime.dwLowDateTime;
  ft.HighPart = data.ftLastWriteTime.dwHighDateTime;
  ULARGE_INTEGER sz;
  sz.LowPart = data.nFileSizeLow;
  sz.HighPart = data.nFileSizeHigh;
  out.mtime_ticks = static_cast<long long>(ft.QuadPart);
  out.size = static_cast<long long>(sz.QuadPart);
  out.change_ticks = basic.ChangeTime.QuadPart;
  out.device = data.dwVolumeSerialNumber;
  out.file_id = (static_cast<std::uint64_t>(data.nFileIndexHigh) << 32) | data.nFileIndexLow;
  return true;
#else
  struct stat st;
  if (stat(path.c_str(), &st) != 0) return false;
  out.mtime_ticks = static_cast<long long>(st.st_mtim.tv_sec) * 1000000000LL +
                    static_cast<long long>(st.st_mtim.tv_nsec);
  out.size = static_cast<long long>(st.st_size);
  out.change_ticks = static_cast<long long>(st.st_ctim.tv_sec) * 1000000000LL + st.st_ctim.tv_nsec;
  out.device = st.st_dev;
  out.file_id = st.st_ino;
  return true;
#endif
}

/// Record that this process has seen `resolved` in its current version.
static void record_observation(const std::string& resolved,
    const std::optional<FileVersion>& expected = {}) {
  FileVersion version;
  if (stat_version(resolved, version) && (!expected || version.unchanged_since(*expected))) {
    context::Context::current().record_observation(resolved, version);
  }
}

/// Drop every observation (tests only: keeps one case from authorizing another).
/// 按上下文重置：只清当前上下文那一份。
void reset_observation_state_for_tests() {
  context::Context::current().reset_observations();
}

// ---------------------------------------------------------------------------
// read_file: count all lines, retaining only the requested page.
// ---------------------------------------------------------------------------

std::string read_file(const std::string& request_json) {
  LOG_TRACE("tools::read_file entry");

  // Parse request JSON
  std::string path;
  std::uint64_t offset = 1;
  std::uint64_t column = 1;
  std::uint64_t limit = 2000;

  try {
    // Support both plain path string and JSON object for backward compat
    if (!request_json.empty() && request_json[0] == '{') {
      auto req = json::parse(request_json);
      if (!req.is_object()) return error_result("Invalid request JSON: expected object");
      std::string ferr;
      if (!read_optional_string(req, "path", "", path, ferr)) return error_result(ferr);
      if (req.contains("offset") && !req["offset"].is_null()) {
        if (!req["offset"].is_number_integer()) return error_result("offset must be an integer");
        if (req["offset"] < 1) return error_result("offset must be >= 1");
        offset = req["offset"].get<std::uint64_t>();
      }
      if (req.contains("column") && !req["column"].is_null()) {
        if (!req["column"].is_number_integer() || req["column"] < 1) {
          return error_result("column must be an integer >= 1");
        }
        column = req["column"].get<std::uint64_t>();
      }
      if (req.contains("limit") && !req["limit"].is_null()) {
        if (!req["limit"].is_number_integer()) return error_result("limit must be an integer");
        if (req["limit"] < 1) return error_result("limit must be >= 1");
        limit = req["limit"] > 100000 ? 100000 : req["limit"].get<std::uint64_t>();
      }
    } else {
      // Plain path string (backward compat)
      path = request_json;
    }
  } catch (const json::parse_error&) {
    // If JSON parsing fails, treat as plain path
    path = request_json;
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }

  // Resolve the local path
  std::string resolved;
  std::string err = check_file_path(path, resolved);
  if (!err.empty()) return error_result(err);

  // Check existence
  if (!path_exists(resolved)) {
    return error_result("File not found: " + path);
  }

  // Check is file (not directory)
  if (is_dir(resolved)) {
    return error_result("Path is a directory, not a file: " + path);
  }

  FileVersion observed;
  if (!stat_version(resolved, observed)) return error_result("Cannot open file: " + path);
  if (is_binary(resolved)) {
    return error_result("Cannot read binary file");
  }

  std::ifstream f(native_path(resolved), std::ios::binary);
  if (!f) {
    return error_result("Cannot open file: " + path);
  }

  // Skipped lines can themselves be arbitrarily long. Carry CRLF and an
  // unfinished line across reads, without buffering even one skipped line.
  std::string page;
  std::uint64_t total_lines = 0, end = 0, first_line_chars = 0;
  bool in_line = false, after_cr = false, keep = false;
  char buffer[64 * 1024];
  while (f.read(buffer, sizeof(buffer)) || f.gcount()) {
    std::string_view chunk(buffer, static_cast<size_t>(f.gcount()));
    while (!chunk.empty()) {
      if (after_cr) {
        after_cr = false;
        if (chunk.front() == '\n') {
          chunk.remove_prefix(1);
          continue;
        }
      }
      if (!in_line) {
        in_line = true;
        ++total_lines;
        keep = total_lines >= offset && total_lines - offset < limit;
        if (keep) {
          end = total_lines;
          const auto number = std::to_string(total_lines);
          if (number.size() < 6) page.append(6 - number.size(), ' ');
          page += number;
          page += '\t';
        }
      }
      const auto newline = chunk.find_first_of("\r\n");
      if (keep) {
        auto text = chunk.substr(0, newline);
        // Count UTF-8 leading bytes, matching Rust str::chars(). A skipped
        // scalar can span buffers, and so can the first scalar we retain.
        if (total_lines == offset && column > 1 && first_line_chars < column) {
          while (!text.empty()) {
            if ((static_cast<unsigned char>(text.front()) & 0xc0) != 0x80 &&
                ++first_line_chars == column) break;
            text.remove_prefix(1);
          }
        }
        page.append(text);
      }
      if (newline == std::string_view::npos) break;
      if (keep) page += '\n';
      in_line = false;
      after_cr = chunk[newline] == '\r';
      chunk.remove_prefix(newline + 1);
    }
  }
  if (f.bad() || !f.eof()) return error_result("Cannot read file: " + path);
  if (in_line && keep) page += '\n';

  json resp;
  resp["ok"] = true;
  resp["content"] = std::move(page);
  resp["total_lines"] = total_lines;
  resp["start_line"] = end ? offset : 0;
  resp["start_column"] = end ? column : 0;
  resp["end_line"] = end;

  if (total_lines && !end) {
    resp["notice"] = "offset exceeds file length (" + std::to_string(total_lines) + " lines)";
  } else if (end < total_lines) {
    resp["truncated"] = true;
    std::ostringstream notice;
    // 续读参数要给成**能直接照抄**的（fix-silent-truncation 8.1）：原来只写
    // "Use offset/limit to read more."，调用方还得自己算下一段从哪行开始。
    const auto next_offset = end + 1;
    notice << "File has " << total_lines << " lines, showing " << offset << "-" << end
           << ". To continue reading, call read_file with {\"path\": \"<same path>\", \"offset\": "
           << next_offset << ", \"limit\": " << limit << "}.";
    resp["notice"] = notice.str();
  }

  // A page that cannot cross the JSON boundary did not observe the file.
  std::string encoded;
  try {
    encoded = resp.dump();
  } catch (const json::type_error&) {
    return error_result("Cannot read file: expected valid UTF-8 text");
  }
  LOG_INFO("read_file: " + resolved + " (" + std::to_string(observed.size) + " bytes, lines " + std::to_string(offset) + "-" + std::to_string(end) + ")");
  record_observation(resolved, observed);
  return encoded;
}

// ---------------------------------------------------------------------------
// Atomic publication
//
// A write must never leave the target half-written: stage the whole content to a
// sibling temp file, then rename it over the target. The rename is atomic between
// the old and the new file, so a crash leaves either the old file or the new one.
//
// 进程级 staging 锁（change add-context-handles）：两个上下文可能同时写同一个目标
// 文件，而「清理旧暂存 → 生成新暂存 → 改名」三步共用同一组 `.tmp-*` 名字。只靠
// 每上下文的写闸门会互删对方正在写的暂存文件，所以这三步用一把进程级锁串起来；
// 序号计数器也必须是原子的（非原子 ++ 会让两个线程生成同名暂存文件）。
// ---------------------------------------------------------------------------

static std::mutex g_staging_mutex;
static std::atomic<unsigned long> g_staging_counter{0};
static std::atomic<int> g_staging_pause_ms{0};
static thread_local void (*g_staging_hook)(bool) = nullptr;

void set_staging_hook_for_tests(void (*hook)(bool)) {
  g_staging_hook = hook;
}

enum class FileWriteState { pending, cancelled, committing };
using FileWriteOperation = std::shared_ptr<std::atomic<FileWriteState>>;
static std::mutex g_file_write_operations_mutex;
static std::map<std::uint64_t, FileWriteOperation> g_file_write_operations;
static std::uint64_t g_next_file_write_id = 0;

static std::uint64_t begin_file_write_operation() {
  std::lock_guard<std::mutex> lock(g_file_write_operations_mutex);
  if (g_next_file_write_id == UINT64_MAX) return 0;
  const auto id = ++g_next_file_write_id;
  g_file_write_operations.emplace(id, std::make_shared<std::atomic<FileWriteState>>(FileWriteState::pending));
  return id;
}

static FileWriteOperation find_file_write_operation(std::uint64_t id) {
  std::lock_guard<std::mutex> lock(g_file_write_operations_mutex);
  auto it = g_file_write_operations.find(id);
  return it == g_file_write_operations.end() ? FileWriteOperation{} : it->second;
}

static void cancel_file_write_operation(std::uint64_t id) {
  if (auto operation = find_file_write_operation(id)) {
    auto expected = FileWriteState::pending;
    operation->compare_exchange_strong(expected, FileWriteState::cancelled);
  }
}

static void end_file_write_operation(std::uint64_t id) {
  std::lock_guard<std::mutex> lock(g_file_write_operations_mutex);
  g_file_write_operations.erase(id);
}

static std::string cancelled_write_result() {
  return R"({"ok":false,"cancelled":true,"error":"File write cancelled before commit"})";
}

static std::string resolve_write_operation(const json& req, FileWriteOperation& operation) {
  const auto id = req.find("_file_write_operation");
  if (id == req.end()) return {};
  if (!id->is_number_unsigned()) return error_result("Invalid file write operation");
  operation = find_file_write_operation(id->get<std::uint64_t>());
  if (!operation) return error_result("Unknown file write operation");
  if (operation->load() == FileWriteState::cancelled) return cancelled_write_result();
  if (req.value("_file_write_workspace", "") != workspace()) {
    return error_result("File write workspace changed before tool execution");
  }
  const auto expected_root = physical_file_path(native_path(req.value("_file_write_physical_workspace", "")));
  const auto actual_root = physical_file_path(native_path(workspace()));
  if (expected_root.empty() || actual_root.empty() ||
      !within_physical_workspace(expected_root, actual_root) || !within_physical_workspace(actual_root, expected_root)) {
    return error_result("Physical file write workspace changed before tool execution");
  }
  return {};
}

void set_staging_pause_for_tests(int milliseconds) {
  g_staging_pause_ms.store(milliseconds, std::memory_order_relaxed);
}

static std::string path_dir(const std::string& p) {
  size_t s = p.rfind('/');
  return (s == std::string::npos) ? std::string(".") : p.substr(0, s);
}

static std::string path_base(const std::string& p) {
  size_t s = p.rfind('/');
  return (s == std::string::npos) ? p : p.substr(s + 1);
}

/// Sibling staging path: <dir>/<name>.tmp-<pid>-<n>. Must share the directory,
/// otherwise the final rename could cross a volume and stop being atomic.
/// 调用方必须持有 `g_staging_mutex`。
static std::string next_staging_path(const std::string& resolved) {
#ifdef _WIN32
  const unsigned long pid = static_cast<unsigned long>(GetCurrentProcessId());
#else
  const unsigned long pid = static_cast<unsigned long>(getpid());
#endif
  return path_dir(resolved) + "/" + path_base(resolved) + ".tmp-" +
         std::to_string(pid) + "-" +
         std::to_string(g_staging_counter.fetch_add(1, std::memory_order_relaxed) + 1);
}

/// Remove staging files a previous run left behind for this same target
/// (process killed between staging and rename). Failure to clean is not fatal.
static void cleanup_stale_staging(const std::string& resolved) {
  const std::string dir = path_dir(resolved);
  const std::string prefix = path_base(resolved) + ".tmp-";
#ifdef _WIN32
  const std::wstring wide_dir = utf8_to_wide(dir);
  if (wide_dir.empty()) return;
  WIN32_FIND_DATAW fd;
  HANDLE h = FindFirstFileW((wide_dir + L"/*").c_str(), &fd);
  if (h == INVALID_HANDLE_VALUE) return;
  do {
    if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
    const std::string name = wide_to_utf8(fd.cFileName);
    if (name.compare(0, prefix.size(), prefix) == 0) {
      DeleteFileW((wide_dir + L"/" + fd.cFileName).c_str());
    }
  } while (FindNextFileW(h, &fd));
  FindClose(h);
#else
  DIR* d = opendir(dir.c_str());
  if (!d) return;
  struct dirent* entry;
  while ((entry = readdir(d)) != nullptr) {
    if (std::strncmp(entry->d_name, prefix.c_str(), prefix.size()) == 0) {
      unlink((dir + "/" + entry->d_name).c_str());
    }
  }
  closedir(d);
#endif
}

/// Atomically replace `resolved` with `content`.
/// Returns an empty string on success, or a JSON error result:
///   "Cannot stage file: <path>"                                  — temp could not be written
///   "Cannot replace file: <path> (rename failed, error <code>)"  — rename refused (e.g. read-only)
///
/// 清理旧暂存、生成新暂存、改名三步在同一把进程级锁里完成：两个上下文写同一目标
/// 时，任何一方都不会删掉另一方正在写的 `.tmp-*`。
static std::string write_atomically(const std::string& resolved, const std::string& content,
    const std::function<std::string()>& before_publication = {}) {
  std::lock_guard<std::mutex> staging_lock(g_staging_mutex);
  cleanup_stale_staging(resolved);
  const std::string temp = next_staging_path(resolved);

#ifdef _WIN32
  const std::wstring wide_temp = utf8_to_wide(temp);
  const std::wstring wide_target = utf8_to_wide(resolved);
  if (wide_temp.empty() || wide_target.empty()) {
    return error_result("Cannot stage file: " + resolved);
  }
  FILE* fp = nullptr;
  const errno_t open_err = _wfopen_s(&fp, wide_temp.c_str(), L"wb");
  if (open_err != 0 || fp == nullptr) {
    return error_result("Cannot stage file: " + resolved);
  }
  bool staged_ok = (fwrite(content.data(), 1, content.size(), fp) == content.size());
  if (staged_ok && _commit(_fileno(fp)) != 0) staged_ok = false;  // flush to disk
  fclose(fp);
  if (!staged_ok) {
    DeleteFileW(wide_temp.c_str());
    return error_result("Cannot stage file: " + resolved);
  }
  const int pause_ms = g_staging_pause_ms.load(std::memory_order_relaxed);
  if (pause_ms > 0) std::this_thread::sleep_for(std::chrono::milliseconds(pause_ms));
  if (g_staging_hook) g_staging_hook(false);
  if (before_publication) {
    auto error = before_publication();
    if (!error.empty()) {
      DeleteFileW(wide_temp.c_str());
      return error;
    }
  }
  if (g_staging_hook) g_staging_hook(true);
  if (!MoveFileExW(wide_temp.c_str(), wide_target.c_str(),
                   MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
    const DWORD code = GetLastError();
    DeleteFileW(wide_temp.c_str());
    return error_result("Cannot replace file: " + resolved + " (rename failed, error " +
                        std::to_string(static_cast<unsigned long>(code)) + ")");
  }
#else
  FILE* fp = std::fopen(temp.c_str(), "wb");
  if (fp == nullptr) {
    return error_result("Cannot stage file: " + resolved);
  }
  bool staged_ok = (fwrite(content.data(), 1, content.size(), fp) == content.size());
  if (staged_ok && fsync(fileno(fp)) != 0) staged_ok = false;
  std::fclose(fp);
  if (!staged_ok) {
    std::remove(temp.c_str());
    return error_result("Cannot stage file: " + resolved);
  }
  const int pause_ms = g_staging_pause_ms.load(std::memory_order_relaxed);
  if (pause_ms > 0) std::this_thread::sleep_for(std::chrono::milliseconds(pause_ms));
  if (g_staging_hook) g_staging_hook(false);
  if (before_publication) {
    auto error = before_publication();
    if (!error.empty()) {
      std::remove(temp.c_str());
      return error;
    }
  }
  if (g_staging_hook) g_staging_hook(true);
  if (std::rename(temp.c_str(), resolved.c_str()) != 0) {
    const int code = errno;
    std::remove(temp.c_str());
    return error_result("Cannot replace file: " + resolved + " (rename failed, error " +
                        std::to_string(code) + ")");
  }
#endif
  // A second workspace can commit to the same target as soon as the staging
  // lock is released. Record this edit's version before that can happen.
  if (before_publication) record_observation(resolved);
  return "";
}

static std::string stale_file_result(const std::string& resolved) {
  return json{{"ok", false}, {"code", "stale"},
      {"error", "cannot edit \"" + resolved + "\": file changed since it was read; read it again before editing"}}.dump();
}

static std::string claim_publication(const FileWriteOperation& operation,
    const std::string& path, const std::string& resolved, const std::optional<FileVersion>& before,
    bool check_version = true) {
  if (operation && operation->load() == FileWriteState::cancelled) return cancelled_write_result();
  std::string authorized;
  if (!check_file_path(path, authorized).empty() || authorized != resolved) {
    return error_result("File write path changed before commit");
  }
  if (check_version) {
    FileVersion current;
    const bool exists = stat_version(resolved, current);
    if ((before && (!exists || !current.unchanged_since(*before))) ||
        (!before && (exists || path_exists(resolved)))) {
      return stale_file_result(resolved);
    }
  }
  if (operation) {
    auto expected = FileWriteState::pending;
    if (!operation->compare_exchange_strong(expected, FileWriteState::committing)) {
      return expected == FileWriteState::cancelled ? cancelled_write_result() :
          error_result("File write operation already has a commit owner");
    }
  }
  return {};
}

// ---------------------------------------------------------------------------
// write_file
// ---------------------------------------------------------------------------

std::string write_file(const std::string& request_json) {
  LOG_TRACE("tools::write_file entry");

  std::string path;
  std::string content;
  FileWriteOperation operation;
  try {
    auto req = json::parse(request_json);
    if (!req.is_object()) return error_result("Invalid request JSON: expected object");
    if (auto error = resolve_write_operation(req, operation); !error.empty()) return error;
    std::string ferr;
    if (!read_optional_string(req, "path", "", path, ferr)) return error_result(ferr);
    if (!read_optional_string(req, "content", "", content, ferr)) return error_result(ferr);
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }

  if (path.empty()) {
    return error_result("path is required");
  }

  // Resolve the local path
  std::string resolved;
  std::string err = check_file_path(path, resolved);
  if (!err.empty()) return error_result(err);

  // If resolved path is a directory, reject
  if (path_exists(resolved) && is_dir(resolved)) {
    return error_result("Path is a directory, not a file: " + path);
  }

  bool created = !path_exists(resolved);
  FileVersion existing;
  if (!created && !stat_version(resolved, existing)) return error_result("Cannot open file: " + path);
  const auto before = created ? std::optional<FileVersion>{} : std::optional<FileVersion>{existing};

  // Create parent directories if needed
  struct NewDirectories {
    std::vector<std::filesystem::path> paths;
    bool keep = false;
    ~NewDirectories() {
      if (keep) return;
      for (auto it = paths.rbegin(); it != paths.rend(); ++it) {
#ifdef _WIN32
        RemoveDirectoryW(it->c_str());
#else
        rmdir(it->c_str());
#endif
      }
    }
  } directories;
  std::vector<std::filesystem::path> missing;
  std::error_code directory_error;
  for (auto parent = native_path(resolved).parent_path(); !parent.empty(); parent = parent.parent_path()) {
    if (std::filesystem::exists(parent, directory_error)) break;
    if (directory_error || parent == parent.parent_path()) return error_result("Cannot create parent directory: " + path);
    missing.push_back(parent);
  }
  for (auto it = missing.rbegin(); it != missing.rend(); ++it) {
    if (operation && operation->load() == FileWriteState::cancelled) return cancelled_write_result();
    if (std::filesystem::create_directory(*it, directory_error)) directories.paths.push_back(*it);
    if (directory_error) return error_result("Cannot create parent directory: " + path);
  }

  // Write file atomically: stage to a sibling temp file, then rename over the target
  {
    std::string write_err = write_atomically(resolved, content,
        [&] { return claim_publication(operation, path, resolved, before, operation != nullptr); });
    if (!write_err.empty()) return write_err;
  }
  directories.keep = true;

  json resp;
  resp["ok"] = true;
  resp["path"] = resolved;
  resp["bytes_written"] = static_cast<int>(content.size());
  resp["created"] = created;

  LOG_INFO("write_file: " + resolved + " (" + std::to_string(content.size()) + " bytes, created=" + (created ? "true" : "false") + ")");
  return safe_dump(resp);
}

// ---------------------------------------------------------------------------
// File metadata detection
// ---------------------------------------------------------------------------

struct FileMeta {
  std::string indent_style = "spaces"; // "tabs" or "spaces"
  int indent_width = 4;
  std::string line_ending = "LF"; // "LF" or "CRLF"
};

static FileMeta detect_file_meta(const std::string& content) {
  FileMeta meta;

  // Detect line ending
  size_t crlf_count = 0;
  size_t lf_count = 0;
  for (size_t i = 0; i < content.size(); ++i) {
    if (content[i] == '\r' && i + 1 < content.size() && content[i + 1] == '\n') {
      crlf_count++;
      i++;
    } else if (content[i] == '\n') {
      lf_count++;
    }
  }
  if (crlf_count > lf_count) {
    meta.line_ending = "CRLF";
  }

  // Detect indent style (scan first 50 lines)
  int tab_lines = 0;
  int space_lines = 0;
  std::vector<int> space_widths;
  size_t start = 0;
  for (int line = 0; line < 50 && start < content.size(); ++line) {
    if (content[start] == '\t') {
      tab_lines++;
    } else if (content[start] == ' ') {
      space_lines++;
      int count = 0;
      while (count <= 8 && start + count < content.size() && content[start + count] == ' ') ++count;
      if (count > 0 && count <= 8) space_widths.push_back(count);
    }
    const auto newline = content.find('\n', start);
    if (newline == std::string::npos) break;
    start = newline + 1;
  }

  if (tab_lines > space_lines) {
    meta.indent_style = "tabs";
    meta.indent_width = 1;
  } else if (!space_widths.empty()) {
    meta.indent_style = "spaces";
    // Find most common indent width
    std::sort(space_widths.begin(), space_widths.end());
    int best_width = 4;
    int best_count = 0;
    // Check common widths: 2, 4, 8
    for (int w : {2, 4, 8}) {
      int c = static_cast<int>(std::count(space_widths.begin(), space_widths.end(), w));
      if (c > best_count) {
        best_count = c;
        best_width = w;
      }
    }
    meta.indent_width = best_width;
  }

  return meta;
}

// ---------------------------------------------------------------------------
// Whitespace normalization
// ---------------------------------------------------------------------------

static std::string normalize_whitespace(std::string_view text, const FileMeta& meta) {
  std::string result;
  result.reserve(text.size());
  const auto trim_trailing = [&] {
    while (!result.empty() && (result.back() == ' ' || result.back() == '\t')) result.pop_back();
  };
  for (size_t i = 0; i < text.size(); ++i) {
    char c = text[i];
    if (c == '\r' || c == '\n') {
      trim_trailing();
      if (c == '\r' && i + 1 < text.size() && text[i + 1] == '\n') ++i;
      result += '\n';
      continue;
    }
    // Tab → spaces (using detected indent width)
    if (c == '\t' && meta.indent_style == "spaces") {
      result.append(meta.indent_width, ' ');
      continue;
    }
    result += c;
  }

  trim_trailing();
  return result;
}

// ---------------------------------------------------------------------------
// Levenshtein distance
// ---------------------------------------------------------------------------

constexpr size_t kEditPreviewBytes = 1024 * 1024;

#ifdef SIDECAR_SRC_DIR  // sidecar_tests only
static thread_local void (*g_diagnostic_hook)() = nullptr;
void set_diagnostic_hook_for_tests(void (*hook)()) { g_diagnostic_hook = hook; }
#endif

// Only the optional nearest-line suggestion spends this budget. Compare the
// shorter string across columns, so two rows of at most sqrt(budget) + 1
// integers are live. No matrix is allocated until the work fits.
static std::optional<size_t> levenshtein_distance(std::string_view a, std::string_view b,
                                                 size_t& cells, const FileWriteOperation& operation) {
  while (!a.empty() && !b.empty() && a.front() == b.front()) {
    a.remove_prefix(1);
    b.remove_prefix(1);
  }
  while (!a.empty() && !b.empty() && a.back() == b.back()) {
    a.remove_suffix(1);
    b.remove_suffix(1);
  }
  if (a.size() < b.size()) std::swap(a, b);
  const size_t m = a.size(), n = b.size();
  if (!n) return m;
  if (m > cells / n) return std::nullopt;
  cells -= m * n;

  std::vector<int> prev(n + 1);
  std::vector<int> curr(n + 1);

  for (size_t j = 0; j <= n; ++j) prev[j] = static_cast<int>(j);

  for (size_t i = 0; i < m; ++i) {
#ifdef SIDECAR_SRC_DIR
    if (g_diagnostic_hook) g_diagnostic_hook();
#endif
    if (operation && operation->load() == FileWriteState::cancelled) return std::nullopt;
    curr[0] = static_cast<int>(i) + 1;
    for (size_t j = 0; j < n; ++j) {
      int cost = (a[i] == b[j]) ? 0 : 1;
      curr[j + 1] = std::min({
        curr[j] + 1,        // insertion
        prev[j + 1] + 1,    // deletion
        prev[j] + cost      // substitution
      });
    }
    prev.swap(curr);
  }

  return prev[n];
}

// ---------------------------------------------------------------------------
// Diagnostic match — suggest a nearest line only if its distance is proven.
// ---------------------------------------------------------------------------

static std::optional<json> diagnostic_match(const std::string& content,
                                            std::string_view normalized,
                                            const std::string& old_text,
                                            const FileMeta& meta,
                                            const FileWriteOperation& operation) {
  json diagnosis;
  diagnosis["file_indent"] = meta.indent_style == "tabs" ? "tabs" : (std::to_string(meta.indent_width) + " spaces");
  diagnosis["file_line_ending"] = meta.line_ending;
  if (old_text.size() > kEditPreviewBytes) {
    diagnosis["closest_match_omitted"] = "Comparison text exceeds the diagnostic preview size";
    return diagnosis;
  }
  std::string norm_old = normalize_whitespace(old_text, meta);
  size_t best_line = 0;
  std::string_view best_text;
  size_t best_dist = std::string_view::npos, skipped_lower_bound = std::string_view::npos;
  size_t cells = 8 * 1024 * 1024; // per failure, across all lines, <24 KiB of row storage

  // Reuse tier 2's normalized lines. Normalization preserves line boundaries.
  std::string_view remaining(content);
  for (size_t ln = 1; !remaining.empty(); ++ln) {
    if (operation && operation->load() == FileWriteState::cancelled) return std::nullopt;
    const auto newline = remaining.find_first_of("\r\n");
    const auto text = remaining.substr(0, newline);
    const auto norm_text = normalized.substr(0, normalized.find('\n'));
    // Every insertion or deletion changes length by exactly one.
    const auto lower = std::max(norm_text.size(), norm_old.size()) -
                       std::min(norm_text.size(), norm_old.size());
    if (lower < best_dist) {
      const auto dist = levenshtein_distance(norm_text, norm_old, cells, operation);
      if (!dist) {
        if (operation && operation->load() == FileWriteState::cancelled) return std::nullopt;
        skipped_lower_bound = std::min(skipped_lower_bound, lower);
      } else if (*dist < best_dist) {
        best_dist = *dist;
        best_line = ln;
        best_text = text;
      }
    }
    if (newline == std::string_view::npos || !best_dist) break;
    const bool crlf = remaining[newline] == '\r' && newline + 1 < remaining.size() &&
                      remaining[newline + 1] == '\n';
    remaining.remove_prefix(newline + (crlf ? 2 : 1));
    normalized.remove_prefix(std::min(normalized.size(), norm_text.size() + 1));
  }
  if (skipped_lower_bound < best_dist) {
    diagnosis["closest_match_omitted"] = "Nearest line could not be verified within the diagnostic work budget";
    return diagnosis;
  }
  if (best_text.size() > kEditPreviewBytes - old_text.size()) {
    diagnosis["closest_match_omitted"] = "Comparison text exceeds the diagnostic preview size";
    return diagnosis;
  }

  // Generate difference list
  std::vector<std::string> differences;
  if (meta.indent_style == "tabs") {
    // Check if old_text uses spaces instead of tabs
    if (old_text.find("  ") != std::string::npos) {
      differences.push_back("indentation: file uses tabs, you used spaces");
    }
  } else {
    // Check indentation width
    int old_indent = 0;
    for (char c : old_text) {
      if (c == ' ') old_indent++;
      else if (c == '\t') { old_indent += meta.indent_width; }
      else break;
    }
    if (old_indent > 0 && old_indent != meta.indent_width) {
      differences.push_back("indentation: file uses " + std::to_string(meta.indent_width) +
                            " spaces, you used " + std::to_string(old_indent));
    }
  }

  if (meta.line_ending == "CRLF" && old_text.find("\r\n") == std::string::npos) {
    differences.push_back("line ending: file uses CRLF, you used LF");
  } else if (meta.line_ending == "LF" && old_text.find("\r\n") != std::string::npos) {
    differences.push_back("line ending: file uses LF, you used CRLF");
  }

  json closest;
  closest["line"] = best_line;
  closest["actual_text"] = std::string(best_text);
  closest["your_text"] = old_text;

  if (!differences.empty()) {
    closest["differences"] = differences;
  }

  diagnosis["closest_match"] = std::move(closest);
  return diagnosis;
}

// ---------------------------------------------------------------------------
// edit_file batch — per-pair resolution & helpers
// ---------------------------------------------------------------------------

struct EditPair {
  std::string old_text;
  std::string new_text;
  bool replace_all = false;
};

enum class MatchTier { None, Exact, Normalized };

struct HitRange {
  size_t start;
  size_t end;
};

// Both ambiguous matches and diff hunks are reported in increasing byte order.
struct LineCursor {
  size_t pos = 0, line = 1;
  size_t advance(const std::string& content, size_t offset) {
    for (; pos < offset; ++pos) {
      if (content[pos] == '\n' ||
          (content[pos] == '\r' && (pos + 1 == content.size() || content[pos + 1] != '\n'))) ++line;
    }
    return line;
  }
};

/// Resolve `old_text` against `content`, returning hit ranges in ORIGINAL byte
/// coordinates. Exact matches are used when present; otherwise whitespace
/// normalization is tried. Returns the tier that matched (None if neither).
/// Empty `old_text` is guaranteed rejected by the caller before this runs.
static MatchTier resolve_edit_hits(const std::string& content,
                                   const std::string& old_text,
                                   const FileMeta& meta,
                                   std::optional<std::string>& norm_content,
                                   std::vector<HitRange>& ranges) {
  ranges.clear();

  // ---- Tier 1: Exact match ----
  size_t pos = 0;
  while ((pos = content.find(old_text, pos)) != std::string::npos) {
    ranges.push_back({pos, pos + old_text.size()});
    pos += old_text.size();
  }
  if (!ranges.empty()) return MatchTier::Exact;

  // ---- Tier 2: Whitespace-normalized match ----
  std::string norm_old = normalize_whitespace(old_text, meta);
  if (!norm_content) norm_content = normalize_whitespace(content, meta);
  if (norm_old.empty()) return MatchTier::None;

  // Map normalized positions back to original content coordinates by
  // advancing both positions only once for the entire sequence of hits.
  size_t oi = 0, ni = 0, whitespace_end = 0;
  auto map_norm_to_orig = [&](size_t target_norm_pos) -> size_t {
    while (oi < content.size() && ni < target_norm_pos) {
      char c = content[oi];
      if (c == '\r' && oi + 1 < content.size() && content[oi + 1] == '\n') {
        oi += 2; ni += 1;           // CRLF → LF
      } else if (c == '\r') {
        oi += 1; ni += 1;           // bare CR → LF
      } else if (c == ' ' || c == '\t') {
        // Trailing-whitespace check MUST come before tab→spaces expansion:
        // peek ahead to see if this space/tab block is followed by a line
        // boundary or EOF, which means normalize_whitespace would strip it
        // entirely. A bare \r counts as a boundary too: normalize_whitespace
        // converts bare \r to \n FIRST and then strips trailing whitespace.
        size_t peek = std::max(oi, whitespace_end);
        while (peek < content.size() &&
               (content[peek] == ' ' || content[peek] == '\t')) {
          peek++;
        }
        whitespace_end = peek;
        if (peek >= content.size() || content[peek] == '\n' ||
            content[peek] == '\r') {
          oi = peek; // skip all trailing whitespace, no ni advance
          if (peek < content.size() && content[peek] == '\r') {
            if (peek + 1 < content.size() && content[peek + 1] == '\n') {
              oi += 2; ni += 1;  // CRLF → \n
            } else {
              oi += 1; ni += 1;  // bare \r → \n
            }
          } else if (peek < content.size()) {
            oi += 1; ni += 1;    // \n
          }
        } else if (c == '\t' && meta.indent_style == "spaces") {
          oi += 1; ni += meta.indent_width; // non-trailing tab → N spaces
        } else {
          oi += 1; ni += 1;
        }
      } else {
        oi += 1; ni += 1;
      }
    }
    return oi;
  };

  pos = 0;
  while ((pos = norm_content->find(norm_old, pos)) != std::string::npos) {
    const size_t start = map_norm_to_orig(pos);
    pos += norm_old.size();
    const size_t end = map_norm_to_orig(pos);
    if (end > start) ranges.push_back({start, end});
  }
  return ranges.empty() ? MatchTier::None : MatchTier::Normalized;
}

// ---------------------------------------------------------------------------
// edit_file — batch edits array, three-tier matching
// ---------------------------------------------------------------------------

std::string edit_file(const std::string& request_json) {
  LOG_TRACE("tools::edit_file entry");

  std::string path;
  std::vector<EditPair> pairs;
  FileWriteOperation operation;

  try {
    auto req = json::parse(request_json);
    if (!req.is_object()) return error_result("Invalid request JSON: expected object");
    if (auto error = resolve_write_operation(req, operation); !error.empty()) return error;
    std::string ferr;
    if (!read_optional_string(req, "path", "", path, ferr)) return error_result(ferr);
    if (!req.contains("edits") || !req["edits"].is_array() || req["edits"].empty()) {
      return error_result("edits must contain at least one replacement");
    }
    const auto& edits = req["edits"];
    pairs.reserve(edits.size());
    for (const auto& e : edits) {
      if (!e.is_object()) {
        return error_result("edits entries must be objects");
      }
      EditPair p;
      if (!read_optional_string(e, "old_text", "", p.old_text, ferr)) return error_result(ferr);
      if (!read_optional_string(e, "new_text", "", p.new_text, ferr)) return error_result(ferr);
      if (e.contains("replace_all") && !e["replace_all"].is_null()) {
        if (!e["replace_all"].is_boolean()) return error_result("replace_all must be a boolean");
        p.replace_all = e["replace_all"].get<bool>();
      } else {
        p.replace_all = false;
      }
      pairs.push_back(std::move(p));
    }
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }

  if (path.empty()) return error_result("path is required");

  // ---- Per-pair structural validation: empty old_text → immediate reject ----
  // (prevents find() empty-string infinite loop; each hit advances by
  // old_text.size(), which is 0 for an empty old_text)
  for (size_t i = 0; i < pairs.size(); ++i) {
    if (pairs[i].old_text.empty()) {
      json resp;
      resp["ok"] = false;
      resp["error"] = "old_text must not be empty";
      resp["pair"] = i;
      return resp.dump();
    }
  }

  // ---- Resolve the local path ----
  std::string resolved;
  std::string err = check_file_path(path, resolved);
  if (!err.empty()) return error_result(err);

  // Check existence
  if (!path_exists(resolved)) {
    return error_result("File not found: " + path);
  }
  if (is_dir(resolved)) {
    return error_result("Path is a directory, not a file: " + path);
  }

  // ---- Non-text protection (whole request level) ----
  {
    std::ifstream fs(native_path(resolved), std::ios::binary);
    if (fs) {
      char buf[512] = {};
      fs.read(buf, sizeof(buf));
      auto n = fs.gcount();
      for (std::streamsize i = 0; i < n; ++i) {
        if (buf[i] == '\0') {
          return error_result("Cannot edit binary or non-text file");
        }
      }
    }
  }

  // ---- Read-before-edit and freshness guard ----
  // Placed after the unreadable/directory protections (their verdicts are
  // final and "go read it first" would be wrong advice) and before reading the
  // content (a stale basis must report staleness, not a misleading match failure).
  FileVersion read_version;
  {
    FileVersion observed_version;
    if (!context::Context::current().observed_version(resolved, observed_version)) {
      json resp;
      resp["ok"] = false;
      resp["code"] = "not_observed";
      resp["error"] = "cannot edit \"" + resolved + "\": read the file first";
      return resp.dump();
    }
    if (!stat_version(resolved, read_version) || !(read_version == observed_version)) return stale_file_result(resolved);
  }

  // ---- Read file content ----
  std::ifstream f(native_path(resolved), std::ios::binary);
  if (!f) {
    return error_result("Cannot open file: " + path);
  }
  std::string content;
  if (read_version.size < 0 || static_cast<std::uint64_t>(read_version.size) > content.max_size()) {
    return error_result("File cannot fit in memory: " + path);
  }
  content.resize(static_cast<size_t>(read_version.size));
  if (!f.read(content.data(), static_cast<std::streamsize>(content.size())) ||
      f.peek() != std::char_traits<char>::eof() || f.bad()) {
    FileVersion current;
    if (!stat_version(resolved, current) || !current.unchanged_since(read_version)) return stale_file_result(resolved);
    return error_result("Cannot read file: " + path);
  }
  f.close();

  // An earlier page may not have included the invalid part of this file.
  if (!spill::is_valid_utf8(content)) return error_result("Cannot edit file: expected valid UTF-8 text");

  // ---- Detect file metadata ----
  FileMeta meta = detect_file_meta(content);

  // ---- Validation phase: resolve every pair against ORIGINAL content ----
  struct AppliedHit {
    size_t start;
    size_t end;
    size_t pair;
  };

  std::vector<HitRange> ranges;
  std::vector<AppliedHit> hits;
  std::optional<std::string> norm_content;
  bool any_normalized = false;

  for (size_t i = 0; i < pairs.size(); ++i) {
    if (operation && operation->load() == FileWriteState::cancelled) return cancelled_write_result();
    const EditPair& p = pairs[i];
    MatchTier tier = resolve_edit_hits(content, p.old_text, meta, norm_content, ranges);
    if (tier == MatchTier::None) {
      // Tier 3: diagnostic error identifying the failing pair
      auto diagnosis = diagnostic_match(content, *norm_content, p.old_text, meta, operation);
      if (!diagnosis || (operation && operation->load() == FileWriteState::cancelled)) {
        return cancelled_write_result();
      }
      json resp;
      resp["ok"] = false;
      resp["error"] = "old_text not found in file";
      resp["pair"] = i;
      resp["diagnosis"] = std::move(*diagnosis);
      return safe_dump(resp);
    }
    if (tier == MatchTier::Normalized) {
      any_normalized = true;
    }
    if (!p.replace_all && ranges.size() > 1) {
      // Multiple matches — reject with line numbers
      LineCursor cursor;
      std::vector<size_t> match_lines;
      match_lines.reserve(ranges.size());
      for (const auto& r : ranges) {
        match_lines.push_back(cursor.advance(content, r.start));
      }
      json resp;
      resp["ok"] = false;
      resp["error"] = "old_text matches " + std::to_string(ranges.size()) + " locations";
      resp["pair"] = i;
      resp["matches"] = std::move(match_lines);
      resp["hint"] = "Use replace_all:true to replace all, or provide more context to make old_text unique";
      if (tier == MatchTier::Normalized) {
        resp["matched_with"] = "whitespace normalization";
      }
      return resp.dump();
    }
    size_t n = p.replace_all ? ranges.size() : 1;
    for (size_t k = 0; k < n; ++k) {
      hits.push_back({ranges[k].start, ranges[k].end, i});
    }
  }
  norm_content.reset();
  std::vector<HitRange>().swap(ranges);

  // ---- Overlap detection: different pairs' hit ranges must not overlap ----
  if (hits.size() > 1) {
    std::sort(hits.begin(), hits.end(),
              [](const AppliedHit& a, const AppliedHit& b) {
                if (a.start != b.start) return a.start < b.start;
                return a.end < b.end;
              });
    // Interval lemma: sorted by start, ANY overlap implies some ADJACENT pair
    // overlaps. Same-pair ranges never overlap (find advances past each hit), so an
    // adjacent overlap here necessarily crosses pairs.
    for (size_t i = 1; i < hits.size(); ++i) {
      if (hits[i].start < hits[i - 1].end) {
        json resp;
        resp["ok"] = false;
        resp["error"] = "edits overlap";
        resp["pairs"] = json::array({hits[i - 1].pair, hits[i].pair});
        return resp.dump();
      }
    }
  }

  // ---- Collect one hunk per applied hit, in file order ----
  // Built from the ORIGINAL content and the actual hit ranges, so a
  // whitespace-normalized match reports the bytes that really left the file,
  // not the caller's old_text.
  json hunks_json = json::array();
  LineCursor cursor;
  size_t preview_left = kEditPreviewBytes - 2; // serialized array excluding []
  for (const auto& h : hits) {
    const auto& replacement = pairs[h.pair].new_text;
    const auto removed = h.end - h.start;
    if (removed > preview_left || replacement.size() > preview_left - removed) break;
    json hunk;
    hunk["start_line"] = cursor.advance(content, h.start);
    hunk["old_text"] = content.substr(h.start, removed);
    hunk["new_text"] = replacement;
    const size_t encoded = hunk.dump().size() + (hunks_json.empty() ? 0 : 1);
    if (encoded > preview_left) break;
    preview_left -= encoded;
    hunks_json.push_back(std::move(hunk));
  }

  // Fill from the end in reverse original-offset order. Each unchanged span
  // and each replacement is copied once, even when every hit changes length.
  std::string result;
  size_t output_size = content.size();
  for (const auto& h : hits) output_size -= h.end - h.start;
  for (const auto& h : hits) {
    const auto added = pairs[h.pair].new_text.size();
    if (added > result.max_size() - output_size) return error_result("Edited file cannot fit in memory: " + path);
    output_size += added;
  }
  result.resize(output_size);
  size_t src = content.size(), dest = output_size;
  for (auto it = hits.rbegin(); it != hits.rend(); ++it) {
    if (operation && operation->load() == FileWriteState::cancelled) return cancelled_write_result();
    const size_t unchanged = src - it->end;
    dest -= unchanged;
    std::memcpy(result.data() + dest, content.data() + it->end, unchanged);
    const auto& replacement = pairs[it->pair].new_text;
    dest -= replacement.size();
    std::memcpy(result.data() + dest, replacement.data(), replacement.size());
    src = it->start;
  }
  std::memcpy(result.data(), content.data(), src);

  json resp;
  resp["ok"] = true;
  resp["replacements"] = hits.size();
  if (any_normalized) resp["matched_with"] = "whitespace normalization";
  if (hunks_json.size() != hits.size()) {
    resp["hunks_omitted"] = "too large";
  } else {
    resp["hunks"] = std::move(hunks_json);
  }
  auto encoded = resp.dump();
  std::string write_err = write_atomically(resolved, result,
      [&] { return claim_publication(operation, path, resolved, read_version); });
  if (!write_err.empty()) return write_err;
  LOG_INFO("edit_file: " + resolved + " " + std::to_string(hits.size()) + " replacements (batch)");
  return encoded;
}

// ---------------------------------------------------------------------------
// list_dir
// ---------------------------------------------------------------------------

std::string list_dir(const std::string& path) {
  LOG_TRACE("tools::list_dir entry: " + path);
  // Resolve the local path
  std::string resolved;
  std::string err = check_file_path(path, resolved);
  if (!err.empty()) return error_result(err);

  // Check existence
  if (!path_exists(resolved)) {
    return error_result("Directory not found: " + path);
  }

  // Check is directory
  if (!is_dir(resolved)) {
    return error_result("Not a directory: " + path);
  }

  // Enumerate
  json entries = json::array();

#ifdef _WIN32
  const std::wstring wide_search = utf8_to_wide(resolved + "\\*");
  if (wide_search.empty()) {
    return error_result("Cannot read directory: " + path);
  }
  WIN32_FIND_DATAW fd;
  HANDLE h = FindFirstFileW(wide_search.c_str(), &fd);
  if (h == INVALID_HANDLE_VALUE) {
    return error_result("Cannot read directory: " + path);
  }
  do {
    const std::string name = wide_to_utf8(fd.cFileName);
    if (name == "." || name == "..") continue;
    entries.push_back({
        {"name", name},
        {"type", (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ? "directory" : "file"},
    });
  } while (FindNextFileW(h, &fd));
  FindClose(h);
#else
  DIR* d = opendir(resolved.c_str());
  if (!d) {
    return error_result("Cannot read directory: " + path);
  }
  struct dirent* entry;
  while ((entry = readdir(d)) != nullptr) {
    if (std::strcmp(entry->d_name, ".") == 0 || std::strcmp(entry->d_name, "..") == 0) continue;
    std::string full_path = resolved + "/" + entry->d_name;
    entries.push_back({
        {"name", std::string(entry->d_name)},
        {"type", is_dir(full_path) ? "directory" : "file"},
    });
  }
  closedir(d);
#endif

  std::string entries_json = safe_dump(entries);
  std::string result = ok_result(entries_json);
  LOG_INFO("list_dir: " + resolved + " (" + result + ")");
  return result;
}

// ---------------------------------------------------------------------------
// ripgrep-backed search tools (glob_file / grep_file)
// ---------------------------------------------------------------------------

// Search subprocess timeout (matches web_fetch SUBPROCESS_TIMEOUT_SEC)
static const int SEARCH_TIMEOUT_SEC = 30;

/// Locate the rg binary. Windows: DLL-relative + CWD-relative candidate paths
/// (no PATH fallback — matching resolve_script_path pattern); POSIX: PATH probe.
static std::string resolve_rg_path() {
  if (auto file = runtime_paths::release_file("tools/rg.exe")) return *file;
#ifdef _WIN32
  wchar_t dll_path[MAX_PATH] = {0};
  HMODULE hModule = nullptr;
  static int dummy = 0;
  GetModuleHandleExW(
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    reinterpret_cast<LPCWSTR>(&dummy), &hModule);
  if (hModule) {
    GetModuleFileNameW(hModule, dll_path, MAX_PATH);
  }
  std::string dir;
  if (dll_path[0] != L'\0') {
    dir = wide_to_utf8(dll_path);
    size_t last_sep = dir.find_last_of("\\/");
    if (last_sep != std::string::npos) dir = dir.substr(0, last_sep);
  }
  const char* suffixes[] = {
    "/../tools/rg.exe", "/tools/rg.exe",
    "/../share/aliasagent/tools/rg.exe", "/share/aliasagent/tools/rg.exe",
  };
  for (const auto* suffix : suffixes) {
    std::string candidate = dir + suffix;
    if (path_exists(candidate)) return candidate;
  }
  const char* cwd_suffixes[] = {"tools/rg.exe", "../tools/rg.exe"};
  for (const auto* c : cwd_suffixes) {
    if (path_exists(c)) {
      // Return an ABSOLUTE path: the subprocess runner sets the child's cwd
      // (lpCurrentDirectory), and CreateProcess resolves a relative argv[0]
      // against that cwd — which would fail to find rg.
      std::string abs = canonical(c);
      if (!abs.empty()) return abs;
      return c;
    }
  }
  return "";  // not found — caller returns install guidance
#else
  const char* path_env = getenv("PATH");
  if (path_env) {
    std::string p = path_env;
    size_t start = 0;
    while (start <= p.size()) {
      size_t end = p.find(':', start);
      std::string d = (end == std::string::npos) ? p.substr(start) : p.substr(start, end - start);
      std::string cand = d.empty() ? "rg" : d + "/rg";
      if (access(cand.c_str(), X_OK) == 0) return cand;
      if (end == std::string::npos) break;
      start = end + 1;
    }
  }
  return "";
#endif
}

/// Validate a glob pattern: allowed character set (A-Za-z0-9*?.,_/-[]{}!), no
/// absolute path, no `..` path segment (a `..` inside a filename like `a..b.txt`
/// is legal — the check is per path segment, not substring).
static bool is_valid_glob_pattern(const std::string& pattern, std::string& error) {
  if (pattern.empty()) {
    error = "pattern is required";
    return false;
  }
  if (pattern[0] == '/' || pattern[0] == '\\') {
    error = "absolute path not allowed";
    return false;
  }
#ifdef _WIN32
  if (pattern.size() >= 2 && pattern[1] == ':') {
    error = "absolute path not allowed";
    return false;
  }
#endif
  static const char kAllowed[] =
      "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789*?.,_/-[]{}!";
  for (char c : pattern) {
    if (strchr(kAllowed, c) == nullptr) {
      // Never construct a JSON error from just the first byte of a UTF-8 character.
      error = static_cast<unsigned char>(c) >= 128 ? "invalid character in glob pattern"
          : std::string("invalid character in glob pattern: ") + c;
      return false;
    }
  }
  // Reject ".." only as an independent path segment (directory traversal).
  std::string seg;
  for (size_t i = 0; i <= pattern.size(); ++i) {
    if (i == pattern.size() || pattern[i] == '/' || pattern[i] == '\\') {
      if (seg == "..") {
        error = "path traversal not allowed (..)";
        return false;
      }
      seg.clear();
    } else {
      seg += pattern[i];
    }
  }
  return true;
}

static std::string glob_error(const std::string& error) {
  if (error == "pattern is required") return error_result(error);
  return json{{"ok", false}, {"error", error},
      {"hint", "Put the directory in root. Use a relative glob such as **/*.md with forward slashes."}}.dump();
}

/// Convert an rg output path to a search-root-relative path (de-rooting).
/// Handles absolute-under-root (strip prefix + separator), already-relative
/// (use as-is, normalize backslashes), and absolute-outside-root (keep as-is,
/// logged by caller). Path comparison is case-insensitive on Windows.
static std::string strip_root_prefix(const std::string& path, const std::string& root) {
  std::string p = path;
  for (auto& c : p) if (c == '\\') c = '/';

  bool is_abs = false;
#ifdef _WIN32
  is_abs = p.size() >= 2 && p[1] == ':';
#else
  is_abs = !p.empty() && p[0] == '/';
#endif

  if (is_abs && p.size() >= root.size()) {
    bool prefix_match = false;
#ifdef _WIN32
    prefix_match = _strnicmp(p.c_str(), root.c_str(), root.size()) == 0;
#else
    prefix_match = p.compare(0, root.size(), root) == 0;
#endif
    if (prefix_match) {
      if (p.size() == root.size()) return ".";
      if (root.back() == '/') return p.substr(root.size());
      if (p[root.size()] == '/') {
        return p.substr(root.size() + 1);
      }
      // Prefix matches but next char is not a separator (e.g. root2) — NOT
      // under the root; fall through and keep the path as-is.
    }
  }
  return p;
}

/// Find files within the workspace matching a glob pattern (ripgrep-backed).
/// Request JSON: {"pattern":"...", "max_results":N}
/// Returns JSON: {"ok":true,"paths":[...],"count":N,"truncated":true|false}
std::string glob_file(const std::string& request_json) {
  LOG_TRACE("tools::glob_file entry");

  std::string requested_root;
  std::string pattern;
  int max_results = 200;
  try {
    auto req = json::parse(request_json);
    if (!req.is_object()) return error_result("Invalid request JSON: expected object");
    if (req.contains("root") && !req["root"].is_null() && !req["root"].is_string()) {
      return error_result("root must be a directory path");
    }
    std::string ferr;
    if (!read_optional_string(req, "root", ".", requested_root, ferr)) return error_result("root must be a directory path");
    if (!read_optional_string(req, "pattern", "", pattern, ferr)) return error_result(ferr);
    if (req.contains("max_results") && !req["max_results"].is_null()) {
      if (!req["max_results"].is_number()) return error_result("max_results must be a number");
      max_results = req["max_results"].get<int>();
    }
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }

  std::string verr;
  if (!is_valid_glob_pattern(pattern, verr)) return glob_error(verr);
  if (max_results <= 0) return error_result("max_results must be >= 1");
  std::string glob_root;
  if (auto error = search_directory(requested_root, glob_root); !error.empty()) return error_result(error);

  std::string rg = resolve_rg_path();
  if (rg.empty()) {
    return error_result("rg not found — install ripgrep or place rg.exe in tools/");
  }

  // rg --files --no-require-git -g <pattern> <workspace_root>
  std::vector<std::string> argv;
  argv.push_back(rg);
  argv.push_back("--files");
  argv.push_back("--no-require-git");
  argv.push_back("-g");
  argv.push_back(pattern);
  argv.push_back(glob_root);

  // Stream-parse the newline-delimited --files output and terminate rg early
  // once max_results paths are collected (D4: "max_results 到达即终止"), so a
  // huge tree does not buffer unboundedly or run to the 30s timeout when the
  // first results were already available.
  std::vector<std::string> paths;  // holds at most max_results entries
  bool truncated = false;
  std::string leftover;

  subprocess::Options opts;
  opts.timeout_seconds = SEARCH_TIMEOUT_SEC;
  opts.cwd = glob_root;
  opts.on_stdout_chunk = [&](const std::string& chunk) -> bool {
    leftover += chunk;
    size_t nl;
    while ((nl = leftover.find('\n')) != std::string::npos) {
      std::string line = leftover.substr(0, nl);
      leftover.erase(0, nl + 1);
      if (!line.empty() && line.back() == '\r') line.pop_back();
      if (line.empty()) continue;
      if (paths.size() < static_cast<size_t>(max_results)) {
        paths.push_back(strip_root_prefix(line, glob_root));
      } else {
        truncated = true;
        return true;  // terminate rg — max_results already collected
      }
    }
    return false;
  };

  subprocess::Result res = subprocess::run(argv, opts);

  if (!res.started) return error_result("Failed to start ripgrep");
  if (res.timed_out) return error_result("glob_file timed out after 30 seconds");
  // Exit code: 0 = files found, 1 = no match (normal empty result, success),
  // 2 = error (ripgrepDoc section 4). Skip when the truncation handler
  // terminated the process (killed processes have no meaningful exit code).
  if (!res.stopped_early && res.exit_code == 2) {
    std::string err = res.stderr_data.empty() ? "unknown ripgrep error" : res.stderr_data;
    json resp;
    resp["ok"] = false;
    resp["error"] = "search failed: " + err;
    return safe_dump(resp);
  }

  size_t count = paths.size();

  json resp;
  resp["ok"] = true;
  resp["paths"] = json::array();
  for (size_t i = 0; i < count; ++i) resp["paths"].push_back(paths[i]);
  resp["count"] = count;
  if (truncated) resp["truncated"] = true;

  LOG_INFO("glob_file: pattern=" + pattern + " matched=" + std::to_string(count) +
           " truncated=" + (truncated ? "true" : "false"));
  return safe_dump(resp);
}

// ---------------------------------------------------------------------------
// grep_file — ripgrep --json regex content search
// ---------------------------------------------------------------------------

/// Minimal base64 decoder (rg `--json` encodes non-UTF-8 path/text as `bytes`,
/// which the doc marks UNVERIFIED; accept it leniently when `text` is absent).
static std::string base64_decode(const std::string& in) {
  static const char* tbl =
      "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  int val[256];
  for (int i = 0; i < 256; ++i) val[i] = -1;
  for (int i = 0; i < 64; ++i) val[static_cast<unsigned char>(tbl[i])] = i;
  std::string out;
  int buffer = 0, bits = 0;
  for (unsigned char c : in) {
    if (c == '=' || c == '\n' || c == '\r') continue;
    if (c > 255 || val[c] < 0) continue;
    buffer = (buffer << 6) | val[c];
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out += static_cast<char>((buffer >> bits) & 0xFF);
    }
  }
  return out;
}

/// Classify rg's exit-2 stderr: true when it is a regex parse error (which
/// grep_file reports as "invalid regex"), false for other (soft) errors such as
/// an unreadable file (reported as "search failed"). Exposed for testing.
bool classify_grep_regex_error(const std::string& stderr_data) {
  std::string lower = stderr_data;
  std::transform(lower.begin(), lower.end(), lower.begin(),
                 [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
  return lower.find("regex parse error") != std::string::npos ||
         lower.find("regex parse") != std::string::npos;
}

constexpr size_t MAX_GREP_LINE_BYTES = 512;

static std::string truncate_utf8_line(const std::string& raw, bool& was_truncated) {
  if (raw.size() <= MAX_GREP_LINE_BYTES) {
    was_truncated = false;
    return raw;
  }
  size_t cut = MAX_GREP_LINE_BYTES;
  // Back up across UTF-8 continuation bytes (10xxxxxx) to land on a code-point boundary.
  while (cut > 0 && (static_cast<unsigned char>(raw[cut]) & 0xC0) == 0x80) {
    --cut;
  }
  was_truncated = true;
  const size_t omitted = raw.size() - cut;
  return raw.substr(0, cut) + " ...[line truncated, " + std::to_string(omitted) + " bytes omitted]";
}

/// Build a grep match entry `{path, line?, text?, line_truncated?}` from an `--json` match
/// message's `data` object, de-rooting the path. Degrades gracefully when
/// fields are absent (path via `bytes` base64, missing line_number omitted).
/// The field schema is verified in Docs/ripgrepDoc.md section 1.1. Exposed for
/// testing the lenient-degradation paths.
json build_match_entry(const json& data, const std::string& root) {
  json entry;
  if (data.is_object()) {
    if (data.contains("path") && data["path"].is_object()) {
      const auto& pathobj = data["path"];
      if (pathobj.contains("text") && pathobj["text"].is_string()) {
        entry["path"] = strip_root_prefix(pathobj["text"].get<std::string>(), root);
      } else if (pathobj.contains("bytes") && pathobj["bytes"].is_string()) {
        entry["path"] = strip_root_prefix(
            base64_decode(pathobj["bytes"].get<std::string>()), root);
      }
    }
    if (data.contains("line_number") && data["line_number"].is_number()) {
      entry["line"] = data["line_number"].get<int>();
    }
    if (data.contains("lines") && data["lines"].is_object()) {
      const auto& linesobj = data["lines"];
      bool has_line = false;
      std::string raw_line;
      if (linesobj.contains("text") && linesobj["text"].is_string()) {
        raw_line = linesobj["text"].get<std::string>();
        has_line = true;
      } else if (linesobj.contains("bytes") && linesobj["bytes"].is_string()) {
        raw_line = base64_decode(linesobj["bytes"].get<std::string>());
        has_line = true;
      }
      if (has_line) {
        bool line_truncated = false;
        entry["text"] = truncate_utf8_line(raw_line, line_truncated);
        if (line_truncated) {
          entry["line_truncated"] = true;
        }
      }
    }
  }
  return entry;
}

/// Search file contents within the workspace using a regular expression
/// (ripgrep-backed). Request JSON:
///   {"pattern":"...", "glob":"...", "ignore_case":bool, "max_results":N}
/// Returns JSON:
///   {"ok":true,"matches":[{"path":"...","line":N,"text":"..."}],
///    "count":N,"truncated":true|false}
/// or {"ok":false,"error":"..."}
std::string grep_file(const std::string& request_json) {
  LOG_TRACE("tools::grep_file entry");

  std::string requested_root;
  std::string pattern;
  std::string glob;
  bool ignore_case = false;
  int max_results = 100;
  try {
    auto req = json::parse(request_json);
    if (!req.is_object()) return error_result("Invalid request JSON: expected object");
    if (req.contains("root") && !req["root"].is_null() && !req["root"].is_string()) {
      return error_result("root must be a directory path");
    }
    std::string ferr;
    if (!read_optional_string(req, "root", ".", requested_root, ferr)) return error_result("root must be a directory path");
    if (!read_optional_string(req, "pattern", "", pattern, ferr)) return error_result(ferr);
    if (!read_optional_string(req, "glob", "", glob, ferr)) return error_result(ferr);
    if (req.contains("ignore_case") && !req["ignore_case"].is_null()) {
      if (!req["ignore_case"].is_boolean()) return error_result("ignore_case must be a boolean");
      ignore_case = req["ignore_case"].get<bool>();
    }
    if (req.contains("max_results") && !req["max_results"].is_null()) {
      if (!req["max_results"].is_number()) return error_result("max_results must be a number");
      max_results = req["max_results"].get<int>();
    }
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }

  if (pattern.empty()) return error_result("pattern is required");
  if (max_results <= 0) return error_result("max_results must be >= 1");
  if (!glob.empty()) {
    std::string verr;
    if (!is_valid_glob_pattern(glob, verr)) return glob_error(verr);
  }
  std::string grep_root;
  if (auto error = search_directory(requested_root, grep_root); !error.empty()) return error_result(error);

  std::string rg = resolve_rg_path();
  if (rg.empty()) {
    return error_result("rg not found — install ripgrep or place rg.exe in tools/");
  }

  // rg --json -n --no-require-git --sort path [--glob <glob>] [-i] [-m N] -- <pattern> <root>
  std::vector<std::string> argv;
  argv.push_back(rg);
  argv.push_back("--json");
  argv.push_back("-n");
  argv.push_back("--no-require-git");
  // Deterministic output: --sort path walks in per-directory ascending name
  // order (depth-first), so repeated calls return identical file/match order.
  argv.push_back("--sort");
  argv.push_back("path");
  if (!glob.empty()) {
    argv.push_back("--glob");
    argv.push_back(glob);
  }
  if (ignore_case) argv.push_back("-i");
  // -m is a per-file cap at a relaxed multiple of the global limit so a single
  // file cannot monopolize all results (4x — MAX_COUNT_MULTIPLIER).
  constexpr int MAX_COUNT_MULTIPLIER = 4;
  argv.push_back("-m");
  argv.push_back(std::to_string(static_cast<long long>(max_results) * MAX_COUNT_MULTIPLIER));
  argv.push_back("--");  // isolate pattern so it is never parsed as a flag
  argv.push_back(pattern);
  argv.push_back(grep_root);

  // Stream-parse the --json message stream and decide truncation by message
  // type (the stream always ends with a `summary` message — ripgrepDoc section
  // 1). After collecting max_results `match` messages, the next message being
  // a `match` → truncated; being a `summary` → total is exactly max_results
  // (or fewer), no truncation.
  json matches = json::array();
  bool truncated = false;
  bool decided = false;
  std::string leftover;

  subprocess::Options opts;
  opts.timeout_seconds = SEARCH_TIMEOUT_SEC;
  opts.cwd = grep_root;
  opts.on_stdout_chunk = [&](const std::string& chunk) -> bool {
    leftover += chunk;
    size_t nl;
    while ((nl = leftover.find('\n')) != std::string::npos) {
      std::string line = leftover.substr(0, nl);
      leftover.erase(0, nl + 1);
      if (line.empty()) continue;
      if (decided) continue;  // already saw summary — skip any stragglers
      json msg;
      try {
        msg = json::parse(line);
      } catch (...) {
        continue;  // lenient — skip unparseable lines
      }
      if (!msg.is_object() || !msg.contains("type") || !msg["type"].is_string()) continue;
      std::string type = msg["type"].get<std::string>();
      if (type == "match") {
        if (matches.size() < static_cast<size_t>(max_results)) {
          // Lenient extraction (schema verified in ripgrepDoc 1.1; degrade
          // when fields are absent).
          json data = (msg.contains("data") && msg["data"].is_object())
              ? msg["data"]
              : json::object();
          matches.push_back(build_match_entry(data, grep_root));
        } else {
          truncated = true;
          decided = true;
          return true;  // terminate rg — we have enough
        }
      } else if (type == "summary") {
        // Total is within the limit. Do NOT return true here — stopping the
        // process early would discard its real exit code, hiding soft errors
        // (rg emits summary then exits 2 when some files were unreadable).
        decided = true;
      }
    }
    return false;
  };

  subprocess::Result res = subprocess::run(argv, opts);

  if (!res.started) return error_result("Failed to start ripgrep");
  if (res.timed_out) return error_result("grep_file timed out after 30 seconds");

  // Map exit codes only when the process was NOT terminated early by the
  // truncation handler (a killed process has no meaningful exit code). Exit 0
  // (match) and 1 (no match, normal empty result) are success; exit 2 is an
  // error (regex error or soft error such as an unreadable file — ripgrepDoc
  // section 4) distinguished via stderr. The summary message does NOT suppress
  // the exit-2 check: rg emits summary and still exits 2 on soft errors.
  if (!res.stopped_early) {
    if (res.exit_code == 2) {
      bool regex_error = classify_grep_regex_error(res.stderr_data);
      json resp;
      resp["ok"] = false;
      resp["error"] = regex_error
          ? ("invalid regex: " + res.stderr_data)
          : ("search failed: " + (res.stderr_data.empty() ? "unknown ripgrep error" : res.stderr_data));
      return safe_dump(resp);
    }
  }

  json resp;
  resp["ok"] = true;
  resp["matches"] = matches;
  resp["count"] = matches.size();
  if (truncated) resp["truncated"] = true;
  LOG_INFO("grep_file: pattern=" + pattern + " matches=" + std::to_string(matches.size()) +
           " truncated=" + (truncated ? "true" : "false"));
  return safe_dump(resp);
}

// ---------------------------------------------------------------------------
// read_image — 校验并描述一张图（字节本身不从这里回传，由 caller 读文件后发票）
//
// 校验顺序见 tools.h 的注释：沙箱 → 存在 → 是文件 → 扩展名 → 字节上限 →
// 魔数 → 魔数与扩展名对账 → 宽高可读 → 单边 ≤ 8192。
// ---------------------------------------------------------------------------

namespace {

/// 文件字节数；取不到返回 -1。
long long image_file_size(const std::string& path) {
  std::ifstream f(native_path(path), std::ios::binary | std::ios::ate);
  if (!f) return -1;
  std::streamoff size = f.tellg();
  return size < 0 ? -1 : static_cast<long long>(size);
}

/// 整个文件读进内存；失败返回 false。
bool image_read_all(const std::string& path, std::string& out) {
  std::ifstream f(native_path(path), std::ios::binary);
  if (!f) return false;
  out.assign(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
  return f.good() || f.eof();
}

}  // namespace

// 官方单张图片上限（Docs/DeepSeekAPIDoc.md §6.4.3「单张图片最大大小（base64 / 外部
// URL）32 MiB」）与单边像素上限（同表「图片最大尺寸：单边最长 8192 像素」）。
constexpr long long kMaxImageBytes = 33554432;   // 32 MiB
constexpr int kMaxImageSide = 8192;

std::string read_image(const std::string& request_json) {
  LOG_TRACE("tools::read_image entry");

  // 参数：与 read_file 一样，同时接受 JSON 对象与裸路径字符串
  std::string path;
  try {
    if (!request_json.empty() && request_json[0] == '{') {
      auto req = json::parse(request_json);
      if (!req.is_object()) return error_result("Invalid request JSON: expected object");
      std::string ferr;
      if (!read_optional_string(req, "path", "", path, ferr)) return error_result(ferr);
    } else {
      path = request_json;
    }
  } catch (const json::parse_error&) {
    path = request_json;
  } catch (const json::exception& e) {
    return error_result("Invalid request JSON: " + std::string(e.what()));
  }
  if (path.empty()) return error_result("Missing required parameter: path");

  // 1. 沙箱 → 2. 存在 → 3. 是文件
  std::string resolved;
  std::string err = check_file_path(path, resolved);
  if (!err.empty()) return error_result(err);
  if (!path_exists(resolved)) return error_result("File not found: " + path);
  if (is_dir(resolved)) return error_result("Path is a directory, not a file: " + path);

  // 4. 扩展名先筛一遍
  image_probe::Format declared = image_probe::format_for_extension(path);
  if (declared == image_probe::Format::kUnknown) {
    std::string ext = "（无扩展名）";
    size_t dot = path.find_last_of('.');
    size_t sep = path.find_last_of("/\\");
    if (dot != std::string::npos && (sep == std::string::npos || dot > sep)) {
      ext = path.substr(dot);
    }
    return error_result("Not an image: " + path + "（扩展名 " + ext +
                        " 不声明受支持的图片格式；只接受 .png/.jpg/.jpeg/.webp/.gif）");
  }

  // 5. 字节上限：先看大小再读内容，别为了报错把 33 MB 读进内存
  const long long bytes = image_file_size(resolved);
  if (bytes < 0) return error_result("Cannot read file: " + path);
  if (bytes > kMaxImageBytes) {
    return error_result("Image too large: " + path + "（" + std::to_string(bytes) +
                        " 字节，单张上限 " + std::to_string(kMaxImageBytes) + " 字节）");
  }

  std::string data;
  if (!image_read_all(resolved, data)) return error_result("Cannot read file: " + path);

  // 6. 魔数 → 7. 与扩展名对账
  image_probe::Format actual = image_probe::format_for_magic(
      reinterpret_cast<const unsigned char*>(data.data()), data.size());
  if (actual == image_probe::Format::kUnknown) {
    return error_result("Unsupported image format: " + path +
                        "（文件内容不是 PNG/JPEG/GIF/WebP）");
  }
  if (actual != declared) {
    return error_result("Image type mismatch: " + path + "（扩展名声明 " +
                        image_probe::media_type(declared) + "，字节实际是 " +
                        image_probe::media_type(actual) + "）");
  }

  // 8. 宽高可读 → 9. 单边上限
  image_probe::Size size = image_probe::dimensions(data);
  if (!size.ok()) return error_result("Cannot read image dimensions: " + path);
  if (size.width > kMaxImageSide || size.height > kMaxImageSide) {
    return error_result("Image dimension too large: " + path + "（" +
                        std::to_string(size.width) + "x" + std::to_string(size.height) +
                        "，单边上限 " + std::to_string(kMaxImageSide) + " 像素）");
  }

  const std::string media = image_probe::media_type(actual);
  // 信封与结构化字段里的路径都用**解析后的绝对路径**（`resolved`），不用模型给的那串。
  // 原因：调用侧要拿这个路径去读文件 —— 卡片缩略图（`Image.file`）和下一轮请求里的
  // image 块都从它来。工作区相对路径在界面进程里打不开（CWD 不是工作区），
  // 实测到了：模型传 `blue64.png`，卡片上就显示 `[图片已丢失：blue64.png]`。
  const std::string envelope = "<path>" + resolved + "</path>\n<type>image</type>\n<content>\n" +
                               media + " image, " + std::to_string(size.width) + "x" +
                               std::to_string(size.height) + " px, " + std::to_string(bytes) +
                               " bytes\n</content>";

  json out;
  out["ok"] = true;
  out["content"] = envelope;
  out["image"] = {
      {"path", resolved},
      {"media_type", media},
      {"width", size.width},
      {"height", size.height},
      {"bytes", static_cast<int>(bytes)},
  };
  LOG_INFO("read_image: " + resolved + " " + media + " " + std::to_string(size.width) + "x" +
           std::to_string(size.height) + " " + std::to_string(bytes) + " bytes");
  return out.dump();
}

// ---------------------------------------------------------------------------
// read_clipboard_image — 把剪贴板里的图落成一个 PNG 文件并回报路径
//
// 剪贴板里可能是 PNG（浏览器复制图片给的那一种），也可能只有 DIB（截图工具
// 给的那一种，要自己编码）。两条都由 clipboard_image 负责，这里只管：
// 建目录 → 取数 → 转 PNG → 落盘 → 回报路径与尺寸。
// ---------------------------------------------------------------------------

namespace {

/// 递归创建目录（也接受已经存在的）。路径里的反斜杠先统一成斜杠。
void ensure_dirs(const std::string& dir) {
  std::string normalized = dir;
  for (auto& c : normalized) {
    if (c == '\\') c = '/';
  }
  std::string current;
  for (size_t i = 0; i < normalized.size(); ++i) {
    current += normalized[i];
    if (normalized[i] == '/' || i == normalized.size() - 1) {
      if (!current.empty() && current.back() == '/') current.pop_back();
      if (!current.empty()) {
#ifdef _WIN32
        if (current.size() == 2 && current[1] == ':') {
          if (i < normalized.size()) current += '/';
          continue;
        }
#endif
        make_one_dir(current);
      }
      if (i < normalized.size()) current += '/';
    }
  }
}

/// `paste-YYYYMMDD-HHMMSS-mmm`：粘贴那一刻的时间戳，用来给落盘文件起名。
std::string paste_timestamp() {
  const auto now = std::chrono::system_clock::now();
  const std::time_t seconds = std::chrono::system_clock::to_time_t(now);
  const long long millis =
      std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()).count() %
      1000;
  std::tm local{};
#ifdef _WIN32
  localtime_s(&local, &seconds);
#else
  localtime_r(&seconds, &local);
#endif
  char date_part[32] = {0};
  std::strftime(date_part, sizeof(date_part), "%Y%m%d-%H%M%S", &local);
  char buffer[48] = {0};
  std::snprintf(buffer, sizeof(buffer), "%s-%03lld", date_part, millis);
  return std::string(buffer);
}

}  // namespace

std::string read_clipboard_image(const std::string& request_json) {
  LOG_TRACE("tools::read_clipboard_image entry");

  std::string dest_dir;
  try {
    auto req = json::parse(request_json);
    if (!req.is_object()) return error_result("Invalid request JSON: expected object");
    std::string ferr;
    if (!read_optional_string(req, "dest_dir", "", dest_dir, ferr)) return error_result(ferr);
  } catch (const json::exception&) {
    return error_result("Invalid request JSON");
  }
  if (dest_dir.empty()) return error_result("Missing required parameter: dest_dir");

  ensure_dirs(dest_dir);

  clipboard_image::RawClipboard raw;
  const bool got = clipboard_image::current_reader()(raw);
  if (raw.kind == clipboard_image::Kind::kBusy) {
    // 打不开剪贴板 ≠ 里面没有图：Windows 的剪贴板是独占资源，别的程序可能正占着它。
    // 报"没有图"会让用户以为自己白复制了，所以这里单独给一句能照着做的提示。
    return error_result("clipboard is busy (another program is holding it) — try again");
  }
  if (!got || raw.kind == clipboard_image::Kind::kNone || raw.bytes.empty()) {
    return error_result("clipboard has no image");
  }

  const std::string png = clipboard_image::raw_to_png_bytes(raw);
  if (png.empty()) return error_result("clipboard image could not be converted to PNG");

  image_probe::Size size = image_probe::dimensions(png);
  if (!size.ok()) return error_result("clipboard image could not be converted to PNG");

  // 同一毫秒撞名就往后加序号，直到找到空位（正常情况第一次就中）
  const std::string stamp = paste_timestamp();
  std::string target;
  for (int index = 1;; ++index) {
    target = dest_dir + "/paste-" + stamp + "-" + std::to_string(index) + ".png";
    if (!path_exists(target)) break;
  }

  const std::string write_error = write_atomically(target, png);
  if (!write_error.empty()) return write_error;  // 已经是 {"ok":false,...}

  json out;
  out["ok"] = true;
  out["path"] = target;
  out["media_type"] = "image/png";
  out["width"] = size.width;
  out["height"] = size.height;
  out["bytes"] = static_cast<int>(png.size());
  LOG_INFO("read_clipboard_image: wrote " + target + " " + std::to_string(size.width) + "x" +
           std::to_string(size.height) + " " + std::to_string(png.size()) + " bytes");
  return out.dump();
}

} // namespace tools

// Narrow process-local ABI for the tool worker. These symbols neither dispatch
// tools nor expose operation IDs to the model or to an RPC client.
#if defined(SIDECAR_EXPORTS)
#ifdef _WIN32
#define FILE_WRITE_API __declspec(dllexport)
#else
#define FILE_WRITE_API __attribute__((visibility("default")))
#endif
#else
#define FILE_WRITE_API
#endif

extern "C" FILE_WRITE_API std::uint64_t begin_file_write() noexcept {
  try { return tools::begin_file_write_operation(); } catch (...) { return 0; }
}

extern "C" FILE_WRITE_API void cancel_file_write(std::uint64_t id) noexcept {
  tools::cancel_file_write_operation(id);
}

extern "C" FILE_WRITE_API void end_file_write(std::uint64_t id) noexcept {
  tools::end_file_write_operation(id);
}
