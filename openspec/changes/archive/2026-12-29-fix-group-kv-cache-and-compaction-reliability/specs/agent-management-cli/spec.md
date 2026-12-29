## ADDED Requirements

### Requirement: 纯 CLI 委托状态与汇总透出运行中与终态缓存命中率及前缀稳定性诊断

本机管理 RPC `group.task.get` SHALL 直接按 `gateway_attempts` 聚合返回运行中与已结算状态的顶层 `metering`（包含 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`、`cache_hit_ratio`、`prefix_changes` 与 `cacheAnomaly`，并在 `publicOnly: true` 移动端查询时遵守既有隐私边界剥离内部诊断明细）；纯 CLI 的 `aliasagent dev-group status` 与 `aliasagent dev-group summary` SHALL 透出该聚合计量与诊断字段，帮助外部编程 Agent 与开发者无需翻查底层日志即可直接核对缓存效率与异常消耗。

#### Scenario: 运行中与已结算的 `dev-group status` / `summary` 和 `group.task.get` 输出缓存命中与前缀变动指标
- **WHEN** 开发者或外部编程 Agent 在一次包含多步工具调用的委托执行中或完成后运行 `aliasagent --profile dev dev-group status` / `summary` 或 `call group.task.get`
- **THEN** 返回 JSON 的计量/诊断结构明确包含 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_hit_ratio` 与 `prefix_changes`，并在存在缓存雪崩告警时包含 `cacheAnomaly` 详情
