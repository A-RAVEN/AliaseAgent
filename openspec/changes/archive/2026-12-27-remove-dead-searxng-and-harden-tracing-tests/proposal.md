## Why

1. `sidecar/src/search_provider.cpp` 早已固定跳过 SearXNG 探活并将 `g_searxng_available` 写死为 `false`，运行时永远不会使用 SearXNG，但仓库仍残留 `sidecar/src/searxng_search.{cpp,h}`、`sidecar/test/test_utils/searxng_harness.h`、`scripts/setup_searxng.{bat,sh}`、`scripts/start_searxng.bat`、`tools/searxng/` 以及 `DEBUGGING.md`、`.gitignore`、`Docs/Regression/tools.md`、`Docs/user-guide/` 等多处死代码与文档引用。
2. [Docs/known-bugs.md](../../../Docs/known-bugs.md) 中唯一留存的确定性测试缺口：`sidecar/test/ffi_tracing_test.cpp` 仍只有 3 条基础用例，缺少向 256 槽 `FfiRingBuffer` 写入 300+ 事件后的环形回绕与 `dump_ffi_ring_buffer()` 崩溃日志输出格式断言。

## What Changes

- 彻底删除运行时已停用的 SearXNG 死代码与配套脚本：
  - 删除 `sidecar/src/searxng_search.cpp`、`sidecar/src/searxng_search.h`、`sidecar/test/test_utils/searxng_harness.h`、`scripts/setup_searxng.bat`、`scripts/setup_searxng.sh`、`scripts/start_searxng.bat`、`tools/searxng/`；
  - 清理 `sidecar/CMakeLists.txt`、`sidecar/src/search_provider.{h,cpp}`、`sidecar/test/search_provider_test.cpp`、`sidecar/test/mock_server.h`、`sidecar/test/runtime_safety_test.cpp`、`DEBUGGING.md`、`.gitignore`、`Docs/Regression/tools.md`（`TW-01`）与 `Docs/user-guide/{configuration.md,tools-web.md}` 中的废弃 SearXNG 实现与指引；
  - 在 `apply_search_config_json` 中对存量配置里可能残留的 `"searxng"` JSON 键保持静默忽略（兼容旧配置文件，不因废弃字段报错），并在 `sidecar/test/search_provider_test.cpp` 增加独立的真实注册表（重置 test-mode 后）兼容单测，完整保留 `zhipuai`、`kimi`、`deepseek` 三个有效搜索后端与 `web-search` 既有工具可见性/返回契约。
- 为 `sidecar/src/crash_handler.{h,cpp}` 补充仅测试使用的日志目录切换辅助函数（`crash_set_log_dir_for_tests`）并修复 `sidecar/test/mock_server.h` 大响应单次 `send()` 截断风险，在 `sidecar/test/ffi_tracing_test.cpp` 中补齐 256 槽 `FfiRingBuffer` 写入 300+ SSE 事件后的环形回绕与 `dump_ffi_ring_buffer()` 崩溃日志格式断言（覆盖 `Last 256 FFI calls:`、最新 256 条有序条目与网关销毁后 `FFI ring buffer: empty`）。
- 原地构建并同步开发版 Release `sidecar.dll`，运行完整 C++ Catch2 `~[live]` 与 Rust 真实 DLL `gateway::tests`，并在唯一开发版验证加载与零弹窗。

## User-Facing Workflow & Acceptance Boundary

- **用户看到什么**：普通对话、搜索与配置体验零退化；存量配置中若残留 `"searxng"` 段仍正常加载不报错；文档不再出现已失效的本地 SearXNG 搭建步骤。
- **真实依赖与前置**：仅依赖本机 CMake/MSVC 工具链、Rust 工具链与唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`），无需外网或登录。
- **怎样算失败**：生产源码（`sidecar/src/`、`rust/`、`web/`、`shell/`）、`sidecar/CMakeLists.txt`、`scripts/`、`.gitignore`、`DEBUGGING.md`、`Docs/user-guide/` 或 `Docs/Regression/tools.md` 仍残留 `searxng` 引用；存量配置带 `"searxng"` 对象时 `apply_search_config_json` 报错；`ffi_tracing_test` 300 事件回绕或 `dump_ffi_ring_buffer()` 日志断言失败或临时目录句柄泄漏；或更新后的开发版 `sidecar.dll` 导致核心启动失败/触发 `desktop.alert`。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `web-search`: 明确移除已废弃的本地 SearXNG 后端实现并要求配置解析静默忽略旧 `"searxng"` 键，保持 `zhipuai`、`kimi`、`deepseek` 行为与可见性不变。
- `ffi-tracing`: 明确要求测试套件覆盖 256 槽 `FfiRingBuffer` 超过 256 次（如 300+ 次）回调写入的环形回绕与 `dump_ffi_ring_buffer()` 输出格式校验。

## Impact

- **C++ Sidecar & Tests**：`sidecar/CMakeLists.txt`、`sidecar/src/search_provider.{h,cpp}`、`sidecar/src/crash_handler.{h,cpp}`、`sidecar/src/searxng_search.{h,cpp}`（删除）、`sidecar/test/{search_provider_test.cpp,mock_server.h,runtime_safety_test.cpp,ffi_tracing_test.cpp}`、`sidecar/test/test_utils/searxng_harness.h`（删除）
- **Scripts & Docs**：`scripts/setup_searxng.{bat,sh}`（删除）、`scripts/start_searxng.bat`（删除）、`tools/searxng/`（删除）、`.gitignore`、`DEBUGGING.md`、`Docs/Regression/tools.md`、`Docs/user-guide/{configuration.md,tools-web.md}`、`Docs/known-bugs.md`
