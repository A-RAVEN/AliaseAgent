## Why

[Docs/known-bugs.md](../../../Docs/known-bugs.md) 记录了一项长期遗留的 Sidecar 并发性能瓶颈：在 `sidecar/src/search_provider.cpp` 中，`dispatch_web_search` 在调用 `provider->search(...)` 时全程持有 `provider_mutex_for(provider->name())` 互斥锁，导致同轮或跨成员并发调用同一搜索 provider（如多个并行群成员同时使用 `deepseek` 或 `kimi` 执行 `web_search`）时被完全串行化，白白放大等待延迟甚至触发总超时；同时 `zhipuai_search.cpp` 的 `g_zhipuai_mutex` 也横跨了整次阻塞 HTTP 请求，进一步锁死了同 provider 并发。

## What Changes

- **移除 `dispatch_web_search` 包裹整次 HTTP 请求的粗粒度 provider 锁**：在 `sidecar/src/search_provider.cpp` 中不再持 `provider_mutex_for(provider->name())` 阻塞执行 `provider->search(...)`，仅在配置读写（`configure` / provider 快照）时使用短锁保证线程安全。
- **收窄各搜索后端内部锁粒度，严禁持锁做网络 I/O**：
  - `sidecar/src/deepseek_search.cpp` 与 `sidecar/src/kimi_search.cpp`：调用 `search()` 时仅在开头短锁拷贝 `api_key`/`base_url`/`model` 配置快照，随后无锁使用每请求独立的 CURL handle 并发执行 HTTP 请求；
  - `sidecar/src/zhipuai_search.cpp`：`g_zhipuai_mutex` 仅在「预约下一次冷却放行时刻（`g_last_request_time`）与更新 `g_consecutive_400_count`」微秒级临界区内持有，在 `sleep_for` 冷却等待与 `curl_easy_perform()` 网络 I/O 期间一律释放锁。
- **补充确定性多线程并发 Catch2 单测**：验证同 provider 两次并发 `web_search` 在受控本地 stub 上真正重叠执行（耗时远小于串行之和），且并发 `configure()` + `search()` 无数据竞争。

## Capabilities

### New Capabilities

- 无。

### Modified Capabilities

- `web-search`：同一搜索 provider 的并发请求 SHALL 允许网络 I/O 并发执行，不再因粗粒度互斥锁全程串行阻塞，同时保持每 provider 配置线程安全与既有限流/退避语义。

## Impact

- **C++ Sidecar**：`sidecar/src/search_provider.cpp`、`sidecar/src/{deepseek_search,kimi_search,zhipuai_search}.{h,cpp}`、`sidecar/test/search_provider_test.cpp`。
- **Rust / Web**：**零修改**（ABI 与 JSON 响应格式完全不变，仅重编 `sidecar.dll` 并更新 `Docs/known-bugs.md` 清理对应遗留项）。
- **与并行变更边界**：100% 纯 C++ Sidecar 文件域，与所有 Rust / Web 变更完全物理隔离。
