## 1. 移除 SearXNG 死代码与配套脚本（Implementation）

- [ ] 1.1 删除 `sidecar/src/searxng_search.cpp`、`sidecar/src/searxng_search.h`、`sidecar/test/test_utils/searxng_harness.h`、`scripts/setup_searxng.bat`、`scripts/setup_searxng.sh`、`scripts/start_searxng.bat` 及 `tools/searxng/`。
- [ ] 1.2 从 `sidecar/CMakeLists.txt`、`sidecar/src/search_provider.h`、`sidecar/src/search_provider.cpp`、`sidecar/test/mock_server.h`、`sidecar/test/runtime_safety_test.cpp` 与 `sidecar/test/search_provider_test.cpp` 移除废弃 SearXNG 实现与测试引用；新增测试重置辅助 `clear_test_providers()`，并在 `search_provider_test.cpp` 补一条兼容单测验证旧配置中残留 `"searxng"` 段时 `apply_search_config_json` 静默成功且 `get_configured_providers()` / `get_search_providers_json()` 不含 `searxng`。
- [ ] 1.3 清理 `.gitignore`、`DEBUGGING.md`、`Docs/Regression/tools.md`（`TW-01`）、`Docs/user-guide/configuration.md` 与 `Docs/user-guide/tools-web.md` 中过时的 SearXNG 引用与安装说明。

## 2. 补齐 FFI 环形缓冲 300 事件回绕与转储测试（Implementation & Tests）

- [ ] 2.1 在 `sidecar/src/crash_handler.{h,cpp}` 新增测试隔离辅助 `crash_set_log_dir_for_tests(const char* crash_dir)`（关闭已有句柄、打开测试目录 `crash.log` 或在 `nullptr` 时关闭释放，保持生产 `crash_init()` 幂等语义不变），并修复 `sidecar/test/mock_server.h::serve()` 循环 `send()` 防止 >64 KB SSE 响应被截断。
- [ ] 2.2 在 `sidecar/test/ffi_tracing_test.cpp` 中新增 300+ SSE 事件回绕与 `dump_ffi_ring_buffer()` 输出格式断言（使用 RAII 句柄守卫确保 Windows `TempDir` 清理无残留，断言 `Last 256 FFI calls:`、恰好 256 行 `"  [<ts>] <type> payload=<len>"`、末行为 `done payload=0` 且最早 `chunk` 被环形覆盖，以及网关析构后写出 `FFI ring buffer: empty`）。

## 3. 构建、全量工程回归与开发版验证（Build & Acceptance）

- [ ] 3.1 执行 `powershell -File scripts/rebuild_sidecar.ps1 -BuildType Release`（编译 Release `sidecar.dll` 并同步至开发版），再执行 `cmake --build sidecar/build/windows --config Release --target sidecar_tests --parallel` 并运行 `sidecar/build/windows/Release/sidecar_tests.exe "~[live]"`（0 失败）；读取 `build/dev-native/current.txt` 设置 `ALIASAGENT_TEST_GATEWAY_DLL` 运行 `cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core gateway::tests -- --ignored --test-threads=1`（随后清除环境变量）。
- [ ] 3.2 核实生产源码（`sidecar/src/`、`rust/`、`web/`、`shell/`）、`sidecar/CMakeLists.txt`、`scripts/`、`.gitignore`、`DEBUGGING.md`、`Docs/user-guide/` 与 `Docs/Regression/tools.md` 零 `searxng` 残留（`sidecar/test/` 仅保留兼容旧配置单测）。
- [ ] 3.3 核对开发版 `sidecar.dll` 哈希与最新构建一致，启动唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`，持续监控 stderr `desktop.alert`），通过 CLI 核对 `core.ping`、`config.get` 工具目录与实窗只读截图（`ALERTS=0`），正常礼停释放端口 `16706`。
- [ ] 3.4 同步清理 `Docs/known-bugs.md` 中 `ffi_tracing_test.cpp` 已闭环条目，运行 `openspec validate remove-dead-searxng-and-harden-tracing-tests --strict`、`python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`。

## 4. 独立复审与归档（Independent Post-Review & Closeout）

- [ ] 4.1 派发未参与实施的独立子 agent 复审源码 diff、单测输出与唯一开发版实证，修复阻断项并获 `VERDICT: PASS` 后归档并同步主规格、RoadMap、TODO 与回归目录。
