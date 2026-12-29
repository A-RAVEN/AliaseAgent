# gateway-context-usage Specification

## Purpose
明确普通网关每次请求的计量依据、预算边界与校准范围，区分实际消耗、估算和缺测，确保重开后仍能逐次核对主请求、工具续轮和摘要生成的成本。
## Requirements
### Requirement: 每次普通网关尝试独立对账

系统 SHALL 对每次主请求、工具续轮、纠错、选段、L1、L2 和容量重试分配独立身份，按所属会话、成员、运行、用途和可用的发送标识关联预检、出站、预算及终态。核对依据 SHALL 在重启和测试进程清理后可读，禁止通过邻近时间、最后一条助手消息或累计用量推断归属。

#### Scenario: 两个成员交错调用并穿插后台摘要
- **WHEN** 甲首次请求后调用工具并继续，乙同时发言，后台另有摘要完成
- **THEN** 各次请求分别对应自己的出站投影与终态，工具续轮不累加前一次输入，摘要和乙的回报不能更新甲的主快照

#### Scenario: 预检拒发、超限重试及取消
- **WHEN** 本地拒发一个候选，另一次实际出站后超限并合法重试，用户取消后旧终态迟到
- **THEN** 拒发记录无实际出站和实测值，重试关联原尝试并保留原始错误阶段。重复或迟到终态不重复计量、不改变取消结果、不替换较新的证据

#### Scenario: 重启恢复
- **WHEN** 在网关出站后、收到完整用量前核心中断，或打开没有本功能记录的旧库
- **THEN** 已记录的尝试保留最后可证阶段，缺少终态明确显示中断或未知。旧记录不虚构用量，不为取数补发请求

### Requirement: 按已确认的协议语义核算完整输入

系统 SHALL 保留允许的原始输入、缓存读取、缓存创建、输出计数字段及存在性，按可核验且有版本的规则导出完整输入 A 和可用性原因。仅成功、完整且语义确定的样本可用于校准。原始计量、完整上下文输入和费用统计 MUST 分开。

#### Scenario: 互斥字段与已含缓存的总数
- **WHEN** 一种协议报告互斥输入 5、读取 7、创建 11，另一种协议报告总输入 23 且命中 7
- **THEN** 两者的 A 都为 23。写入分档、别名、输出和已含的缓存明细均不重复相加

#### Scenario: 流首尾、缺数及未知语义
- **WHEN** 首帧有输入，末帧补充输出或重复累计值，或者只收到无法确认是否含缓存的 35
- **THEN** 按协议合并同一请求各字段，累计值不累加。缺失、冲突、负数、溢出或无法解释的用量保留原因，A 未知时不得填零或进入校准

### Requirement: 校准依据可复核

每条新规则 SHALL 在相同真实请求上对照现行估算、事前预测和完整回报，并用独立的后续请求验证。报告 MUST 包含模型与规则版本、样本范围、有效和排除数、逐次误差、低估尾部及等待和容量误判。不得以重复发送同一业务请求取得对照。

#### Scenario: 只有单个有效读数或同一批数据被用来选规则
- **WHEN** 还没有独立验证样本，或无法核对每次调用
- **THEN** 保留原估算并报告缺口，不把旧比值、训练样本或跨模型平均值作为启用依据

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

