# web-search

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-5f630d58a7057160.01a1eb92614f3874 可用清单反映真实配置

**后端清单与可用性** · 主规格

- **WHEN** 配置里写了 `search.deepseek` 且密钥可用
- **THEN** 可用后端清单 SHALL 至少包含 `deepseek`；清单里 SHALL NOT 出现没有配好凭据的后端或已移除的 `searxng`

### S-f2432b110a53fe56.8be928640882fb55 指定后端时只发给它

**后端清单与可用性** · 主规格

- **WHEN** 一次 `web_search` 调用指定了 `providers: ["kimi"]`
- **THEN** 这次搜索 SHALL 只调用 `kimi`，SHALL NOT 调用清单里的其它后端

### S-d8810666ddec74f9.a2214ba001d0ea09 存量配置含废弃 searxng 段时平滑兼容

**后端清单与可用性** · 主规格

- **WHEN** `apply_search_config_json` 收到包含 `"searxng": {"base_url": "http://localhost:8888"}` 的旧配置
- **THEN** 配置初始化 SHALL 成功返回且不因该废弃键报错，同时不注册任何 SearXNG 搜索后端

### S-1cb0ef7a877f6a5b.09f38baa196b0b19 有 DeepSeek 模型就有搜索工具

**搜索工具的可见性** · 主规格

- **WHEN** 会话模型用的是 Anthropic 兼容的 DeepSeek 端点且密钥齐全，`search` 段为空
- **THEN** 发给模型的工具定义里 SHALL 含 `web_search`（这条行为与改动前不同：以前必须有付费搜索密钥才有）

### S-adb8a4fab0cc19e3.032fbf4c70e558b8 清单为空时工具不出现

**搜索工具的可见性** · 主规格

- **WHEN** 所有后端都不可用
- **THEN** 工具定义里 SHALL 没有 `web_search`，SHALL NOT 用一个空清单去注册这个工具

### S-6f1920f09586aa84.568b072f6dce977f 形状不变

**搜索入口的输入与返回形状** · 主规格

- **WHEN** 新增 `deepseek` 后端之后，模型调用 `web_search` 并得到结果
- **THEN** 返回 SHALL 仍是按后端分组的命名空间结构，条目字段仍是标题、网址、正文；SHALL NOT 出现只属于某个后端的私有字段

### S-f67967ea240698f5.12f4a50f30eacdbf 一个后端失败不影响别的

**搜索入口的输入与返回形状** · 主规格

- **WHEN** 一次搜索同时发给两个后端，其中一个失败
- **THEN** 返回里那个后端 SHALL 带自己的错误说明，另一个后端的结果 SHALL 照常返回

### S-dd8ee438d69bc77b.7da64f1b701ba514 Malformed OpenAI SSE field types and space-free data prefix are handled safely

**Exception-safe OpenAI SSE transport and non-blocking search dispatch** · 主规格

- **WHEN** an OpenAI SSE chunk arrives as `data:{"choices":[{"delta":{"content":123}}]}` or `data:{"choices":[{"delta":{"content":"ok"}}]}`
- **THEN** the space-free `"data:"` line is parsed, invalid field types do not throw into libcurl, and `curl_slist` headers are freed when the request completes.

### S-9c0a804b5f251aaa.8e9042b29773f219 Timed-out search provider does not lock out concurrent callers

**Exception-safe OpenAI SSE transport and non-blocking search dispatch** · 主规格

- **WHEN** one search provider blocks until timeout inside `dispatch_web_search`
- **THEN** `g_dispatch_mutex` is not held during provider execution or `std::future` teardown, allowing concurrent search dispatches to proceed without blocking for 60 seconds.

### S-29c87ff068cf8165.f862ee6820d31f1b 模板列表反映搜索后端未配置原因

**无可用搜索后端时的只读诊断与可执行错误说明** · 主规格

- **WHEN** `config.json` 未配置任何可用搜索后端（`deepseek`、`zhipuai`、`kimi` 均不可用），客户端经 `template.list` 读取模板状态
- **THEN** 返回的 `toolStates.web_search` SHALL 标明 `available: false`、`enabled: false` 与包含可配后端名（`deepseek`、`zhipuai`、`kimi`）的可读中文说明，且模型请求的工具清单中 SHALL NOT 出现 `web_search`

### S-8daeac3ebc5e06ad.c8f01866dd03411b 直接调用侧车搜索时的可执行错误指引

**无可用搜索后端时的只读诊断与可执行错误说明** · 主规格

- **WHEN** 侧车 `dispatch_web_search` 在无可用后端时被调用，或请求的 `providers` 均不在已配置清单中
- **THEN** 返回 SHALL 保持 `ok: false` 与原有错误前缀（`No search providers configured` / `None of the requested providers are configured`），并附带可配后端列表或当前可用后端名，SHALL NOT 包含任何密钥或凭据值

### S-f1ee9928b73caa3c.790250a1532904f8 同一搜索后端并发收到两次搜索请求

**多后端并发搜索与单后端无网络阻塞锁** · relax-web-search-provider-concurrency (ADDED)

- **WHEN** 两个并发调用同时通过 `dispatch_web_search` 请求同一已配置搜索 provider
- **THEN** 两次请求的 `provider->search` 能够同时进入执行而不互相串行阻塞，且均正确返回各自结果

### S-2fac66b111ff1a4d.9d1cddafdfa5d17e 并发搜索期间原子切换后端配置

**多后端并发搜索与单后端无网络阻塞锁** · relax-web-search-provider-concurrency (ADDED)

- **WHEN** 多个线程正在执行同一后端的 `search()` 时另一线程并发调用原子 `configure()` 切换凭据或将 DeepSeek 地址切为非 DeepSeek 地址
- **THEN** 进行中的请求使用入口一致快照完成执行，不发生数据竞争、撕裂读或将非 DeepSeek 凭据误发，后续请求生效新配置
