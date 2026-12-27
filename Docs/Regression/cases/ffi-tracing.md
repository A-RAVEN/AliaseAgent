# ffi-tracing

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-42d33e131899eebf.4ce37543f994c1d0 on_chunk callback traced

**C-to-旧核心 callback invocation tracing** · 主规格

- **WHEN** `dispatch_events()` invokes `on_chunk`
- **THEN** a TRACE log entry is written: `"FFI: on_chunk(len=<N>) thread=<TID>"`

### S-966e14c4de2017f5.a4a5203716306bc9 on_tool_call callback traced

**C-to-旧核心 callback invocation tracing** · 主规格

- **WHEN** `dispatch_events()` invokes `on_tool_call`
- **THEN** a TRACE log entry is written: `"FFI: on_tool_call(len=<N>) thread=<TID>"`

### S-0acaa7cf94e0a7f7.0bfa687f2e24a8b8 send_message entry traced

**旧核心-to-C entry function tracing** · 主规格

- **WHEN** `send_message` is called from 旧核心
- **THEN** a TRACE log entry is written with model name and message count
- **AND** the `api_key` parameter is redacted as `<REDACTED>`

### S-c7705eb1a165468a.252a7ca18f8d6197 set_workspace entry traced

**旧核心-to-C entry function tracing** · 主规格

- **WHEN** `set_workspace` is called from 旧核心
- **THEN** a TRACE log entry is written with the workspace path

### S-413dfdcfea1b72f6.e0ae4c33411be1a9 read_file entry traced

**旧核心-to-C entry function tracing** · 主规格

- **WHEN** `read_file` is called from 旧核心
- **THEN** a TRACE log entry is written with the file path

### S-3a9e26af7131622a.402256de4dd20794 Ring buffer records callback invocations

**FFI call ring buffer** · 主规格

- **WHEN** each C-to-旧核心 callback is invoked via `dispatch_events()` for a request on a context
- **THEN** an entry is pushed into that context's gateway ring buffer containing: callback type (`chunk`/`tool_call`/`thinking`/`done`), payload byte size, and monotonic timestamp

### S-c70bc8432b3c3bc2.7915ec51348da176 Ring buffer wraps at capacity

**FFI call ring buffer** · 主规格

- **WHEN** more than 256 callbacks are invoked on one context
- **THEN** that ring buffer's oldest entries are overwritten (circular buffer behavior)

### S-549fc1553ec4c825.7677d90e345b1dbb Ring buffer thread safety

**FFI call ring buffer** · 主规格

- **WHEN** ring buffer push occurs from any thread
- **THEN** access is guarded by a lightweight spinlock (`std::atomic_flag`), independent of the Logger mutex

### S-aae4ef03bd46b46c.ada7acad9cc40904 Another context keeps its own entries

**FFI call ring buffer** · 主规格

- **WHEN** context 甲 and context 乙 each complete a request
- **THEN** 甲's ring buffer SHALL contain only 甲's callbacks and 乙's SHALL contain only 乙's; neither SHALL clear or overwrite the other

### S-ccbdd21c5acf0cd2.7481052d90962ddf Crash after FFI calls

**Ring buffer dump on crash** · 主规格 / remove-dead-searxng-and-harden-tracing-tests (MODIFIED)

- **WHEN** a crash occurs after several FFI callback invocations
- **THEN** the crash log contains "Last N FFI calls:" followed by the most recently registered context's ring buffer contents with timestamps

### S-a2553bb746bf839e.9f4986e58a57b574 Crash before any FFI calls

**Ring buffer dump on crash** · 主规格 / remove-dead-searxng-and-harden-tracing-tests (MODIFIED)

- **WHEN** a crash occurs before any FFI callbacks were invoked
- **THEN** the crash log contains "FFI ring buffer: empty"

### S-37f3e290b79aee5d.3e7dcd8490df2304 Last gateway destroyed before crash

**Ring buffer dump on crash** · 主规格 / remove-dead-searxng-and-harden-tracing-tests (MODIFIED)

- **WHEN** the only contexts have been disposed and then a crash occurs
- **THEN** the crash log contains "FFI ring buffer: empty" and does not read the disposed gateway's memory

### S-b9ba4bc5d7b4c623.326d7285d2467257 Crash after more than 256 FFI calls wraps cleanly

**Ring buffer dump on crash** · remove-dead-searxng-and-harden-tracing-tests (MODIFIED)

- **WHEN** more than 256 callbacks (e.g., 300 SSE text deltas plus DONE) are dispatched through `ModelGateway` and `dump_ffi_ring_buffer()` runs
- **THEN** the crash log contains "Last 256 FFI calls:" with exactly 256 entries preserving the newest callbacks in order and overwriting the oldest entries
