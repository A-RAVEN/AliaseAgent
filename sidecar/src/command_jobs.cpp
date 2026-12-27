#include "command_tool.h"
#include "context.h"
#include "spill.h"
#include "subprocess.h"

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <thread>

namespace command_tool {
using json = nlohmann::json;
using namespace std::chrono;
using Clock = steady_clock;

static std::string encode(const json& j) {
  return j.dump(-1, ' ', false, json::error_handler_t::replace);
}
static json failure(const std::string& error) { return {{"ok", false}, {"error", error}}; }

// Keep two bounded windows. The growing file, never a second unbounded
// in-memory copy, owns the original bytes.
struct Stream {
  spill::Written file;
  std::ofstream out;
  std::string first, last;
  size_t size = 0, cursor = 0;
  void open(context::Context& ctx, const char* name) {
    file = spill::write_for_context(ctx, ctx.name(), name, "");
    if (file.ok) {
      out.open(std::filesystem::u8path(file.path), std::ios::binary | std::ios::app);
      if (!out) fail();
    }
  }
  void fail() {
    file.ok = false;
    file.error = "无法追加 spill 文件：" + file.path;
  }
  void append(const std::string& bytes, size_t preview) {
    if (file.ok && !out.write(bytes.data(), bytes.size()).flush()) fail();
    const size_t cap = preview * 8 + 4;
    first.append(bytes, 0, cap - first.size());
    last += bytes;
    if (last.size() > cap) last.erase(0, last.size() - cap);
    size += bytes.size();
  }
  bool shape(json& row, const char* tag, size_t preview, bool consume, bool done) {
    const bool cut = size > first.size() || spill::char_count(first) > preview * 2;
    if (cut && !file.ok) {
      row = failure(std::string(tag == std::string("stdout") ? "标准输出" : "标准错误") + "超过预览阈值，无法写入 spill：" + file.error);
      return false;
    }
    const auto head = cut ? spill::head_chars(first, preview) : first;
    const auto tail = cut ? spill::tail_chars(last, preview) : "";
    const auto skipped = size - head.size() - tail.size();
    row["truncated"][tag] = cut;
    const bool emit_spill = file.ok && (size > 0 || !done);
    if (emit_spill) {
      row["spill"][tag] = {{"ref", file.path}, {"total_bytes", size},
          {"omitted_bytes", skipped}, {"head", head}, {"tail", tail}};
    }
    if (consume) {
      std::string buf;
      if (size == first.size()) buf = first.substr(cursor);
      else {
        std::ifstream input(std::filesystem::u8path(file.path), std::ios::binary);
        buf.resize((std::min)(size - cursor, preview * 8));
        if (!input.seekg(cursor).read(buf.data(), buf.size())) {
          row = failure("无法读取作业输出：" + file.path);
          return false;
        }
      }
      // Leave a split UTF-8 code point for the next read.
      if (!buf.empty() && (!done || cursor + buf.size() < size)) {
        size_t i = buf.size() - 1;
        while (i && (buf[i] & 0xc0) == 0x80) --i;
        unsigned char c = buf[i];
        size_t width = c >= 240 ? 4 : c >= 224 ? 3 : c >= 192 ? 2 : 1;
        if (buf.size() - i < width) buf.resize(i);
      }
      cursor += buf.size();
      row[tag] = spill::preview_text(buf);
      row["remaining_bytes"][tag] = size - cursor;
      if (emit_spill) {
        row["spill"][tag].erase("head");
        row["spill"][tag].erase("tail");
      }
    } else {
      std::string text = spill::preview_text(head);
      if (cut) text += "\n[... " + std::to_string(skipped) + " bytes omitted of " +
          std::to_string(size) + "; full output: " + file.path +
          " — read it back with read_spill (ref, offset=" + std::to_string(head.size()) +
          ", limit=" + std::to_string(skipped) + ")]\n" + spill::preview_text(tail);
      row[tag] = text;
    }
    return true;
  }
};

struct Job {
  std::mutex mu;
  std::condition_variable cv;
  std::string id, scope, summary;
  std::atomic<bool> stop{false};
  bool done = false, killed = false, started = false;
  int code = -1;
  unsigned long launch_error_code = 0;
  std::string launch_error_message;
  size_t preview;
  Stream out, err;
  Clock::time_point start = Clock::now(), end;
  std::thread worker;
  // Once the worker publishes done it never takes mu again.
  void reap() {
    if (done && worker.joinable()) worker.join();
  }
  ~Job() {
    stop = true;
    if (worker.joinable()) worker.join();
  }
  void run(std::vector<std::string> argv, subprocess::Options opts) noexcept {
    subprocess::Result result;
    try {
      opts.cancelled = [this] { return stop.load(); };
      opts.on_stdout_chunk = [this](const std::string& b) {
        std::lock_guard<std::mutex> lock(mu);
        out.append(b, preview);
        return stop.load();
      };
      opts.on_stderr_chunk = [this](const std::string& b) {
        std::lock_guard<std::mutex> lock(mu);
        err.append(b, preview);
        return stop.load();
      };
      result = subprocess::run(argv, opts);
    } catch (...) {
      // Report launch/collection failure to the waiting caller.
    }
    std::lock_guard<std::mutex> lock(mu);
    out.out.close();
    err.out.close();
    started = result.started;
    code = result.exit_code;
    launch_error_code = result.launch_error_code;
    launch_error_message = std::move(result.launch_error_message);
    killed = result.stopped_early || (!started && stop);
    end = Clock::now();
    done = true;
    cv.notify_all();
  }
  json snapshot(bool background, bool consume, bool brief = false) {
    const bool launch_failed = done && !started && !killed;
    json r = {{"ok", true}, {"timed_out", false},
        {"duration_ms", duration_cast<milliseconds>((done ? end : Clock::now()) - start).count()}};
    if (done) r["exit_code"] = code;
    if (done && killed) r["status"] = "killed";
    if (background) {
      r["job_id"] = id;
      r["status"] = !done ? "running" : killed ? "killed" : code ? "failed" : "done";
    }
    if (launch_failed) {
      r["ok"] = false;
      r["error"] = "命令没能安全启动，请检查工作目录和进程树权限";
      if (launch_error_code != 0) r["os_error"] = launch_error_code;
      if (!launch_error_message.empty()) r["os_error_message"] = launch_error_message;
      if (background) r["status"] = "failed";
    }
    if (brief) r["command"] = summary;
    else {
      const auto previous = out.cursor;
      if (!out.shape(r, "stdout", preview, consume, done) ||
             !err.shape(r, "stderr", preview, consume, done)) {
        out.cursor = previous;
        if (background) {
          r["job_id"] = id;
          r["status"] = done ? "failed" : "running";
          r["duration_ms"] = duration_cast<milliseconds>((done ? end : Clock::now()) - start).count();
          if (done) r["exit_code"] = code;
        }
      }
    }
    return r;
  }
};

struct Registry {
  std::mutex mu;
  std::map<std::string, std::shared_ptr<Job>> jobs;
#ifdef _WIN32
  HANDLE group = CreateJobObjectW(nullptr, nullptr);
#endif
  ~Registry() {
    for (auto& item : jobs) item.second->stop = true;
    jobs.clear();
#ifdef _WIN32
    if (group) CloseHandle(group);
#endif
  }
};

static std::shared_ptr<Registry> registry(context::Context& ctx) {
  std::lock_guard<std::mutex> lock(ctx.jobs_mutex);
  if (!ctx.jobs) ctx.jobs = std::make_shared<Registry>();
  return ctx.jobs;
}
void stop_jobs(context::Context& ctx) {
  std::lock_guard<std::mutex> lock(ctx.jobs_mutex);
  ctx.jobs.reset();
}

std::string launch(context::Context& ctx, std::vector<std::string> argv,
                   subprocess::Options opts, const std::string& command, std::string id,
                   std::string scope, long long grace, size_t preview) {
  static std::atomic<unsigned long long> seq{0};
  auto reg = registry(ctx);
  auto job = std::make_shared<Job>();
  job->id = id.empty() ? "job-" + std::to_string(++seq) : std::move(id);
  job->scope = std::move(scope);
  job->summary = spill::head_chars(command, 120);
  job->preview = (std::min)(preview, size_t(1024 * 1024));
  job->out.open(ctx, "stdout");
  job->err.open(ctx, "stderr");
#ifdef _WIN32
  opts.context_job = reg->group;
#endif
  // Not published yet. Hold through registration so a zero wait returns immediately.
  std::unique_lock<std::mutex> lock(job->mu);
  {
    std::lock_guard<std::mutex> lock(reg->mu);
    if (!reg->jobs.emplace(job->id, job).second) return encode(failure("重复的作业编号"));
    try {
      job->worker = std::thread(&Job::run, job.get(), std::move(argv), std::move(opts));
    } catch (...) {
      reg->jobs.erase(job->id);
      throw;
    }
  }
  if (grace > 0) job->cv.wait_for(lock, milliseconds(grace), [&] { return job->done; });
  const bool background = !job->done;
  auto result = job->snapshot(background, false);
  lock.unlock();
  if (!background) {
    std::lock_guard<std::mutex> gate(reg->mu);
    reg->jobs.erase(job->id);
  }
  return encode(result);
}

std::string control(context::Context& ctx, const std::string& operation, const std::string& request) {
  auto args = json::parse(request);
  auto reg = registry(ctx);
  auto scope = args.value("_scope", "");
  std::shared_ptr<Job> job;
  {
    std::lock_guard<std::mutex> guard(reg->mu);
    if (operation == "job_list") {
      json rows = json::array();
      for (auto& pair : reg->jobs) {
        auto& item = *pair.second;
        if (item.scope != scope) continue;
        std::lock_guard<std::mutex> lock(item.mu);
        rows.push_back(item.snapshot(true, false, true));
      }
      return encode({{"ok", true}, {"jobs", rows}});
    }
    auto it = reg->jobs.find(args.value("job_id", ""));
    if (it == reg->jobs.end() || it->second->scope != scope)
      return encode(failure("找不到该上下文和执行授权下的作业"));
    job = it->second;
  }
  std::unique_lock<std::mutex> lock(job->mu);
  if (operation == "job_kill") job->stop = true;
  if (operation == "job_kill" || args.value("wait", false)) {
    auto ms = args.value("timeout_ms", 5000LL);
    job->cv.wait_for(lock, milliseconds(std::clamp(ms, 0LL, 5000LL)), [&]{ return job->done; });
  }
  job->reap();
  return encode(job->snapshot(true, operation == "job_output"));
}
}  // namespace command_tool
