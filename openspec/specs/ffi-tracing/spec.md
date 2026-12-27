# FFI Boundary Tracing — Spec

## Purpose

规定 旧核心 与 C++ Sidecar 双向调用的 TRACE 日志，以及各上下文如何独立保存最近的回调元数据，供崩溃处理器从最近注册的存活网关写入诊断日志。
## Requirements
### Requirement: C-to-旧核心 callback invocation tracing
The sidecar SHALL log each invocation of a C-to-旧核心 callback (on_chunk, on_tool_call, on_thinking, on_done) at TRACE level with callback type and thread ID.

#### Scenario: on_chunk callback traced
- **WHEN** `dispatch_events()` invokes `on_chunk`
- **THEN** a TRACE log entry is written: `"FFI: on_chunk(len=<N>) thread=<TID>"`

#### Scenario: on_tool_call callback traced
- **WHEN** `dispatch_events()` invokes `on_tool_call`
- **THEN** a TRACE log entry is written: `"FFI: on_tool_call(len=<N>) thread=<TID>"`

### Requirement: 旧核心-to-C entry function tracing
The sidecar SHALL log each entry into a C function called from 旧核心 (`send_message`, `set_workspace`, `read_file`, `list_dir`) at TRACE level.

#### Scenario: send_message entry traced
- **WHEN** `send_message` is called from 旧核心
- **THEN** a TRACE log entry is written with model name and message count
- **AND** the `api_key` parameter is redacted as `<REDACTED>`

#### Scenario: set_workspace entry traced
- **WHEN** `set_workspace` is called from 旧核心
- **THEN** a TRACE log entry is written with the workspace path

#### Scenario: read_file entry traced
- **WHEN** `read_file` is called from 旧核心
- **THEN** a TRACE log entry is written with the file path

### Requirement: FFI call ring buffer
Each context's model gateway SHALL maintain a fixed-size ring buffer of the last 256 C-to-旧核心 callback invocations belonging to that context, recording callback type, parameter size, and timestamp. Contexts SHALL NOT write into one another's ring buffer.

#### Scenario: Ring buffer records callback invocations
- **WHEN** each C-to-旧核心 callback is invoked via `dispatch_events()` for a request on a context
- **THEN** an entry is pushed into that context's gateway ring buffer containing: callback type (`chunk`/`tool_call`/`thinking`/`done`), payload byte size, and monotonic timestamp

#### Scenario: Ring buffer wraps at capacity
- **WHEN** more than 256 callbacks are invoked on one context
- **THEN** that ring buffer's oldest entries are overwritten (circular buffer behavior)

#### Scenario: Ring buffer thread safety
- **WHEN** ring buffer push occurs from any thread
- **THEN** access is guarded by a lightweight spinlock (`std::atomic_flag`), independent of the Logger mutex

#### Scenario: Another context keeps its own entries
- **WHEN** context 甲 and context 乙 each complete a request
- **THEN** 甲's ring buffer SHALL contain only 甲's callbacks and 乙's SHALL contain only 乙's; neither SHALL clear or overwrite the other

### Requirement: Ring buffer dump on crash
On crash, the crash handler SHALL dump the ring buffer of the most recently registered live gateway to the crash log. Registration and lookup SHALL be guarded by one mutex; a destroyed gateway SHALL clear the pointer if it still points at that gateway, so the dump never dereferences freed memory. The automated C++ test suite SHALL verify ring buffer wraparound after more than 256 callbacks (e.g., 300+ SSE events) and assert the dumped crash log header, entry count (capped at 256), chronological retention of newest entries, and empty dump after gateway destruction.

#### Scenario: Crash after FFI calls
- **WHEN** a crash occurs after several FFI callback invocations
- **THEN** the crash log contains "Last N FFI calls:" followed by the most recently registered context's ring buffer contents with timestamps

#### Scenario: Crash after more than 256 FFI calls wraps cleanly
- **WHEN** more than 256 callbacks (e.g., 300 SSE text deltas plus DONE) are dispatched through `ModelGateway` and `dump_ffi_ring_buffer()` runs
- **THEN** the crash log contains "Last 256 FFI calls:" with exactly 256 entries preserving the newest callbacks in order and overwriting the oldest entries

#### Scenario: Crash before any FFI calls
- **WHEN** a crash occurs before any FFI callbacks were invoked
- **THEN** the crash log contains "FFI ring buffer: empty"

#### Scenario: Last gateway destroyed before crash
- **WHEN** the only contexts have been disposed and then a crash occurs
- **THEN** the crash log contains "FFI ring buffer: empty" and does not read the disposed gateway's memory

