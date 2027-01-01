# tool-result-continuation Specification

## Purpose

保证长工具结果在可用容量内完整交付，必要时允许原调用者按权限续读未收到的部分，保留跨群消息的进度并避免重复执行原操作。

## Requirements
### Requirement: 长结果按原权限完整交付

系统 SHALL 按真实可用上下文和传输容量提供完整结果或可继续读取的引用。原生、历史重放与外部工具桥都 MUST 保持结果可追溯。读取剩余内容 MUST NOT 重新执行原工具。既有可续读的命令输出和文件引用仍然有效。

#### Scenario: 长消息中段包含工作要求

- **WHEN** group_read 返回的消息在中段包含唯一要求，整页超过原 8000 个 UTF-16 单元门槛
- **THEN** 能容纳时完整送达。需要分段时，模型从已交付内容得知如何取回中段，读完后与原消息逐字相同，下一批不会丢失或重复消费

#### Scenario: 已消费的跨群结果

- **WHEN** 目标群新回复、验收版本或工作列表超出本页容量
- **THEN** 只有已交付或已保存成可访问结果的部分才允许确认消费。剩余信息可按相同身份和版本获取，部分 JSON 不冒充完整对象

#### Scenario: 带副作用的长工具返回

- **WHEN** 读取同一 MCP 调用的多页结果，重读某一页或重新打开对话
- **THEN** 原调用只执行一次，页边界连续，完整内容可核对。撤权、错误作用域、失效引用或版本不符时明确拒绝且不泄露内容

### Requirement: 跨群读取尊重显式等待

群读取 SHALL 区分等待结束与请求结束。系统 MUST NOT 将有效的显式时长静默缩为 15 秒或因时间换算溢出而出错。

#### Scenario: 等待中的新进展或撤权

- **WHEN** 指定等待 60 秒，前 15 秒无事件，第 20 秒出现新消息或授权被撤销
- **THEN** 对应地返回新进展或拒绝访问。取消、待验或终态可以更早返回。等待自然结束不取消原委托

### Requirement: 普通网关全工具通用的最坏密度双上限有界投影与续读

普通网关模型在投影全部文本型工具结果（覆盖文件检索、文件读写、MCP、跨群、分页工具及未来新工具）时，系统 SHALL 按最终投影后的序列化字节与最坏 token 密度（1 byte ≈ 1 token），从 `cfg.window` 派生单条结果内联上限（`max(window * 3 / 100, 4096)`）与单轮（单条助手消息全部并行工具结果合计）总内联上限（`max(window * 6 / 100, 8192)`），并为同轮工具必要回执预留最小空间：
1. `read_tool_result` 与 `read_spill` 同样计入单轮总预算，由 Rust 侧按实际 `cfg.window` 下发 `read_spill` 上限并按本轮剩余容量截短分页切片，保留原游标与准确 `nextOffset`，MUST NOT 生成递归分页引用；
2. `read_context_source` 保留自身游标协议并收紧既有 `sourceBudgetBytes`；`group_read` 与 `group_external_read` 复用既有授权回执查找路径；MCP 沿用原 `serviceBinding`；`read_image` 保留图片块仅对其文本部分应用文本预算；
3. 其余超限工具结果复用既有静态挂入的 `read_tool_result` 投影为有界预览与续读句柄，并稳定化 `continuation::save()` 的 `run` 键（`call["runId"] → message → turn.run_id`）及兼容 `toolName` 以防跨轮 `reference` 漂移；数据库 MUST 完整保留原始 `call["result"]` 供无损历史追溯与逐字拼回。

#### Scenario: 单条超大 MCP/文件结果或同轮 15 路分页/并行调用均受单轮总预算约束且可续读

- **WHEN** 普通网关成员单次调用任意工具返回数 MB 结果，或同一步并行发起 15 次工具/分页调用（含 `read_spill`/`read_tool_result`）累计超出单轮总内联上限，随后继续对话或经 `continueWork` 重建历史
- **THEN** 模型上下文在当前步与历史重建中均严格受限于单条与单轮序列化总预算，分页工具保留原游标不套娃，`read_context_source`/`group_external_read`/MCP 沿用各自原授权与续读契约，数据库完整原件无损可逐字拼回且跨轮 `reference` 保持稳定
