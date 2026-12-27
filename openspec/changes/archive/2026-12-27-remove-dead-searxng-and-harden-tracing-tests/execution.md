# `remove-dead-searxng-and-harden-tracing-tests`（H2）执行与验收记录

## 1. 死代码清理与零残留核对

- 删除文件与目录：`sidecar/src/searxng_search.{cpp,h}`、`sidecar/test/test_utils/searxng_harness.h`、`scripts/setup_searxng.{bat,sh}`、`scripts/start_searxng.bat`、`tools/searxng/`。
- 清理引用：`sidecar/CMakeLists.txt`、`sidecar/src/search_provider.{h,cpp}`、`sidecar/test/{mock_server.h,runtime_safety_test.cpp,search_provider_test.cpp}`、`.gitignore`、`DEBUGGING.md`、`Docs/Regression/tools.md`（`TW-01`）、`Docs/user-guide/{configuration.md,tools-web.md}`。
- 范围零残留核查（`sidecar/src/`、`rust/`、`web/`、`shell/`、`sidecar/CMakeLists.txt`、`scripts/`、`.gitignore`、`DEBUGGING.md`、`Docs/user-guide/`、`Docs/Regression/tools.md`）：**`SEARXNG_RESIDUAL_COUNT=0`**（`sidecar/test/search_provider_test.cpp` 仅保留旧 `"searxng"` 配置键静默兼容单测）。

## 2. 工程构建与回归测试

- `powershell -File scripts/rebuild_sidecar.ps1 -BuildType Release`：编译 Release `sidecar.dll` 并同步至 `build/dev-native/13243ceb8c20e9cbf100d2df2c2203fea42d1c26184643d9a4535bf936639542/sidecar.dll`（`SHA256=6111E20C67A4F5A4C7BAD8975675D21F8019286527FF02F9CB79F4A39629FE4A`）。
- `cmake --build sidecar/build/windows --config Release --target sidecar_tests --parallel` + `sidecar_tests.exe "~[live]"`：**All tests passed（6,586 assertions in 442 test cases）**，含：
  - `Search config: deprecated searxng key is ignored and never registered`（通过 `clear_test_providers()` 实测真实注册表）
  - `FFI: ring buffer wraps after 300+ events and dump formats crash log cleanly`（经 `crash_set_log_dir_for_tests` 与循环 `send()` `MockServer` 写入 300 条递增长度 `text_delta` + `message_stop`，断言 `Last 256 FFI calls:`、256 条 `"  [<ts>] <type> payload=<len>"`、保留 `46..300` + `done payload=0` 以及网关析构后 `FFI ring buffer: empty`）。
- Rust 真实 DLL 网关测试（`ALIASAGENT_TEST_GATEWAY_DLL` 指向上述同步 DLL）：`gateway::tests -- --ignored --test-threads=1` **5 passed / 0 failed**。
- 静态校验：`openspec validate remove-dead-searxng-and-harden-tracing-tests --strict` PASS，`sync_regression_cases.py --check` PASS（`2,981` 条），`check_native_sources.py` PASS（`4,680` 文件）；已清理 `Docs/known-bugs.md` 中 `ffi_tracing_test.cpp` 闭环条目。

## 3. 唯一开发版真实路径验证

- 启动唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`（`PID=14288`，核心 `PID=5300`，数据根 `%USERPROFILE%/.aliasagent-dev`，持续监控 stderr）：
  - `core.ping` 返回 `ok: true, profile: "dev"`，`config.get` 返回 `48` 工具含 `run_command`；
  - 核实 `aliasagent-core.exe` 实际加载模块路径精确等于 `build/dev-native/13243ceb8c20e9cbf100d2df2c2203fea42d1c26184643d9a4535bf936639542/sidecar.dll`（`SHA256=6111E20C...`）；
  - 非交互只读截图：`build/history-review/stage-h2-dev-accept.png`（`183,772` bytes），`ALERTS=0`，`core.shutdown` 退出码 `0` 且端口 `16706` 已释放。

## 4. 独立后审与归档

- 独立后审子 agent（`d6d1be5f`）复核删除文件清单、源码/文档/测试 diff、DLL SHA-256 一致性、`sidecar_tests.exe "[ffi_tracing],[compat]"`（787 断言 / 5 用例）、限定范围 `git grep -i searxng`（0 命中）、静态门禁与实窗截图，返回 **`VERDICT: PASS`**（零阻断项）。

