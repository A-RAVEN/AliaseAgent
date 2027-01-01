## ADDED Requirements

### Requirement: 多后端并发搜索与单后端无网络阻塞锁

`dispatch_web_search` SHALL 并发派发所有选中的搜索后端，且 MUST NOT 在执行阻塞网络 I/O（`provider->search` / `curl_easy_perform`）或限流休眠期间持有阻塞同后端其他请求的互斥锁。各搜索后端 MUST 通过原子多字段配置与入口全量快照透传保证并发重配与 `search()` 线程安全（严守 DeepSeek D2 凭据闸门无撕裂读），并在需要发包节拍控制（如 ZhipuAI 冷却退避）时在输入校验之后仅在独立短锁内预约发包槽位、锁外休眠与请求，保持既有 moderation 400 指数退避语义。

#### Scenario: 同一搜索后端并发收到两次搜索请求

- **WHEN** 两个并发调用同时通过 `dispatch_web_search` 请求同一已配置搜索 provider
- **THEN** 两次请求的 `provider->search` 能够同时进入执行而不互相串行阻塞，且均正确返回各自结果

#### Scenario: 并发搜索期间原子切换后端配置

- **WHEN** 多个线程正在执行同一后端的 `search()` 时另一线程并发调用原子 `configure()` 切换凭据或将 DeepSeek 地址切为非 DeepSeek 地址
- **THEN** 进行中的请求使用入口一致快照完成执行，不发生数据竞争、撕裂读或将非 DeepSeek 凭据误发，后续请求生效新配置
