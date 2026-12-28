## ADDED Requirements

### Requirement: `web_fetch` 工具可用性不依赖搜索后端配置

`web_fetch` 的工具目录注册与可见性 SHALL 独立于 `web_search` 后端配置。即使未配置任何搜索服务或搜索基础设施初始化失败，`web_fetch` 仍 SHALL 保留在工具目录中，并继续遵守既有的模板勾选、工作授权、SSRF 拦截与 Python/curl 回退规则。

#### Scenario: 未配置搜索服务时仍可使用 `web_fetch`

- **WHEN** 配置中未配置任何 `search` 后端（或 `ensure_search_infra` 初始化失败），且模板包含 `web_fetch`
- **THEN** 动态工具目录 SHALL 隐藏 `web_search`，同时保留 `web_fetch`；模型在获准工作路径下调用 `web_fetch` 读取公开网址时 SHALL 正常执行，访问内网/回环地址时 SHALL 仍被既有 SSRF 规则拒绝
