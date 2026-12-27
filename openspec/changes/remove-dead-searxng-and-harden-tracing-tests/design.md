## Context

- `sidecar/src/search_provider.cpp` 已将 `g_searxng_available` 写死为 `false` 并打印 `SearXNG liveness check: skipped (assume unavailable)`，`get_configured_providers()` 从不返回 SearXNG。
- 当前活跃搜索后端仅有 `zhipuai`、`kimi`、`deepseek` 三者，且 `openspec/specs/web-search/spec.md` 已明确无可用后端时从工具目录隐藏 `web_search`。
- `sidecar/src/model_gateway.cpp` 维护固定 256 槽 `FfiRingBuffer` 并导出 `dump_ffi_ring_buffer()`（定义于 `crash_handler.h`），以格式 `"  [%llu] %s payload=%zu"`（小写事件名 `"chunk"` / `"tool_call"` / `"thinking"` / `"done"`）写入崩溃日志；`sidecar/src/crash_handler.cpp` 中的 `crash_init()` 具进程级单次初始化闩锁且不关闭日志句柄，导致测试无法在多个用例或独立 `TempDir` 下安全隔离与清理。

## Goals / Non-Goals

**Goals:**
- 彻底移除 SearXNG C++ 实现、测试夹具、安装/启动脚本、本地目录、`.gitignore`、`DEBUGGING.md`、`Docs/Regression/tools.md` 与用户文档说明；
- 保留对旧配置 JSON 中 `"searxng"` 键的静默忽略（向后兼容旧 `config.json`），并提供测试用 `clear_test_providers()` 避免 `g_test_mode_active` 闩锁造成空断言；
- 新增仅测试用的 `crash_set_log_dir_for_tests(const char* crash_dir)`（配 RAII 守卫关闭句柄）并加固 `MockServer::serve()` 循环 `send()` 防 >64KB 截断，在 `ffi_tracing_test.cpp` 中可靠覆盖 300+ 事件回绕与 `dump_ffi_ring_buffer()` 格式断言；
- 原地构建并同步开发版 Release `sidecar.dll`，在唯一开发版完成回归验证。

**Non-Goals:**
- 不修改 `web_search` 对模型暴露的按后端分组返回结构，不改动 `zhipuai` / `kimi` / `deepseek` 搜索逻辑；
- 不改变生产路径 `crash_init()` 的幂等语义；
- 不新增免费搜索后端。

## Decisions

### D1：向后兼容存量配置中的 `"searxng"` 键与注册表清理
- 删除 `sidecar/src/searxng_search.{h,cpp}` 及 `search_provider.cpp` 中全部 `searxng` 静态变量、探活跳过日志、`SEARXNG_TIMEOUT_SEC` 与 `get_configured_providers()` 中的 SearXNG 分支；`get_configured_providers()` 与 `get_search_providers_json()` 仅保留 `zhipuai`、`kimi`、`deepseek`。
- `apply_search_config_json` 仅解析 `zhipuai`、`kimi`、`deepseek` 与会话模型凭据，对未识别键（包含旧配置中的 `"searxng"`）不报错。
- 在 `search_provider.{h,cpp}` 补充 `clear_test_providers()`（或测试重置函数）清除 `g_test_mode_active`，使旧 `"searxng"` 兼容单测真实校验 `get_configured_providers()` / `get_search_providers_json()` 而不被前面测试的 `set_test_providers({})` 掩盖。

### D2：`crash_set_log_dir_for_tests` 与 `ffi_tracing_test.cpp` 300 事件回绕测试
- 在 `sidecar/src/crash_handler.{h,cpp}` 新增测试辅助函数 `crash_set_log_dir_for_tests(const char* crash_dir)`（沿用仓库 `*_for_tests()` 惯例）：关闭先前打开的 `g_crash_log_handle`/`g_crash_log_fd`，当 `crash_dir != nullptr` 时打开 `<crash_dir>/crash.log` 供 `crash_log()` 写入，当 `crash_dir == nullptr` 时仅关闭并清空句柄，确保 Windows `~TempDir()` 删除目录无文件占用泄漏且测试与运行顺序完全无关。
- 在 `sidecar/test/mock_server.h::serve()` 将单次 `send()` 改为循环写完整个 `response` 缓冲，避免 300+ 条 SSE 事件（~69 KB）在 Windows 64 KB TCP 缓冲边界被截断。
- 在 `sidecar/test/ffi_tracing_test.cpp` 新增回绕与转储格式测试（带 RAII `CrashLogScope`）：
  1. 构造含 300 条递增长度 `text_delta`（如 payload 长度 `1..300` 对应唯一可区分字节数）+ `message_stop`（共 301 次回调 > 256 槽）的 SSE 响应；
  2. 执行 `ModelGateway::execute(...)` 后立即调用 `dump_ffi_ring_buffer()`；
  3. 关闭句柄并读取 `<TempDir>/crash.log` 断言：① 含 `Last 256 FFI calls:` 标题；② 紧随恰好 256 行匹配 `"  [<ts>] <type> payload=<len>"` 格式；③ 末行为 `done payload=0`，首条 `chunk` 的 `payload` 反映被保留的新窗口（如 `payload=46`，最早的 `payload=1..45` 已被环形覆盖）；
  4. 网关离开作用域析构后再调 `dump_ffi_ring_buffer()`，断言日志写出 `FFI ring buffer: empty`（不解引用已释放网关）。

### D3：构建、同步与开发版验收
- 执行 `powershell -File scripts/rebuild_sidecar.ps1 -BuildType Release`（配置、编译 Release `sidecar.dll` 并自动调用 `scripts/sync_sidecar_dll.ps1` 同步开发版 DLL）；
- 执行 `cmake --build sidecar/build/windows --config Release --target sidecar_tests --parallel` 并运行 `sidecar/build/windows/Release/sidecar_tests.exe "~[live]"`；
- 读取 `build/dev-native/current.txt` 设置 `ALIASAGENT_TEST_GATEWAY_DLL` 指向对应 `build/dev-native/<ver>/sidecar.dll`，运行 `cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core gateway::tests -- --ignored --test-threads=1`，完成后清除该环境变量；
- 启动唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`），核对 `core.ping`、`config.get` 工具目录与只读实窗截图（`ALERTS=0`），礼停释放端口 `16706`。

## Risks / Trade-offs

- **[Risk] `runtime_safety_test.cpp` 原先传 `"searxng":{"base_url":[]}` 测配置字段非法类型** → Mitigation：将该测试样例改为针对有效后端（如 `"kimi":{"api_key":123}` / `"zhipuai":{"api_key":[]}`），同时在 `search_provider_test.cpp` 单独保留兼容测试验证含旧 `"searxng"` 段的 `config.json` 静默忽略且不注册 SearXNG。
- **[Risk] 删掉 `tools/searxng/` 或脚本后某处构建/校验脚本引用它** → Mitigation：删除后运行 `python scripts/check_native_sources.py`、CMake 重新配置构建并核对限定范围内的零残留 grep。
