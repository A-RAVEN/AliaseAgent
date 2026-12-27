#include "command_tool.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>

#include "subprocess.h"
#include "spill.h"
#include "tools.h"
#include "context.h"

#ifdef _WIN32
#include <windows.h>
#else
#include <sys/stat.h>
#include <unistd.h>
#endif

using nlohmann::json;

namespace command_tool {

namespace {

/// UTF-8 输出钉成不带 BOM 的 UTF-8；用 `; ` 与命令接在同一行，好让 PowerShell
/// 报错时的行号仍对应调用方命令的行号（前缀与命令之间**不许插换行**）。
const char* kEncodingPreamble =
    "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); "
    "$OutputEncoding = [System.Text.UTF8Encoding]::new($false); ";

// ---------------------------------------------------------------------------
// 可执行文件解析
// ---------------------------------------------------------------------------

#ifdef _WIN32
/// UTF-8 → UTF-16。**复用 `subprocess` 里那一份，不要在这里另写一个** ——
/// 我手写过一版（把每个字节当成一个码元），它是错的，表现是"目录明明存在却报
/// 不存在"，查了很久。工作区里完全可能有中文路径，而 `GetFileAttributesA`
/// 这类 ANSI 接口在中文名下会失败。
std::wstring to_wide(const std::string& s) { return subprocess::utf8_to_wide(s); }

/// 正斜杠换成原生反斜杠：`GetFileAttributesW` / `CreateProcess` 这类接口只认
/// Windows 原生分隔符，而 `tools::resolve` 给的是正斜杠规范形。
std::string to_native(const std::string& path) {
  std::string out = path;
  for (auto& c : out)
    if (c == '/') c = '\\';
  return out;
}
#endif

bool file_exists(const std::string& path) {
#ifdef _WIN32
  const std::wstring w = to_wide(to_native(path));
  return !w.empty() && GetFileAttributesW(w.c_str()) != INVALID_FILE_ATTRIBUTES;
#else
  return access(path.c_str(), X_OK) == 0;
#endif
}

bool is_directory(const std::string& path) {
#ifdef _WIN32
  const std::wstring w = to_wide(to_native(path));
  if (w.empty()) return false;
  const DWORD attr = GetFileAttributesW(w.c_str());
  if (attr != INVALID_FILE_ATTRIBUTES) {
    return (attr & FILE_ATTRIBUTE_DIRECTORY) != 0;
  }
  // 备用探针：极少数情况下 `GetFileAttributesW` 会对一个确实存在的目录返回
  // "不存在"，而同一个路径用 `CreateFileW` 打开是成功的。多问一句不花钱，能少一类
  // "目录明明在却被拒"的假阴性（本机排查这一类问题时被它误导过很久）。
  HANDLE h = CreateFileW(w.c_str(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                         OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, nullptr);
  if (h == INVALID_HANDLE_VALUE) return false;
  BY_HANDLE_FILE_INFORMATION info = {};
  const bool ok = GetFileInformationByHandle(h, &info) != 0;
  CloseHandle(h);
  return ok && (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
#else
  struct stat st;
  return stat(path.c_str(), &st) == 0 && S_ISDIR(st.st_mode);
#endif
}

/// 按固定顺序找一个 PowerShell：先 PowerShell 7 的两处安装位置，再 PATH 里的
/// `pwsh.exe`，最后是 Windows PowerShell 5.1。四处都没有就返回空串
/// （**不许**换成 cmd 或 bash —— 方言固定是 PowerShell）。
std::string resolve_powershell() {
#ifdef _WIN32
  auto env = [](const wchar_t* name) -> std::string {
    const DWORD needed = GetEnvironmentVariableW(name, nullptr, 0);
    if (needed == 0) return std::string();
    std::wstring buf(needed, L'\0');
    const DWORD n = GetEnvironmentVariableW(name, buf.data(), needed);
    if (n == 0 || n >= needed) return std::string();
    buf.resize(n);
    return subprocess::wide_to_utf8(buf);
  };
  const std::string pf = env(L"ProgramFiles");
  const std::string pf86 = env(L"ProgramFiles(x86)");
  if (!pf.empty() && file_exists(pf + "\\PowerShell\\7\\pwsh.exe")) {
    return pf + "\\PowerShell\\7\\pwsh.exe";
  }
  if (!pf86.empty() && file_exists(pf86 + "\\PowerShell\\7\\pwsh.exe")) {
    return pf86 + "\\PowerShell\\7\\pwsh.exe";
  }
  const std::string path = env(L"PATH");
  size_t start = 0;
  while (start <= path.size()) {
    const size_t sep = path.find(';', start);
    const std::string dir =
        path.substr(start, sep == std::string::npos ? std::string::npos : sep - start);
    if (!dir.empty()) {
      const std::string cand = dir + "\\pwsh.exe";
      if (file_exists(cand)) return cand;
    }
    if (sep == std::string::npos) break;
    start = sep + 1;
  }
  const std::string system_root = env(L"SystemRoot");
  const std::string fallback =
      (system_root.empty() ? std::string("C:\\Windows") : system_root) +
      "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
  if (file_exists(fallback)) return fallback;
  return "";
#else
  for (const char* c : {"/usr/bin/pwsh", "/usr/local/bin/pwsh", "/usr/bin/powershell"}) {
    if (file_exists(c)) return c;
  }
  return "";
#endif
}

// ---------------------------------------------------------------------------
// 小工具：取配置值
// ---------------------------------------------------------------------------

long long int_field(const json& req, const char* key, long long fallback,
                    long long minimum = 1) {
  if (!req.contains(key)) return fallback;
  const json& v = req[key];
  if (!v.is_number_integer() && !v.is_number_float()) return fallback;
  const long long n = v.get<long long>();
  return n < minimum ? fallback : n;
}

}  // namespace

std::vector<std::string> build_invocation(const std::string& shell,
                                          const std::string& command) {
  return {shell, "-NoLogo", "-NoProfile", "-NonInteractive", "-Command",
          std::string(kEncodingPreamble) + command};
}

std::string run_command(const std::string& request_json) {
  json req;
  try {
    req = json::parse(request_json.empty() ? "{}" : request_json);
  } catch (const std::exception& e) {
    return json{{"ok", false},
                {"error", std::string("请求不是合法的 JSON：") + e.what()}}
        .dump();
  }
  if (!req.is_object()) {
    return json{{"ok", false}, {"error", "请求必须是一个 JSON 对象"}}.dump();
  }

  const std::string command = req.value("command", std::string());
  if (command.empty()) {
    return json{{"ok", false}, {"error", "command 不能为空"}}.dump();
  }

  // ---- 工作目录：相对当前工作区解析，越界拒绝（连命令都不执行）----
  std::string workdir = tools::workspace();
#ifdef _WIN32
  workdir = to_native(workdir);
#endif
  const std::string requested_dir = req.value("workdir", std::string());
  if (!requested_dir.empty()) {
    std::string requested_native = requested_dir;
#ifdef _WIN32
    requested_native = to_native(requested_native);
#endif
    const std::string resolved = tools::resolve(requested_native);
    if (resolved.empty()) {
      return json{{"ok", false},
                  {"error", "工作目录无法解析：" + requested_dir +
                                "（相对路径按当前工作区解析）"}}
          .dump();
    }
    if (!tools::is_within_workspace(resolved)) {
      return json{{"ok", false},
                  {"error", "工作目录不允许在工作区之外：" + requested_dir}}
          .dump();
    }
    if (!is_directory(resolved)) {
      return json{{"ok", false}, {"error", "工作目录不存在或不是目录：" + resolved}}.dump();
    }
    workdir = resolved;
#ifdef _WIN32
    workdir = to_native(workdir);
#endif
  }

  // ---- 可执行文件 ----
  const std::string shell = resolve_powershell();
  if (shell.empty()) {
    return json{{"ok", false},
                {"error",
                 "找不到 PowerShell：已依次查找 PowerShell 7 的两处安装位置、PATH 里的 "
                 "pwsh.exe、以及 Windows PowerShell 5.1，四处都不存在。本工具只执行 "
                 "PowerShell 方言的命令，不会改用别的解释器。"}}
        .dump();
  }

  const auto grace = int_field(req, "grace_ms", 5000);
  subprocess::Options opts;
  opts.cwd = workdir;
  opts.extra_env = {{"NO_COLOR", "1"}, {"PAGER", "cat"}, {"GIT_PAGER", "cat"}};
  return launch(context::Context::current(), build_invocation(shell, command), opts,
                command, req.value("_job", ""), req.value("_scope", ""),
                grace > 600000 ? 5000 : grace,
                int_field(req, "preview_chars", spill::kDefaultPreviewChars));
}

}  // namespace command_tool
