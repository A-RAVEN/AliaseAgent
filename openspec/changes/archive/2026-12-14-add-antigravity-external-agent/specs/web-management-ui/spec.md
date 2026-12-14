## MODIFIED Requirements

### Requirement: Codex 型 Provider 的管理与探测

web Providers 页 SHALL 支持添加/编辑 **Codex 和 Antigravity 型 provider**：表单提供类型选择（`HTTP` / `Codex` / `Antigravity`）；选任一外部类型时隐藏网关地址与密钥控件（不写 `base_url` / `api_key`），显示可选的 `command`、`startup_timeout_ms`、`shutdown_timeout_ms`（后两者留空 = 用缺省）；保存走既有 `config.save`，payload 带相应的 `kind: "codex"` 或 `kind: "antigravity"`。HTTP provider 的现有表单、字段、探测与保存行为 MUST 逐字不变。本条覆盖既有 Provider 管理页对「每个 Provider 显示网关地址/密钥」的适用范围：两种外部 provider 不显示这两个字段，改显示 `command` / 超时。

#### Scenario: 按提供方探测目录
- **WHEN** 用户发起 Codex 探测或遇到探测错误
- **THEN** Codex provider 的「探测」SHALL 走 `provider-model-discovery` 的 Codex 模型发现（`model/list` RPC，失败回退 `~/.codex/models_cache.json`）：成功时把模型目录写回该 provider 并显示模型条数/档位；失败时行内显示可归因原因（不静默清空旧目录），且不阻塞模板保存/聊天发送。探测器/缓存都失败时，模板编辑器按「模板编辑器的 provider 驱动模型与档位」的降级分支处理。

#### Scenario: 新建 Codex provider

- **WHEN** 用户在 Providers 页新建一个类型为 Codex 的 provider，填名称与可选 command 后保存
- **THEN** 配置的 `providers.<名>` 带 `kind: "codex"`、不含 `api_key`/`base_url`；重开编辑页仍显示 Codex 类型与 command

#### Scenario: Codex provider 探测成功

- **WHEN** 用户对一个可用的 Codex provider 点「探测」，`model/list` 返回模型
- **THEN** 该 provider 的 `models` / `discovered_at` 写回，行内显示模型条数与档位；HTTP provider 的探测路径不变

#### Scenario: Codex provider 探测失败

- **WHEN** `model/list` 失败且 `~/.codex/models_cache.json` 也不可用
- **THEN** 行内显示可归因失败原因，旧目录原样保留；MUST NOT 静默清空目录、MUST NOT 让 Providers 页崩溃

#### Scenario: HTTP provider 表单不变

- **WHEN** 用户编辑一个没有 `kind` 的既有 provider
- **THEN** 表单仍显示网关地址/密钥，探测仍走既有 `GET /v1/models`，行为与本能力引入前一致

#### Scenario: 编辑 Antigravity 条目
- **WHEN** 用户在桌面登记 Antigravity 并探测，随后在配对 Android 上重开
- **THEN** 显示同一主机的执行类型、命令、超时与模型探测结果，远端沿用本机命令来源限制，不能指定任意可执行文件。保存其他条目不丢失 Antigravity 字段

## ADDED Requirements

### Requirement: Antigravity 双端首启、模板和运行反馈
桌面和配对 Android SHALL 使用同一主机的执行目标。首启和新增模板在主机发现本地 Antigravity 时提供独立入口。模型、思考强度、指令、头像和工具均按目标呈现，外部目标隐藏内置窗口及压缩设置。群成员、工具活动、停止、错误和原生上下文说明显示实际目标。

#### Scenario: 两个本地选项与一个网关并存
- **WHEN** 从空配置使用本地 Antigravity 创建默认模板，再添加已登记目标和网关并来回切换
- **THEN** 本地选项不要求网关或模型，已登记目标可从账号目录选择或手填，编辑与重开保持原值。未使用的目标不触发登录，Codex 默认选择和网关字段不被覆盖

#### Scenario: 跨端核对同一执行
- **WHEN** 用户在手机和桌面查看同一单聊、混合群及成员历史
- **THEN** 两端均能区分真实提供方、显示同一轮工具结果与最终状态，支持停止和继续。外部成员无伪造占用环，公开视图无私有参数，失败后不残留生成中状态
