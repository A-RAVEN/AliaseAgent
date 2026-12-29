## ADDED Requirements

### Requirement: 持久记录前缀指纹、缓存命中拆分与雪崩诊断保护

每次普通网关尝试记录（`gateway_attempts`）SHALL 持久化 `prefixHash`（由实际出站 `tools` 与 `system` 计算）、`prefixChanged`、`prefixChangeReason` 与缓存拆分指标（`uncachedInputTokens`、`cacheReadInputTokens`、`cacheCreationInputTokens`、`cacheHitRatio`）。对于完全未上报任何缓存字段的端点（如本地非缓存模型），`cacheReadInputTokens` 与 `cacheHitRatio` SHALL 保持 `null`（不得填 `0.0`）且不触发低命中雪崩告警或保护。当单次运行在已上报缓存字段的大上下文（估算输入超过模型窗口比例阈值）下连续出现极低缓存命中或出现意外前缀变动时，核心 SHALL 记录结构化 `cacheAnomaly` 诊断；当单次运行的累计未命中输入超过由模型窗口派生的异常保护阈值且整体缓存命中率低于阈值时，核心 SHALL 以可恢复终态 `cache_miss_storm_stopped` 中止本轮循环并明示原因与定位，且绝不关闭上下文压缩或丢失历史记录。

#### Scenario: 连续大上下文未命中触发诊断告警与可恢复保护
- **WHEN** 一名成员在支持缓存计数的端点上单次运行中连续 3 次大上下文工具续轮的实测缓存命中率低于 20%
- **THEN** 核心记录结构化 `cacheAnomaly` 诊断并可通过 `group.task.get` 与 `context.usage.list` 读取
- **AND** 若累计未命中输入继续越过由模型窗口派生的安全保护阈值且整体命中率仍低于 30%，核心以 `cache_miss_storm_stopped` 可控中止本轮并保留完整历史与已完成工作，绝不关闭后续上下文压缩

#### Scenario: 非缓存本地模型不误触雪崩告警或中止
- **WHEN** 本地模型端点在多步大上下文工具调用中未返回任何缓存读/写计数字段
- **THEN** 记录保持 `cacheHitRatio = null`，既不触发 `cacheAnomaly` 也不中止正常运行

### Requirement: 无歧义 `/v1/messages` 互斥分拆的真实输入确认

在既有 `prompt.total.v1` 与 `prompt.hit_miss.v1` 确认规则之外，当 `protocol == "messages"` 且网关返回完整的 `(input_tokens, cache_read_input_tokens, cache_creation_input_tokens)` 三元组并满足数学排他条件（`cache_read_input_tokens > 0` 且 `input_tokens < cache_read_input_tokens`，或同一进程内同 `(provider_id, credential_revision, normalized_base_url, model, protocol)` 已经由该条件自证互斥且本次总和落在本地估算合理比例界内）时，系统 SHALL 按版本化规则 `messages.exclusive_proven.v1` 确认 `actualInputTokens = input_tokens + cache_read_input_tokens + cache_creation_input_tokens` 并允许该样本进入影子校准；不依赖供应商显示别名，对仍存在语义歧义的响应继续保守保留 `unverified_split`。

#### Scenario: Anthropic 风格高缓存命中回报自证互斥并恢复校准
- **WHEN** `/v1/messages` 成功请求返回 `input_tokens=184`、`cache_read_input_tokens=222208`、`cache_creation_input_tokens=0` 且无 `prompt_tokens`
- **THEN** 系统按 `messages.exclusive_proven.v1` 确认 `actualInputTokens=222392`，不再标为 `unverified_split`，并允许后续同前缀请求利用该样本校准本地估算

#### Scenario: 首次零缓存且无独立总量的未知转发代理仍保守拒认
- **WHEN** 一个尚未自证互斥的 `/v1/messages` 端点首次返回 `input_tokens=5000`、`cache_read_input_tokens=0`、`cache_creation_input_tokens=0` 且无 `prompt_tokens`
- **THEN** 系统保持 `actualInputTokens=null` 与 `reason="unverified_split"`，不猜测其语义
