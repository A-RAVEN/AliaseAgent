## MODIFIED Requirements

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
