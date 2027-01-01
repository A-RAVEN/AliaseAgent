#include "runtime_paths.h"
#include "spill.h"

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <sstream>
#include <string>

#include <nlohmann/json.hpp>

#include "context.h"
#include "subprocess.h"

#ifdef _WIN32
#include <windows.h>
#include <direct.h>
#else
#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

using nlohmann::json;

namespace spill {

namespace {

/// 测试注入的"写到这么多字节后失败"；`kNoInjectedFailure` 表示不注入。
size_t g_fail_after = kNoInjectedFailure;

std::string g_root_override;

/// 统一成原生分隔符：Windows 上后续所有文件操作都用 `\`。
std::string native(std::string p) {
#ifdef _WIN32
    for (auto& c : p)
        if (c == '/') c = '\\';
#endif
    return p;
}

std::string join(const std::string& dir, const std::string& name) {
    return native(dir + "/" + name);
}

std::string last_os_error() {
#ifdef _WIN32
    const DWORD code = GetLastError();
    if (code == 0) return "没有系统错误码";
    LPWSTR buf = nullptr;
    const DWORD n = FormatMessageW(
        FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
        nullptr, code, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT), reinterpret_cast<LPWSTR>(&buf), 0,
        nullptr);
    std::string text;
    if (n > 0 && buf) {
        // 宽字符只取 ASCII 部分即可：这里只要一个能看懂的短原因
        for (DWORD i = 0; i < n; ++i) {
            const wchar_t w = buf[i];
            if (w == L'\r' || w == L'\n') break;
            text += (w < 128) ? static_cast<char>(w) : '?';
        }
        LocalFree(buf);
    }
    if (text.empty()) text = "系统错误 " + std::to_string(code);
    return text + "（错误码 " + std::to_string(code) + "）";
#else
    return std::string(std::strerror(errno));
#endif
}

bool make_dir(const std::string& path) {
#ifdef _WIN32
    return _wmkdir(std::filesystem::u8path(path).c_str()) == 0 || errno == EEXIST;
#else
    return mkdir(path.c_str(), 0755) == 0 || errno == EEXIST;
#endif
}

/// 逐级建目录（`<根>/<会话>`），已存在的层不算错。
bool make_dirs(const std::string& path) {
    std::string current;
    for (size_t i = 0; i < path.size(); ++i) {
        const char c = path[i];
        current += c;
#ifdef _WIN32
        const bool sep = (c == '\\' || c == '/');
#else
        const bool sep = (c == '/');
#endif
        if (!sep) continue;
#ifdef _WIN32
        if (current.size() == 3 && current[1] == ':' && (current[2] == '\\' || current[2] == '/'))
            continue;  // 盘符根
#endif
        if (current.size() <= 1) continue;
        std::string trimmed = current;
        while (!trimmed.empty() && (trimmed.back() == '\\' || trimmed.back() == '/')) trimmed.pop_back();
        if (trimmed.empty()) continue;
        if (!make_dir(trimmed)) return false;
    }
    if (!path.empty() && !make_dir(path)) return false;
    return true;
}

/// 目录能不能列（用来区分"根目录不可读"和别的错）。
bool dir_readable(const std::string& path) {
#ifdef _WIN32
    const std::string pattern = native(path + "/*");
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW(std::filesystem::u8path(pattern).c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return false;
    FindClose(h);
    return true;
#else
    DIR* d = opendir(path.c_str());
    if (!d) return false;
    closedir(d);
    return true;
#endif
}

/// 规范化为绝对路径（不要求文件存在）。失败返回空串。
std::string canonical(const std::string& path) {
#ifdef _WIN32
    std::error_code ec;
    auto full = std::filesystem::absolute(std::filesystem::u8path(path), ec);
    return ec ? std::string() : full.lexically_normal().u8string();
#else
    if (!path.empty() && path[0] == '/') return path;
    char cwd[4096];
    if (!getcwd(cwd, sizeof(cwd))) return std::string();
    return std::string(cwd) + "/" + path;
#endif
}

bool same_prefix_ci(const std::string& path, const std::string& prefix) {
    if (path.size() < prefix.size()) return false;
    for (size_t i = 0; i < prefix.size(); ++i) {
#ifdef _WIN32
        const char a = static_cast<char>(::tolower(static_cast<unsigned char>(path[i])));
        const char b = static_cast<char>(::tolower(static_cast<unsigned char>(prefix[i])));
        if (a != b) return false;
#else
        if (path[i] != prefix[i]) return false;
#endif
    }
    return true;
}

/// `path` 是否落在 `dir` 之内（含 dir 自身）。两边都必须是已规范化的绝对路径。
bool is_inside(const std::string& path, const std::string& dir) {
    std::string prefix = dir;
    while (!prefix.empty() && (prefix.back() == '\\' || prefix.back() == '/')) prefix.pop_back();
    if (prefix.empty()) return false;
    if (!same_prefix_ci(path, prefix)) return false;
    if (path.size() == prefix.size()) return true;
    const char next = path[prefix.size()];
    return next == '\\' || next == '/';
}

std::string fail(const std::string& reason) {
    return json{{"ok", false}, {"error", reason}}.dump(-1, ' ', false, json::error_handler_t::replace);
}

long long int_field(const json& req, const char* key, long long fallback, long long minimum) {
    if (!req.contains(key)) return fallback;
    const json& v = req[key];
    if (v.is_number_unsigned()) {
        const uint64_t u = v.get<uint64_t>();
        const uint64_t max_ll = static_cast<uint64_t>(std::numeric_limits<long long>::max());
        const long long n = u > max_ll ? std::numeric_limits<long long>::max() : static_cast<long long>(u);
        return n < minimum ? fallback : n;
    }
    if (v.is_number_integer()) {
        const long long n = v.get<long long>();
        return n < minimum ? fallback : n;
    }
    if (v.is_number_float()) {
        const double d = v.get<double>();
        if (!std::isfinite(d)) return fallback;
        if (d < static_cast<double>(minimum)) return fallback;
        if (d >= static_cast<double>(std::numeric_limits<long long>::max())) {
            return std::numeric_limits<long long>::max();
        }
        return static_cast<long long>(d);
    }
    return fallback;
}

/// 该位置是不是一个码点的起点（续字节 `10xxxxxx` 不是）。
bool is_char_start(const std::string& s, size_t i) {
    if (i >= s.size()) return false;
    return (static_cast<unsigned char>(s[i]) & 0xC0) != 0x80;
}

}  // namespace

std::string root() {
    if (!g_root_override.empty()) return native(g_root_override);
    return native((runtime_paths::data_root() / "spill").u8string());
}

void set_root_for_tests(const std::string& path) { g_root_override = path; }

void reset_call_seq_for_tests() {
  context::Context::current().reset_spill_seq_for_tests();
}

void set_fail_after_bytes_for_tests(size_t bytes) { g_fail_after = bytes; }

std::string session_dir_name(const std::string& session) {
    if (session.empty()) return "no-session";
    static const char* kHex = "0123456789ABCDEF";
    std::string out;
    out.reserve(session.size());
    for (const char ch : session) {
        const unsigned char b = static_cast<unsigned char>(ch);
        // 只保留小写字母、数字、下划线与连字符；大写必须编码掉（Windows 不区分
        // 大小写），`.` 与 `%` 也编码掉（防止 `..` 跑出根目录与二次解码歧义）。
        const bool keep = (b >= 'a' && b <= 'z') || (b >= '0' && b <= '9') ||
                          b == '_' || b == '-';
        if (keep) {
            out += static_cast<char>(b);
        } else {
            out += '%';
            out += kHex[b >> 4];
            out += kHex[b & 0x0F];
        }
    }
    return out;
}

std::string context_dir(const std::string& key) {
    return join(root(), session_dir_name(key));
}

namespace {

/// 列一个目录里的普通文件名（不含 `.` / `..`）。目录不存在时返回空。
std::vector<std::string> list_files(const std::string& dir) {
    std::vector<std::string> names;
#ifdef _WIN32
    const std::string pattern = native(dir + "/*");
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW(std::filesystem::u8path(pattern).c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return names;
    do {
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
        names.push_back(std::filesystem::path(fd.cFileName).u8string());
    } while (FindNextFileW(h, &fd));
    FindClose(h);
#else
    DIR* d = opendir(dir.c_str());
    if (!d) return names;
    struct dirent* entry;
    while ((entry = readdir(d)) != nullptr) {
        if (std::strcmp(entry->d_name, ".") == 0 || std::strcmp(entry->d_name, "..") == 0)
            continue;
        names.push_back(entry->d_name);
    }
    closedir(d);
#endif
    return names;
}

bool path_is_file(const std::string& path) {
#ifdef _WIN32
    const DWORD attr = GetFileAttributesW(std::filesystem::u8path(path).c_str());
    return attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY);
#else
    struct stat st;
    return stat(path.c_str(), &st) == 0 && S_ISREG(st.st_mode);
#endif
}

/// 解析到绝对路径；不要求目标存在（Windows 用 GetFullPathName，POSIX 先试
/// realpath，失败时解析父目录再拼文件名）。返回空串表示无法解析。
std::string normalize_ref(const std::string& ref) {
#ifdef _WIN32
    return canonical(ref);
#else
    char buf[PATH_MAX];
    if (realpath(ref.c_str(), buf)) return std::string(buf);
    const size_t slash = ref.find_last_of('/');
    if (slash == std::string::npos) {
        char cwd[4096];
        if (!getcwd(cwd, sizeof(cwd))) return std::string();
        return std::string(cwd) + "/" + ref;
    }
    const std::string parent = slash == 0 ? std::string("/") : ref.substr(0, slash);
    const std::string base = ref.substr(slash + 1);
    if (realpath(parent.c_str(), buf)) {
        std::string out(buf);
        if (out.empty() || out.back() != '/') out += '/';
        return out + base;
    }
    return canonical(ref);
#endif
}

}  // namespace

void initialize_sequence_for_context(context::Context& ctx) {
    const std::string dir = context_dir(ctx.name());
    if (dir.empty()) return;
    unsigned max_seq = 0;
    for (const auto& name : list_files(dir)) {
        // 只认 `<6 位序号>-<流>.txt`：这是本工具自己的命名格式。
        if (name.size() < 6) continue;
        bool all_digits = true;
        unsigned seq = 0;
        for (size_t i = 0; i < 6; ++i) {
            if (name[i] < '0' || name[i] > '9') { all_digits = false; break; }
            seq = seq * 10 + static_cast<unsigned>(name[i] - '0');
        }
        if (!all_digits) continue;
        if (name.size() <= 6 || name[6] != '-') continue;
        if (seq > max_seq) max_seq = seq;
    }
    if (max_seq > 0) ctx.raise_spill_seq_floor(max_seq);
}

void remove_context_dir(const std::string& key) {
    const std::string dir = context_dir(key);
    if (dir.empty()) return;
    for (const auto& name : list_files(dir)) {
        runtime_paths::remove_file(join(dir, name));
    }
#ifdef _WIN32
    _wrmdir(std::filesystem::u8path(dir).c_str());
#else
    rmdir(dir.c_str());
#endif
}

std::string path_for(const std::string& session, const std::string& tag, unsigned seq) {
    char name[128];
    std::snprintf(name, sizeof(name), "%06u-%s.txt", seq, tag.c_str());
    return join(join(root(), session_dir_name(session)), name);
}

/// 把 `tmp` 原子地换成 `dst`。**目标已存在时必须覆盖** —— 用 `std::rename` 会失败
/// （Windows 的 CRT `rename` 拒绝覆盖），症状是"应用重启后序号又从 1 开始，撞上上次
/// 留下的同名文件，于是大输出直接报写盘失败"。NTFS 上 `MoveFileExW` 带
/// `MOVEFILE_REPLACE_EXISTING` 是原子替换，正好是这个语义。
bool replace_file(const std::string& tmp, const std::string& dst) {
#ifdef _WIN32
    const std::wstring wtmp = subprocess::utf8_to_wide(tmp);
    const std::wstring wdst = subprocess::utf8_to_wide(dst);
    if (wtmp.empty() || wdst.empty()) return false;
    return MoveFileExW(wtmp.c_str(), wdst.c_str(),
                       MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
#else
    return std::rename(tmp.c_str(), dst.c_str()) == 0;
#endif
}

Written write_for_context(context::Context& ctx, const std::string& session,
                          const std::string& tag, const std::string& content) {
  Written w;
  const std::string dir = join(root(), session_dir_name(session));
  if (!make_dirs(dir)) {
    w.error = "无法创建 spill 目录：" + dir + "（" + last_os_error() + "）";
    return w;
  }
  // 取号走该上下文自己的原子计数器：两个线程同时调用也不会拿到同一个序号。
  const unsigned seq = ctx.next_spill_seq();
  const std::string final_path = path_for(session, tag, seq);
  const std::string tmp_path = final_path + ".tmp";

  FILE* f = runtime_paths::open_file(tmp_path, "wb");
  if (!f) {
    w.error = "无法打开 spill 临时文件：" + tmp_path + "（" + last_os_error() + "）";
    return w;
  }
  const size_t budget = (g_fail_after == kNoInjectedFailure)
                            ? content.size()
                            : std::min(content.size(), g_fail_after);
  const size_t written = std::fwrite(content.data(), 1, budget, f);
  bool ok = (std::fflush(f) == 0);
  if (std::fclose(f) != 0) ok = false;
  if (!ok || written != budget || budget != content.size()) {
    runtime_paths::remove_file(tmp_path);
    if (budget != content.size() && ok) {
      w.error = "写入 spill 文件失败：" + tmp_path + "（模拟写盘中断：只写出 " +
                std::to_string(written) + " / " + std::to_string(content.size()) + " 字节）";
    } else {
      w.error = "写入 spill 文件失败：" + tmp_path + "（" + last_os_error() + "）";
    }
    return w;
  }
  if (!replace_file(tmp_path, final_path)) {
    runtime_paths::remove_file(tmp_path);
    w.error = "无法把 spill 临时文件改名到：" + final_path + "（" + last_os_error() + "）";
    return w;
  }
  w.ok = true;
  w.path = final_path;
  w.bytes = content.size();
  return w;
}

Written write(const std::string& session, const std::string& tag, const std::string& content) {
  return write_for_context(context::Context::current(), session, tag, content);
}

bool is_valid_utf8(const std::string& s) {
    size_t i = 0;
    while (i < s.size()) {
        const unsigned char b = static_cast<unsigned char>(s[i]);
        size_t len = 0;
        if (b < 0x80) {
            ++i;
            continue;
        } else if ((b & 0xE0) == 0xC0) {
            len = 2;
        } else if ((b & 0xF0) == 0xE0) {
            len = 3;
        } else if ((b & 0xF8) == 0xF0) {
            len = 4;
        } else {
            return false;  // 续字节出现在这里，或 0xF8 以上
        }
        if (i + len > s.size()) return false;
        for (size_t k = 1; k < len; ++k) {
            if ((static_cast<unsigned char>(s[i + k]) & 0xC0) != 0x80) return false;
        }
        // 过长编码 / 代理区 / 超出 U+10FFFF
        const unsigned char b1 = static_cast<unsigned char>(s[i + 1]);
        if (len == 2 && b < 0xC2) return false;
        if (len == 3) {
            if (b == 0xE0 && b1 < 0xA0) return false;
            if (b == 0xED && b1 > 0x9F) return false;
        }
        if (len == 4) {
            if (b == 0xF0 && b1 < 0x90) return false;
            if (b == 0xF4 && b1 > 0x8F) return false;
            if (b > 0xF4) return false;
        }
        i += len;
    }
    return true;
}

size_t char_count(const std::string& s) {
    size_t n = 0;
    for (size_t i = 0; i < s.size(); ++i)
        if (is_char_start(s, i)) ++n;
    return n;
}

std::string head_chars(const std::string& s, size_t n) {
    if (n == 0) return std::string();
    size_t seen = 0;
    for (size_t i = 0; i < s.size(); ++i) {
        if (!is_char_start(s, i)) continue;
        if (seen == n) return s.substr(0, i);
        ++seen;
    }
    return s;
}

std::string tail_chars(const std::string& s, size_t n) {
    if (n == 0) return std::string();
    size_t seen = 0;
    for (size_t i = s.size(); i > 0;) {
        --i;
        if (!is_char_start(s, i)) continue;
        ++seen;
        if (seen == n) return s.substr(i);
    }
    return s;
}

std::string read_request(const context::Context& ctx, const std::string& request_json) {
    json req;
    try {
        req = json::parse(request_json.empty() ? "{}" : request_json);
    } catch (const std::exception& e) {
        return fail(std::string("请求不是合法的 JSON：") + e.what());
    }
    if (!req.is_object()) return fail("请求必须是一个 JSON 对象");
    if (!req.contains("ref") || !req["ref"].is_string())
        return fail("缺少 ref（spill 引用）");

    const std::string ref = req["ref"].get<std::string>();
    const long long offset = int_field(req, "offset", 0, 0);
    const long long preview = int_field(req, "preview_chars", 1000, 1);
    const long long default_limit =
        preview > std::numeric_limits<long long>::max() / 2
            ? std::numeric_limits<long long>::max()
            : preview * 2;
    long long limit = int_field(req, "limit", default_limit, 1);
    bool limit_clamped = false;
    if (req.contains("max_limit_bytes") && !req["max_limit_bytes"].is_null()) {
        const long long max_limit = int_field(req, "max_limit_bytes", 0, 1);
        if (max_limit > 0 && limit > max_limit) {
            limit = max_limit;
            limit_clamped = true;
        }
    }

    // ① 根目录得能读（不可读时给一条与其它情况都不同的说法）
    const std::string root_dir = root();
    if (!dir_readable(root_dir)) {
        return fail("spill 根目录不可读：" + root_dir + "（" + last_os_error() + "）");
    }

    // ② 引用必须落在 spill 根目录之内 —— 先规范化再比前缀，不许被 `..` 绕过
    const std::string want = normalize_ref(ref);
    if (want.empty()) return fail("引用无法解析为绝对路径：" + ref);
    const std::string base = canonical(root_dir);
    if (base.empty()) return fail("spill 根目录无法解析为绝对路径：" + root_dir);
    if (!is_inside(want, base)) return fail("引用不在 spill 根目录内：" + ref);

    // ③ 而且只能落在**该上下文自己的目录**里。`<乙>/../<甲>/文件` 规范化之后
    //    落在甲目录，这里必须拒绝 —— 只看根目录前缀会把它放过去。
    const std::string own_dir = canonical(context_dir(ctx.name()));
    if (own_dir.empty()) {
        return fail("spill 上下文目录无法解析为绝对路径：" + context_dir(ctx.name()));
    }
    if (!is_inside(want, own_dir)) {
        return fail("引用不属于该上下文的目录（" + ctx.name() + "）：" + ref);
    }

    // ④ 引用存在（在根与上下文目录都判定之后再看存在性：不存在的引用要报
    //    「引用不存在」，不能被规范化失败误报成越界）
    if (!path_is_file(want)) return fail("引用不存在：" + want);
    FILE* f = runtime_paths::open_file(want, "rb");
    if (!f) return fail("引用不存在：" + want);

    // 获取文件总字节数（不把整份大文件读进内存）
    uint64_t u_total = 0;
#ifdef _WIN32
    if (_fseeki64(f, 0, SEEK_END) != 0) {
        std::fclose(f);
        return fail("无法读取引用长度：" + want);
    }
    const long long pos = _ftelli64(f);
#else
    if (fseeko(f, 0, SEEK_END) != 0) {
        std::fclose(f);
        return fail("无法读取引用长度：" + want);
    }
    const long long pos = static_cast<long long>(ftello(f));
#endif
    if (pos < 0) {
        std::fclose(f);
        return fail("无法读取引用长度：" + want);
    }
    u_total = static_cast<uint64_t>(pos);
    const long long total = static_cast<long long>(u_total);

    // ④ 区间越界（严格无符号无溢出校验：绝不静默截断或返回空成功）
    const uint64_t u_offset = static_cast<uint64_t>(offset);
    const uint64_t u_limit = static_cast<uint64_t>(limit);
    if (u_offset > u_total || u_limit > u_total - u_offset) {
        std::fclose(f);
        return fail("读取区间越界：offset=" + std::to_string(offset) + " limit=" +
                    std::to_string(limit) + " total_bytes=" + std::to_string(total));
    }

    // 仅定位到 lookbehind 起点并读取所需切片（前置最多 3 字节用于前向边界回退，
    // 若末尾小于总长则多读最多 3 字节用于校验 UTF-8 字符边界及前向回退）。
    const uint64_t lookbehind_start = u_offset >= 3 ? (u_offset - 3) : 0;
    const size_t lookbehind = static_cast<size_t>(u_offset - lookbehind_start);
    const uint64_t tail_avail = u_total - (u_offset + u_limit);
    const bool need_lookahead = tail_avail > 0;
    const size_t lookahead = static_cast<size_t>(std::min<uint64_t>(3, tail_avail));
    const size_t want_read = lookbehind + static_cast<size_t>(u_limit) + lookahead;
#ifdef _WIN32
    if (_fseeki64(f, static_cast<long long>(lookbehind_start), SEEK_SET) != 0) {
        std::fclose(f);
        return fail("无法定位引用偏移：" + want);
    }
#else
    if (fseeko(f, static_cast<off_t>(lookbehind_start), SEEK_SET) != 0) {
        std::fclose(f);
        return fail("无法定位引用偏移：" + want);
    }
#endif
    std::string buf(want_read, '\0');
    size_t got_total = 0;
    while (got_total < want_read) {
        const size_t n = std::fread(&buf[got_total], 1, want_read - got_total, f);
        if (n == 0) break;
        got_total += n;
    }
    std::fclose(f);
    if (got_total < lookbehind + static_cast<size_t>(u_limit)) {
        const uint64_t readable = got_total > lookbehind ? (got_total - lookbehind) : 0;
        return fail("读取区间越界：offset=" + std::to_string(offset) + " limit=" +
                    std::to_string(limit) + " total_bytes=" + std::to_string(u_offset + readable));
    }
    buf.resize(got_total);

    // ⑤ 切点必须落在字符边界上（否则返回的会是半个字符），失败时提供确定性的最近合法偏移。
    // 若本次 limit 是由宿主窗口上限夹紧的，则自动向前回退到合法 UTF-8 边界避免误报。
    const size_t slice_start = lookbehind;
    uint64_t effective_limit = u_limit;
    size_t slice_end = slice_start + static_cast<size_t>(effective_limit);
    if (u_offset > 0 && static_cast<size_t>(effective_limit) > 0 && !is_char_start(buf, slice_start)) {
        size_t back = 1;
        while (back <= lookbehind && !is_char_start(buf, slice_start - back)) ++back;
        const uint64_t nearest =
            (back <= lookbehind) ? (u_offset - back) : (u_offset - lookbehind);
        return json{{"ok", false},
                    {"error", "切点落在多字节字符中间：offset=" + std::to_string(offset)},
                    {"nearest_valid_offset", static_cast<long long>(nearest)}}
            .dump(-1, ' ', false, json::error_handler_t::replace);
    }
    if (need_lookahead && buf.size() > slice_end && !is_char_start(buf, slice_end)) {
        size_t back = 1;
        const size_t max_back = std::min<size_t>(3, static_cast<size_t>(effective_limit));
        while (back <= max_back && !is_char_start(buf, slice_end - back)) ++back;
        uint64_t nearest = u_offset;
        if (back <= max_back && is_char_start(buf, slice_end - back)) {
            nearest = u_offset + effective_limit - back;
        }
        // If limit was smaller than the single code point starting at u_offset, advance to its end.
        if (nearest <= u_offset) {
            size_t fwd = 1;
            while (fwd < lookahead && slice_end + fwd < buf.size() &&
                   !is_char_start(buf, slice_end + fwd)) {
                ++fwd;
            }
            nearest = u_offset + effective_limit + fwd;
            if (nearest > u_total) nearest = u_total;
        }
        if (limit_clamped && nearest > u_offset) {
            effective_limit = nearest - u_offset;
            slice_end = slice_start + static_cast<size_t>(effective_limit);
        } else {
            return json{{"ok", false},
                        {"error", "区间末尾落在多字节字符中间：offset+limit=" +
                                      std::to_string(u_offset + effective_limit)},
                        {"nearest_valid_offset", static_cast<long long>(nearest)}}
                .dump(-1, ' ', false, json::error_handler_t::replace);
        }
    }

    const std::string slice = buf.substr(slice_start, static_cast<size_t>(effective_limit));
    const json next_offset =
        (u_offset + effective_limit < u_total)
            ? json(static_cast<long long>(u_offset + effective_limit))
            : json(nullptr);
    json out = {{"ok", true},
                {"text", slice},
                {"bytes_read", static_cast<long long>(slice.size())},
                {"total_bytes", total},
                {"next_offset", next_offset}};
    if (limit_clamped) {
        out["limit_clamped"] = true;
    }
    return out.dump(-1, ' ', false, json::error_handler_t::replace);
}

namespace {

/// 把不合法的 UTF-8 字节换成替换字符；顺便把 CRLF 归一成 LF（发给模型的文本用
/// LF 更省 token，也免得同一段内容出现两种换行）。**不丢内容、不崩**。
///
/// 只在"拼内联预览"这一步用；spill 文件里写的是原始字节（见 `shape_stream` 的
/// 不变量 ②）。
std::string sanitize_utf8(const std::string& in) {
  std::string out;
  out.reserve(in.size());
  size_t i = 0;
  auto is_cont = [](unsigned char b) { return (b & 0xC0) == 0x80; };
  while (i < in.size()) {
    const unsigned char b = static_cast<unsigned char>(in[i]);
    size_t len = 0;
    if (b < 0x80) {
      len = 1;
    } else if ((b & 0xE0) == 0xC0) {
      len = 2;
    } else if ((b & 0xF0) == 0xE0) {
      len = 3;
    } else if ((b & 0xF8) == 0xF0) {
      len = 4;
    }
    bool ok = len > 0 && i + len <= in.size();
    if (ok) {
      for (size_t k = 1; k < len; ++k) {
        if (!is_cont(static_cast<unsigned char>(in[i + k]))) {
          ok = false;
          break;
        }
      }
      if (ok && len == 2 && b < 0xC2) ok = false;  // 过长编码不接受
      if (ok && len == 3 && b == 0xE0 && static_cast<unsigned char>(in[i + 1]) < 0xA0) ok = false;
      if (ok && len == 4 && b == 0xF0 && static_cast<unsigned char>(in[i + 1]) < 0x90) ok = false;
    }
    if (ok) {
      out.append(in, i, len);
      i += len;
    } else {
      out += "\xEF\xBF\xBD";  // U+FFFD
      i += 1;
    }
  }
  std::string normalized;
  normalized.reserve(out.size());
  for (size_t k = 0; k < out.size(); ++k) {
    if (out[k] == '\r' && k + 1 < out.size() && out[k + 1] == '\n') continue;
    normalized += out[k];
  }
  return normalized;
}

}  // namespace

std::string preview_text(const std::string& s) { return sanitize_utf8(s); }

StreamShape shape_stream(context::Context& ctx, const std::string& raw, size_t preview_chars,
                         const std::string& session, const char* tag,
                         Written* written_out) {
  StreamShape r;
  const Written w = write_for_context(ctx, session, tag, raw);
  if (written_out) *written_out = w;
  if (!w.ok) {
    // 写盘失败：先把能给的给出去，形态交给调用方判断。
    r.inline_text = sanitize_utf8(raw);
    return r;
  }
  const size_t total = w.bytes;
  const size_t chars = char_count(raw);
  const size_t threshold =
      preview_chars > std::numeric_limits<size_t>::max() / 2
          ? std::numeric_limits<size_t>::max()
          : preview_chars * 2;
  if (chars <= threshold) {
    // 内联全文：不出现任何"省略"字样（否则省略量会是 0 或负数）
    r.inline_text = sanitize_utf8(raw);
    r.truncated = false;
    r.envelope = {{"ref", w.path},
                  {"total_bytes", total},
                  {"omitted_bytes", 0},
                  {"head", raw},
                  {"tail", ""}};
    return r;
  }

  const std::string head = head_chars(raw, preview_chars);
  const std::string tail = tail_chars(raw, preview_chars);
  const size_t covered = head.size() + tail.size();
  const size_t omitted = total > covered ? total - covered : 0;
  r.truncated = true;
  r.envelope = {{"ref", w.path},
                {"total_bytes", total},
                {"omitted_bytes", omitted},
                {"head", head},
                {"tail", tail}};

  // 省略说明写在**头尾之间**：动态拼接避免长群聊路径被定长缓冲截断。
  std::ostringstream how;
  how << "[... " << omitted << " bytes omitted of " << total << "; full output: " << w.path
      << " — read it back with read_spill (ref, offset=" << head.size() << ", limit=" << omitted
      << ")]";
  r.inline_text = sanitize_utf8(head) + "\n" + how.str() + "\n" + sanitize_utf8(tail);
  return r;
}

}  // namespace spill
