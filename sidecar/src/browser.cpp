#include "runtime_paths.h"
#include "browser.h"
#include "context.h"
#include "tools.h"
#include "logger.h"
#include "subprocess.h"
#include <nlohmann/json.hpp>
#include <string>
#include <vector>
#include <map>
#include <thread>
#include <mutex>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>

#ifdef _WIN32
#include <windows.h>
#include <tlhelp32.h>
#endif

using json = nlohmann::json;

namespace browser {

// Per-command response timeout: browser ops (goto/click) use OP_TIMEOUT_SEC=30s
// in the worker; give the sidecar a little headroom.
static const long BROWSER_RESPONSE_TIMEOUT_MS = 60000L;
// One-shot availability probe timeout (seconds). Raised from 30s: the probe
// cold-launches a headless Edge per call (the worker's `available` path), which
// under real-desktop load can exceed 30s and spuriously report "unavailable" —
// the root of live runs being skipped with `browser probe did not run` (12.2).
static const long AVAILABLE_TIMEOUT_SEC = 60L;
// One-shot probe attempts before concluding unavailable: the first probe may
// time out under load; retry once before accepting a transient failure as fact.
static const int AVAILABLE_PROBE_ATTEMPTS = 2;

// ============================================================================
// Python availability (cached once via std::call_once with verified binary)
// ============================================================================

static std::once_flag g_python_once;
static std::string g_python_bin;
#ifdef _WIN32
static const char* PYTHON_BINARIES[] = {"python", "python3", nullptr};
#else
static const char* PYTHON_BINARIES[] = {"python3", "python", nullptr};
#endif

static const std::string& detect_python_bin() {
  std::call_once(g_python_once, []() {
    for (int i = 0; PYTHON_BINARIES[i] != nullptr; ++i) {
      std::string cmd = std::string(PYTHON_BINARIES[i]) + " --version";
#ifdef _WIN32
      FILE* fp = _popen(cmd.c_str(), "r");
#else
      FILE* fp = popen(cmd.c_str(), "r");
#endif
      if (fp) {
        char buf[128] = {0};
        bool got = fgets(buf, sizeof(buf), fp) && buf[0] != '\0';
        int ret = -1;
#ifdef _WIN32
        ret = _pclose(fp);
#else
        ret = pclose(fp);
#endif
        if (got && ret == 0) {
          g_python_bin = PYTHON_BINARIES[i];
          LOG_INFO("browser: python detected: " + std::string(buf));
          return;
        }
      }
    }
    LOG_WARN("browser: python not found on PATH");
  });
  return g_python_bin;
}

// ============================================================================
// Script path resolution (browser_worker.py), mirroring web_fetch
// ============================================================================

static std::string resolve_script_path() {
  if (auto file = runtime_paths::release_file("scripts/browser_worker.py")) return *file;
  std::string dir;
#ifdef _WIN32
  wchar_t dll_path[MAX_PATH] = {0};
  HMODULE hModule = nullptr;
  static int dummy = 0;
  GetModuleHandleExW(
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    reinterpret_cast<LPCWSTR>(&dummy), &hModule);
  if (hModule && GetModuleFileNameW(hModule, dll_path, MAX_PATH) > 0) {
    dir = subprocess::wide_to_utf8(dll_path);
  }
#else
  char dll_path[4096] = {0};
  FILE* maps = fopen("/proc/self/maps", "r");
  if (maps) {
    char line[4096];
    while (fgets(line, sizeof(line), maps)) {
      if (strstr(line, "sidecar.so") || strstr(line, "libsidecar")) {
        char* path_start = strchr(line, '/');
        if (path_start) {
          char* end = strchr(path_start, '\n');
          if (end) *end = '\0';
          snprintf(dll_path, sizeof(dll_path), "%s", path_start);
          break;
        }
      }
    }
    fclose(maps);
  }
  if (dll_path[0] != '\0') dir = dll_path;
#endif
  if (!dir.empty()) {
    size_t last_sep = dir.find_last_of("\\/");
    if (last_sep != std::string::npos) dir = dir.substr(0, last_sep);
  }
  const char* suffixes[] = {
    "/../scripts/browser_worker.py",
    "/scripts/browser_worker.py",
    "/../share/aliasagent/scripts/browser_worker.py",
    "/share/aliasagent/scripts/browser_worker.py",
  };
  for (const auto* suffix : suffixes) {
    std::string candidate = dir + suffix;
    if (FILE* f = runtime_paths::open_file(candidate, "r")) {
      fclose(f);
      return candidate;
    }
  }
  const char* cwd_suffixes[] = {"scripts/browser_worker.py", "../scripts/browser_worker.py"};
  for (const char* c : cwd_suffixes) {
    if (FILE* f = runtime_paths::open_file(c, "r")) {
      fclose(f);
      return c;
    }
  }
  LOG_WARN("browser: browser_worker.py not found");
  return "scripts/browser_worker.py";  // best guess; launch will fail if missing
}

// ============================================================================
// Persistent worker handle (Windows). Thread-unsafe globals are guarded by
// g_cmd_mutex for send_command; the stderr drain runnss on its own thread.
// ============================================================================

#ifdef _WIN32
static HANDLE g_proc = nullptr;
static HANDLE g_job = nullptr;
static HANDLE g_stdin_wr = nullptr;   // parent -> child stdin
static HANDLE g_stdout_rd = nullptr;  // child stdout -> parent
static HANDLE g_stderr_rd = nullptr;  // child stderr -> parent
static bool g_in_job = false;
static std::thread g_stderr_thread;
static std::atomic<bool> g_alive{false};
// 子进程代次：每次 start_worker 成功都推进一格。上下文记录自己浏览器会话所属
// 的代次；代次一变，说明页面已经随旧进程消失，必须先收到一次 dead:true。
static std::atomic<std::uint64_t> g_worker_generation{0};
// 锁顺序固定为「生命周期锁 → 命令锁」：存活检查、启停、句柄替换、代次推进都在
// 生命周期锁内完成，命令的读写再取命令锁。反过来拿就会死锁。
static std::mutex g_lifecycle_mutex;
static std::mutex g_cmd_mutex;

// Availability-probe cache (12.2): remember ONLY an authoritative success so a
// repeated probe never re-cold-launches a headless Edge. A `available:false`
// answer is deliberately NOT cached — it can be a genuine absence OR a transient
// load-induced cold-launch timeout the worker collapsed to false; caching it
// would permanently under-declare the tool (the 12.2 mistake this guards
// against). So g_probe_known is set only when the worker confirmed available.
// Dedicated mutex for availability probe cache (never nested with g_lifecycle_mutex).
static std::mutex g_probe_mutex;
static bool g_probe_known = false;
static bool g_probe_available = false;
static std::string g_probe_channel;

static bool worker_running() {
  if (g_proc == nullptr) return false;
  DWORD code = 0;
  if (!GetExitCodeProcess(g_proc, &code)) return false;
  return code == STILL_ACTIVE;
}

// change browser-headless-panel D7：按 parent 关系回收 worker 的**整棵进程树**。
//
// headless 仍然起 Edge 进程，而 Edge 是 python worker 的孙进程。当宿主自己已经在一个
// job 里时 `AssignProcessToJobObject` 会失败（g_in_job=false）：此时
// `TerminateJobObject` 无效，只杀 python 会留下 Edge 子/孙进程成为孤儿（台账 #9 的
// 孙进程拓扑）。所以这里用 Toolhelp 快照按 ParentProcessID 收集整棵树，再从最深的
// 一层往上 TerminateProcess —— 不依赖 job，in_job 两种路径都做同一次兜底清扫。
//
// 只在停我们**自己的** worker 时调用；快照与 OpenProcess 之间理论上存在 PID 复用
// 窗口（毫秒级、且目标是我们刚死的 worker 的后代），按“先收集再深到浅”执行把窗口
// 压到最小。
static void terminate_descendant_processes_impl(DWORD root_pid, int* terminated_out) {
  if (root_pid == 0) return;
  std::map<DWORD, std::vector<DWORD>> children;
  HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
  if (snapshot == INVALID_HANDLE_VALUE) return;
  PROCESSENTRY32W entry = {};
  entry.dwSize = sizeof(entry);
  if (Process32FirstW(snapshot, &entry)) {
    do {
      children[entry.th32ParentProcessID].push_back(entry.th32ProcessID);
    } while (Process32NextW(snapshot, &entry));
  }
  CloseHandle(snapshot);

  std::vector<DWORD> descendants;
  std::vector<DWORD> frontier{root_pid};
  while (!frontier.empty()) {
    const DWORD parent = frontier.back();
    frontier.pop_back();
    const auto it = children.find(parent);
    if (it == children.end()) continue;
    for (const DWORD child : it->second) {
      descendants.push_back(child);
      frontier.push_back(child);
    }
  }
  if (descendants.empty()) return;
  LOG_INFO("browser: terminating " + std::to_string(descendants.size()) +
           " descendant process(es) of the worker (orphan sweep)");
  int terminated = 0;
  // BFS 顺序是父先于子；倒序即“先杀最深的一层”，父进程不会在子进程之前消失。
  for (auto it = descendants.rbegin(); it != descendants.rend(); ++it) {
    HANDLE process = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, FALSE, *it);
    if (process == nullptr) continue;
    TerminateProcess(process, 1);
    WaitForSingleObject(process, 1000);
    CloseHandle(process);
    ++terminated;
  }
  if (terminated_out != nullptr) *terminated_out = terminated;
}

static void terminate_descendant_processes(DWORD root_pid) {
  terminate_descendant_processes_impl(root_pid, nullptr);
}

// Caller must hold g_lifecycle_mutex (and optionally g_cmd_mutex).
// Never acquires g_lifecycle_mutex or g_cmd_mutex itself.
static void stop_worker() {
  g_alive = false;
  if (g_stdin_wr) { CloseHandle(g_stdin_wr); g_stdin_wr = nullptr; }  // EOF -> worker exits
  if (g_proc) {
    // Give the worker a brief grace window to exit on stdin EOF, then terminate
    // the entire descendant tree and the worker process BEFORE joining
    // g_stderr_thread so a hung child holding stderr open can never deadlock
    // stop_worker(). Keep g_proc open until AFTER join() because stderr_drain
    // queries worker_running().
    if (WaitForSingleObject(g_proc, 150) != WAIT_OBJECT_0) {
      terminate_descendant_processes(GetProcessId(g_proc));
      if (g_in_job && g_job) { TerminateJobObject(g_job, 1); }
      else { TerminateProcess(g_proc, 1); }
      WaitForSingleObject(g_proc, 2000);
    } else {
      terminate_descendant_processes(GetProcessId(g_proc));
    }
  }
  if (g_stderr_thread.joinable()) g_stderr_thread.join();
  if (g_proc) { CloseHandle(g_proc); g_proc = nullptr; }
  if (g_stdout_rd) { CloseHandle(g_stdout_rd); g_stdout_rd = nullptr; }
  if (g_stderr_rd) { CloseHandle(g_stderr_rd); g_stderr_rd = nullptr; }
  if (g_job) { CloseHandle(g_job); g_job = nullptr; }
  g_in_job = false;
}

// Process-exit cleanup for the persistent worker: acquire g_lifecycle_mutex so
// teardown is serialized with any concurrent worker lifecycle operation.
static void shutdown_worker_atexit() {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  stop_worker();
}

static void stderr_drain(HANDLE hPipe) {
  char buf[4096];
  DWORD avail = 0;
  while (true) {
    // Peek for available bytes; if the pipe closed (0 avail + no data) break.
    if (!PeekNamedPipe(hPipe, nullptr, 0, nullptr, &avail, nullptr)) break;
    if (avail == 0) { Sleep(30); if (!worker_running()) break; continue; }
    DWORD rd = 0;
    DWORD to_read = (avail < sizeof(buf) - 1) ? avail : sizeof(buf) - 1;
    if (!ReadFile(hPipe, buf, to_read, &rd, nullptr) || rd == 0) break;
    buf[rd] = '\0';
    // Route each line into sidecar.log VERBATIM so the machine-readable
    // `browser-record:` line appears intact for test attribution.
    std::string chunk(buf, rd);
    size_t nl;
    while ((nl = chunk.find('\n')) != std::string::npos) {
      std::string line = chunk.substr(0, nl);
      if (!line.empty() && line.back() == '\r') line.pop_back();
      if (!line.empty()) LOG_RAW(line);
      chunk.erase(0, nl + 1);
    }
    if (!chunk.empty()) LOG_RAW(chunk);
  }
}

// Read one complete line ('\n'-terminated JSON) from the worker's stdout.
// Returns false on timeout / process death / pipe error.
static bool read_response(std::string& out) {
  char buf[8192];
  std::string acc;
  auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(BROWSER_RESPONSE_TIMEOUT_MS);
  while (true) {
    DWORD avail = 0;
    if (!PeekNamedPipe(g_stdout_rd, nullptr, 0, nullptr, &avail, nullptr)) return false;
    if (avail > 0) {
      DWORD rd = 0;
      DWORD to_read = (avail < sizeof(buf) - 1) ? avail : sizeof(buf) - 1;
      if (!ReadFile(g_stdout_rd, buf, to_read, &rd, nullptr) || rd == 0) return false;
      acc.append(buf, rd);
      size_t nl = acc.find('\n');
      while (nl != std::string::npos) {
        // Return the first line; keep any extra (shouldn't happen — one line per cmd).
        out = acc.substr(0, nl);
        return true;
      }
    } else {
      if (!worker_running()) return false;
      if (std::chrono::steady_clock::now() >= deadline) { LOG_WARN("browser: response timeout"); return false; }
      Sleep(30);
    }
  }
}

static bool start_worker_argv(const std::vector<std::string>& worker_argv) {
  stop_worker();
  LOG_INFO("browser: starting persistent worker");

  HANDLE hStdinRd = nullptr, hStdinWr = nullptr;
  HANDLE hStdOutRd = nullptr, hStdOutWr = nullptr;
  HANDLE hStdErrRd = nullptr, hStdErrWr = nullptr;
  HANDLE hJob = nullptr;
  auto close_all = [&]() {
    if (hStdinRd) CloseHandle(hStdinRd);
    if (hStdinWr) CloseHandle(hStdinWr);
    if (hStdOutRd) CloseHandle(hStdOutRd);
    if (hStdOutWr) CloseHandle(hStdOutWr);
    if (hStdErrRd) CloseHandle(hStdErrRd);
    if (hStdErrWr) CloseHandle(hStdErrWr);
    if (hJob) CloseHandle(hJob);
  };

  SECURITY_ATTRIBUTES sa = {sizeof(sa), nullptr, TRUE};
  if (!CreatePipe(&hStdinRd, &hStdinWr, &sa, 0) ||
      !CreatePipe(&hStdOutRd, &hStdOutWr, &sa, 0) ||
      !CreatePipe(&hStdErrRd, &hStdErrWr, &sa, 0)) {
    LOG_WARN("browser: pipe creation failed");
    close_all();
    return false;
  }
  SetHandleInformation(hStdinWr, HANDLE_FLAG_INHERIT, 0);
  SetHandleInformation(hStdOutRd, HANDLE_FLAG_INHERIT, 0);
  SetHandleInformation(hStdErrRd, HANDLE_FLAG_INHERIT, 0);

  STARTUPINFOEXW siex = {};
  siex.StartupInfo.cb = sizeof(siex);
  siex.StartupInfo.hStdInput = hStdinRd;
  siex.StartupInfo.hStdOutput = hStdOutWr;
  siex.StartupInfo.hStdError = hStdErrWr;
  siex.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;

  std::vector<char> attr_buf;
  LPPROC_THREAD_ATTRIBUTE_LIST attr_list = nullptr;
  HANDLE inherit_handles[3] = {hStdinRd, hStdOutWr, hStdErrWr};
  SIZE_T attr_size = 0;
  InitializeProcThreadAttributeList(nullptr, 1, 0, &attr_size);
  if (attr_size > 0) {
    attr_buf.resize(attr_size);
    auto candidate = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(attr_buf.data());
    if (InitializeProcThreadAttributeList(candidate, 1, 0, &attr_size)) {
      if (UpdateProcThreadAttribute(candidate, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                                    inherit_handles, sizeof(inherit_handles), nullptr, nullptr)) {
        attr_list = candidate;
        siex.lpAttributeList = attr_list;
      } else {
        DeleteProcThreadAttributeList(candidate);
      }
    }
  }

  hJob = CreateJobObjectW(nullptr, nullptr);
  if (hJob) {
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION jeli = {};
    jeli.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(hJob, JobObjectExtendedLimitInformation, &jeli, sizeof(jeli));
  }

  auto cmd_buf = subprocess::build_command_line_wide(worker_argv);
  PROCESS_INFORMATION pi = {};
  DWORD flags = CREATE_NO_WINDOW | (attr_list ? EXTENDED_STARTUPINFO_PRESENT : 0);
  BOOL ok = CreateProcessW(nullptr, cmd_buf.data(), nullptr, nullptr, TRUE,
                           flags, nullptr, nullptr, &siex.StartupInfo, &pi);
  if (attr_list) DeleteProcThreadAttributeList(attr_list);
  CloseHandle(hStdinRd); hStdinRd = nullptr;
  CloseHandle(hStdOutWr); hStdOutWr = nullptr;
  CloseHandle(hStdErrWr); hStdErrWr = nullptr;
  if (!ok) {
    LOG_WARN("browser: failed to create worker process");
    close_all();
    return false;
  }
  bool in_job = false;
  if (hJob) in_job = AssignProcessToJobObject(hJob, pi.hProcess) != 0;
  CloseHandle(pi.hThread);

  g_proc = pi.hProcess;
  g_job = hJob;
  g_stdin_wr = hStdinWr;
  g_stdout_rd = hStdOutRd;
  g_stderr_rd = hStdErrRd;
  g_in_job = in_job;
  g_alive = true;
  // Important: the child owns hStdInWr / hStdOutRd / hStdErrWr (closed above).
  g_stderr_thread = std::thread(stderr_drain, hStdErrRd);
  static bool atexit_registered = false;
  if (!atexit_registered) {
    atexit_registered = true;
    std::atexit(shutdown_worker_atexit);
  }
  LOG_INFO("browser: worker started (pid handle set)");
  const std::uint64_t generation =
      g_worker_generation.fetch_add(1, std::memory_order_acq_rel) + 1;
  LOG_INFO("browser: worker generation=" + std::to_string(generation));
  return true;
}

static bool start_worker() {
  const std::string& python_bin = detect_python_bin();
  if (python_bin.empty()) {
    LOG_WARN("browser: python not available");
    return false;
  }
  std::string script = resolve_script_path();
  return start_worker_argv({python_bin, script});
}

// 发一条命令并读回一行响应。**调用方必须已经持有 g_lifecycle_mutex**（在它内部
// 再取 g_cmd_mutex）：存活检查、停止子进程、句柄替换都与这里的读写同属一个临界区。
static std::string send_command_locked(const json& cmd) {
  std::lock_guard<std::mutex> lock(g_cmd_mutex);
  if (!g_alive || !worker_running()) {
    // Worker died mid-command (race after run_browser_op's ensure): surface a
    // detectable failure once (never silently restart). The next command reopens.
    LOG_WARN("browser: worker not running on command");
    stop_worker();
    json resp;
    resp["ok"] = false;
    resp["dead"] = true;
    resp["needs_relaunch"] = true;
    resp["error"] = "browser session not connected - issue the command again to reopen";
    return resp.dump();
  }
  std::string cmd_str = cmd.dump() + "\n";
  DWORD written = 0;
  if (!WriteFile(g_stdin_wr, cmd_str.data(), (DWORD)cmd_str.size(), &written, nullptr)) {
    LOG_WARN("browser: failed to write command to worker");
    stop_worker();
    return "{\"ok\":false,\"error\":\"browser worker write failed\",\"dead\":true}";
  }
  std::string line;
  if (!read_response(line)) {
    // Stuck / dead worker: kill so a fresh one is spawned on the next command.
    stop_worker();
    return "{\"ok\":false,\"error\":\"browser operation timed out or worker died\",\"dead\":true}";
  }
  return line;
}

// 子进程是否活着。调用方必须持有 g_lifecycle_mutex。
static bool worker_alive_locked() { return g_alive && worker_running(); }

// 给一个上下文发 `open`（显式建/重开它的 BrowserContext，不新建浏览器进程）。
// 调用方必须持有 g_lifecycle_mutex。
static bool send_open_locked(const std::string& ctx_name, std::string& error) {
  json open_cmd;
  open_cmd["cmd"] = "open";
  open_cmd["ctx"] = ctx_name;
  const std::string resp_text = send_command_locked(open_cmd);
  try {
    const auto j = json::parse(resp_text);
    if (j.value("ok", false)) return true;
    error = j.value("error", std::string("open failed"));
  } catch (const std::exception& e) {
    error = std::string("open response not JSON: ") + e.what() + " (" + resp_text + ")";
  }
  return false;
}

// Ensure a worker for an op WITHOUT silently hiding a dead session:
//   - first command ever for this CONTEXT: start the worker if needed, then send
//     an explicit `open` (open semantics) and issue the command;
//   - the context's recorded generation is stale (worker died or another context
//     restarted it): surface the failure ONCE (dead:true) and let the caller
//     explicitly retry; the retry starts a fresh worker generation + `open`;
//   - a context never silently gets a BrowserContext it did not open.
// Returns "" with out_err set on an unavailable stack; otherwise the worker's
// response JSON (a dead:true error on the first post-death command).
// 调用方必须持有 g_lifecycle_mutex。
static std::string run_browser_op_locked(const json& cmd, std::string& out_err) {
  context::Context& ctx = context::Context::current();
  const std::string ctx_name = ctx.name();
  const context::BrowserSessionState state = ctx.browser_state();

  bool need_open = false;
  if (!state.has_session) {
    if (!worker_alive_locked()) {
      if (!start_worker()) {
        out_err = "browser unavailable (python/playwright/script path)";
        LOG_WARN("browser: op rejected, worker not startable: " + out_err);
        return "";
      }
    }
    need_open = true;
  } else if (!worker_alive_locked() ||
             state.generation != g_worker_generation.load(std::memory_order_acquire)) {
    // 该上下文登记过的页面已经随旧代次消失。
    if (!ctx.allow_reopen()) {
      ctx.set_allow_reopen(true);
      LOG_WARN("browser: context '" + ctx_name +
               "' sees a stale worker generation - surfacing dead:true once");
      json resp;
      resp["ok"] = false;
      resp["dead"] = true;
      resp["needs_relaunch"] = true;
      resp["error"] = "browser session not connected - issue the command again to reopen";
      return resp.dump();
    }
    // 该上下文的显式重试：起新代次，再对它自己的上下文发 open。
    ctx.set_allow_reopen(false);
    if (!start_worker()) {
      out_err = "browser unavailable (python/playwright/script path)";
      LOG_WARN("browser: reopen failed, worker not startable: " + out_err);
      return "";
    }
    need_open = true;
  }

  if (need_open) {
    std::string open_error;
    if (!send_open_locked(ctx_name, open_error)) {
      json resp;
      resp["ok"] = false;
      resp["dead"] = true;
      resp["needs_relaunch"] = true;
      resp["error"] = "browser open failed: " + open_error;
      return resp.dump();
    }
    ctx.set_browser_session(
        true, g_worker_generation.load(std::memory_order_acquire));
    LOG_INFO("browser: context '" + ctx_name + "' opened at generation " +
             std::to_string(ctx.browser_state().generation));
  }

  json with_ctx = cmd;
  with_ctx["ctx"] = ctx_name;  // ctx wins over any user-supplied key
  return send_command_locked(with_ctx);
}

static std::string run_browser_op(const json& cmd, std::string& out_err) {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  return run_browser_op_locked(cmd, out_err);
}

// ============================================================================
// Screenshot (change browser-headless-panel)
//
// Routing / worker-lifecycle lock / generation accounting MIRROR
// run_browser_op_locked above, with ONE deliberate semantic difference: it NEVER
// opens a browser session. A screenshot of a context with no live browser session
// must fail visibly (dead:true / code=no_session) rather than implicitly opening a
// blank page — the on-demand panel polls this channel, and a blank page would
// masquerade as "the page". That is why this path does NOT reuse the need_open
// auto-open branch of browser_snapshot.
//
// 调用方必须持有 g_lifecycle_mutex。
static std::string run_browser_screenshot_locked(const json& cmd, std::string& out_err) {
  (void)out_err;
  context::Context& ctx = context::Context::current();
  const std::string ctx_name = ctx.name();
  const context::BrowserSessionState state = ctx.browser_state();
  auto no_session = [&](const std::string& why) {
    json resp;
    resp["ok"] = false;
    resp["dead"] = true;
    resp["needs_relaunch"] = true;
    resp["code"] = "no_session";
    resp["error"] = "screenshot: no live browser session for context '" + ctx_name +
                    "' (" + why + ") - open a browser session with a browser tool "
                    "first; screenshot never opens one";
    LOG_WARN("browser: screenshot rejected for '" + ctx_name + "': " + why);
    return resp.dump();
  };
  if (!state.has_session) {
    return no_session("this context never opened a browser session");
  }
  if (!worker_alive_locked()) {
    return no_session("worker not running");
  }
  if (state.generation != g_worker_generation.load(std::memory_order_acquire)) {
    return no_session("stale worker generation");
  }
  json with_ctx = cmd;
  with_ctx["ctx"] = ctx_name;  // ctx wins over any user-supplied key
  return send_command_locked(with_ctx);
}

static std::string run_browser_screenshot(const json& cmd, std::string& out_err) {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  return run_browser_screenshot_locked(cmd, out_err);
}

// Test hook: tear down the persistent worker and reset this context's session
// state: - was_started=false -> fresh state (the next op is a session startup).
//   - was_started=true  -> simulate a session that HAD started then died (the next
//                        op is a watchdog dead-detection: dead:true once, then the
//                        following op is the AI's explicit reopen).
void reset_session(bool was_started) {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  stop_worker();
  context::Context& ctx = context::Context::current();
  if (was_started) {
    // 记成「本代次开过、但进程已死」：下一次操作走死亡提示分支。
    ctx.set_browser_session(true, g_worker_generation.load(std::memory_order_acquire));
  } else {
    ctx.clear_browser_session();
  }
  ctx.set_allow_reopen(false);
}

// Test hook (change browser-headless-panel D7): run the SAME orphan sweep
// stop_worker uses against an arbitrary root process and report how many
// descendants it terminated. It exists so the in_job=false path can be verified
// on a machine where the sidecar's own job happens to succeed (where closing the
// job would mask whether the sweep works).
int sweep_descendants_for_tests(unsigned long root_pid) {
  int terminated = 0;
  terminate_descendant_processes_impl(static_cast<DWORD>(root_pid), &terminated);
  return terminated;
}

bool stop_hung_child_for_tests(const std::vector<std::string>& argv) {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  if (!start_worker_argv(argv)) return false;
  Sleep(100);
  const bool was_running = worker_running();
  stop_worker();
  return was_running && !worker_running();
}

// 销毁上下文时关闭它的浏览器会话：子进程已死时只清本地记录，不为了清理重启进程。
void close_context(context::Context& ctx) {
  std::lock_guard<std::mutex> life(g_lifecycle_mutex);
  const context::BrowserSessionState state = ctx.browser_state();
  if (!state.has_session) {
    ctx.clear_browser_session();
    return;
  }
  if (!worker_alive_locked()) {
    LOG_INFO("browser: close skipped (worker already dead), clearing local state for '" +
             ctx.name() + "'");
    ctx.clear_browser_session();
    return;
  }
  json cmd;
  cmd["cmd"] = "close";
  cmd["ctx"] = ctx.name();
  const std::string resp = send_command_locked(cmd);
  LOG_INFO("browser: close for '" + ctx.name() + "' -> " + resp);
  ctx.clear_browser_session();
}

#else  // !_WIN32 — graceful degradation: browser tools not supported here.

static std::string browser_unsupported() {
  json resp;
  resp["ok"] = false;
  resp["error"] = "browser tools are only supported on Windows (Playwright + Edge)";
  resp["available"] = false;
  return resp.dump();
}

static std::string run_browser_op(const json& cmd, std::string& out_err) {
  out_err = "browser tools not supported on this platform";
  return "";
}

// Screenshot shares the same unsupported-platform degradation (declared so the
// public entry points compile on every platform).
static std::string run_browser_screenshot(const json& cmd, std::string& out_err) {
  (void)cmd;
  out_err = "browser tools not supported on this platform";
  return "";
}

// Test hook: no-op on non-Windows (browser tool unsupported here). Declared in
// browser.h so the test executable links on every platform.
void reset_session(bool was_started) {
  (void)was_started;
}

// Test hook: the orphan sweep is Windows-only; nothing to sweep elsewhere.
int sweep_descendants_for_tests(unsigned long root_pid) {
  (void)root_pid;
  return 0;
}

bool stop_hung_child_for_tests(const std::vector<std::string>& argv) {
  (void)argv;
  return false;
}

// Dispose hook: nothing to close on non-Windows; only local bookkeeping remains.
void close_context(context::Context& ctx) { ctx.clear_browser_session(); }

#endif // _WIN32

// ============================================================================
// Public API
// ============================================================================

std::string browser_available() {
#ifdef _WIN32
  const std::string& python_bin = detect_python_bin();
  if (python_bin.empty()) {
    return "{\"ok\":true,\"available\":false,\"error\":\"python not found\"}";
  }
  std::lock_guard<std::mutex> probe_lock(g_probe_mutex);
  if (g_probe_known) {
    json cached;
    cached["ok"] = true;
    cached["available"] = g_probe_available;
    cached["channel"] = g_probe_channel;
    return cached.dump();
  }
  std::string script = resolve_script_path();
  json req;
  req["cmd"] = "available";
  // The one-shot probe cold-launches a headless Edge; under load that can cross
  // the timeout (a transient condition, NOT "stack absent"). Retry once before
  // concluding the stack is unusable. NOTE: available:false is deliberately NOT
  // cached (see the pass-through below) -- it may be a genuine absence OR a
  // transient load-induced slow cold-launch, so a later probe re-runs.
  std::string last_error = "browser probe did not run";
  for (int attempt = 0; attempt < AVAILABLE_PROBE_ATTEMPTS; ++attempt) {
    subprocess::Options opts;
    opts.stdin_data = req.dump() + "\n";
    opts.timeout_seconds = AVAILABLE_TIMEOUT_SEC;
    subprocess::Result res = subprocess::run({python_bin, script}, opts);
    if (!res.started || res.timed_out) {
      last_error = res.timed_out ? "browser probe timed out" : "browser probe did not run";
      continue;
    }
    if (res.stdout_data.empty()) { last_error = "browser probe empty"; continue; }
    // Strip trailing newline.
    std::string out = res.stdout_data;
    while (!out.empty() && (out.back() == '\n' || out.back() == '\r')) out.pop_back();
    try {
      auto parsed = json::parse(out);
      if (parsed.is_object() && parsed.contains("ok") && parsed["ok"].is_boolean() &&
          parsed["ok"].get<bool>()) {
        const bool avail = parsed.contains("available") && parsed["available"].is_boolean() &&
                           parsed["available"].get<bool>();
        if (avail) {
          g_probe_known = true;
          g_probe_available = true;
          g_probe_channel = (parsed.contains("channel") && parsed["channel"].is_string())
              ? parsed["channel"].get<std::string>() : std::string();
          return parsed.dump();
        }
        last_error = (parsed.contains("error") && parsed["error"].is_string())
            ? parsed["error"].get<std::string>() : std::string("browser not usable");
        continue;  // re-probe (could be a transient load timeout, not real absence)
      }
      last_error = "browser probe invalid";
    } catch (...) { last_error = "browser probe invalid"; }
  }
  return json{{"ok", true}, {"available", false}, {"error", last_error}}.dump();
#else
  return "{\"ok\":true,\"available\":false,\"error\":\"browser tools not supported on this platform\"}";
#endif
}

using BrowserOpRunner = std::string (*)(const json&, std::string&);

static std::string browser_op_body(const char* request_json, const char* cmd,
                                   BrowserOpRunner runner) {
#ifdef _WIN32
  json worker_cmd;
  worker_cmd["cmd"] = cmd;
  std::string err_str = "{}";
  try {
    if (request_json && request_json[0] != '\0') {
      auto req = json::parse(request_json);
      if (req.is_object()) {
        for (auto it = req.begin(); it != req.end(); ++it) {
          worker_cmd[it.key()] = it.value();
        }
      }
    }
    worker_cmd["cmd"] = cmd;  // cmd wins over any user-supplied key.
    std::string out_err;
    std::string resp = runner(worker_cmd, out_err);
    if (!out_err.empty()) {
      json r;
      r["ok"] = false;
      r["error"] = out_err;
      return r.dump();
    }
    return resp.empty() ? "{\"ok\":false,\"error\":\"browser call returned empty\"}" : resp;
  } catch (const std::exception& e) {
    json r;
    r["ok"] = false;
    r["error"] = std::string("browser: ") + e.what();
    return r.dump();
  }
#else
  (void)request_json; (void)cmd; (void)runner;
  return browser_unsupported();
#endif
}

std::string browser_navigate(const std::string& request_json) {
  return browser_op_body(request_json.c_str(), "navigate", run_browser_op);
}
std::string browser_click(const std::string& request_json) {
  return browser_op_body(request_json.c_str(), "click", run_browser_op);
}
std::string browser_type(const std::string& request_json) {
  return browser_op_body(request_json.c_str(), "type", run_browser_op);
}
std::string browser_snapshot(const std::string& request_json) {
  return browser_op_body(request_json.c_str(), "snapshot", run_browser_op);
}
std::string browser_screenshot(const std::string& request_json) {
  // Mirrors browser_snapshot routing/lock/generation, but the runner never opens
  // a session (see run_browser_screenshot_locked).
  return browser_op_body(request_json.c_str(), "screenshot", run_browser_screenshot);
}

} // namespace browser
