## MODIFIED Requirements

### Requirement: Agent 按生效配置过滤实际工具与请求参数

系统 SHALL 以 `ToolCatalog` 作为**本地**工具定义的唯一只读目录，Agent SHALL 按实例生效配置过滤该目录中的工具，只有配置允许的工具才能进入模型请求。配置或编辑结果含目录中不存在的工具名时 SHALL 显式报错并列出名字，不得静默丢弃。模型、`thinkingMode`、`thinkingEffort` 和系统提示词 SHALL 由同一份实例生效配置传入既有 `sendMessage` 路径，不得在发送前从其它全局配置重新读取。

在「目录 ∩ 模板清单」之外，候选工具清单 SHALL **无条件追加**两类不属于本地目录的全局工具：`load_skill`（既有行为）与当前已发现的 MCP 工具（`mcp__` 前缀，见 `mcp-client` 能力）。这两类 MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 让未列出它们的模板报 `UnknownToolsException`；模板里手写了 `load_skill` 时不得重复追加。MCP 工具 SHOULD 按 `(服务器, 原始名)` 排序后追加，使同一集合的请求前缀稳定。每次实际请求 SHALL 按角色、工作、授权和资源范围再过滤。单人自动工作仅允许在取得执行授权前展示符合条件的入口，执行前仍须取得授权并完整复核。

`mcp__` 前缀的 `tool_use` SHALL 路由到 MCP 客户端执行（见 `mcp-client` 的「调用路由与结果映射」）；该前缀命中但工具不存在、服务器未连接或已移除时 SHALL 返回可归因失败（含名字与服务器），MUST NOT 落到通用 `Unknown tool:` 文案、MUST NOT 静默成功。没有 MCP 配置时不额外注入远程工具。

#### Scenario: 未允许的工具不发送

- **WHEN** 模板允许文件读取工具但不允许命令工具，使用该模板的 Agent 发起模型请求，且允许直接读取
- **THEN** 请求的工具定义包含文件读取工具且不包含命令工具

#### Scenario: 未知工具名必须可见

- **WHEN** 既有配置或模板编辑结果包含 `ToolCatalog` 中不存在的工具名
- **THEN** 创建或保存失败并列出该工具名，不得只从请求中静默移除后继续

#### Scenario: 请求参数来自本实例

- **WHEN** 一个 Agent 使用指定模型、推理强度和系统提示词发起请求
- **THEN** 实际 `sendMessage` 参数与该 Agent 的生效配置一致，不使用 `general` 或其它实例的值

#### Scenario: MCP 工具进入候选且不入本地目录

- **WHEN** 已发现 MCP 工具 2 个，模板的工具清单只写了 `read_file`，当前身份和执行授权允许所有候选
- **THEN** 请求里的工具名包含 `read_file`、2 个 `mcp__*` 与 `load_skill`；`ToolCatalog.nameSet` 不含任何 `mcp__*`；模板保存/创建不因清单里没有它们而报错

#### Scenario: MCP 调用被路由而不是落 Unknown tool

- **WHEN** 模型对一个 `mcp__fixture__echo` 发起 `tool_use`
- **THEN** 该调用被 MCP 客户端处理（假服务端收到原始名 `echo` 的 `tools/call`），工具结果回喂；结果文本不含 `Unknown tool`

#### Scenario: 不存在的 MCP 工具给可归因失败

- **WHEN** 模型对一个不存在的 `mcp__fixture__missing` 发起 `tool_use`
- **THEN** 工具结果失败，错误文本含该名字与服务器名（不是通用 `Unknown tool`），且整轮继续完成

#### Scenario: 没有 MCP 时的工具集合

- **WHEN** 未配置 MCP，模板工具清单为默认列表
- **THEN** 仅原有本地工具、全局工具及当轮控制工具可按权限进入请求，不重复追加

#### Scenario: 认领前后的请求
- **WHEN** 多人群成员认领一项工作，汇报后结束本次执行，随后在另一轮继续原任务，模板和已发现工具均未改变
- **THEN** 保留原认领。仅当本次调度已核准关联该任务时，依赖该授权的工具才可进入实际请求，用户配置不变。先前的工具调用与结果仍可关联，历史记录不赋予新权限
