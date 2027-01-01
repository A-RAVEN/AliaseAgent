# web-search Specification

## Purpose
TBD - created by archiving change add-deepseek-web-search. Update Purpose after archive.
## Requirements
### Requirement: 后端清单与可用性

系统 SHALL 支持多个搜索后端，每个后端 SHALL 声明自己的名字与一句人能看懂的说明，并 SHALL 自己判断"我配好了没有"。可用的后端 SHALL 组成一份清单；一次搜索 SHALL 只发给本次调用指定的后端，未指定时发给全部可用后端。

至少 SHALL 支持这三个：`zhipuai`、`kimi`、`deepseek`。前两个需要各自在 `search` 段配密钥；`deepseek` 的凭据来源见 `deepseek-search-provider` 那份规范（自己写一份，或**仅当模型地址确实指向 DeepSeek 时**回落复用）。已废弃的本地 SearXNG 后端实现 SHALL 被移除，且配置加载 SHALL 静默忽略旧配置中可能残留的 `searxng` 键而不报错。

#### Scenario: 可用清单反映真实配置

- **WHEN** 配置里写了 `search.deepseek` 且密钥可用
- **THEN** 可用后端清单 SHALL 至少包含 `deepseek`；清单里 SHALL NOT 出现没有配好凭据的后端或已移除的 `searxng`

#### Scenario: 指定后端时只发给它

- **WHEN** 一次 `web_search` 调用指定了 `providers: ["kimi"]`
- **THEN** 这次搜索 SHALL 只调用 `kimi`，SHALL NOT 调用清单里的其它后端

#### Scenario: 存量配置含废弃 searxng 段时平滑兼容

- **WHEN** `apply_search_config_json` 收到包含 `"searxng": {"base_url": "http://localhost:8888"}` 的旧配置
- **THEN** 配置初始化 SHALL 成功返回且不因该废弃键报错，同时不注册任何 SearXNG 搜索后端

### Requirement: 搜索工具的可见性

`web_search` 工具 SHALL 只在**可用后端清单非空**时出现在发给模型的工具定义里；清单为空时该工具 SHALL 完全不出现（而不是出现一个调用必然失败的工具）。这份清单 SHALL 在决定工具可见性的那一刻按当前配置算出来。

#### Scenario: 有 DeepSeek 模型就有搜索工具

- **WHEN** 会话模型用的是 Anthropic 兼容的 DeepSeek 端点且密钥齐全，`search` 段为空
- **THEN** 发给模型的工具定义里 SHALL 含 `web_search`（这条行为与改动前不同：以前必须有付费搜索密钥才有）

#### Scenario: 清单为空时工具不出现

- **WHEN** 所有后端都不可用
- **THEN** 工具定义里 SHALL 没有 `web_search`，SHALL NOT 用一个空清单去注册这个工具

### Requirement: 搜索入口的输入与返回形状

`web_search` 对模型暴露的参数 SHALL 保持不变：`query`（必填）、`providers`（可选，指定后端）、`depth`（可选）、`max_results`（可选，条数上限）。返回 SHALL 保持不变：按后端分组的命名空间结构，每组里是结果条目（标题、网址、正文）与可能的错误。新增后端 SHALL NOT 改变这两个形状。

#### Scenario: 形状不变

- **WHEN** 新增 `deepseek` 后端之后，模型调用 `web_search` 并得到结果
- **THEN** 返回 SHALL 仍是按后端分组的命名空间结构，条目字段仍是标题、网址、正文；SHALL NOT 出现只属于某个后端的私有字段

#### Scenario: 一个后端失败不影响别的

- **WHEN** 一次搜索同时发给两个后端，其中一个失败
- **THEN** 返回里那个后端 SHALL 带自己的错误说明，另一个后端的结果 SHALL 照常返回

### Requirement: Exception-safe OpenAI SSE transport and non-blocking search dispatch
`openai_transport.cpp` SHALL catch `nlohmann::json::exception` and validate JSON field types inside `parse_openai_event`, accept both `"data: "` and space-free `"data:"` SSE lines, and free `curl_slist` request headers without leaking. `search_provider.cpp::dispatch_web_search` SHALL NOT hold `g_dispatch_mutex` across `std::future` destruction, SHALL validate config field types before `.get<std::string>()`, SHALL serialize results with `error_handler_t::replace`, and SHALL guarantee `curl_global_init` via `std::call_once`.

#### Scenario: Malformed OpenAI SSE field types and space-free data prefix are handled safely
- **WHEN** an OpenAI SSE chunk arrives as `data:{"choices":[{"delta":{"content":123}}]}` or `data:{"choices":[{"delta":{"content":"ok"}}]}`
- **THEN** the space-free `"data:"` line is parsed, invalid field types do not throw into libcurl, and `curl_slist` headers are freed when the request completes.

#### Scenario: Timed-out search provider does not lock out concurrent callers
- **WHEN** one search provider blocks until timeout inside `dispatch_web_search`
- **THEN** `g_dispatch_mutex` is not held during provider execution or `std::future` teardown, allowing concurrent search dispatches to proceed without blocking for 60 seconds.

### Requirement: 无可用搜索后端时的只读诊断与可执行错误说明

系统 SHALL 在保持「无可用搜索后端时不对模型暴露 `web_search` 工具」的前提下，通过只读模板工具状态与侧车调用返回向用户和调用方提供清晰的不可用原因，且 MUST NOT 暴露任何密钥或凭据。

#### Scenario: 模板列表反映搜索后端未配置原因

- **WHEN** `config.json` 未配置任何可用搜索后端（`deepseek`、`zhipuai`、`kimi` 均不可用），客户端经 `template.list` 读取模板状态
- **THEN** 返回的 `toolStates.web_search` SHALL 标明 `available: false`、`enabled: false` 与包含可配后端名（`deepseek`、`zhipuai`、`kimi`）的可读中文说明，且模型请求的工具清单中 SHALL NOT 出现 `web_search`

#### Scenario: 直接调用侧车搜索时的可执行错误指引

- **WHEN** 侧车 `dispatch_web_search` 在无可用后端时被调用，或请求的 `providers` 均不在已配置清单中
- **THEN** 返回 SHALL 保持 `ok: false` 与原有错误前缀（`No search providers configured` / `None of the requested providers are configured`），并附带可配后端列表或当前可用后端名，SHALL NOT 包含任何密钥或凭据值

### Requirement: 多后端并发搜索与单后端无网络阻塞锁

`dispatch_web_search` SHALL 并发派发所有选中的搜索后端，且 MUST NOT 在执行阻塞网络 I/O（`provider->search` / `curl_easy_perform`）或限流休眠期间持有阻塞同后端其他请求的互斥锁。各搜索后端 MUST 通过原子多字段配置与入口全量快照透传保证并发重配与 `search()` 线程安全（严守 DeepSeek D2 凭据闸门无撕裂读），并在需要发包节拍控制（如 ZhipuAI 冷却退避）时在输入校验之后仅在独立短锁内预约发包槽位、锁外休眠与请求，保持既有 moderation 400 指数退避语义。

#### Scenario: 同一搜索后端并发收到两次搜索请求

- **WHEN** 两个并发调用同时通过 `dispatch_web_search` 请求同一已配置搜索 provider
- **THEN** 两次请求的 `provider->search` 能够同时进入执行而不互相串行阻塞，且均正确返回各自结果

#### Scenario: 并发搜索期间原子切换后端配置

- **WHEN** 多个线程正在执行同一后端的 `search()` 时另一线程并发调用原子 `configure()` 切换凭据或将 DeepSeek 地址切为非 DeepSeek 地址
- **THEN** 进行中的请求使用入口一致快照完成执行，不发生数据竞争、撕裂读或将非 DeepSeek 凭据误发，后续请求生效新配置

