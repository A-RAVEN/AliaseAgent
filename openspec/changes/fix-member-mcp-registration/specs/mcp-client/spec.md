> 2026-12-26 与 [群任务简化](../../../simplify-group-tools-from-chat-evidence/overlap.md) 对齐。依 E5、E8 区分真实操作与群主决定。 原条款见 Git 54ca393，保留历史验收及未验结论。

## MODIFIED Requirements

### Requirement: agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）

核心 SHALL 保留 `mcp_register` 作为注册和更新的模板权限及旧调用兼容入口。新装配的获准模型请求 SHALL 将该权限展开为 `mcp_register_stdio` 和 `mcp_register_http` 两个明确入口，不同时展示通用注册工具。两者与既有 `mcp_unregister`（按名注销）、`mcp_list`（只读查询）均受核心工具目录和模板子集约束，复用同一注册服务、配置校验与写路径。既有 CLI、RPC、模板和历史调用保持兼容，MUST NOT 通过别名增加授权。

`mcp_list` SHALL 只读状态。所有注册入口和 `mcp_unregister` 的工具描述 SHALL 告知两者会**修改持久应用配置**（写入 `config.json` 的 `mcp` 块、重启后仍生效）；stdio 服务器将**以本机用户权限启动进程**；没有沙箱、没有审批提示、效果不可撤销（沿用「外部工具的安全告知」的诚实告知立场，MUST NOT 增加确认弹窗或权限模式）。各注册入口的描述 SHALL 说明：注册成功后新工具从**下一次模型请求**起可用（当前在途请求不含它们）。

校验 SHALL 先于写盘：服务器名违反 `[A-Za-z0-9_-]{1,32}`、同时给 `command` 与 `url`、两者都不给、`args`/`env`/`headers` 形状非法、`enabled` 非布尔——SHALL 返回 `ok:false` 且 `config.json` 未被修改，错误可归因（哪个键、什么原因）。`mcp_unregister` 对不存在的名字 SHALL 返回可归因失败，MUST NOT 静默成功。

#### Scenario: 成员缺少工作授权

- **WHEN** 成员未领取任务或执行授权已经失效，且没有适用的工具豁免
- **THEN** 注册与注销 SHALL 在写入或启动服务前被拒绝，MCP 来源重绑后旧的工具豁免 SHALL NOT 继续生效

#### Scenario: 注册成功并返回发现工具清单

- **WHEN** 模型调用 `mcp_register_stdio` 注册一个可连接的假 stdio 服务器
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
- **THEN** 该 Agent 的请求工具定义里没有任何注册入口，直接指定别名也不能取得权限，其余模板不受影响

#### Scenario: 只呈现所选传输需要的参数

- **WHEN** 获准成员获取工具定义
- **THEN** 本地模型定义要求 name、command、args，无参程序填空数组，仅另允许 env、cwd、enabled。服务端兼容无参独立程序，启用裸 Node 且未指定脚本、启动选项或预载时先提示补全 args，不写入或启动。HTTP 入口要求 name、url，仅另允许 headers、enabled。两者禁止额外字段，服务端独立校验，不根据错误输入静默切换传输

#### Scenario: 旧调用和实际连接结果

- **WHEN** 旧调用或 RPC 提交合法的单一传输配置
- **THEN** 使用相同授权和注册服务，保持原配置、持久化和连接状态语义。注册结果以实际发现为准，不将已保存等同于已连接

### Requirement: 状态与可观测性

系统 SHALL 为每个配置的服务器维护可读状态：名字、传输、状态（`disabled` / `connecting` / `connected` / `failed`）、时代与协商版本、工具数、最后错误。连接、发现、重连、关闭、失败 SHALL 各写一行日志，含服务器名与可归因原因；stdio 的 stderr SHALL 持续排空并逐行记录来源和安全标记，不记录服务原文或私有配置但 MUST NOT 被当作错误判定（规范明确 stderr 不是错误信号）。

无头核心 SHALL 提供 `mcp.status` 方法返回这些状态（按名字排序；未配置时返回空列表而不是错误）；方法名 SHALL 出现在 `kCoreRpcMethodNames` 且与 `_registerMethods` 一致（漏注册抛错），并出现在用户文档的 RPC 表里（按表行核对）。

#### Scenario: 状态反映三种情形

- **WHEN** 配置里有一个连上的服务器、一个连不上的服务器、一个 `enabled:false` 的服务器，调用 `mcp.status`
- **THEN** 返回三项：连上的 `state=connected` 且 `toolCount` 为其工具数、带 `era`/`protocolVersion`；连不上的 `state=failed` 且 `lastError` 非空；禁用的 `state=disabled` 且未建立连接

#### Scenario: 未配置时是空表

- **WHEN** 没有 `mcp` 配置时调用 `mcp.status`
- **THEN** 返回 `{servers: []}`（成功响应，不是错误码）

#### Scenario: 方法清单与文档一致

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.status` 可被调用、`kCoreRpcMethodNames` 与实现一致，且文档 RPC 表里有它独立一行

#### Scenario: 失败日志可归因

- **WHEN** 一个 stdio 服务器的可执行文件不存在
- **THEN** 日志有一行含该服务器名、启动阶段与「找不到 / 无法启动」这类原因；stderr 行（若有）只以独立安全标记出现。不得泄漏 command、args、路径、环境变量、请求头或服务反射值

## ADDED Requirements

### Requirement: 注册错误可安全纠正

系统 MUST 在写盘和连接前校验新旧入口，报告具体错误类别、可公开字段和修正方向。系统 SHALL 保留必要的安全结构信息，保护参数值，同时保持无进展时收尾和未知副作用防重放。

#### Scenario: 漏填与冲突

- **WHEN** 兼容调用既未给 command 也未给 url、同时给两者，或专用入口缺必填项、跨传输、字段为空或类型错误
- **THEN** 对应错误准确区分原因。下一次允许纠错的模型输入包含必要的字段结构和纠正方向，不写盘、不联网、不启动服务

#### Scenario: 保护敏感值并允许有效修订

- **WHEN** 参数包含本地路径、命令、请求头、URL、环境变量、未知键或服务反射值
- **THEN** 新旧名称及桥接调用的历史、上下文、回执和诊断只保留安全的已知字段结构与必要分类，不回显敏感键值。用户原消息保持原样
- **AND** 同一权限下真正修正参数后可继续，不能因统一脱敏占位误判为重复，也不能靠更换调用编号或无关字段无限重试

### Requirement: 成员实际使用新服务的依据

系统 SHALL 将配置保存、连接、工具发现和实际调用分别关联至本次工作及服务代次，按实际工具回执记录，不以配置成功或工作结清推断文件内容。

#### Scenario: 接入并读取文件

- **WHEN** 成员受托接入指定服务并通过新工具读取文件
- **THEN** 注册成功后下一次可用业务工具的模型请求含对应原生工具。本次授权来源的真实读取成功才具备读取依据，公开结果须能与实际文件核对

#### Scenario: 保存后失败或来源已改变

- **WHEN** 已写入配置但连接失败、被禁用、服务被替换、缺少所需工具或调用返回业务错误
- **THEN** 如实区分已保存和未完成的部分，不能确认已接通并读取。仅要求保存禁用配置时按该目标核对，不强求启动
