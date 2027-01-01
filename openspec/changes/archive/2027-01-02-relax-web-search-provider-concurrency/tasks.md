## 1. Sidecar 搜索后端锁粒度与原子配置重构（纯 C++）

- [x] 1.1 `[委派 AliasAgent 开发群]` 修改 `sidecar/src/search_provider.cpp`：移除 `g_provider_mutexes` / `provider_mutex_for` 与 `dispatch_web_search` 中包裹 `provider->search(...)` 的互斥锁；改造 `apply_search_config_json` / `apply_deepseek_gate` 改为先判定 `available` 再调用各后端原子多字段 `configure(...)`。
- [x] 1.2 `[委派 AliasAgent 开发群]` 修改 `sidecar/src/{deepseek_search,kimi_search,zhipuai_search}.{h,cpp}`：补充 `cfg_mutex_`、原子多字段 `configure(...)`（保留加锁 `set_*` 兼容旧单测）、`search()` 入口全量快照透传（覆盖 `build_request_body` / `perform_request`）、按值返回 `std::string` 的 getter 及 C++11 线程安全 `get_*_provider()` 单例；将 `zhipuai_search.cpp` 的 `g_zhipuai_mutex` 收窄为“输入校验后、独立短锁预约槽位（含首次 epoch 0 判定）+ 锁外 `sleep_until` 与 `curl_easy_perform` + 锁内按既有 moderation 400 规则更新计数”。
- [x] 1.3 `[委派 AliasAgent 开发群]` 在 `sidecar/test/search_provider_test.cpp` 新增：带 3 秒超时屏障的同 provider 双并发重叠测试、基于 `DeepSeekSearch::set_transport` 的并发 `configure()` + `search()`（含 D2 防撕裂断言）线程安全测试，以及 ZhipuAI 槽位预约与 moderation 400 内部 helper 确定性回归测试（不误用单线程 `MockServer`）。

## 2. 构建验证、实机核验与收尾

- [x] 2.1 `[主 Agent 直做]` 重新构建 Release `sidecar.dll` 与 `sidecar_tests.exe`，运行全量 Catch2（`~[live]`）与 Rust 真实 `sidecar.dll` 网关测试全绿；原地更新开发版 `sidecar.dll` 并在唯一开发版（`16706`）验证正常加载且无告警（`desktop.alert = 0`）。
- [x] 2.2 `[主 Agent 直做]` 清理 [Docs/known-bugs.md](../../../Docs/known-bugs.md) 中已解决的 `web_search` 同 provider 串行遗留条目，先同步 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行 `openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`。
- [x] 2.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付并归档。
