## ADDED Requirements

### Requirement: agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）

系统 SHALL 提供三个内置工具：`mcp_register`（注册或更新一个 MCP 服务器，参数 = 服务器名 + 与「MCP 服务器配置块」要求同形的 stdio 或 Streamable HTTP 传输配置 + 可选 `enabled`）、`mcp_unregister`（按名注销）、`mcp_list`（返回各服务器状态，薄适配既有状态快照）。三者 SHALL 注册进现行核心工具目录并进入基础工具清单；模板用工具子集排除时 SHALL NOT 出现在该 Agent 请求里。三者 SHALL 是核心注册服务的薄适配器，MUST NOT 自带第二份校验或写盘逻辑。

`mcp_list` SHALL 只读状态。`mcp_register` 和 `mcp_unregister` 的工具描述 SHALL 告知两者会**修改持久应用配置**（写入 `config.json` 的 `mcp` 块、重启后仍生效）；stdio 服务器将**以本机用户权限启动进程**；没有沙箱、没有审批提示、效果不可撤销（沿用「外部工具的安全告知」的诚实告知立场，MUST NOT 增加确认弹窗或权限模式）。`mcp_register` 的描述 SHALL 说明：注册成功后新工具从**下一次模型请求**起可用（当前在途请求不含它们）。

校验 SHALL 先于写盘：服务器名违反 `[A-Za-z0-9_-]{1,32}`、同时给 `command` 与 `url`、两者都不给、`args`/`env`/`headers` 形状非法、`enabled` 非布尔——SHALL 返回 `ok:false` 且 `config.json` 未被修改，错误可归因（哪个键、什么原因）。`mcp_unregister` 对不存在的名字 SHALL 返回可归因失败，MUST NOT 静默成功。

#### Scenario: 成员缺少工作授权

- **WHEN** 成员未领取任务或执行授权已经失效，且没有适用的工具豁免
- **THEN** 注册与注销 SHALL 在写入或启动服务前被拒绝，MCP 来源重绑后旧的工具豁免 SHALL NOT 继续生效

#### Scenario: 注册成功并返回发现工具清单

- **WHEN** 模型调用 `mcp_register` 注册一个可连接的假 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"connected"`，且 `tools` 列出该服务器全部 `mcp__<名>__*` 公开名（只列名，不含 schema）；`config.json` 的 `mcp.servers` 含该条目

#### Scenario: 校验失败不写盘

- **WHEN** 模型调用 `mcp_register` 同时给 `command` 与 `url`（或服务器名含空格）
- **THEN** 结果 `ok:false` 且错误点名原因；`config.json` 与注册前逐字节相同，无任何连接动作

#### Scenario: 已注册但连不上

- **WHEN** 模型注册一个 command 不存在的 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"failed"` 且 `error` 含可归因原因；条目保留在 `config.json`（与手编的死服务器同待遇），`mcp_list` 可见其为 failed

#### Scenario: 注销与未知名字

- **WHEN** 先注销一个已注册服务器，再注销一次同名
- **THEN** 第一次 `ok:true` 且条目从 `config.json` 移除；第二次 `ok:false` 点名该名字不存在

#### Scenario: 模板排除后工具不出现

- **WHEN** 某 Agent 模板的工具清单不含 `mcp_register`
- **THEN** 该 Agent 的请求工具定义里没有它（其余模板不受影响）

### Requirement: 注册写路径与持久化

注册/注销 SHALL 走唯一写路径：读**最新** `config.json` → 修改 `mcp` 块 → 整份写回（沿用「保存配置不丢 mcp 块」的保真口径，providers / agent_types / profile 等其它块 MUST NOT 受影响）→ 触发现有 Rust MCP 管理器的差量同步。写盘 SHALL 串行（复用核心配置写回路径），MUST NOT 引入第二把锁或与 `config.save` 竞争的并行写。

注册条目 SHALL 持久化：核心重启后按既有启动路径自动连接（与用户手编 config.json 完全等价）。同名注册 SHALL 等价于更新：旧连接关闭、按新配置重连（复用既有差量场景「改配置原地重连」），MUST NOT 发明第二套更新语义。

#### Scenario: 写路径不动其它块

- **WHEN** 在含 providers、agent_types、profile 与既有 mcp 服务器的配置上注册新服务器
- **THEN** 写回后其它块逐字段不变，既有服务器条目不变，仅 `mcp.servers` 多一项

#### Scenario: 重启后仍在

- **WHEN** agent 注册一个服务器后核心重启
- **THEN** 启动路径按 `config.json` 的 `mcp` 块自动连接该服务器，其工具出现在装配清单（与用户手编等价）

#### Scenario: 同名注册即更新

- **WHEN** 对已连接的服务器 A 以不同 `args` 再次 `mcp_register`
- **THEN** A 的旧连接被关闭、按新配置重连（日志可辨），其它服务器连接不动；结果反映新配置的发现结果

### Requirement: 注册的即时生效

注册写盘且发现完成后，**下一次装配**的请求工具清单 SHALL 含新服务器的 `mcp__*` 工具（沿用装配每轮现读），MUST NOT 要求重启、重建 Agent 实例或用户再发一条特定消息。注销后下一轮装配 SHALL 不再含其工具。`mcp_register` 返回前 SHALL await 该服务器的连接与 `tools/list`（受 `connect_timeout_ms` 约束），使结果里的工具清单是真实发现结果而非预期。

#### Scenario: 注册后下一次请求即可调用

- **WHEN** 模型在第 N 轮调用 `mcp_register` 成功，第 N+1 轮对其中一个新工具发起 `tool_use`
- **THEN** 第 N+1 轮请求的 tools 含该 `mcp__` 工具，调用按既有路由到达服务器并返回结果

#### Scenario: 注销后下一轮消失

- **WHEN** 模型调用 `mcp_unregister` 注销服务器 A
- **THEN** 下一轮装配的工具清单不含 `mcp__A__*`，再调用该名按「已移除的工具名」可归因失败

#### Scenario: 一次发送的后续请求与过期调用

- **WHEN** 网关在一次用户发送内再次请求模型，或者核心重新装配外部工具桥
- **THEN** 核心 SHALL 同步更新定义和来源快照，保持只允许纠错工具的请求限制。已发出的调用在对应来源被替代或删除重建后 SHALL 被拒绝。当前外部客户端已缓存的目录不作热更新保证。

#### Scenario: 注册禁用项或非法参数

- **WHEN** 本机传入 name 和扁平传输字段
- **THEN** enabled 为 false 时 SHALL 保存 disabled 且不启动。显式 null、跨传输键、畸形配置和不存在的注销 SHALL 在任何写盘或连接前拒绝，旧配置也不触发迁移。等待被替代时 SHALL 返回 superseded。配对设备 SHALL NOT 获得本机注册权限。

### Requirement: MCP 注册的 RPC 面

无头核心 SHALL 提供 `mcp.register` 与 `mcp.unregister` 方法，参数与结果同 agent 工具面（同一实现）；方法名 SHALL 在 Rust RPC 分发与管理 CLI 方法清单中一致，写入仅向受信本机管理调用方开放，并出现在用户文档的 RPC 表里（按表行核对）。`mcp.status` 行为不变。

#### Scenario: RPC 注册与工具注册等价

- **WHEN** 客户端经 `mcp.register` 注册假服务器，随后装配获准成员的工具清单
- **THEN** 该服务器工具出现（与 agent 工具注册后的状态一致），`mcp.status` 显示 connected

#### Scenario: 方法清单与文档一致

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.register` / `mcp.unregister` 可被调用、清单与实现一致，且文档 RPC 表里各有独立一行
