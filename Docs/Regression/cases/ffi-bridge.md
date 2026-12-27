# ffi-bridge

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-6c654e0f70cae668.94e92d2c9bcdf6af Library found and loaded

**Dynamic library loading** · 主规格

- **WHEN** the 旧界面框架 app starts and the Sidecar dynamic library exists at the expected path
- **THEN** the library is loaded successfully and FFI function pointers are resolved

### S-805768e5576a8cec.2997e8a76a6750b2 Library not found

**Dynamic library loading** · 主规格

- **WHEN** the 旧界面框架 app starts and the Sidecar library is missing
- **THEN** the app displays an error message indicating the Sidecar component is not installed and exits gracefully

### S-d248022acf091a7d.372d52f5f7fb6ff1 恢复既有会话也能取得上下文

**Context handle exports** · 主规格

- **WHEN** 应用重启后从数据库恢复一条会话，或切换到一条尚未在本进程建过上下文的会话
- **THEN** `ensureContext` SHALL 创建或复用对应上下文并确保工作区已初始化，随后工具调用 SHALL NOT 报 `unknown_context`

### S-f4733bf72997f9d2.1dc74602704bc88c 工具调用不读取错误的当前会话

**Context handle exports** · 主规格

- **WHEN** 一次模型轮次属于会话甲，执行工具前界面已切到会话乙
- **THEN** 这次工具调用 SHALL 仍使用调用方显式传入的甲句柄，SHALL NOT 读取当时的 `_currentId` 顶替

### S-c6e0c8c2f81d3f0c.560aae4e4baf02db 删会话先排空再删数据

**Context handle exports** · 主规格

- **WHEN** 删除一条仍有模型请求或长命令的会话
- **THEN** 桥 SHALL 先停止该上下文新调用并等待 `disposeContext` 完成，再删除数据库消息与更新列表；spill 目录 SHALL 由同一次 `dispose_context` 清理

### S-4ffc665a708abebc.eb6ffde58269ed44 没拿到句柄时不发工具请求

**Context handle exports** · 主规格

- **WHEN** 一次工具调用无法取得所属会话的句柄
- **THEN** 桥 SHALL 报错并 SHALL NOT 用空句柄、机器级默认句柄或别的会话句柄发出请求

### S-827ce8874333c9b5.cc73b158ff733246 Successful invocation

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with a valid context handle, valid parameters and callbacks
- **THEN** C++ side begins processing on that context's model gateway and returns a non-negative request ID

### S-33dd0094c8438e61.88988d4f5ecb471f Thinking mode and effort passed

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the C++ side receives both values and includes adaptive thinking configuration in the API request

### S-fbd0e5673e9e5988.3d4cd24ece1a65d3 Thinking disabled

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with `thinking_mode = "disabled"` or empty string
- **THEN** the C++ side explicitly disables thinking and leaves the output length to the provider

### S-2cdcc481d0cfdc40.0773643c34f1cd78 Invalid parameters

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with an invalid context-independent parameter (for example malformed messages JSON)
- **THEN** C++ side returns a negative error code and calls on_done with the corresponding error

### S-06f453340803af08.de55651527d89696 Empty api key keeps the existing early return

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with an empty or null api key on a valid context
- **THEN** C++ side returns 1, calls on_done(0, "", "", 0, 0), and starts no HTTP request

### S-ab95966767d4df02.7f15f3658da88517 Unknown context

**Send message via FFI** · 主规格

- **WHEN** 旧核心 calls `send_message` with an unknown context handle
- **THEN** C++ returns a negative code, delivers `unknown_context` through on_done, and does not enqueue the request

### S-0c0dcc9aad21babd.b80539817d30ab11 Versioned gateway budget

**Send message via FFI** · 主规格

- **WHEN** the Rust host calls `send_message_with_userdata_v2` with the resolved output budget
- **THEN** the transport SHALL send a positive budget as `max_tokens`, omit it for zero, and preserve the original ABI for callers of the legacy export

### S-d446ad94359600c3.334407f2efe9b952 Text chunk delivered

**Streaming text callback** · 主规格

- **WHEN** C++ receives a `content_block_delta` event with `text_delta` type
- **THEN** the `on_chunk` callback is invoked with the text string, and 旧核心 appends it to the UI

### S-fab5242fa4cbdaa1.62baee30dc2e2d9c Tool call delivered

**Tool call callback** · 主规格

- **WHEN** C++ receives `content_block_start` (tool_use) → accumulates `input_json_delta` fragments → receives `content_block_stop` for that block index
- **THEN** the `on_tool_call` callback is invoked with the complete tool_use JSON (including `id`, `name`, and fully assembled `input`)

### S-cd52ee45ea3ee7a2.29d4148e0273a37b Thinking block delivered

**Thinking block callback** · 主规格

- **WHEN** C++ receives `content_block_start` (thinking) → accumulates `thinking_delta` (thinking text) and `signature_delta` (signature) → receives `content_block_stop` for the thinking block index
- **THEN** the `on_thinking` callback is invoked with a JSON object `{"type":"thinking","thinking":"...","signature":"..."}`

### S-e0967fa2b8f86299.075f4eca2aa2ff39 No thinking in response

**Thinking block callback** · 主规格

- **WHEN** the model response does not include extended thinking (or thinking is disabled)
- **THEN** the `on_thinking` callback is not invoked

### S-8244acde54e62f8d.c87c002ab37ab60f Successful completion

**Completion callback** · 主规格

- **WHEN** C++ receives `message_stop` event
- **THEN** `on_done` is called with code 0, empty error, the `stop_reason` from `message_delta`, and the measured usage (input/output tokens)

### S-e4d479e2023f5136.659963184e51e19a Error completion

**Completion callback** · 主规格

- **WHEN** C++ encounters an HTTP error or network failure
- **THEN** `on_done` is called with non-zero code, descriptive error message, and the last known `stop_reason` (may be empty)

### S-54f0292ed308c968.eaeb6d6743955f95 token_count written from usage

**Completion callback** · 主规格

- **WHEN** 旧核心 receives usage for a message
- **THEN** the token_count column for that message row is written

### S-8d6475a2fab5d989.8ff7722496f2c3dd Error message pointer safety

**Callback pointer lifetime safety** · 主规格

- **WHEN** an error occurs during `send_message` and on_done is called with an error string
- **THEN** the error string pointer references memory in the sidecar's stable string pool (`pending_strings` deque member, cleared only at the start of the next request after the previous done was processed), not a local `std::string`

### S-0c9561bfe24327fc.08ea120099d529c8 String literal safety

**Callback pointer lifetime safety** · 主规格

- **WHEN** a fixed error message is passed to a callback
- **THEN** string literals are acceptable as they reside in static storage

### S-c880fe576eba57b0.d14ae81b3d12b06f Main isolate receives callbacks in real-time

**Callbacks created on main isolate** · 主规格

- **WHEN** the C++ side invokes a callback during an active curl stream
- **THEN** the callback 旧核心 closure executes on the main isolate immediately (not queued behind a blocked worker isolate)

### S-45ffddfa119c6b15.24dd6210e9c2f98e Worker uses rebuilt pointers

**Callbacks created on main isolate** · 主规格

- **WHEN** the worker isolate invokes send_message via FFI
- **THEN** it rebuilds the native function pointers from their addresses (received via spawn args) and passes them

### S-60e0ea2048e35f32.928bfb257e3d7be3 Future completes on done

**sendMessage completion via Completer** · 主规格

- **WHEN** on_done fires with code 0
- **THEN** the sendMessage Future completes successfully

### S-6ed8f761bb16ed61.500abaa745e7c46c Future completes with error

**sendMessage completion via Completer** · 主规格

- **WHEN** on_done fires with a non-zero code
- **THEN** the sendMessage Future completes with the error surfaced

### S-cb9305a1d3405edb.d84e83736dded768 Duplicate done ignored

**sendMessage completion via Completer** · 主规格

- **WHEN** on_done fires a second time (e.g., `message_stop` followed by `[DONE]` marker)
- **THEN** the second invocation is ignored; no StateError is thrown and the Future is not completed twice

### S-a199d4376d1f528c.a85d58657e178314 New request waits for active request

**Request serialization gate and cancellation** · 主规格

- **WHEN** `sendMessage` is called on a context while that context's previous request is still streaming
- **THEN** the new call waits until the previous request's done has been processed, then proceeds

### S-9b5a31ed784b07d9.366818ea2b54cc59 Another context does not wait

**Request serialization gate and cancellation** · 主规格

- **WHEN** two different contexts each call `sendMessage` while neither has an active request
- **THEN** both requests SHALL be in flight at the same time; neither SHALL be held behind the other's done

### S-95ce2704aafa7b6a.67099b6fef9fbde9 Timeout triggers real cancellation

**Request serialization gate and cancellation** · 主规格

- **WHEN** the 120s receive timeout fires
- **THEN** `cancel_request(handle, request_id)` is invoked, the C++ request terminates, and on_done(-1) is delivered by the curl thread before the bridge closes callables or allows a new request

### S-cce281c0d7cd6009.c7aeed56e3274847 Cancel never delivers done

**Request serialization gate and cancellation** · 主规格

- **WHEN** the existing fallback window expires after cancellation without a real done
- **THEN** the waiting Future SHALL fail with an error, the context SHALL become `context_poisoned`, no synthetic model on_done SHALL be delivered, and a new request on that context SHALL be rejected until disposal or process restart

### S-28bd9b23f381dda8.7ed5978de92a27e4 Bridge assigns unique ids

**Request-id targeted cancel (assign a per-request id)** · 主规格

- **WHEN** `sendMessage` is called
- **THEN** a fresh monotonically-increasing `request_id` is assigned before enqueueing and passed to the C++ `send_message`

### S-c6dcf694677d7752.f05c594915e45159 cancelRequest targets the fold's request id

**Request-id targeted cancel (assign a per-request id)** · 主规格

- **WHEN** `cancelRequest()` is invoked while a background fold request is the most recently enqueued/active request of that context
- **THEN** `cancel_request(handle, foldRequestId)` is called (NOT a no-arg cancel), so the fold request aborts and the user request (different id) is unaffected

### S-6fa1c7f3c398eabc.35ed8bcc6c315a20 Cancel does not reach another context

**Request-id targeted cancel (assign a per-request id)** · 主规格

- **WHEN** two contexts each have a request in flight and one context cancels its own
- **THEN** only that context's request aborts; the other context's request keeps streaming

### S-d3902b2ff2b9f4bf.bc99b06090ed66bc Symbol resolves and returns JSON

**read_image via FFI** · 主规格

- **WHEN** 旧核心 calls the exported `read_image` with a valid context handle and a valid image path inside that context's workspace
- **THEN** the returned string parses as JSON with `ok == true`, and `image.media_type` / `image.width` / `image.height` / `image.bytes` are all present

### S-e55ec88ada999155.89e6429915267f4d Failure shape matches the other tools

**read_image via FFI** · 主规格

- **WHEN** the exported `read_image` is called with a non-existent path
- **THEN** the returned JSON has `ok == false` and an `error` string, and no `image` object

### S-1243b68a0b105ab7.ecb63a7eef01fbef Clipboard holds an image

**read_clipboard_image via FFI** · 主规格

- **WHEN** the injected clipboard source yields bitmap bytes and `read_clipboard_image` is called with a valid context handle and an existing directory
- **THEN** a new `.png` file exists in that directory and the JSON reports its absolute path, `image/png`, and non-zero width/height/bytes

### S-3c3b15bcf93c70d2.c6b00247fbc2c00e Clipboard holds text only

**read_clipboard_image via FFI** · 主规格

- **WHEN** the injected clipboard source yields nothing
- **THEN** the call returns `ok:false` with `error` equal to `clipboard has no image`, and no file is written

### S-d04689a1b503b274.500389ea01c92bb5 Destination directory is created

**read_clipboard_image via FFI** · 主规格

- **WHEN** `dest_dir` points at a directory that does not exist yet
- **THEN** the directory is created recursively and the PNG is written inside it

### S-af1896fd6e635658.3da7695cffe3fac6 符号解析并返回区间

**read_spill via FFI** · 主规格

- **WHEN** 旧核心 用一份合法引用与合法区间调用导出的 `read_spill`
- **THEN** 返回的 JSON SHALL 满足 `ok == true`，且 `text` 与 spill 文件对应区间逐字节相同

### S-edb7796bc5d57e55.6f29024281426454 越界报错

**read_spill via FFI** · 主规格

- **WHEN** `offset + limit` 超过该引用的总字节数
- **THEN** 返回 SHALL 是 `ok:false`，`error` 里 SHALL 说明是越界，而不是静默返回能读到的部分

### S-163c9a91dd348b3d.8221d0698c7bb888 引用不在 spill 根目录内

**read_spill via FFI** · 主规格

- **WHEN** `ref` 指向 `~/.aliasagent/config.json`
- **THEN** 返回 SHALL 是 `ok:false`，且错误文本与"引用不存在"不同

### S-63ba6b0b43fc8092.09f60d4e0e37c80d 切点多字节字符

**read_spill via FFI** · 主规格

- **WHEN** 区间起点落在某个中文字符的第二个字节上
- **THEN** 返回 SHALL 是 `ok:false` 并说明切点落在多字节字符中间，SHALL NOT 返回半个字符

### S-089394672b94bc70.b37bb0f171b6182f 句柄指向另一个上下文时不串

**read_spill via FFI** · 主规格

- **WHEN** 上下文 `甲` 与 `乙` 各有一份 spill 文件，用 `乙` 的句柄去读 `甲` 的引用
- **THEN** 返回 SHALL 是 `ok:false`（引用不属于该上下文的目录），SHALL NOT 读回 `甲` 的内容

### S-362e209c5f4ba1ac.b648cabd21756792 桥返回父上下文实际工作区

**get_workspace 通过 FFI 暴露给 Agent 创建路径** · 主规格

- **WHEN** 父上下文已通过 `set_workspace` 设置工作区，子运行创建路径通过 `ISidecar` 查询父句柄
- **THEN** 返回值等于该父上下文的实际工作区，且不使用当前界面会话或应用主目录顶替

### S-964653949738cb01.5118af21b8ea74af 未知句柄错误保留

**get_workspace 通过 FFI 暴露给 Agent 创建路径** · 主规格

- **WHEN** 旧核心 桥用未知句柄调用 `get_workspace`
- **THEN** 调用方收到 `ok:false` 和 `unknown_context`，没有创建上下文或返回成功空串

### S-dfee0d949a83eb27.20fca0f3f05addc9 假 sidecar 与真实桥接口一致

**get_workspace 通过 FFI 暴露给 Agent 创建路径** · 主规格

- **WHEN** 测试注入实现 `ISidecar` 的假 sidecar 并运行子 Agent 创建路径
- **THEN** 假 sidecar 能记录被查询的父句柄并提供工作区，旧核心 静态分析不报告缺少接口实现

### S-eccb6f5616f8f546.f97d624bcfcdb788 Non-UTF-8 file content and null optional parameter never terminate host

**Complete FFI exception guard, atomic context entry, and UTF-8 replacement** · 主规格

- **WHEN** `grep_file`, `glob_file`, or `list_dir` is invoked through the context FFI with a `null` optional parameter or encounters GBK / invalid UTF-8 bytes in matched lines or filenames
- **THEN** the FFI call returns valid UTF-8 JSON (replacing invalid bytes or returning structured `{ok: false, error}`) without throwing across the ABI or aborting the host process, while `read_file` on invalid UTF-8 bytes continues to return `ok: false` without recording an edit observation.

### S-f04e795661d58f0b.f447d912846b21da Concurrent context disposal rejects late handle entry cleanly

**Complete FFI exception guard, atomic context entry, and UTF-8 replacement** · 主规格

- **WHEN** a context begins disposal (`disposing_ == true`) while another thread attempts to enter that context via handle resolution
- **THEN** `Context::try_enter()` refuses entry and returns `unknown_context` / `context_disposing` without racing on torn-down context resources.

### S-4f87a514216a4a35.57497e36f6c62594 Repeated gateway creation reuses cached DLL handle

**Process-lifetime sidecar library reuse** · 主规格

- **WHEN** multiple `Gateway` instances are opened and dropped sequentially against the same `sidecar.dll` path
- **THEN** the underlying DLL handle is reused from the process cache without repeated `FreeLibrary` teardown churn.
