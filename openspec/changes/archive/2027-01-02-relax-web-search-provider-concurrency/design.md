## Context

当前 `sidecar/src/search_provider.cpp:471–476` 为每个 provider 维护 `g_provider_mutexes[name]`，并在 `std::async` 线程中用 `std::lock_guard<std::mutex> plock(*pmtx)` 包住整个 `provider->search(query, depth, max_results)`。同时 `sidecar/src/zhipuai_search.cpp:92` 的 `g_zhipuai_mutex` 从入口一路锁到第 275 行返回（横跨 30 秒网络 I/O）；且三个后端目前采用逐字段 `set_*` setter（特别是 `apply_deepseek_gate` 分步写入 `base_url`、`api_key` 后再写 `gate_passed`），移除粗锁后如不改为原子配置与完整快照透传会产生撕裂读甚至短暂击穿 D2 凭据闸门。

## Goals / Non-Goals

- **Goals**：
  1. 彻底消除在阻塞网络 I/O（`curl_easy_perform`）与冷却休眠（`std::this_thread::sleep_until`）期间持有任何互斥锁；
  2. 通过原子多字段 `configure(...)` + `search()` 入口一次性配置快照透传，确保并发重配与搜索零撕裂读、严守 D2 凭据闸门；
  3. 完整保留 ZhipuAI 既有的输入预校验优先、moderation 400 指数退避（含 `"不安全"`/`"敏感"` 自增、其他全部归零、`shift = min(count, 3)`）与冷却节拍，但改为“锁内预约槽位 + 锁外休眠与网络请求”。
- **Non-Goals**：
  - 不更改 `web_search` FFI 签名、入参或 JSON 返回结构；
  - 不引入新的 HTTP 连接池或第三方依赖库。

## Decisions

### 1. 移除 `search_provider.cpp` 的 `g_provider_mutexes` 整次搜索串行锁与线程安全单例

- 删除 `g_provider_mutexes` 与 `provider_mutex_for`，`dispatch_web_search` 在 `g_config_mutex` 下取得 `std::shared_ptr<ISearchProvider>` 快照后无锁并发调用 `provider->search(...)`；
- 将三个 `get_*_provider()` 顺手改为 C++11 函数内 `static auto instance = std::make_shared<...>(); return instance;` 消除懒初始化竞态。

### 2. 原子多字段 `configure(...)`、入口全量快照透传与按值 Getter

- 为 `DeepSeekSearch`、`KimiSearch`、`ZhipuAISearch` 各自增加轻量 `mutable std::mutex cfg_mutex_`：
  - 保留既有 `set_*`（内部加 `cfg_mutex_` 兼容现有单测），并新增原子多字段 `configure(...)` 供 `apply_search_config_json` / `apply_deepseek_gate` 调用；`apply_deepseek_gate` 先计算 `available`，再一次性原子写入 `(section_present, gate_passed, available ? key : "", base, model)`，彻底杜绝非 DeepSeek 地址的中间撕裂态；
  - `search()` 入口在 `cfg_mutex_` 下一次性拷贝全量 `ConfigSnapshot`（`DeepSeekSearch` 含 `gate_passed`/`api_key`/`base_url`/`model`/`transport_override` 并透传给 `build_request_body`；`KimiSearch` 含 `api_key`/`base_url`/`model` 并透传给两轮 `perform_request`；`ZhipuAISearch` 含 `api_key`/`search_engine`），之后全程无锁操作局部快照与每请求独立 CURL handle；
  - `api_key()`/`base_url()`/`model()`/`search_engine()` 等公开 getter 加锁**按值返回 `std::string`**（调用点均为值语义，消除并发引用悬垂）。

### 3. ZhipuAI 冷却槽位预约（参数校验后、锁外休眠与网络 I/O）

- 在 `zhipuai_search.cpp` 中，先完成配置快照与参数校验（`api_key.empty()` / `query.empty()` 立即返回，不碰冷却锁，保持 `Rate guard: empty key skips cooldown` `< 100ms` 契约）；
- 校验通过后在独立 `g_zhipuai_mutex`（不与 `cfg_mutex_` 嵌套）内预约槽位：首次调用（`g_last_request_time` 为默认 epoch 0）直接取 `scheduled = now`，否则按 `cooldown = BASE_COOLDOWN_MS << std::min(g_consecutive_400_count, 3)` 计算 `scheduled = max(now, g_last_request_time + cooldown)` 并更新 `g_last_request_time = scheduled`，**立即解锁**；
- 锁外 `sleep_until(scheduled)` 与 `curl_easy_perform()`；
- 请求结束后短暂加锁按既有规则更新 `g_consecutive_400_count`：**仅 HTTP 400 且正文含 `"不安全"` 或 `"敏感"` 时自增，普通 400 及所有非 400（含网络错误/429/500/200）一律归零**。

### 4. 确定性并发验证策略（不误用单线程 `MockServer`）

- **同 provider 并发重叠**：在 `search_provider_test.cpp` 通过 `set_test_providers` 注入带 3 秒超时同步屏障的测试 `ISearchProvider`，并发两次 `dispatch_web_search` 验证两者同时进入 `search()`；
- **并发 `configure()` + `search()` 线程安全与 D2 闸门防撕裂**：基于 `DeepSeekSearch::set_transport` 本地无网 stub 并发交替切换 DeepSeek/非 DeepSeek 配置并持续发起 `search()`，断言绝不出现非 DeepSeek 地址携带会话密钥的撕裂请求；
- **ZhipuAI 槽位预约与 moderation 400 回归**：抽出轻量可测内部槽位预约/400 更新 helper（含测试重置钩子）做确定性单测，避免受单线程 `MockServer`（`listen(sock, 1)`）与全局静态状态跨用例污染影响。
