## ADDED Requirements

### Requirement: 普通网关全工具通用的最坏密度双上限有界投影与续读

普通网关模型在投影全部文本型工具结果（覆盖文件检索、文件读写、MCP、跨群、分页工具及未来新工具）时，系统 SHALL 按最终投影后的序列化字节与最坏 token 密度（1 byte ≈ 1 token），从 `cfg.window` 派生单条结果内联上限（`max(window * 3 / 100, 4096)`）与单轮（单条助手消息全部并行工具结果合计）总内联上限（`max(window * 6 / 100, 8192)`），并为同轮工具必要回执预留最小空间：
1. `read_tool_result` 与 `read_spill` 同样计入单轮总预算，由 Rust 侧按实际 `cfg.window` 下发 `read_spill` 上限并按本轮剩余容量截短分页切片，保留原游标与准确 `nextOffset`，MUST NOT 生成递归分页引用；
2. `read_context_source` 保留自身游标协议并收紧既有 `sourceBudgetBytes`；`group_read` 与 `group_external_read` 复用既有授权回执查找路径；MCP 沿用原 `serviceBinding`；`read_image` 保留图片块仅对其文本部分应用文本预算；
3. 其余超限工具结果复用既有静态挂入的 `read_tool_result` 投影为有界预览与续读句柄，并稳定化 `continuation::save()` 的 `run` 键（`call["runId"] → message → turn.run_id`）及兼容 `toolName` 以防跨轮 `reference` 漂移；数据库 MUST 完整保留原始 `call["result"]` 供无损历史追溯与逐字拼回。

#### Scenario: 单条超大 MCP/文件结果或同轮 15 路分页/并行调用均受单轮总预算约束且可续读

- **WHEN** 普通网关成员单次调用任意工具返回数 MB 结果，或同一步并行发起 15 次工具/分页调用（含 `read_spill`/`read_tool_result`）累计超出单轮总内联上限，随后继续对话或经 `continueWork` 重建历史
- **THEN** 模型上下文在当前步与历史重建中均严格受限于单条与单轮序列化总预算，分页工具保留原游标不套娃，`read_context_source`/`group_external_read`/MCP 沿用各自原授权与续读契约，数据库完整原件无损可逐字拼回且跨轮 `reference` 保持稳定
