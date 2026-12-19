## MODIFIED Requirements

### Requirement: 目录解析按 magpie 事实标准逐字段回落

解析 `{data:[...]}` 响应时，每个模型条目 SHALL 记录 `id`、`display_name`、`context_window`、`max_output_tokens`、`modalities.input`、`modalities.output`、`supported_reasoning_levels[].effort`、`native_endpoints`、`pricing`；`native_endpoints` 与 `pricing` 缺失 SHALL 记为"未知"（该网关文档语义：未知整个省略），MUST NOT 补齐成空集合冒充已知。回落规则：单条缺 `id` 或 `id` 非字符串 → 丢弃该条并打一行日志点名原始 JSON，其余条目照常入库，被丢弃条数 SHALL 计入"丢弃 X"而 **不计入**"移除"；`context_window` 缺失或非正整数 → 该条记"窗口未知"；`supported_reasoning_levels` 为 `[]` → 合法语义"无已知档位"，不算解析失败；`modalities.input` 含不在模板旧字段中的取值（如 `video`）→ 目录 MUST 照录原值，任何过滤只发生在回填模板输入框之时（检测≠能力，略去必须可见）。宿主 SHALL 根据原始输入列表独立解析视频能力，有效列表包含 video 为已声明，非空有效列表不含 video 为未声明支持，缺失、空或格式错误为未知。不得依据输出模态、模型名或 native_endpoints 推断支持。响应顶层不是对象、`data` 缺失或非数组 → 判定"该端点不是 magpie 标准目录"，本次结果整体作废，旧目录保留；完整原始响应 SHALL 写入 `~/.aliasagent/logs/model_discovery_error_<UTC 时刻>.txt`，界面 SHALL 显示总字符数、按既有配置 `spill.preview_chars` 长度的预览、以及"已略去多少字符、完整内容见 <路径>"（截断可见且可恢复）。

#### Scenario: 实测网关目录落库

- **WHEN** 对本机 magpie 网关探测成功（2026-11-04 实测其目录含 10 条、3 个上游）
- **THEN** 每个条目的 `id`、`display_name`、`context_window`（如 `deepseek/deepseek-flash` 为 1048576）、`modalities.input`（含 `video` 的照录）、`supported_reasoning_levels` 全部写入 `providers.<名>.models`

#### Scenario: 坏条目不砸整份目录

- **WHEN** 响应 `data` 数组里有一条缺 `id`
- **THEN** 其余条目全部正常入库，日志有一行点名被丢弃条目的原始 JSON

#### Scenario: 非标准响应整体作废

- **WHEN** 端点返回顶层数组或非 JSON 文本
- **THEN** 判定不是 magpie 标准目录，旧目录与 `discovered_at` 不变，界面显示总字符数、按 `spill.preview_chars` 长度的预览、"已略去多少字符"与完整响应落盘文件的路径

#### Scenario: 截断后全文仍可取回

- **WHEN** 原始响应超过预览长度且用户在界面看到截断标记
- **THEN** 按界面给出的 `~/.aliasagent/logs/model_discovery_error_<UTC 时刻>.txt` 路径能读到与网关返回逐字节相同的完整响应

#### Scenario: 目录与模板能力分别处理

- **WHEN** 两家 Provider 有同名模型，一家声明 video，另一家没有输入信息
- **THEN** 只有前者提供原生视频候选，后者显示未知。回填与保存模板不向旧 input_modalities 写入 video，不抹掉目录的原始声明
