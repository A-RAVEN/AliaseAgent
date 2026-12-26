# crash-diagnostics

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-a73304839e66d6ad.a2f148d16721de60 Crash handler registered on first send_message

**Unhandled exception filter registration** · 主规格

- **WHEN** any sidecar function is called for the first time (e.g., `send_message` or `set_workspace`)
- **THEN** `ensure_debug_infra()` is called, registering both `SetUnhandledExceptionFilter` and `std::set_terminate`

### S-207198b144fddb16.0759f711e48c6ed9 Crash handler idempotent

**Unhandled exception filter registration** · 主规格

- **WHEN** sidecar functions are called multiple times
- **THEN** the crash handler is registered only once (idempotent guard)

### S-28d4474414b58881.03404a5710241500 Access violation produces minidump

**Minidump generation on crash (Windows)** · 主规格

- **WHEN** an unhandled access violation occurs in C++ sidecar code
- **THEN** a minidump file is written to `~/.aliasagent/crashes/sidecar_crash_YYYYMMDD_HHMMSS.dmp`
- **AND** the crash log file records the crash timestamp and exception code

### S-9a90bf405adcc9d4.a717470b72138c54 C++ uncaught exception produces minidump

**Minidump generation on crash (Windows)** · 主规格

- **WHEN** an uncaught C++ exception propagates through `extern "C"` boundary
- **THEN** `std::terminate` handler writes a minidump before process exit

### S-ea577a411a27a6e2.587f5a025a7b3afc Minidump does not contain heap memory

**Minidump generation on crash (Windows)** · 主规格

- **WHEN** a crash occurs during `send_message` while `api_key` is in memory
- **THEN** the resulting `.dmp` file does NOT contain the API key in extractable form (no heap dump)

### S-e09d3fed0624c650.44007975628d3b54 Crashes directory exists before sidecar use

**Crash directory pre-creation** · 主规格

- **WHEN** `Logger::init()` completes
- **THEN** the directory `~/.aliasagent/crashes/` exists

### S-de2530fc22f32b18.eaef0c112b860d8f Crash during logging does not deadlock

**Crash log using reentrant writer** · 主规格

- **WHEN** a crash occurs while `Logger::mutex_` is held (e.g., during a `LOG_INFO` call)
- **THEN** the crash handler successfully writes the crash record without deadlocking

### S-aecb31309fa2cb9e.9c1ee215acf03138 Crash log written to crashes directory

**Crash log using reentrant writer** · 主规格

- **WHEN** a crash is handled
- **THEN** a crash log entry is appended to `~/.aliasagent/crashes/crash.log` with timestamp and exception information

### S-e2bf06f884464ef4.0ad9fcfbeaf893ac Old dumps rotated out

**Crash dump lifecycle management** · 主规格

- **WHEN** a new crash dump is written and the total count exceeds 10
- **THEN** the oldest `.dmp` file in the crashes directory is deleted

### S-89dcd2d09495af21.05321153ddee54cc Signal produces text backtrace

**Cross-platform crash handling (Linux/macOS)** · 主规格

- **WHEN** a segmentation fault occurs on Linux
- **THEN** a text backtrace with function names is appended to the crash log file
