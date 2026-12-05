#include "logger.h"
#include "runtime_paths.h"
#include <chrono>
#include <ctime>
#include <iomanip>
#include <sstream>
#include <cstdlib>
#include <cstring>
#include <filesystem>

Logger& Logger::instance() {
  static Logger inst;
  return inst;
}

std::string Logger::crash_dir_;

std::string Logger::crash_dir() {
  return crash_dir_;
}

static void ensure_dir(const std::string& path) {
  std::error_code ec;
  std::filesystem::create_directories(std::filesystem::u8path(path), ec);
}

static void rotate_logs(const std::string& log_path) {
  namespace fs = std::filesystem;
  std::error_code ec;
  auto path = fs::u8path(log_path);
  auto sz = fs::file_size(path, ec);
  if (ec || sz < 10 * 1024 * 1024) return;
  auto first = path;
  auto second = path;
  first.replace_extension(".1.log");
  second.replace_extension(".2.log");
  fs::remove(second, ec);
  fs::rename(first, second, ec);
  fs::rename(path, first, ec);
}

void Logger::init(const std::string& log_dir) {
  std::lock_guard<std::mutex> lock(mutex_);
  if (initialized_) return;

  // Read ALIASAGENT_LOG_LEVEL env var (once, at init time)
  const char* env_level = std::getenv("ALIASAGENT_LOG_LEVEL");
  if (env_level) {
    if (std::strcmp(env_level, "trace") == 0 || std::strcmp(env_level, "TRACE") == 0) {
      current_level_.store(TRACE, std::memory_order_relaxed);
    } else if (std::strcmp(env_level, "info") == 0 || std::strcmp(env_level, "INFO") == 0) {
      current_level_.store(INFO, std::memory_order_relaxed);
    } else if (std::strcmp(env_level, "warn") == 0 || std::strcmp(env_level, "WARN") == 0) {
      current_level_.store(WARN, std::memory_order_relaxed);
    } else if (std::strcmp(env_level, "error") == 0 || std::strcmp(env_level, "ERROR") == 0 ||
               std::strcmp(env_level, "err") == 0 || std::strcmp(env_level, "ERR") == 0) {
      current_level_.store(ERR, std::memory_order_relaxed);
    }
    // Unrecognized values → default to INFO (already set)
  }

  // Ensure log directory exists
  ensure_dir(log_dir);

  // Pre-create crashes directory
  crash_dir_ = log_dir;
  // Replace trailing "/logs" with "/crashes"
  {
    std::string ld = log_dir;
    if (ld.size() >= 5 && ld.substr(ld.size() - 5) == "/logs") {
      crash_dir_ = ld.substr(0, ld.size() - 5) + "/crashes";
    } else if (ld.size() >= 5 && ld.substr(ld.size() - 5) == "\\logs") {
      crash_dir_ = ld.substr(0, ld.size() - 5) + "\\crashes";
    }
  }
  ensure_dir(crash_dir_);

  std::string filename = log_dir + "/sidecar.log";

  // Log rotation: check size, rotate if > 10MB
  rotate_logs(filename);

  file_.open(std::filesystem::u8path(filename), std::ios::out | std::ios::app);
  if (runtime_paths::environment_path("ALIASAGENT_PROFILE") == "test") {
    // A test owns its directory and cleans it before its host process exits.
    temporary_log_ = filename;
    file_.close();
  }
  initialized_ = true;
}

void Logger::log(Level level, const std::string& message) {
  log_raw(timestamp() + " [" + level_str(level) + "] " + message);
}

void Logger::log_raw(const std::string& message) {
  std::lock_guard<std::mutex> lock(mutex_);
  if (!temporary_log_.empty()) {
    std::ofstream stream(std::filesystem::u8path(temporary_log_), std::ios::app);
    stream << message << '\n';
  } else if (file_.is_open()) {
    file_ << message << std::endl;
  }
}

std::string Logger::timestamp() {
  auto now = std::chrono::system_clock::now();
  auto t = std::chrono::system_clock::to_time_t(now);
  auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(
      now.time_since_epoch()) % 1000;

  std::tm tm;
#ifdef _WIN32
  localtime_s(&tm, &t);
#else
  localtime_r(&t, &tm);
#endif

  std::ostringstream oss;
  oss << std::put_time(&tm, "%Y-%m-%d %H:%M:%S")
      << '.' << std::setfill('0') << std::setw(3) << ms.count();
  return oss.str();
}

const char* Logger::level_str(Level level) {
  switch (level) {
    case TRACE: return "TRACE";
    case INFO:  return "INFO";
    case WARN:  return "WARN";
    case ERR:   return "ERROR";
  }
  return "???";
}